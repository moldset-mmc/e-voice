"""Integration tests for the packaged E Voice executable. No microphone required.

Recordings and reference texts by Conneau et al., Google FLEURS (test split),
https://huggingface.co/datasets/google/fleurs, CC BY 4.0
https://creativecommons.org/licenses/by/4.0/
We convert float32 to PCM16 and concatenate clips, separated by 1.2 s.
Audio and reference files are temporary test inputs only.
"""
import argparse
import hashlib
import io
import json
import re
import struct
import subprocess
import sys
import tarfile
import time
import unicodedata
import wave
from concurrent.futures import ThreadPoolExecutor
from http.client import HTTPException
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen

REV = '70bb2e84b976b7e960aa89f1c648e09c59f894dd'
BASE = 'https://huggingface.co/datasets/google/fleurs/resolve/' + REV + '/data/'
PREFIX = 4 * 1024 * 1024
# One real utterance per language. Pin the first 4 MiB of each compressed test
# archive and the full reference TSV before parsing any downloaded content.
SAMPLES = {
    'en_us': ('10233995782544396174.wav',
              'ed908be44bfedaa4a7b092e5ab5491396e847d7b11e3579a6938b20c3745494e',
              '74c046239374deeb60fa63f258f907388093a32bcaa3140965f70ef05c79f7ca'),
    'ro_ro': ('10062960180544582399.wav',
              'd1206dac96570b773f2d23935230357c2ca6f87acf8580a60d70fb6726d95f73',
              'ac56b925a2a647521ae3177ec3c222617668cbc90b9b86910cdb48d69572ebe3'),
    'ru_ru': ('10011799110630615565.wav',
              '74c205dcb4d7c30b4983f467bbe60e374c04fb8e665a4483f8cfcf78f997015d',
              'cd54f261220f49afbb4c128633a737eca4a22f6c0a8233d3cc891478d06676e6')
}
MIXES = ['ro-en-ru', 'ru-en-ro']


def fetch(path, digest, prefix=False):
    for attempt in range(4):
        headers = {'Range': f'bytes=0-{PREFIX-1}'} if prefix and attempt < 2 else {}
        try:
            with urlopen(Request(BASE + path, headers=headers), timeout=45) as resp:
                # A CDN may ignore Range (HTTP 200). Never read the whole archive.
                data = resp.read(PREFIX if prefix else 2 * 1024 * 1024)
                print(f'{path} HTTP {resp.status}, read {len(data)} bytes', flush=True)
                if hashlib.sha256(data).hexdigest() == digest:
                    return data
                problem = 'SHA-256 mismatch or truncated response'
        except HTTPError as error:
            problem = f'HTTP {error.code}'
        except (OSError, HTTPException) as error:
            problem = type(error).__name__
        print(f'{path}, attempt {attempt + 1}: {problem}', file=sys.stderr)
        if attempt < 3:
            time.sleep(3 * 2 ** attempt)
    raise RuntimeError(f'Could not verify FLEURS {path}: {problem}')


def recording(locale):
    name, archive_hash, tsv_hash = SAMPLES[locale]
    chunk = fetch(locale + '/audio/test.tar.gz', archive_hash, True)
    refs = fetch(locale + '/test.tsv', tsv_hash).decode('utf-8')
    fields = next(r.split('\t') for r in refs.splitlines() if '\t' + name + '\t' in r)
    with tarfile.open(fileobj=io.BytesIO(chunk), mode='r|gz') as archive:
        member = next(m for m in archive if m.name == 'test/' + name and m.isfile())
        src = archive.extractfile(member).read()
    # All three pinned float WAV files have the same 58-byte header.
    if (src[8:16] != b'WAVEfmt ' or struct.unpack_from('<HHI', src, 20) != (3, 1, 16000)
            or src[50:54] != b'data' or len(src) - 58 != int(fields[-2]) * 4):
        raise ValueError(f'Unexpected WAV layout: {name}')
    pcm = b''.join(struct.pack('<h', min(32767, max(-32768, round(x * 32768))))
                   for x, in struct.iter_unpack('<f', src[58:]))
    return pcm, fields[3]


