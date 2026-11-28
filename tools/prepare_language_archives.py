"""Package the verified language catalog from pinned upstream models."""
import argparse
import hashlib
from pathlib import Path
import shutil
import tarfile
from tempfile import TemporaryDirectory
from urllib.error import URLError
from urllib.request import Request, urlopen

from language_packs import MODELS
from tools.package_language import make_archive


CC_BY = 'https://creativecommons.org/licenses/by/4.0/legalcode.txt'
APACHE = 'https://www.apache.org/licenses/LICENSE-2.0.txt'
TEXT_LIMIT = 262144
MOONSHINE_BYTES = 111266225
MOONSHINE_SHA256 = '43232c1d13013d37317163baec3135bd771a186a4356f28c889bab453bb0e891'
NOTICES = {
    'en': '''Moonshine Base English by Useful Sensors, Inc. (dba Moonshine AI).
https://github.com/moonshine-ai/moonshine
The English model is MIT-licensed under Section 1 of the included license.
The Sherpa-ONNX project prepared this quantized export.
https://github.com/k2-fsa/sherpa-onnx
''',
    'ro': '''SpeD Parakeet Ro by the SpeD research team, Apache License 2.0.
https://huggingface.co/gabrielpirlo/Sped_ParakeetRomanian_110M_TDT-CTC
Adapted from the NVIDIA NeMo Parakeet Hybrid TDT-CTC 110M checkpoint,
licensed by NVIDIA under Creative Commons Attribution 4.0 International.
https://huggingface.co/nvidia/parakeet-tdt_ctc-110m
cristimihailax prepared the Romanian ONNX and int8 export.
''',
    'de': '''German FastConformer by NVIDIA, CC BY 4.0.
https://huggingface.co/nvidia/stt_de_fastconformer_hybrid_large_pc
csukuangfj prepared this Sherpa-ONNX transducer export and int8 quantization.
''',
    'es': '''Spanish FastConformer by NVIDIA, CC BY 4.0.
https://huggingface.co/nvidia/stt_es_fastconformer_hybrid_large_pc
OpenVoiceOS prepared the ONNX export.
https://huggingface.co/OpenVoiceOS/stt_es_fastconformer_hybrid_large_pc_onnx
krut42 prepared the int8 CTC export and added Sherpa-ONNX metadata.
''',
    'fr': '''French FastConformer by NVIDIA, CC BY 4.0.
https://huggingface.co/nvidia/stt_fr_fastconformer_hybrid_large_pc
OpenVoiceOS prepared the ONNX export.
https://huggingface.co/OpenVoiceOS/stt_fr_fastconformer_hybrid_large_pc_onnx
krut42 prepared the int8 CTC export and added Sherpa-ONNX metadata.
''',
}


def upstream(url):
    request = Request(url, headers={'User-Agent': 'EVoice-Release-Build/1.0'})
    try:
        return urlopen(request, timeout=60)
    except URLError as exc:
        raise ValueError(f'Could not fetch {url}: {exc}') from exc


def read_license(url, required_text):
    with upstream(url) as response:
        data = response.read(TEXT_LIMIT + 1)
    if len(data) > TEXT_LIMIT or required_text not in data:
        raise ValueError(f'Unexpected licence text at {url}')
    return data


def download(url, path, size):
    with upstream(url) as response, path.open('wb') as output:
        remaining = size
        while remaining:
            block = response.read(min(remaining, 1024 * 1024))
            if not block:
                raise ValueError(f'Incomplete download: {url}')
            output.write(block)
            remaining -= len(block)
        if response.read(1):
            raise ValueError(f'Unexpected download size: {url}')


def stage_moonshine(model, directory, cache):
    stem = model.source.rsplit('/', 1)[1].removesuffix('.tar.bz2')
    archive = cache / (stem + '.tar.bz2') if cache else directory / (stem + '.tar.bz2')
    if not cache:
        download(model.source, archive, MOONSHINE_BYTES)
    with archive.open('rb') as stream:
        if hashlib.file_digest(stream, 'sha256').hexdigest() != MOONSHINE_SHA256:
            raise ValueError('Moonshine upstream archive failed SHA-256 verification')

    targets = {f'{stem}/{name}': (name, size) for name, size, _ in model.files}
    targets[f'{stem}/LICENSE'] = ('LICENSE.txt', None)
    with tarfile.open(archive, 'r|bz2') as source:
        for member in source:
            if member.name not in targets:
                continue
            name, size = targets.pop(member.name)
            valid_size = 0 < member.size <= TEXT_LIMIT if size is None else member.size == size
            if not member.isfile() or not valid_size:
                raise ValueError(f'Unexpected Moonshine archive member: {member.name}')
            with source.extractfile(member) as contents, (directory / name).open('wb') as output:
                shutil.copyfileobj(contents, output)
    if targets:
        raise ValueError(f'Missing Moonshine archive members: {sorted(targets)}')


def prepare_archives(output, cache=None):
    creative_commons = read_license(CC_BY, b'Attribution 4.0 International')
    apache = read_license(APACHE, b'Apache License')
    for language, model in MODELS.items():
        with TemporaryDirectory(prefix=f'evoice-{language}-') as temporary:
            directory = Path(temporary)
            if language == 'en':
                stage_moonshine(model, directory, cache)
            else:
                for name, size, _ in model.files:
                    if cache:
                        shutil.copyfile(cache / language / name, directory / name)
                    else:
                        url = model.source.replace('/tree/', '/resolve/') + '/' + name
                        download(url, directory / name, size)
                terms = apache + b'\n\n' + creative_commons if language == 'ro' else creative_commons
                (directory / 'LICENSE.txt').write_bytes(terms)
            notice = NOTICES[language] + f'\nExact package source: {model.source}\n'
            (directory / 'NOTICE.txt').write_text(notice, encoding='utf-8')
            result = make_archive(language, directory, output)
            print(f'{result.name}: {result.stat().st_size} bytes', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--cache', type=Path, help='Use predownloaded, hash-verified upstream files.')
    args = parser.parse_args()
    try:
        prepare_archives(args.output, args.cache)
    except (OSError, ValueError, tarfile.TarError) as exc:
        parser.exit(1, f'Could not prepare language archives: {exc}\n')


if __name__ == '__main__':
    main()
