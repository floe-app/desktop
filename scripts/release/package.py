#!/usr/bin/env python3
"""Build Floe's release packages for one platform. ffmpeg and ffprobe are always bundled.

  package.py windows --version 0.3.0 --exe target/release/floe.exe --ffmpeg DIR [--msi]
  package.py linux   --version 0.3.0 --exe target/release/floe --ffmpeg DIR
                     [--appimagetool PATH --runtime PATH] [--nfpm PATH]
  package.py macos   --version 0.3.0 --exe target/release/floe --ffmpeg DIR

Writes to --out (default dist/):
  windows  floe-<v>-windows-x86_64.zip (portable) and floe-<v>-windows-x86_64.msi (installer)
  linux    floe-<v>-linux-x86_64.tar.gz, .AppImage, .deb and .rpm
  macos    floe-<v>-macos-<arm64|x86_64>.dmg with Floe.app (ad-hoc signed, not notarized)

--ffmpeg is the output folder of scripts/ffmpeg.sh. Zip and tar.gz archives are reproducible.
The MSI needs WiX Toolset 5 (`wix` with WixToolset.UI.wixext); the AppImage needs appimagetool
and a type2 runtime file; .deb and .rpm need nfpm, dpkg-shlibdeps and readelf. Each optional
format is built only when its tool is given, so the archive layout can be tested anywhere.
"""
from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import json
import os
import plistlib
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path
from typing import NoReturn

ROOT = Path(__file__).resolve().parents[2]
PACKAGING = ROOT / "packaging"
APP_ID = "app.floe.desktop"
MAINTAINER = "tr1xdev <55844996+tr1xdev@users.noreply.github.com>"
HOMEPAGE = "https://github.com/floe-app/desktop"
SUMMARY = "Screen recorder with a native studio and smooth pointer motion"
DESCRIPTION = "Floe records your desktop and exports it as an H.264 MP4."
NOTICES = ("THIRD-PARTY-NOTICES.txt", "LICENSE-FFmpeg.txt", "BUILD-FFmpeg.txt")
EPOCH = (1980, 1, 1, 0, 0, 0)

WINDOWS_README = """\
Floe {version} for Windows x64 (portable)

Double-click floe.exe. Keep all files in this folder together.

Prefer an installer with a Start menu entry and clean uninstall? Download
floe-{version}-windows-x86_64.msi from the same release page instead.

This build is not code-signed, so Windows SmartScreen may warn the first time. Choose
"More info", then "Run anyway". Check the download against SHA256SUMS-windows on the release page:

    Get-FileHash .\\floe-{version}-windows-x86_64.zip

Third-party software: see THIRD-PARTY-NOTICES.txt.
"""

LINUX_README = """\
Floe {version} for Linux x86_64 (portable archive)

Run ./bin/floe from this folder. Recording needs an X11 session (on Wayland, choose an
X11/Xorg session at login).

To add Floe to your application menu for the current user:

    mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/512x512/apps
    ln -sf "$PWD/bin/floe" ~/.local/bin/floe
    cp share/applications/{app_id}.desktop ~/.local/share/applications/
    cp share/icons/hicolor/512x512/apps/floe.png ~/.local/share/icons/hicolor/512x512/apps/

Third-party software: see share/doc/floe/THIRD-PARTY-NOTICES.txt.
"""


def fail(message: str) -> NoReturn:
    sys.exit(f"package.py: {message}")


def run(cmd: list, **kwargs) -> subprocess.CompletedProcess:
    print("+", " ".join(str(c) for c in cmd), flush=True)
    return subprocess.run([str(c) for c in cmd], check=True, **kwargs)


def numeric_version(version: str) -> str:
    match = re.match(r"^(\d+)\.(\d+)\.(\d+)", version)
    if not match:
        fail(f"version {version!r} does not start with MAJOR.MINOR.PATCH")
    return ".".join(match.groups())


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


# --- inputs -------------------------------------------------------------------------------------

def ffmpeg_files(ffmpeg: Path, exe: str) -> dict[str, Path]:
    files = {f"ffmpeg{exe}": ffmpeg / f"ffmpeg{exe}", f"ffprobe{exe}": ffmpeg / f"ffprobe{exe}"}
    files.update({name: ffmpeg / name for name in NOTICES[1:]})
    missing = [str(p) for p in files.values() if not p.is_file()]
    if missing:
        fail(f"missing bundled FFmpeg files (run scripts/ffmpeg.sh): {', '.join(missing)}")
    return files


