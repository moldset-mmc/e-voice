"""Check the public downloads before advancing the E Voice Pages branch."""

import argparse
from concurrent.futures import ThreadPoolExecutor
from html.parser import HTMLParser
import json
from pathlib import Path
import re
from urllib.request import Request, urlopen


REPOSITORY = 'moldset-mmc/e-voice'
RELEASES = f'https://github.com/{REPOSITORY}/releases'
GITHUB_API = f'https://api.github.com/repos/{REPOSITORY}'
RAW_MAIN = f'https://raw.githubusercontent.com/{REPOSITORY}/main'
PAGES = ('index.html', 'ru/index.html', 'ro/index.html', 'es/index.html',
         'fr/index.html', 'de/index.html', 'card/index.html', 'ru/card/index.html')
FLATPAK_FILES = {'E-Voice-Linux-amd64.flatpak', 'E-Voice-Linux-arm64.flatpak'}


class PageLinks(HTMLParser):
    def __init__(self, path):
        super().__init__(convert_charrefs=True)
        self.urls = []
        self.feed(path.read_text(encoding='utf-8'))

    def handle_starttag(self, tag, attributes):
        href = dict(attributes).get('href')
        if tag == 'a' and href:
            self.urls.append(href)


def get(url, method='GET'):
    headers = {'User-Agent': 'E-Voice-Pages-release-check'}
    return urlopen(Request(url, headers=headers, method=method), timeout=20)


def site_downloads(site, tag):
    prefix = f'{RELEASES}/download/{tag}/'
    tag_page = f'{RELEASES}/tag/{tag}'
    downloads = set()
    channels = set()
    for name in PAGES:
        links = PageLinks(site / name).urls
        for link in links:
            if link.startswith(f'{RELEASES}/'):
                if link.startswith(prefix):
                    if not re.fullmatch(r'[A-Za-z0-9._-]+', link.removeprefix(prefix)):
                        raise ValueError(f'{name} has an invalid asset path')
                    downloads.add(link.removeprefix(prefix))
                elif link not in (tag_page, f'{RELEASES}/latest'):
                    raise ValueError(f'{name} points outside release {tag}: {link}')
            if link.startswith(f'https://github.com/{REPOSITORY}'):
                anchor = link.partition('#')[2].lower()
                channels.update(channel for channel in ('homebrew', 'flatpak') if channel in anchor)
    if not downloads:
        raise ValueError('No direct download links were found')
    return downloads, channels


def release_assets(tag, metadata=None):
    if metadata is None:
        with get(f'{GITHUB_API}/releases/latest') as response:
            release = json.load(response)
    else:
        with get(f'{RELEASES}/latest', method='HEAD') as response:
            public_page = response.geturl().partition('?')[0].rstrip('/')
        if public_page != f'{RELEASES}/tag/{tag}':
            raise ValueError(f'{tag} is not the public stable release ({public_page})')
        release = json.loads(metadata.read_text(encoding='utf-8-sig'))
    if release['tag_name'] != tag or release['draft'] or release['prerelease']:
        raise ValueError(f'{tag} is not the public stable release ({release["tag_name"]})')
    return {asset['name']: asset for asset in release['assets'] if asset['state'] == 'uploaded'}


def require_assets(files, assets):
    missing = files - assets.keys()
    if missing:
        raise ValueError(f'Missing published assets: {", ".join(sorted(missing))}')


def check_homebrew(tag, assets):
    with get(f'{RAW_MAIN}/Casks/e-voice.rb') as response:
        cask = response.read().decode('utf-8')
    version = re.search(r'^\s*version "([0-9.]+)"', cask, re.MULTILINE)
    if version is None or f'v{version[1]}' != tag:
        raise ValueError(f'The public Homebrew cask is not pinned to {tag}')
    for selector, architecture in (('arm', 'arm64'), ('intel', 'x86_64')):
        name = f'E-Voice-macOS-{architecture}.pkg'
        digest = assets[name]['digest']
        recorded = re.search(rf'\b{selector}:\s*"([0-9a-f]{{64}})"', cask)
        if recorded is None or f'sha256:{recorded[1]}' != digest:
            raise ValueError(f'The Homebrew checksum does not match {name}')


def check_flatpak(tag, assets):
    require_assets(FLATPAK_FILES | {'SHA256SUMS-flatpak.txt'}, assets)
    prefix = f'{RELEASES}/download/{tag}/'
    for filename in ('README.md', 'README.ru.md'):
        with get(f'{RAW_MAIN}/{filename}') as response:
            readme = response.read().decode('utf-8')
        if any(prefix + file not in readme for file in FLATPAK_FILES):
            raise ValueError(f'{filename} still lacks the {tag} Flatpak links')
    with get(f'{prefix}SHA256SUMS-flatpak.txt') as response:
        checks = {}
        for line in response.read().decode('ascii').splitlines():
            digest, name = line.split()
            if name in checks:
                raise ValueError(f'Duplicate Flatpak checksum for {name}')
            checks[name] = digest
    if checks.keys() != FLATPAK_FILES or any(
        f'sha256:{checks[name]}' != assets[name]['digest'] for name in FLATPAK_FILES
    ):
        raise ValueError(f'The Flatpak checksums do not match the {tag} release assets')


def check_download(tag, asset):
    name = asset['name']
    url = f'{RELEASES}/download/{tag}/{name}'
    if asset['browser_download_url'] != url:
        raise ValueError(f'Unexpected download URL for {name}')
    with get(url, method='HEAD') as response:
        if response.status != 200 or int(response.headers.get('Content-Length', '0')) != asset['size']:
            raise ValueError(f'Published download is missing or incomplete: {name}')
    return name


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--site', type=Path, required=True, help='Path to the staged Pages worktree')
    parser.add_argument('--tag', required=True)
    parser.add_argument('--release-json', type=Path, help='Response from an authenticated GitHub releases/latest request')
    arguments = parser.parse_args()
    if not re.fullmatch(r'v[0-9]+\.[0-9]+\.[0-9]+', arguments.tag):
        parser.error('Use a release tag such as v1.2.0')
    try:
        downloads, channels = site_downloads(arguments.site, arguments.tag)
        assets = release_assets(arguments.tag, arguments.release_json)
        require_assets(downloads, assets)
        if 'homebrew' in channels:
            check_homebrew(arguments.tag, assets)
        if 'flatpak' in channels:
            check_flatpak(arguments.tag, assets)
            downloads.update(FLATPAK_FILES | {'SHA256SUMS-flatpak.txt'})
        with ThreadPoolExecutor(max_workers=5) as pool:
            for name in pool.map(lambda file: check_download(arguments.tag, assets[file]), sorted(downloads)):
                print(f'HTTP 200 {name}')
    except (KeyError, OSError, ValueError) as error:
        parser.exit(1, f'Pages release check failed: {error}\n')
    print(f'All Pages downloads for {arguments.tag} are public')


if __name__ == '__main__':
    main()
