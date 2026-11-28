"""Restore the model pinned in git, or verify an existing offline copy."""
import argparse
from pathlib import Path
import sys
import tempfile
from urllib.request import urlopen

MODEL = Path(__file__).resolve().parents[1] / 'models' / 'gigaam-v3'
if __name__ == '__main__':
    sys.path.insert(0, str(MODEL.parents[1]))
from model_files import VAD_FOLDER, VAD_MODEL, model_entries, verified

VAD_SOURCE = 'https://raw.githubusercontent.com/snakers4/silero-vad/v5.0/files/silero_vad.onnx'


def prepare_file(target, entry, source, offline):
    if verified(target, entry):
        return
    if offline:
        raise RuntimeError(f'Отсутствует или повреждён файл модели {target.name}')
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=target.parent, delete=False, suffix='.partial') as out:
        temporary = Path(out.name)
    try:
        with urlopen(source, timeout=120) as response, temporary.open('wb') as out:
            while block := response.read(1024 * 1024):
                out.write(block)
        if not verified(temporary, entry):
            raise RuntimeError(f'Контрольная сумма файла {target.name} не совпала')
        temporary.replace(target)
    finally:
        temporary.unlink(missing_ok=True)


def prepare(offline=False):
    manifest = model_entries(MODEL)
    remote = f"https://huggingface.co/{manifest['repository']}/resolve/{manifest['revision']}/"
    for entry in manifest['files']:
        name = entry['name']
        prepare_file(MODEL / name, entry, remote + name, offline)
    prepare_file(MODEL.parent / VAD_FOLDER / VAD_MODEL['name'], VAD_MODEL, VAD_SOURCE, offline)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--offline', action='store_true', help='Verify all files without any downloads')
    prepare(parser.parse_args().offline)
