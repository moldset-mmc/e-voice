"""Public entry points that can run without a display, microphone or network."""
import argparse
import json
from pathlib import Path
import sys

from language_packs import MODELS, install_language, installed_directory, model_store


def model_directory(language=None):
    if language in MODELS:
        directory = installed_directory(language, model_store())
        if not directory.is_dir():
            raise ValueError(f'The {language} language archive is not installed.')
        return directory
    if not getattr(sys, 'frozen', False):
        base = Path(__file__).resolve().parent
    elif sys.platform in ('darwin', 'linux'):
        base = Path(sys._MEIPASS)
    else:
        base = Path(sys.executable).resolve().parent
    return base / 'models' / 'gigaam-v3'


def dispatch():
    if any(arg in sys.argv[1:] for arg in ('--transcribe', '--install-language')):
        parser = argparse.ArgumentParser(description='E Voice offline dictation')
        action = parser.add_mutually_exclusive_group(required=True)
        action.add_argument('--transcribe', type=Path, metavar='WAV')
        action.add_argument('--install-language', type=Path, metavar='ZIP')
        parser.add_argument('--language', choices=('ru', *MODELS),
                            help='Use a specific installed language; the default uses the bundled model.')
        parser.add_argument('--output', type=Path, help='Save UTF-8 JSON here')
        args = parser.parse_args()
        try:
            if args.install_language:
                if args.language not in MODELS:
                    parser.error('Select the archive language with --language.')
                path = install_language(args.language, args.install_language, model_store())
                payload = {'language': args.language, 'directory': str(path)}
            else:
                from speech_engine import SpeechEngine
                result = SpeechEngine(model_directory(args.language), args.language).transcribe_file(args.transcribe)
                payload = {'text': result}
        except (OSError, ValueError) as exc:
            parser.error(str(exc))
        data = json.dumps(payload, ensure_ascii=False)
        if args.output:
            args.output.write_text(data + '\n', encoding='utf-8')
        elif sys.stdout is not None:
            print(data)
        else:
            parser.error('Укажите --output для запуска без консоли.')
        return True
    if sys.platform in ('darwin', 'linux'):
        from unix_desktop import main
        main()
        return True
    return False
