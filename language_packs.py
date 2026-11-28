"""Known language assets checked before they reach the inference runtime."""
from dataclasses import dataclass
import hashlib
import os
from pathlib import Path
from shutil import copyfileobj
import sys
from tempfile import TemporaryDirectory
from zipfile import BadZipFile, ZipFile


@dataclass(frozen=True)
class LanguageModel:
    name: str
    recognizer: str
    source: str
    files: tuple[tuple[str, int, str], ...]


# The built-in GigaAM can still be used for Russian and English. These separate
# candidates must pass microphone QA before their archives are published.
MODELS = {
    'en': LanguageModel('Moonshine Base', 'moonshine',
        'https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-moonshine-base-en-quantized-2026-02-27.tar.bz2', (
        ("decoder_model_merged.ort", 109424400,
         'd9d7b333af34bc552580576ddcf248a1c6c839e0d3b43b09afb9376ed009899d'),
        ("encoder_model.ort", 31326816,
         '7c66495948d0d08ec1af454cd4b5514862ae6511e94712a60e6d83eaec8dc8cf'),
        ("tokens.txt", 549350,
         '2870d843e14c1e187bf1913a521562a63b53933814bd7f2145120468f494a049'),
    )),
    'ro': LanguageModel('SpeD Parakeet Ro', 'transducer',
        'https://huggingface.co/cristimihailax/parakeet-ro-110m-tdt-onnx/tree/75b456a58ab5884d6b458ab82094d72de022e76f', (
        ("decoder.int8.onnx", 3955864,
         '28e61e05b00294e01fa95688316f171686e1b8b11340c01af4df8330389262e1'),
        ("encoder.int8.onnx", 131113716,
         'd11d2cd3f46c162cdf0c707808b1e362c3b219c9ee7358528591e61766924ffa'),
        ("joiner.int8.onnx", 1411402,
         '2e232e6ab1c8ec19dedd13056a6438aac2109a5a6ef764032fed3ee78e2c25cd'),
        ("tokens.txt", 10111,
         '1f32243970d6d9cb0a4036953aa4f11847002bf90cf0f0ad6dccfe37b0b9d104'),
    )),
    'de': LanguageModel('NVIDIA FastConformer', 'transducer',
        'https://huggingface.co/csukuangfj/sherpa-onnx-nemo-transducer-stt_de_fastconformer_hybrid_large_pc-int8/tree/df32693bc4328136c455af24035a5ee1ec708df0', (
        ("decoder.int8.onnx", 3955863,
         '4633a4b0a3f21f7ace4df02e772f5b5e63d45f84a71ee1e2660998fc4beb46ad'),
        ("encoder.int8.onnx", 131114014,
         '10fbb959c36c461afb02ea87c109119eb001f30e91a130663bd6d5bbcba74ba9'),
        ("joiner.int8.onnx", 1408183,
         '80f493f2885f6ccbd9cf9c20f4b6c616c2eb6dae48df6a5d4a0653354f7fe66b'),
        ("tokens.txt", 10686,
         'abb1136142604d6d1766ad5060bd4f4b1048d7a096cd094b2d40eec3e666be9f'),
    )),
    'es': LanguageModel('NVIDIA FastConformer', 'ctc',
        'https://huggingface.co/krut42/voice-fastconformer-es-ctc-int8/tree/d7694ab533e189621361a30deb701f189abc7568', (
        ("model.int8.onnx", 173888284,
         '592d3342057253a342aa19cec9937f46645d35d30f52ac427a4ddc72c395a769'),
        ("tokens.txt", 10776,
         '556118db7946e6636018ef59c9e0537b05660b0398e995d60825081e77625e6a'),
    )),
    'fr': LanguageModel('NVIDIA FastConformer', 'ctc',
        'https://huggingface.co/krut42/voice-fastconformer-fr-ctc-int8/tree/8f3995f856738d21f7930e0978344d5237934725', (
        ("model.int8.onnx", 173888277,
         '11dd49f5d63cf948f982a1a95a68d018e3de10a83f3bba642e16db73989d3e43'),
        ("tokens.txt", 10943,
         '1b0a63466e3847115896e795fd64160e689c68efb63c0b648f7a85d33a9a0c1e'),
    )),
}
DOCUMENTS = {'LICENSE.txt', 'NOTICE.txt'}
LANGUAGE_LABELS = {
    '': 'Английский / Русский (встроено)',
    'en': 'English', 'ro': 'Română', 'es': 'Español', 'fr': 'Français', 'de': 'Deutsch',
}


def model_store():
    if os.getenv('EVOICE_DATA_DIR'):
        return Path(os.environ['EVOICE_DATA_DIR']) / 'language-packs'
    if sys.platform == 'win32':
        root = Path(os.getenv('LOCALAPPDATA') or Path.home() / 'AppData/Local') / 'E Voice'
    elif sys.platform == 'darwin':
        root = Path.home() / 'Library/Application Support/E Voice'
    else:
        root = Path(os.getenv('XDG_CONFIG_HOME') or Path.home() / '.config') / 'e-voice'
    return root / 'language-packs'


def installed_directory(language, root):
    model = MODELS[language]
    # Revisions are immutable, so an update can install next to a model in use.
    digest = hashlib.sha256(''.join(item[2] for item in model.files).encode('ascii')).hexdigest()
    return root / language / digest[:16]


def language_choices():
    root = model_store()
    return {label: code for code, label in LANGUAGE_LABELS.items()
            if not code or installed_directory(code, root).is_dir()}


def verify_language_model(language, directory):
    for name, size, checksum in MODELS[language].files:
        path = directory / name
        if not path.is_file() or path.stat().st_size != size:
            raise ValueError(f'Missing or damaged language model file: {name}')
        with path.open('rb') as stream:
            if hashlib.file_digest(stream, 'sha256').hexdigest() != checksum:
                raise ValueError(f'Missing or damaged language model file: {name}')


def install_language(language, archive, root):
    destination = installed_directory(language, root)
    if destination.is_dir():
        verify_language_model(language, destination)
        return destination
    destination.parent.mkdir(parents=True, exist_ok=True)
    expected_sizes = {name: size for name, size, _ in MODELS[language].files}
    with TemporaryDirectory(dir=destination.parent) as temporary:
        staged = Path(temporary) / 'verified'
        staged.mkdir()
        try:
            with ZipFile(archive) as source:
                entries = source.infolist()
                names = {entry.filename for entry in entries}
                if names != expected_sizes.keys() | DOCUMENTS or len(names) != len(entries):
                    raise ValueError('Archive contains the wrong language files')
                for entry in entries:
                    if (entry.filename in expected_sizes and entry.file_size != expected_sizes[entry.filename]
                            or entry.filename in DOCUMENTS and not 0 < entry.file_size <= 262144):
                        raise ValueError('Archive contains a file with an unexpected size: ' + entry.filename)
                    with source.open(entry) as compressed, (staged / entry.filename).open('wb') as output:
                        copyfileobj(compressed, output)
        except BadZipFile as exc:
            raise ValueError('The language archive is damaged') from exc
        verify_language_model(language, staged)
        try:
            staged.rename(destination)
        except OSError:
            if not destination.is_dir():
                raise
            verify_language_model(language, destination)
    return destination

