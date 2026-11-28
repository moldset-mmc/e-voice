"""Report GitHub Releases downloads for independently named language archives."""
import argparse
import json
import re
from urllib.request import Request, urlopen


LANGUAGES = ('en', 'ru', 'ro', 'es', 'fr', 'de')
RELEASE_API = 'https://api.github.com/repos/moldset-mmc/e-voice/releases/'
ASSET_PREFIX = 'E-Voice-Language-'


def language_downloads(release):
    names = {f'{ASSET_PREFIX}{language}.zip': language for language in LANGUAGES}
    counts = dict.fromkeys(LANGUAGES)
    for asset in release['assets']:
        language = names.get(asset['name'])
        if language is None or asset['state'] != 'uploaded':
            continue
        count = asset['download_count']
        if counts[language] is not None or type(count) is not int or count < 0:
            raise ValueError(f'Invalid download count for {language}')
        counts[language] = count
    return {'release': release['tag_name'], 'language_archive_downloads': counts}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tag', help='Read one published release. Defaults to latest.')
    args = parser.parse_args()
    if args.tag and not re.fullmatch(r'v[0-9]+\.[0-9]+\.[0-9]+', args.tag):
        parser.error('Expected a release tag such as v1.1.5.')
    endpoint = 'tags/' + args.tag if args.tag else 'latest'
    request = Request(RELEASE_API + endpoint, headers={'Accept': 'application/vnd.github+json'})
    with urlopen(request, timeout=20) as response:
        report = language_downloads(json.load(response))
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