def notice_text() -> str:
    return (PACKAGING / "THIRD-PARTY-NOTICES.txt").read_text(encoding="utf-8")


# Tree entries: archive path -> (bytes or source Path, unix mode).
Tree = dict[str, tuple[bytes | Path, int]]


def content(value: bytes | Path) -> bytes:
    return value if isinstance(value, bytes) else value.read_bytes()


def write_tree(tree: Tree, dest: Path) -> None:
    for name, (value, mode) in sorted(tree.items()):
        path = dest / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content(value))
        path.chmod(mode)


def write_zip(archive: Path, base: str, tree: Tree) -> None:
    archive.unlink(missing_ok=True)
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for name, (value, mode) in sorted(tree.items()):
            info = zipfile.ZipInfo(f"{base}/{name}", date_time=EPOCH)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3
            info.external_attr = (0o100000 | mode) << 16
            zf.writestr(info, content(value))
    with zipfile.ZipFile(archive) as zf:
        if zf.testzip() is not None:
            fail(f"{archive} failed its CRC test")
        if sorted(zf.namelist()) != sorted(f"{base}/{name}" for name in tree):
            fail(f"{archive} does not contain the expected files")


def write_tar_gz(archive: Path, base: str, tree: Tree) -> None:
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w", format=tarfile.PAX_FORMAT) as tf:
        dirs = sorted({str(Path(base, name).parent) for name in tree} | {base})
        expanded = set()
        for d in dirs:
            parts = Path(d).parts
            expanded.update(str(Path(*parts[: i + 1])) for i in range(len(parts)))
        for d in sorted(expanded):
            info = tarfile.TarInfo(d)
            info.type, info.mode, info.mtime = tarfile.DIRTYPE, 0o755, 0
            tf.addfile(info)
        for name, (value, mode) in sorted(tree.items()):
            data = content(value)
            info = tarfile.TarInfo(f"{base}/{name}")
            info.size, info.mode, info.mtime = len(data), mode, 0
            tf.addfile(info, io.BytesIO(data))
    archive.unlink(missing_ok=True)
    with archive.open("wb") as handle:
        with gzip.GzipFile(filename="", mode="wb", fileobj=handle, mtime=0, compresslevel=9) as gz:
            gz.write(raw.getvalue())


# --- Windows ------------------------------------------------------------------------------------

def pe_check(exe: Path) -> None:
    """64-bit GUI-subsystem PE whose icon resource group 1 is exactly crates/floe/assets/floe.ico."""
    data = exe.read_bytes()
    if data[:2] != b"MZ":
        raise ValueError("not a PE executable")
    (pe_offset,) = struct.unpack_from("<I", data, 0x3C)
    if data[pe_offset : pe_offset + 4] != b"PE\0\0":
        raise ValueError("no PE signature")
    (machine,) = struct.unpack_from("<H", data, pe_offset + 4)
    if machine != 0x8664:
        raise ValueError(f"machine type is {machine:#x}, expected x86-64")
    (magic,) = struct.unpack_from("<H", data, pe_offset + 24)
    if magic != 0x20B:
        raise ValueError("not a PE32+ image")
    (subsystem,) = struct.unpack_from("<H", data, pe_offset + 24 + 68)
    if subsystem != 2:
        raise ValueError(f"subsystem is {subsystem}, expected 2 (Windows GUI); build with --release")

    (section_count,) = struct.unpack_from("<H", data, pe_offset + 6)
    (optional_size,) = struct.unpack_from("<H", data, pe_offset + 20)
    resource_rva, resource_size = struct.unpack_from("<II", data, pe_offset + 24 + 112 + 2 * 8)
    sections = [struct.unpack_from("<IIII", data, pe_offset + 24 + optional_size + i * 40 + 8)
                for i in range(section_count)]

    def at_rva(rva: int, size: int) -> memoryview:
        for _, start, raw_size, offset in sections:
            if start <= rva and rva + size <= start + raw_size:
                pos = offset + rva - start
                if pos + size <= len(data):
                    return memoryview(data)[pos : pos + size]
        raise ValueError("invalid or missing PE resource section")

    directory = at_rva(resource_rva, resource_size)

    def entries(offset: int) -> dict[int, int]:
        named, ids = struct.unpack_from("<HH", directory, offset + 12)
        return dict(struct.unpack_from("<II", directory, offset + 16 + 8 * i)
                    for i in range(named, named + ids))

    def subdir(offset: int, key: int) -> int:
        entry = entries(offset).get(key, 0)
        if not entry & 0x80000000:
            raise ValueError(f"missing PE resource directory ID {key}")
        return entry & 0x7FFFFFFF

    def resource(kind: int, key: int) -> memoryview:
        languages = entries(subdir(subdir(0, kind), key))
        if not languages:
            raise ValueError(f"missing PE resource data for {kind}/{key}")
        rva, size = struct.unpack_from("<II", directory, next(iter(languages.values())))
        return at_rva(rva, size)

    ico = (ROOT / "crates/floe/assets/floe.ico").read_bytes()
    group = resource(14, 1)  # RT_GROUP_ICON; GPUI loads ID 1 for the window
    if group[:6] != ico[:6]:
        raise ValueError("embedded icon group does not match floe.ico")
    (count,) = struct.unpack_from("<H", ico, 4)
    for i in range(count):
        size, pos = struct.unpack_from("<II", ico, 6 + 16 * i + 8)
        (frame_id,) = struct.unpack_from("<H", group, 6 + 14 * i + 12)
        if resource(3, frame_id) != ico[pos : pos + size]:
            raise ValueError(f"embedded icon frame {i} differs from floe.ico")


