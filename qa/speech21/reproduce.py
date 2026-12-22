#!/usr/bin/env python3
"""Recreate the exact source-locked 63-clip corpus without storing speech on GitHub."""
import argparse
import concurrent.futures
import csv
import hashlib
import io
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tarfile
import tempfile
import wave

from rounding import restore_pcm

MANIFEST_SHA = '0e9efc5ad352fee191e22488c94f936d36978865a6b7ee36c8819ba84f01b783'
FLEURS = 'https://huggingface.co/datasets/google/fleurs/resolve/70bb2e84b976b7e960aa89f1c648e09c59f894dd/data'
CV = 'https://huggingface.co/datasets/fsicoli/common_voice_17_0/resolve/8262c16bf297c87a9cd88c51997c4758ed7a8ba2'
LOCALES = {s[:2]:s for s in ('ru_ru en_us kk_kz ky_kg uz_uz be_by fr_fr es_419 ka_ge hy_am ro_ro '
                             'az_az tg_tj de_de it_it nl_nl pl_pl pt_br').split()}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def fetch(url, cap, partial=False):
    cmd = ['curl', '--proto', '=https', '--proto-redir', '=https', '--retry', '3', '--max-time', '90',
           '--retry-max-time', '180', '--silent', '--show-error', '--fail', '--location', '--max-filesize', str(cap)]
    if partial:
        cmd.extend(['--range', f'0-{cap - 1}'])
    data = subprocess.run(cmd + [url], stdout=subprocess.PIPE, check=True).stdout
    if partial and len(data) != cap:
        raise ValueError('short archive response')
    return data


def wav_bytes(pcm):
    buf = io.BytesIO()
    with wave.open(buf,'wb') as wav:
        wav.setnchannels(1)
        wav.setsampwidth(2)
        wav.setframerate(16000)
        wav.writeframes(pcm)
    return buf.getvalue()


def fleurs_pcm(audio):
    # The 54 pinned FLEURS utterances are little-endian mono float32 WAVs.
    # Match the original RC2 fixture converter, independent of SIMD rounding.
    if (len(audio) < 58 or audio[:4] != b'RIFF' or audio[8:16] != b'WAVEfmt '
            or struct.unpack_from('<HHI', audio, 20) != (3, 1, 16000)
            or struct.unpack_from('<H', audio, 34)[0] != 32
            or audio[50:54] != b'data' or (len(audio) - 58) % 4
            or struct.unpack_from('<I', audio, 54)[0] != len(audio) - 58):
        raise ValueError('unexpected FLEURS float WAV layout')
    return b''.join(struct.pack('<h', min(32767, max(-32768, round(x * 32768))))
                    for x, in struct.iter_unpack('<f', audio[58:]))


def common_voice_wav(audio, row):
    # Prefer the native decoder. Retry with scalar operations only if needed.
    for flags in ([], ['-cpuflags', '0']):
        try:
            pcm = subprocess.run(
                ['ffmpeg', '-nostdin', '-v', 'error', *flags, '-i', 'pipe:0',
                 '-threads', '1', '-ac', '1', '-ar', '16000', '-f', 's16le', 'pipe:1'],
                input=audio, stdout=subprocess.PIPE, timeout=45, check=True).stdout
            data = wav_bytes(pcm)
            if sha(data) != row['sha256']:
                data = wav_bytes(restore_pcm(row['wav'], pcm))
            if sha(data) == row['sha256']:
                return data
        except (ValueError, OverflowError, subprocess.SubprocessError):
            if flags:
                raise
        if not flags:
            print(f"{row['wav']}: retrying MP3 with scalar FFmpeg", flush=True)
    raise ValueError(f"{row['wav']} MP3 conversion failed both WAV checksum checks")


