"""Exercise the tag gate and stable/prerelease flag without a tag or GitHub API."""
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


class TagTest(unittest.TestCase):
    def test_tag_gate(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            check = root / 'scripts/release/check-tag.py'
            check.parent.mkdir(parents=True)
            shutil.copyfile(Path(__file__).with_name(check.name), check)
            (root / 'crates/floe').mkdir(parents=True)
            (root / 'crates/floe/Cargo.toml').write_text('[package]\nname="floe"\nversion.workspace=true\n')
            output = root / 'outputs'

            def run(version, tag, lock):
                (root / 'Cargo.toml').write_text('[workspace]\nmembers=["crates/*"]\n'
                                                 f'[workspace.package]\nversion="{version}"\n')
                (root / 'Cargo.lock').write_text(f'[[package]]\nname="floe"\nversion="{lock}"\n')
                output.unlink(missing_ok=True)
                return subprocess.run([sys.executable, check, tag], capture_output=True,
                                      env={**os.environ, 'GITHUB_OUTPUT': str(output)}).returncode

            for version, flag in [('0.2.0', 'false'), ('0.2.0-rc.1', 'true')]:
                for arg in ['v' + version, '--workspace-version']:
                    self.assertEqual(run(version, arg, version), 0)
                    self.assertEqual(output.read_text().splitlines(), [f'version={version}', f'prerelease={flag}'])
            for version, tag, lock in [('0.2.0', 'v0.1.0', '0.2.0'), ('0.2.0', 'v0.2.0', '0.1.0'),
                                       ('0.2.0', '0.2.0', '0.2.0'), ('0.2.0+local', 'v0.2.0+local', '0.2.0+local')]:
                self.assertNotEqual(run(version, tag, lock), 0)
                self.assertFalse(output.exists())


if __name__ == '__main__':
    unittest.main()