def prepare(directory):
    pcm, refs = {}, {}
    with ThreadPoolExecutor(max_workers=3) as pool:
        for locale, result in zip(SAMPLES, pool.map(recording, SAMPLES)):
            key = locale[:2]
            pcm[key], refs[key] = result
    gap = bytes(19200 * 2)
    for key in MIXES:
        pcm[key] = gap.join(pcm[k] for k in key.split('-'))
        refs[key] = ' '.join(refs[k] for k in key.split('-'))
    pcm['silence'] = bytes(16000 * 2)
    refs['silence'] = ''
    for key, audio in pcm.items():
        with wave.open(str(directory / (key + '.wav')), 'wb') as out:
            out.setparams((1, 2, 16000, 0, 'NONE', 'not compressed'))
            out.writeframes(audio)
    return refs


def words(s):
    return re.findall(r'[^\W_]+', unicodedata.normalize('NFC', s).casefold().replace('ё', 'е'))


def errors(ref, hyp):
    # Word-level Levenshtein distance penalizes omission, insertion and reordering.
    prev = list(range(len(hyp) + 1))
    for i, token in enumerate(ref, 1):
        row = [i]
        for j, other in enumerate(hyp, 1):
            row.append(min(row[-1] + 1, prev[j] + 1, prev[j - 1] + (token != other)))
        prev = row
    return prev[-1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--prepare', action='store_true', help='only generate input WAV files')
    parser.add_argument('executable', nargs='?', type=Path)
    parser.add_argument('directory', type=Path)
    opts = parser.parse_args()
    if opts.prepare == bool(opts.executable):
        parser.error('supply --prepare or the path to the E Voice executable')
    directory = opts.directory.resolve()
    directory.mkdir(parents=True, exist_ok=True)
    report = directory / 'speech-results.json'
    report.unlink(missing_ok=True)
    print(__doc__, flush=True)
    refs = prepare(directory)
    if opts.prepare:
        return
    results = []
    for name, target in refs.items():
        wav = directory / (name + '.wav')
        for language in (['auto'] if name in MIXES or name == 'silence' else [name, 'auto']):
            command = [str(opts.executable.resolve()), '--transcribe', str(wav), language]
            run = subprocess.run(command, stdout=subprocess.PIPE, encoding='utf-8', timeout=180)
            ref, hyp = words(target), words(run.stdout)
            count = errors(ref, hyp)
            # Each mixed recording has at least 15 words in its shortest segment.
            # A completely dropped language or swapped order always fails.
            lines = len(run.stdout.strip().splitlines())
            if name == 'silence':
                passed = run.returncode == 3 and run.stdout == ''
            else:
                passed = (run.returncode == 0 and lines == 1 and bool(ref)
                          and count <= len(ref) * 0.20)
            results.append(dict(sample=name, language=language, passed=passed,
                                wav_sha256=hashlib.sha256(wav.read_bytes()).hexdigest(),
                                words=len(ref), errors=count, lines=lines, exit_code=run.returncode))
            print(f"{'PASS' if passed else 'FAIL'} {name}/{language}: "
                  f"{count} word edits / {len(ref)}, lines {lines}, exit {run.returncode}", flush=True)
            if not passed:
                print(f'expected: {target!r}\nobserved: {run.stdout[:500]!r}')
    report.write_text(json.dumps({
        'source': f'https://huggingface.co/datasets/google/fleurs/tree/{REV}',
        'credit': 'Google FLEURS, Conneau et al., CC BY 4.0, converted to PCM16 and combined',
        'license': 'https://creativecommons.org/licenses/by/4.0/',
        'recordings': {k: v[0] for k, v in SAMPLES.items()},
        'checks': results,
    }, indent=2) + '\n', encoding='utf-8')
    if len(results) != 9 or not all(row['passed'] for row in results):
        sys.exit('Packaged transcription check failed')


if __name__ == '__main__':
    main()