def rtf(text: str) -> str:
    body = text.replace("\\", "\\\\").replace("{", "\\{").replace("}", "\\}")
    body = "".join(c if ord(c) < 128 else f"\\u{ord(c)}?" for c in body)
    body = body.replace("\n", "\\par\n")
    return "{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Segoe UI;}}\\fs18\n" + body + "}\n"


def windows(args: argparse.Namespace) -> list[Path]:
    if not args.no_pe_check:
        try:
            pe_check(args.exe)
        except (struct.error, ValueError) as err:
            fail(f"{args.exe}: {err}")
    base = f"floe-{args.version}-windows-x86_64"

    def crlf(text: str) -> bytes:
        return text.replace("\r\n", "\n").replace("\n", "\r\n").encode("utf-8")

    tree: Tree = {
        "floe.exe": (args.exe, 0o755),
        "README.txt": (crlf(WINDOWS_README.format(version=args.version)), 0o644),
        "THIRD-PARTY-NOTICES.txt": (crlf(notice_text()), 0o644),
        "LICENSE.txt": (crlf((ROOT / "LICENSE").read_text(encoding="utf-8")), 0o644),
    }
    for name, path in ffmpeg_files(args.ffmpeg, ".exe").items():
        tree[name] = (path, 0o755 if name.endswith(".exe") else 0o644)
    outputs = [args.out / f"{base}.zip"]
    write_zip(outputs[0], base, tree)

    if args.msi:
        wix = shutil.which("wix") or fail("--msi needs WiX Toolset 5 (`wix`) on PATH")
        with tempfile.TemporaryDirectory() as tmp:
            stage = Path(tmp, "stage")
            write_tree(tree, stage)
            license_rtf = Path(tmp, "license.rtf")
            license_rtf.write_text(rtf(notice_text()), encoding="ascii")
            msi = args.out / f"{base}.msi"
            run([wix, "build", PACKAGING / "windows/floe.wxs", "-arch", "x64",
                 "-ext", "WixToolset.UI.wixext",
                 "-d", f"Version={numeric_version(args.version)}",
                 "-d", f"Stage={stage}", "-d", f"Assets={PACKAGING / 'windows'}",
                 "-d", f"Icon={ROOT / 'crates/floe/assets/floe.ico'}",
                 "-d", f"License={license_rtf}", "-o", msi])
            msi.with_suffix(".wixpdb").unlink(missing_ok=True)
            outputs.append(msi)
    return outputs


# --- Linux --------------------------------------------------------------------------------------

def linux_tree(args: argparse.Namespace) -> Tree:
    tree: Tree = {
        "bin/floe": (args.exe, 0o755),
        f"share/applications/{APP_ID}.desktop": (PACKAGING / f"linux/{APP_ID}.desktop", 0o644),
        "share/icons/hicolor/scalable/apps/floe.svg": (PACKAGING / "icons/floe.svg", 0o644),
        "share/doc/floe/THIRD-PARTY-NOTICES.txt": (PACKAGING / "THIRD-PARTY-NOTICES.txt", 0o644),
        "share/doc/floe/LICENSE.txt": (ROOT / "LICENSE", 0o644),
    }
    for size in (64, 128, 256, 512):
        tree[f"share/icons/hicolor/{size}x{size}/apps/floe.png"] = (PACKAGING / f"icons/floe-{size}.png", 0o644)
    for name, path in ffmpeg_files(args.ffmpeg, "").items():
        if name in NOTICES:
            tree[f"share/doc/floe/{name}"] = (path, 0o644)
        else:
            tree[f"lib/floe/{name}"] = (path, 0o755)
    return tree


