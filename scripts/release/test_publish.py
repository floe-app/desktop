"""Exercise the actual release publisher against a local, stateful GitHub stand-in."""

import hashlib
import itertools
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).parent))
import notes
import publish


class Publication(unittest.TestCase):
    def setUp(self):
        self.enterContext(
            patch.dict(
                os.environ,
                GITHUB_REF_TYPE='tag',
                GITHUB_REF_NAME='v0.10.0',
                GITHUB_EVENT_NAME='push',
                GITHUB_SHA='abc',
                GITHUB_RUN_ID='42',
                GITHUB_REPOSITORY='owner/desktop',
            )
        )
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(publish, 'api', side_effect=self.api))
        self.enterContext(patch.object(publish.subprocess, 'run', side_effect=self.upload))
        self.page: dict = {}
        self.latest = 'v0.9.0'
        self.sha = 'abc'
        self.files = {}
        self.fail_on = ''
        self.release = publish.Release()

    def api(self, path, method='GET', *, optional=False, **fields):
        tag = self.release.tag
        if method == 'GET':
            if path == f'commits/refs/tags/{tag}':
                return {'sha': self.sha}
            if path == f'git/ref/tags/{tag}':
                return {'object': {'type': 'tag', 'sha': 'def'}}
            if path == 'git/tags/def':
                return {'message': '## Changes\n\n- Test release'}
            if path == 'releases/latest':
                return {'tag_name': self.latest} if self.latest else None
            if path == f'releases/tags/{tag}' and (self.page or optional):
                return self.page or None
        if method == 'POST' and path == 'releases':
            self.assertFalse(self.page)
            self.assertEqual(fields['make_latest'], 'false')
            self.page = {'id': 77, 'assets': [], **fields}
            return self.page
        if method == 'PATCH' and path == 'releases/77':
            self.page.update(fields)
            if fields['make_latest'] == 'true':
                self.latest = tag
            return self.page
        self.fail(f'Unexpected request: {method} {path}')

    def upload(self, args, *, check):
        self.assertTrue(check)
        self.assertEqual(args[:4], ['gh', 'release', 'upload', self.release.tag])
        self.assertEqual(args[5:], ['--repo', 'owner/desktop'])
        # Each previous successful upload must already be listed before the next starts.
        for name in self.files:
            self.assertIn(f'[{name}](', self.page['body'])
        path = Path(args[4])
        if path.name == self.fail_on:
            raise subprocess.CalledProcessError(1, args)
        self.assertNotIn(path.name, self.files)
        data = path.read_bytes()
        self.files[path.name] = data
        self.page['assets'].append(
            {
                'name': path.name,
                'state': 'uploaded',
                'size': len(data),
                'digest': 'sha256:' + hashlib.sha256(data).hexdigest(),
            }
        )

    def build(self, key):
        dist = self.root / key
        dist.mkdir(exist_ok=True)
        for name in notes.packages(self.release.version, key):
            (dist / name).write_bytes(name.encode())
        return dist

    def publish(self, key):
        dist = self.build(key)
        self.release.prepare(key, dist)
        self.release.upload(key, dist)
        for path in dist.iterdir():
            path.unlink()

    def test_all_24_completion_orders_and_retries(self):
        for order in itertools.permutations(notes.PLATFORMS):
            with self.subTest(order=order):
                self.page = {}
                self.latest = 'v0.9.0'
                self.files.clear()
                self.release.create()
                self.assertFalse(self.page['draft'] or self.page['prerelease'])
                self.assertEqual(self.page['body'].count('Not yet available'), 4)
                self.assertNotIn('/releases/download/', self.page['body'])
                self.page['body'] += '\nExtra maintainer note'
                done = set()
                for key in order:
                    self.publish(key)
                    done.add(key)
                    body = self.page['body']
                    self.assertTrue(body.startswith('## Changes\n\n- Test release'))
                    self.assertTrue(body.endswith('Extra maintainer note'))
                    self.assertEqual(body.count('## Downloads'), 1)
                    self.assertEqual(body.count('Not yet available'), 4 - len(done))
                    self.assertEqual(body.count('/releases/download/'), len(self.files))
                    for name in self.files:
                        self.assertEqual(
                            body.count(
                                f'[{name}](https://github.com/owner/desktop/releases/download/v0.10.0/{name})'
                            ),
                            1,
                        )
                    self.assertEqual(self.latest == 'v0.10.0', {'windows', 'linux'} <= done)
                    self.assertEqual('SHA256SUMS' in self.files, len(done) == 4)
                self.assertEqual(len(self.files), 13)
                self.assertNotIn('Build status', self.page['body'])
                self.assertEqual(len(self.files['SHA256SUMS'].splitlines()), 8)
                for line in self.files['SHA256SUMS'].decode().splitlines():
                    checksum, name = line.split('  ')
                    self.assertEqual(checksum, hashlib.sha256(self.files[name]).hexdigest())
                    self.assertIn(line, self.page['body'])
                self.release.create()
                self.publish(order[-1])  # The upload mock rejects duplicate filenames.

    def test_partial_upload_keeps_links_and_resumes(self):
        self.release.create()
        self.publish('linux')
        self.fail_on = 'floe-0.10.0-windows-x86_64.zip'
        with self.assertRaises(subprocess.CalledProcessError):
            self.publish('windows')
        self.assertIn('.msi](', self.page['body'])
        self.assertNotIn('.zip](', self.page['body'])
        self.assertIn('.rpm](', self.page['body'])
        self.assertEqual(self.latest, 'v0.9.0')
        self.fail_on = ''
        self.release.upload('windows', self.root / 'windows')
        self.assertIn('.zip](', self.page['body'])
        self.assertEqual(self.latest, 'v0.10.0')

    def test_no_promotion_until_checksums_and_no_downgrade(self):
        self.release.create()
        self.publish('windows')
        self.fail_on = 'SHA256SUMS-linux'
        with self.assertRaises(subprocess.CalledProcessError):
            self.publish('linux')
        self.assertEqual(self.latest, 'v0.9.0')
        self.latest = 'v0.11.0'
        self.fail_on = ''
        self.release.upload('linux', self.root / 'linux')
        self.assertEqual(self.latest, 'v0.11.0')

    def test_prerelease_never_becomes_latest(self):
        os.environ['GITHUB_REF_NAME'] = 'v0.10.0-rc.1'
        self.release = publish.Release()
        self.release.create()
        for platform in notes.PLATFORMS:
            self.publish(platform)
        self.assertTrue(self.page['prerelease'])
        self.assertEqual(self.latest, 'v0.9.0')

    def test_reject_bad_artifacts_and_refuse_replacement(self):
        self.release.create()
        dist = self.build('windows')
        msi = next(dist.glob('*.msi'))
        msi.unlink()
        with self.assertRaises(ValueError):
            self.release.prepare('windows', dist)
        msi.touch()
        with self.assertRaises(ValueError):
            self.release.prepare('windows', dist)
        self.publish('windows')
        self.build('windows')
        msi.write_bytes(b'other build')
        self.release.prepare('windows', dist)
        with self.assertRaisesRegex(ValueError, 'replace'):
            self.release.upload('windows', dist)
        self.assertEqual(self.files[msi.name], msi.name.encode())

    def test_unfinished_or_corrupt_upload_is_not_linked(self):
        self.release.create()
        self.page['assets'].append(
            {'name': 'floe-0.10.0-windows-x86_64.zip', 'state': 'starter', 'size': 0, 'digest': None}
        )
        self.publish('linux')
        self.assertNotIn('.zip](', self.page['body'])
        self.assertNotIn('.msi](', self.page['body'])
        with self.assertRaisesRegex(ValueError, 'replace'):
            self.publish('windows')
        with self.assertRaisesRegex(ValueError, 'mismatched'):
            self.release.refresh({'floe-0.10.0-linux-x86_64.deb': '0' * 64})

    def test_tag_and_page_guards(self):
        self.release.create()
        self.sha = 'moved'
        with self.assertRaisesRegex(ValueError, 'tag moved'):
            self.release.create()
        self.sha = 'abc'
        for change in ({'body': 'manual release'}, {'draft': True}, {'immutable': True}):
            with patch.dict(self.page, change), self.assertRaises(ValueError):
                self.release.create()
        for event in ({'GITHUB_REF_TYPE': 'branch'}, {'GITHUB_EVENT_NAME': 'workflow_dispatch'}):
            with patch.dict(os.environ, event), self.assertRaises(ValueError):
                publish.Release()
