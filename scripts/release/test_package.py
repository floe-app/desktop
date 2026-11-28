"""Offline package checks; the Windows build additionally validates its linked PE resources."""
import hashlib
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class PackageTest(unittest.TestCase):
    def test_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            exe = out / 'floe.exe'
            exe.write_bytes(b'packaging fixture (not an executable)')
            base = 'floe-0.2.0-windows-x86_64'
            archive = out / (base + '.zip')
            cmd = [sys.executable, ROOT / 'scripts/package-windows.py', '--version', '0.2.0',
                   '--out', out, '--exe', exe]
            invalid = subprocess.run(cmd, capture_output=True, text=True)
            self.assertNotEqual(invalid.returncode, 0)
            self.assertIn('not a PE executable', invalid.stderr)
            self.assertFalse(archive.exists())
            cmd.append('--no-pe-check')  # Test layout, not a Windows build.
            subprocess.run(cmd, check=True, capture_output=True)
            with zipfile.ZipFile(archive) as z:
                names = ['floe.exe', 'install-ffmpeg-windows.ps1', 'check-windows.ps1', 'README.txt']
                names += [p.name for pat in ('LICENSE*', 'COPYING*') for p in ROOT.glob(pat) if p.is_file()]
                self.assertCountEqual(z.namelist(), [f'{base}/{name}' for name in names])
                self.assertEqual(z.read(base + '/floe.exe'), exe.read_bytes())
                for script in names[1:3]:
                    self.assertEqual(z.read(f'{base}/{script}'), (ROOT / 'scripts' / script).read_bytes())
                self.assertNotIn(b'prerelease', z.read(base + '/README.txt').lower())
            first = archive.read_bytes()
            checksum = (out / (base + '.zip.sha256')).read_bytes()
            self.assertEqual(checksum, f'{hashlib.sha256(first).hexdigest()}  {base}.zip\n'.encode())
            subprocess.run(cmd, check=True, capture_output=True)
            self.assertEqual(first, archive.read_bytes())


if __name__ == '__main__':
    unittest.main()
