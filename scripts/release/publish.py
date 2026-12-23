"""Publish one verified platform at a time, under the release-writer concurrency group."""

import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen

import notes


def api(path, method='GET', *, optional=False, **fields):
    url = f'https://api.github.com/repos/{os.environ["GITHUB_REPOSITORY"]}/{path}'
    headers = {'Authorization': f'Bearer {os.environ["GH_TOKEN"]}', 'Content-Type': 'application/json'}
    data = json.dumps(fields).encode() if fields else None
    try:
        with urlopen(Request(url, data, headers, method=method), timeout=45) as response:
            return json.load(response)
    except HTTPError as exc:
        if optional and exc.code == 404:
            return None
        raise


def digest(path):
    with path.open('rb') as src:
        return hashlib.file_digest(src, 'sha256').hexdigest()


def manifest(names, hashes):
    return ''.join(f'{hashes[name]}  {name}\n' for name in names).encode('ascii')


def uploaded(release):
    hashes = {}
    for asset in release['assets']:
        if asset['state'] != 'uploaded' or not asset['size']:
            continue
        match = re.fullmatch(r'sha256:([0-9a-f]{64})', asset.get('digest') or '')
        if match:
            hashes[asset['name']] = match[1]
    return hashes


def complete(version, platform, hashes):
    names = notes.packages(version, platform)
    if not hashes.keys() >= set(names):
        return False
    expected = hashlib.sha256(manifest(names, hashes)).hexdigest()
    return hashes.get(f'SHA256SUMS-{platform}') == expected


def promote(version, hashes):
    if '-' in version or not all(complete(version, key, hashes) for key in ('windows', 'linux')):
        return False
    latest = api('releases/latest', optional=True)
    if latest is None:
        return True
    # A slow upload for an older tag must never take Latest from a newer version.
    old = latest['tag_name'].removeprefix('v')
    return tuple(map(int, version.split('.'))) >= tuple(map(int, old.split('.')))


class Release:
    def __init__(self):
        self.tag = os.environ['GITHUB_REF_NAME']
        self.version = self.tag.removeprefix('v')
        self.sha = os.environ['GITHUB_SHA']
        self.repo = os.environ['GITHUB_REPOSITORY']
        self.start = f'<!-- floe:downloads {self.sha} -->'
        self.end = '<!-- /floe:downloads -->'
        if os.environ['GITHUB_REF_TYPE'] != 'tag' or os.environ['GITHUB_EVENT_NAME'] != 'push':
            raise ValueError('Only a verified tag push may publish a release')

    def section(self, hashes):
        url = f'https://github.com/{self.repo}'
        status = f'{url}/actions/runs/{os.environ["GITHUB_RUN_ID"]}'
        table = notes.downloads(self.version, set(hashes), url, status)
        if 'SHA256SUMS' in hashes and all(f in hashes for f in notes.packages(self.version)):
            sums = manifest(notes.packages(self.version), hashes).decode('ascii')
            if hashlib.sha256(sums.encode()).hexdigest() != hashes['SHA256SUMS']:
                raise ValueError('Published SHA256SUMS does not match the packages')
            table += f'\nVerify with `sha256sum --check --ignore-missing SHA256SUMS`:\n\n```\n{sums}```\n'
        return f'{self.start}\n{table}{self.end}'

    def read(self, *, creating=False):
        if api(f'commits/refs/tags/{self.tag}')['sha'] != self.sha:
            raise ValueError('The tag moved; refusing to publish a different commit')
        page = api(f'releases/tags/{self.tag}', optional=creating)
        if page is None:
            return None
        body = page['body'] or ''
        if (
            page['tag_name'] != self.tag
            or page['draft']
            or page.get('immutable')
            or page['prerelease'] != ('-' in self.version)
            or body.count(self.start) != 1
            or body.count(self.end) != 1
            or body.index(self.start) > body.index(self.end)
        ):
            raise ValueError('Not a managed, editable release for this tag and commit')
        return page

    def create(self):
        if self.read(creating=True) is not None:
            return
        obj = api(f'git/ref/tags/{self.tag}')['object']
        changes = ''
        if obj['type'] == 'tag':
            changes = api(f'git/tags/{obj["sha"]}')['message'].strip()
        if '<!-- floe:downloads' in changes or self.end in changes:
            raise ValueError('Tag message contains reserved download markers')
        body = (changes + '\n\n' if changes else '') + self.section({})
        api(
            'releases',
            'POST',
            tag_name=self.tag,
            target_commitish=self.sha,
            name=f'Floe {self.version}',
            body=body,
            draft=False,
            prerelease='-' in self.version,
            make_latest='false',
        )

    def refresh(self, expected):
        page = self.read()
        hashes = uploaded(page)
        if not expected.items() <= hashes.items():
            raise ValueError('Missing or mismatched uploaded files; check the release before retrying')
        body = page['body']
        # Leave the changelog and any maintainer edits outside the managed table intact.
        updated = body.partition(self.start)[0] + self.section(hashes) + body.partition(self.end)[2]
        latest = promote(self.version, hashes)
        api(f'releases/{page["id"]}', 'PATCH', body=updated, make_latest='true' if latest else 'false')
        return hashes

    def prepare(self, platform, dist):
        names = notes.packages(self.version, platform)
        if not names or {p.name for p in dist.iterdir()} != set(names):
            raise ValueError(f'Expected exactly these packages: {names}')
        hashes = uploaded(self.read())
        for name in names:
            path = dist / name
            if path.is_symlink() or not path.is_file() or not path.stat().st_size:
                raise ValueError(f'Empty or invalid package: {name}')
            hashes[name] = digest(path)
        sums = dist / f'SHA256SUMS-{platform}'
        sums.write_bytes(manifest(names, hashes))
        hashes[sums.name] = digest(sums)
        # The last publisher attests the combined list as well as its own files.
        if all(complete(self.version, key, hashes) for key in notes.PLATFORMS):
            (dist / 'SHA256SUMS').write_bytes(manifest(notes.packages(self.version), hashes))

    def upload(self, platform, dist):
        page = self.read()
        remote = uploaded(page)
        existing = {a['name'] for a in page['assets']}
        names = notes.packages(self.version, platform) + [f'SHA256SUMS-{platform}']
        if (dist / 'SHA256SUMS').exists():
            names.append('SHA256SUMS')
        local = {name: digest(dist / name) for name in names}
        for name in existing.intersection(local):
            if remote.get(name) != local[name]:
                raise ValueError(f'Refusing to replace existing asset: {name}')
        # Read back each upload before linking it. If the next upload fails, users
        # can already download the preceding file. A retry also repairs a failed PATCH.
        confirmed = {name: local[name] for name in names if name in existing}
        if confirmed:
            self.refresh(confirmed)
        for name in names:
            if name in existing:
                continue
            subprocess.run(
                ['gh', 'release', 'upload', self.tag, str(dist / name), '--repo', self.repo],
                check=True,
            )
            confirmed[name] = local[name]
            self.refresh(confirmed)


if __name__ == '__main__':
    release = Release()
    if sys.argv[1:] == ['create']:
        release.create()
    elif len(sys.argv) == 3 and sys.argv[2] in notes.PLATFORMS and sys.argv[1] in ('prepare', 'upload'):
        getattr(release, sys.argv[1])(sys.argv[2], Path('dist'))
    else:
        sys.exit('Usage: publish.py create | (prepare|upload) PLATFORM')
