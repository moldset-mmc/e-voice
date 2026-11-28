"""Build one checksum-verified language ZIP for a locally staged model."""
import argparse
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile

from language_packs import DOCUMENTS, MODELS, verify_language_model
from tools.language_downloads import ASSET_PREFIX


def make_archive(language, directory, output):
    verify_language_model(language, directory)
    for name in DOCUMENTS:
        path = directory / name
        if not path.is_file() or not 0 < path.stat().st_size <= 262144:
            raise ValueError(f'Missing licence or attribution document: {name}')
    output.mkdir(parents=True, exist_ok=True)
    filename = f'{ASSET_PREFIX}{language}.zip'
    with TemporaryDirectory(dir=output) as temporary:
        staged = Path(temporary) / filename
        with ZipFile(staged, 'w', compression=ZIP_DEFLATED, compresslevel=4) as archive:
            for name in sorted(DOCUMENTS | {item[0] for item in MODELS[language].files}):
                archive.write(directory / name, arcname=name)
        staged.replace(output / filename)
    return output / filename


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('language', choices=MODELS)
    parser.add_argument('directory', type=Path, help='Stage the model files, LICENSE.txt, and NOTICE.txt here.')
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    try:
        result = make_archive(args.language, args.directory, args.output)
    except (OSError, ValueError) as exc:
        parser.exit(1, f'Language package failed: {exc}\n')
    print(result)


if __name__ == '__main__':
    main()