def prepare(group, output, cache):
    code = group[0]['lang']
    cv = code in ['ba','tk','tt']
    if cv:
        archive_url = f'{CV}/audio/{code}/test/{code}_test_0.tar'
        tsv_url = f'{CV}/transcript/{code}/test.tsv'
    else:
        archive_url = f'{FLEURS}/{LOCALES[code]}/audio/test.tar.gz'
        tsv_url = f'{FLEURS}/{LOCALES[code]}/test.tsv'
    cap = 1_000_000 if cv else 4_194_304
    if cache is None:
        raw_tsv = fetch(tsv_url, 10_000_000)
        raw_archive = fetch(archive_url, cap, True)
    else:
        raw_tsv = (cache / (code + '.tsv')).read_bytes()
        raw_archive = (cache / (code + ('.tar' if cv else '.tgz'))).read_bytes()
    lines = io.StringIO(raw_tsv.decode('utf-8'))
    if cv:
        refs = {r['path']: r['sentence'] for r in csv.DictReader(lines, delimiter='\t', quoting=csv.QUOTE_NONE)
                if r['locale'] == code and int(r['up_votes']) >= 2 and int(r['down_votes']) == 0}
    else:
        refs = {r[1]: r[3] for r in (s.rstrip('\n').split('\t') for s in lines) if len(r) >= 4}
    wanted = {r['source']:r for r in group}
    with tarfile.open(fileobj=io.BytesIO(raw_archive), mode='r|*') as stream:
        for member in stream:
            if member.name not in wanted:
                continue
            row = wanted.pop(member.name)
            if not member.isreg() or not 0 < member.size <= 3_000_000:
                raise ValueError('invalid audio member')
            row['source'] = archive_url + '#' + member.name
            row['text'] = refs[Path(member.name).name].strip()
            row['license'] = 'CC0-1.0' if cv else 'CC-BY-4.0'
            row['reference_url'] = tsv_url
            audio = stream.extractfile(member).read()
            if sha(audio) != row['source_sha256']:
                raise ValueError('source audio changed')
            data = common_voice_wav(audio, row) if cv else wav_bytes(fleurs_pcm(audio))
            if sha(data) != row['sha256']:
                raise ValueError(f"{row['wav']} WAV checksum differs. Check FFmpeg version and architecture.")
            (output / row['wav']).write_bytes(data)
            if not wanted:
                return
    raise ValueError('missing archive member')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path, help='new output directory')
    parser.add_argument('--cache', type=Path, help='optional local archive prefix cache')
    args = parser.parse_args()
    src = Path(__file__).resolve().parent / 'corpus'
    groups = {}
    for line in (src/'selection.tsv').read_text(encoding='ascii').splitlines():
        wav,member,original,converted,seconds = line.split('\t')
        code = wav[:2]
        rows = groups.setdefault(code, [])
        if wav != f'{code}-{len(rows)+1:02}.wav' or code not in set(LOCALES) | {'ba','tk','tt'}:
            raise ValueError('invalid fixture name')
        rows.append(dict(lang=code,wav=wav,text='',sha256=converted,source=member,license='',human=True,
                         source_sha256=original,reference_url='',duration_s=float(seconds)))
    if len(groups) != 21 or any(len(g)!=3 for g in groups.values()):
        raise ValueError('incorrect fixture selection')
    if args.output.exists():
        raise FileExistsError(args.output)
    with tempfile.TemporaryDirectory(dir=args.output.parent) as tmp:
        dest = Path(tmp) / 'recordings'
        dest.mkdir()
        with concurrent.futures.ThreadPoolExecutor(max_workers=5) as pool:
            jobs = [pool.submit(prepare, group, dest, args.cache) for group in groups.values()]
            for job in concurrent.futures.as_completed(jobs):
                job.result()
        raw = ''.join(json.dumps(r,ensure_ascii=False)+'\n' for group in groups.values() for r in group).encode()
        if sha(raw) != MANIFEST_SHA:
            raise ValueError('reference or manifest checksum mismatch')
        (dest/'manifest.jsonl').write_bytes(raw)
        shutil.copyfile(src/'NOTICE.md',dest/'NOTICE.md')
        dest.rename(args.output)
    print(f'{len(groups)} locales, 63 verified WAV files in {args.output}')


if __name__ == '__main__':
    main()
