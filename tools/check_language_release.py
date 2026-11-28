"""Require release-specific manual installation and microphone evidence."""
import argparse
import json
from pathlib import Path
import re
import subprocess

from tools.language_downloads import ASSET_PREFIX, LANGUAGES


PLATFORMS = {'Windows-x64', 'macOS-arm64', 'macOS-x86_64', 'Linux-amd64', 'Linux-arm64'}
REGIONS = {
    'en': ('en',), 'ru': ('ru',), 'ro': ('ro-MD', 'ro-RO'),
    'es': ('es-ES', 'es-MX'), 'fr': ('fr-FR', 'fr-CA'), 'de': ('de-DE',),
}
DICTATION_CHECKS = ('live_microphone', 'offline', 'short_and_long', 'names_and_numbers',
                    'background_noise', 'text_insertion')


def has_notes(value):
    return isinstance(value, str) and bool(value.strip())


def validate_evidence(evidence, tag, languages):
    if evidence.get('release') != tag:
        raise ValueError(f'Manual check must name the release {tag}')
    candidate = evidence.get('candidate', '')
    if not isinstance(candidate, str) or not re.fullmatch(r'[0-9a-f]{40}', candidate):
        raise ValueError('Manual check must identify the tested source commit')
    if not has_notes(evidence.get('reviewed_by')):
        raise ValueError('Missing manual reviewer')
    installs = evidence.get('installations', {})
    for platform in sorted(PLATFORMS):
        result = installs.get(platform, {})
        if result.get('installed_and_launched') is not True or not has_notes(result.get('notes')):
            raise ValueError(f'Missing manual installation evidence for {platform}')
    dictation = evidence.get('dictation', {})
    for language in languages:
        for region in REGIONS[language]:
            result = dictation.get(region, {})
            if (result.get('platform') not in PLATFORMS or not has_notes(result.get('notes'))
                    or any(result.get(check) is not True for check in DICTATION_CHECKS)):
                raise ValueError(f'Missing or failed manual dictation checks for {region}')
    return candidate


def verify_candidate(candidate, evidence_path):
    subprocess.run(['git', 'merge-base', '--is-ancestor', candidate, 'HEAD'],
                   check=True, capture_output=True)
    comparison = subprocess.run(['git', 'diff', '--name-only', candidate, 'HEAD'],
                                check=True, capture_output=True, text=True)
    if set(comparison.stdout.splitlines()) - {evidence_path.as_posix()}:
        raise ValueError('Release sources differ from the manually verified candidate')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tag', required=True)
    parser.add_argument('--release-directory', required=True, type=Path)
    args = parser.parse_args()
    if not re.fullmatch(r'v[0-9]+\.[0-9]+\.[0-9]+', args.tag):
        parser.error('Expected a version tag such as v1.1.5')
    if not args.release_directory.is_dir():
        parser.error('Release directory has not been assembled')
    languages = tuple(language for language in LANGUAGES
                      if language in ('en', 'ru')
                      or (args.release_directory / f'{ASSET_PREFIX}{language}.zip').is_file())
    path = Path('release-qa') / f'{args.tag}.json'
    try:
        candidate = validate_evidence(json.loads(path.read_text(encoding='utf-8')), args.tag, languages)
        verify_candidate(candidate, path)
    except (OSError, ValueError, subprocess.CalledProcessError) as exc:
        parser.exit(1, f'Manual release check failed: {exc}\n')
    print(f'Manual release check passed for {args.tag}: {", ".join(languages)}')


if __name__ == '__main__':
    main()
