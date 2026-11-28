"""Extract one checksum-pinned file from an E Voice build artifact."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
from urllib.request import Request, urlopen
from zipfile import ZipFile


PIN = Path(__file__).with_name('candidate-1.2.0.json')


def sha256(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def download_artifact(entry, archive, api, token):
    url = f'{api}/repos/moldset-mmc/e-voice/actions/artifacts/{entry["artifact_id"]}'
    headers = {'Authorization': f'Bearer {token}', 'Accept': 'application/vnd.github+json'}
    with urlopen(Request(url, headers=headers), timeout=25) as response:
        artifact = json.load(response)
    run = artifact['workflow_run']
    if (artifact['expired'] or artifact['digest'] != f'sha256:{entry["artifact_sha256"]}'
            or run['id'] != entry['run_id'] or run['head_sha'] != entry['run_commit']):
        raise ValueError(f'GitHub metadata does not match pinned artifact {entry["artifact_id"]}')

    result = subprocess.run(
        ['curl', '--silent', '--show-error', '--fail', '--location', '--retry', '2',
         '--max-time', '240', '--header', f'Authorization: Bearer {token}',
         '--header', 'Accept: application/vnd.github+json', '--output', str(archive), f'{url}/zip'],
        check=False,
    )
    if result.returncode:
        raise ValueError(f'GitHub download failed for artifact {entry["artifact_id"]}')
    if archive.stat().st_size != artifact['size_in_bytes'] or sha256(archive) != entry['artifact_sha256']:
        raise ValueError(f'GitHub checksum mismatch for artifact {entry["artifact_id"]}')


def fetch(filename, entry, directory, api, token):
    directory.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=directory) as temporary:
        archive = Path(temporary) / 'artifact.zip'
        download_artifact(entry, archive, api, token)
        extracted = Path(temporary) / filename
        with ZipFile(archive) as zipped:
            if zipped.namelist().count(filename) != 1:
                raise ValueError(f'Expected exactly one {filename} in the artifact')
            with zipped.open(filename) as source, extracted.open('xb') as output:
                shutil.copyfileobj(source, output)
        if sha256(extracted) != entry['sha256']:
            raise ValueError(f'Candidate release checksum mismatch for {filename}')
        target = directory / filename
        if target.exists():
            if sha256(target) != entry['sha256']:
                raise ValueError(f'Different bytes already exist at {target}')
        else:
            extracted.replace(target)
    print(f'SHA-256 verified for {filename} from artifact {entry["artifact_id"]}')


def main():
    pin = json.loads(PIN.read_text(encoding='utf-8'))
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    parser.add_argument('files', nargs='+', choices=tuple(pin['files']))
    options = parser.parse_args()
    token = os.environ.get('GH_TOKEN')
    if not token:
        parser.error('Run from GitHub Actions with a token that can read the candidate artifacts')
    api = 'https://api.github.com'
    try:
        for filename in options.files:
            fetch(filename, pin['files'][filename], options.directory, api, token)
    except (OSError, ValueError) as error:
        parser.exit(1, f'Candidate artifact verification failed: {error}\n')


if __name__ == '__main__':
    main()
