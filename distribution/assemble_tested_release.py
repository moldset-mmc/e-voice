"""Assemble the verified candidate files without rebuilding the release."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import shutil
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from fetch_candidate_file import PIN, download_artifact, sha256


def read_sha256s(path):
    result = {}
    for line in path.read_text(encoding='ascii').splitlines():
        match = re.fullmatch(r'([0-9a-f]{64})  ([A-Za-z0-9._-]+)', line)
        if match is None or match[2] in result:
            raise ValueError('Invalid or repeated name in the candidate checksum list')
        result[match[2]] = match[1]
    return result


def materialize(group, stage, scratch, token, metadata=False):
    archive = scratch / f'{group["artifact_id"]}.zip'
    download_artifact(group, archive, 'https://api.github.com', token)
    with ZipFile(archive) as zipped:
        names = zipped.namelist()
        required = set(group['members'])
        extra = set(names) - required
        if (len(names) != len(set(names)) or not required.issubset(names)
                or (extra and not metadata)
                or any(not re.fullmatch(r'qa-[A-Za-z0-9_-]+\.json', name) for name in extra)):
            raise ValueError(f'Unexpected contents in artifact {group["artifact_id"]}')
        for name in names:
            with zipped.open(name) as source, (stage / name).open('xb') as target:
                shutil.copyfileobj(source, target)
    archive.unlink()
    return names


def assemble(pin, output, token):
    inputs = pin['release_inputs']
    primary = {name for group in inputs['packages'] for name in group['members']}
    primary.add(inputs['license_companion'])
    flatpak = pin['channels']['flatpak'].values()
    channel_entries = [
        dict(entry, members=[entry['filename']], run_commit=pin['channels']['workflow_commit'],
             run_id=pin['channels']['workflow_run']) for entry in flatpak
    ]
    with TemporaryDirectory(dir=output.parent, prefix='verified-release-') as directory:
        scratch = Path(directory)
        stage = scratch / 'files'
        stage.mkdir()
        reports = materialize(inputs['metadata'], stage, scratch, token, metadata=True)
        if not any(name.startswith('qa-') for name in reports):
            raise ValueError('Candidate metadata did not contain the automated QA reports')
        recorded = read_sha256s(stage / 'SHA256SUMS.txt')
        if recorded.keys() != primary:
            raise ValueError('Candidate checksums do not cover the exact native packages and language ZIPs')
        if any(recorded.get(name) != entry['sha256'] for name, entry in pin['files'].items()):
            raise ValueError('Candidate native or language hashes differ from the channel QA pins')

        tasks = inputs['packages'] + channel_entries
        with ThreadPoolExecutor(max_workers=3) as pool:
            for group, names in zip(tasks, pool.map(
                lambda entry: materialize(entry, stage, scratch, token), tasks
            )):
                print(f'Artifact {group["artifact_id"]} verified: {", ".join(names)}')
        bundle_checksums = {entry['filename']: entry['sha256'] for entry in channel_entries}
        for name, digest in sorted((recorded | bundle_checksums).items()):
            if sha256(stage / name) != digest:
                raise ValueError(f'Tested package checksum mismatch: {name}')
        (stage / 'SHA256SUMS-flatpak.txt').write_text(
            ''.join(f'{digest}  {name}\n' for name, digest in sorted(bundle_checksums.items())),
            encoding='ascii',
            newline='\n',
        )
        files = {path.name: sha256(path) for path in sorted(stage.iterdir())}
        stage.rename(output)
    return {
        'tag': f'v{pin["version"]}',
        'candidate': pin['candidate'],
        'candidate_run': pin['release_run'],
        'distribution_run': pin['channels']['workflow_run'],
        'assets': files,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--report', required=True, type=Path)
    args = parser.parse_args()
    token = os.environ.get('GH_TOKEN')
    if not token:
        parser.error('Run with a token that can read the pinned GitHub Actions artifacts')
    if args.output.exists() or args.report.exists():
        parser.error('Use new output and report paths')
    pin = json.loads(PIN.read_text(encoding='utf-8'))
    try:
        report = assemble(pin, args.output.resolve(), token)
        with args.report.open('x', encoding='utf-8', newline='\n') as stream:
            stream.write(json.dumps(report, indent=2) + '\n')
    except (OSError, ValueError) as error:
        parser.exit(1, f'Release assembly failed: {error}\n')
    print(f'Assembled {len(report["assets"])} verified files for {report["tag"]}')


if __name__ == '__main__':
    main()
