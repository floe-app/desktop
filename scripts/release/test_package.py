"""Offline checks of the release archive layouts. CI builds the real packages per platform."""
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PACKAGE = ROOT / "scripts/release/package.py"
sys.path.insert(0, str(PACKAGE.parent))
import package  # noqa: E402


def fake_ffmpeg(folder: Path, exe: str) -> Path:
    folder.mkdir()
    for name in (f"ffmpeg{exe}", f"ffprobe{exe}", "LICENSE-FFmpeg.txt", "BUILD-FFmpeg.txt"):
        (folder / name).write_bytes(f"fixture {name}".encode())
    return folder


class PackageTest(unittest.TestCase):
    def run_package(self, *args: object) -> subprocess.CompletedProcess:
        return subprocess.run([sys.executable, PACKAGE, *map(str, args)], capture_output=True, text=True)

    def test_windows_zip_bundles_ffmpeg(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            exe = out / "floe.exe"
            exe.write_bytes(b"packaging fixture (not an executable)")
            ffmpeg = fake_ffmpeg(out / "ffmpeg", ".exe")
            cmd = ["windows", "--version", "0.3.0", "--exe", exe, "--ffmpeg", ffmpeg, "--out", out]
            invalid = self.run_package(*cmd)
            self.assertNotEqual(invalid.returncode, 0)
            self.assertIn("not a PE executable", invalid.stderr)
            self.assertEqual(self.run_package(*cmd, "--no-pe-check").returncode, 0)
            base = "floe-0.3.0-windows-x86_64"
            archive = out / f"{base}.zip"
            with zipfile.ZipFile(archive) as z:
                names = ["floe.exe", "ffmpeg.exe", "ffprobe.exe", "README.txt", "THIRD-PARTY-NOTICES.txt",
                         "LICENSE.txt", "LICENSE-FFmpeg.txt", "BUILD-FFmpeg.txt"]
                self.assertCountEqual(z.namelist(), [f"{base}/{n}" for n in names])
                self.assertEqual(z.read(f"{base}/ffmpeg.exe"), b"fixture ffmpeg.exe")
                self.assertIn(b"\r\n", z.read(f"{base}/README.txt"))
            first = archive.read_bytes()
            self.run_package(*cmd, "--no-pe-check")
            self.assertEqual(first, archive.read_bytes(), "zip must be reproducible")

    def test_linux_archive_layout(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            exe = out / "floe"
            exe.write_bytes(b"fixture")
            ffmpeg = fake_ffmpeg(out / "ffmpeg", "")
            result = self.run_package("linux", "--version", "0.3.0-rc.1", "--exe", exe, "--ffmpeg", ffmpeg, "--out", out)
            self.assertEqual(result.returncode, 0, result.stderr)
            base = "floe-0.3.0-rc.1-linux-x86_64"
            archive = out / f"{base}.tar.gz"
            with tarfile.open(archive) as tf:
                members = {m.name: m for m in tf.getmembers()}
            for name, mode in [("bin/floe", 0o755), ("lib/floe/ffmpeg", 0o755), ("lib/floe/ffprobe", 0o755),
                               (f"share/applications/{package.APP_ID}.desktop", 0o644),
                               ("share/icons/hicolor/512x512/apps/floe.png", 0o644),
                               ("share/doc/floe/LICENSE-FFmpeg.txt", 0o644), ("share/doc/floe/LICENSE.txt", 0o644),
                               ("README.txt", 0o644)]:
                self.assertEqual(members[f"{base}/{name}"].mode, mode, name)
            self.assertTrue(all(m.mtime == 0 for m in members.values()))
            first = archive.read_bytes()
            self.run_package("linux", "--version", "0.3.0-rc.1", "--exe", exe, "--ffmpeg", ffmpeg, "--out", out)
            self.assertEqual(first, archive.read_bytes(), "tar.gz must be reproducible")

    def test_missing_ffmpeg_is_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            (out / "floe").write_bytes(b"fixture")
            (out / "empty").mkdir()
            result = self.run_package("linux", "--version", "0.3.0", "--exe", out / "floe",
                                      "--ffmpeg", out / "empty", "--out", out)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("scripts/ffmpeg.sh", result.stderr)

    def test_versions_and_rtf(self):
        self.assertEqual(package.numeric_version("0.3.0-rc.1"), "0.3.0")
        text = package.rtf("a {b} \\ c\né")
        self.assertTrue(text.startswith("{\\rtf1"))
        self.assertIn("\\{b\\}", text)
        self.assertIn("\\u233?", text)

    def test_desktop_entry_matches_app_id(self):
        desktop = (ROOT / f"packaging/linux/{package.APP_ID}.desktop").read_text()
        self.assertIn(f"StartupWMClass={package.APP_ID}\n", desktop)
        main = (ROOT / "crates/floe/src/main.rs").read_text()
        self.assertIn(f'const APP_ID: &str = "{package.APP_ID}";', main)
        self.assertIn("app_id: Some(APP_ID.into())", main)


if __name__ == "__main__":
    unittest.main()