def elf_needed(paths: list[Path]) -> list[str]:
    needed: set[str] = set()
    for path in paths:
        dump = run(["readelf", "-d", path], capture_output=True, text=True).stdout
        needed.update(re.findall(r"\(NEEDED\)\s+Shared library: \[([^\]]+)\]", dump))
    return sorted(needed)


def deb_depends(paths: list[Path]) -> list[str]:
    with tempfile.TemporaryDirectory() as tmp:
        Path(tmp, "debian").mkdir()
        Path(tmp, "debian/control").write_text("Source: floe\n\nPackage: floe\nArchitecture: amd64\n")
        result = run(["dpkg-shlibdeps", "-O", *[f"-e{p}" for p in paths]],
                     cwd=tmp, capture_output=True, text=True)
    match = re.search(r"^shlibs:Depends=(.*)$", result.stdout, re.M)
    if not match:
        fail(f"dpkg-shlibdeps printed no dependencies: {result.stdout} {result.stderr}")
    return [dep.strip() for dep in match.group(1).split(",") if dep.strip()]


def linux(args: argparse.Namespace) -> list[Path]:
    base = f"floe-{args.version}-linux-x86_64"
    tree = linux_tree(args)
    archive_tree = dict(tree)
    archive_tree["README.txt"] = (LINUX_README.format(version=args.version, app_id=APP_ID).encode(), 0o644)
    outputs = [args.out / f"{base}.tar.gz"]
    write_tar_gz(outputs[0], base, archive_tree)

    with tempfile.TemporaryDirectory() as tmp:
        if args.appimagetool:
            if not args.runtime:
                fail("--appimagetool needs --runtime (a pinned AppImage type2 runtime file)")
            appdir = Path(tmp, "Floe.AppDir")
            write_tree(tree, appdir / "usr")
            (appdir / "AppRun").symlink_to("usr/bin/floe")
            shutil.copy(PACKAGING / f"linux/{APP_ID}.desktop", appdir / f"{APP_ID}.desktop")
            shutil.copy(PACKAGING / "icons/floe-256.png", appdir / "floe.png")
            (appdir / ".DirIcon").symlink_to("floe.png")
            image = args.out / f"{base}.AppImage"
            env = dict(os.environ, ARCH="x86_64", APPIMAGE_EXTRACT_AND_RUN="1")
            run([args.appimagetool, "--no-appstream", "--runtime-file", args.runtime, appdir, image], env=env)
            outputs.append(image)

        if args.nfpm:
            stage = Path(tmp, "stage")
            write_tree(tree, stage)
            elves = [stage / "bin/floe", stage / "lib/floe/ffmpeg", stage / "lib/floe/ffprobe"]
            # GPUI loads Vulkan at runtime, so it is not a link-time (NEEDED) dependency.
            deb = sorted(set(deb_depends(elves)) | {"libvulkan1"})
            rpm = sorted({f"{lib}()(64bit)" for lib in elf_needed(elves) + ["libvulkan.so.1"]})
            contents = [{"src": str(stage / name), "dst": f"/usr/{name}", "file_info": {"mode": mode}}
                        for name, (_, mode) in sorted(tree.items())]
            config = {
                "name": "floe", "arch": "amd64", "platform": "linux",
                "version": args.version, "version_schema": "semver", "release": "1",
                "section": "video", "priority": "optional", "maintainer": MAINTAINER,
                "vendor": "Floe", "homepage": HOMEPAGE, "description": f"{SUMMARY}\n{DESCRIPTION}",
                "contents": contents,
                "overrides": {
                    "deb": {"depends": deb, "recommends": ["mesa-vulkan-drivers | vulkan-icd"]},
                    "rpm": {"depends": rpm, "recommends": ["mesa-vulkan-drivers"]},
                },
            }
            config_path = Path(tmp, "nfpm.json")
            config_path.write_text(json.dumps(config, indent=2))
            print(json.dumps(config["overrides"], indent=2))
            for packager in ("deb", "rpm"):
                target = args.out / f"{base}.{packager}"
                run([args.nfpm, "package", "--config", config_path, "--packager", packager, "--target", target])
                outputs.append(target)
    return outputs


# --- macOS --------------------------------------------------------------------------------------

def macos_arch(binary: Path, minimum: str) -> str:
    """Read the shipped binary, not the host CPU: Rosetta can hide a wrong build."""
    arch = run(["lipo", "-archs", binary], capture_output=True, text=True).stdout.strip()
    if arch not in ("arm64", "x86_64"):
        fail(f"{binary}: expected one arm64 or x86_64 slice, got {arch!r}")
    commands = run(["otool", "-l", binary], capture_output=True, text=True).stdout
    target = re.search(r"^\s*minos\s+([\d.]+)$", commands, re.MULTILINE)
    if not target or target[1] not in (minimum, minimum + ".0"):
        fail(f"{binary}: expected macOS {minimum}, got {target[1] if target else 'no minos'}")
    return arch


def macos(args: argparse.Namespace) -> list[Path]:
    minimum = (ROOT / "scripts/macos-deployment-target").read_text().strip()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp, "dmg")
        contents = root / "Floe.app/Contents"
        tree: Tree = {
            "MacOS/floe": (args.exe, 0o755),
            "Resources/floe.icns": (PACKAGING / "icons/floe.icns", 0o644),
            "Resources/THIRD-PARTY-NOTICES.txt": (PACKAGING / "THIRD-PARTY-NOTICES.txt", 0o644),
            "Resources/LICENSE.txt": (ROOT / "LICENSE", 0o644),
        }
        for name, path in ffmpeg_files(args.ffmpeg, "").items():
            tree[f"Resources/{name}" if name in NOTICES else f"MacOS/{name}"] = (path, 0o644 if name in NOTICES else 0o755)
        write_tree(tree, contents)
        binaries = contents / "MacOS"
        arch = macos_arch(binaries / "floe", minimum)
        for helper in ("ffmpeg", "ffprobe"):
            if macos_arch(binaries / helper, minimum) != arch:
                fail(f"{helper} does not match Floe's {arch} architecture")
        info = {
            "CFBundleName": "Floe", "CFBundleDisplayName": "Floe", "CFBundleIdentifier": APP_ID,
            "CFBundleExecutable": "floe", "CFBundleIconFile": "floe", "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": numeric_version(args.version), "CFBundleVersion": args.version,
            "CFBundleInfoDictionaryVersion": "6.0", "LSMinimumSystemVersion": minimum,
            "LSApplicationCategoryType": "public.app-category.video", "NSHighResolutionCapable": True,
            "NSCameraUsageDescription": "Floe lists capture devices to record your screen. It does not use the camera.",
            "NSMicrophoneUsageDescription": "Floe records your microphone with the screen when you turn it on in Settings.",
        }
        (contents / "Info.plist").write_bytes(plistlib.dumps(info))
        app = root / "Floe.app"
        for helper in ("ffmpeg", "ffprobe"):
            run(["codesign", "--force", "--sign", "-", binaries / helper])
        run(["codesign", "--force", "--sign", "-", app])
        run(["codesign", "--verify", "--deep", "--strict", app])
        (root / "Applications").symlink_to("/Applications")
        dmg = args.out / f"floe-{args.version}-macos-{arch}.dmg"
        dmg.unlink(missing_ok=True)
        run(["hdiutil", "create", "-volname", "Floe", "-srcfolder", root, "-fs", "HFS+",
             "-format", "UDZO", "-ov", dmg])
        run(["hdiutil", "verify", dmg])
    return [dmg]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("target", choices=("windows", "linux", "macos"))
    parser.add_argument("--version", required=True)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--ffmpeg", type=Path, required=True, help="output folder of scripts/ffmpeg.sh")
    parser.add_argument("--out", type=Path, default=ROOT / "dist")
    parser.add_argument("--msi", action="store_true", help="windows: also build the MSI installer")
    parser.add_argument("--no-pe-check", action="store_true", help="windows: tests only")
    parser.add_argument("--appimagetool", type=Path, help="linux: build the AppImage with this tool")
    parser.add_argument("--runtime", type=Path, help="linux: AppImage type2 runtime file")
    parser.add_argument("--nfpm", type=Path, help="linux: build .deb and .rpm with this nfpm")
    args = parser.parse_args()
    numeric_version(args.version)
    if not args.exe.is_file():
        fail(f"missing {args.exe}; run `cargo build --release --locked -p floe` first")
    args.out.mkdir(parents=True, exist_ok=True)
    outputs = {"windows": windows, "linux": linux, "macos": macos}[args.target](args)
    for path in outputs:
        print(f"{sha256(path)}  {path.name}  ({path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
