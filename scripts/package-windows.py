#!/usr/bin/env python3
"""Package the Windows build of Floe into a zip plus a SHA-256 file.

Usage:
  package-windows.py --version 0.2.0 [--exe target/release/floe.exe] [--out dist]

Produces in --out:
  floe-<version>-windows-x86_64.zip         (single top-level folder of the same name)
  floe-<version>-windows-x86_64.zip.sha256  (`<hex>  <file>`, verifiable with `sha256sum -c`)

Zip layout:
  floe.exe
  install-ffmpeg-windows.ps1   downloads ffmpeg/ffprobe (libx264) next to floe.exe
  check-windows.ps1            verifies local capture/codec support without recording
  README.txt
  LICENSE*                     if the repository has licence files at its root

ffmpeg is deliberately NOT bundled: the usable builds are GPL (libx264) and shipping them would
make Floe's release a GPL redistribution. Users run the installer (pinned URL + SHA-256).

The archive is reproducible (fixed timestamps, sorted entries, fixed permissions). The script
validates floe.exe is a 64-bit x86 GUI-subsystem PE with the supplied icon unless --no-pe-check is given (tests only).
"""
from __future__ import annotations

import argparse
import hashlib
import struct
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
README = """\
Floe {version} (Windows x64, unsigned)

Run floe.exe after installing the encoder.

Floe records and exports video by running ffmpeg and ffprobe, and encodes H.264 with libx264,
so they must be available. They are NOT included in this download (the common Windows builds
are GPL-licensed). Install them once with the bundled script, from this folder:

    powershell -NoProfile -ExecutionPolicy Bypass -File .\\install-ffmpeg-windows.ps1

It downloads a pinned gyan.dev ffmpeg build, checks its SHA-256, and places ffmpeg.exe and
ffprobe.exe next to floe.exe, where Windows finds them without any PATH change. If you already
have an ffmpeg build with libx264 on PATH, you can skip this. To check your setup without
recording your screen:

    powershell -NoProfile -ExecutionPolicy Bypass -File .\\check-windows.ps1

Verify this download: compare the SHA-256 of the zip with the .sha256 file published next to it
(PowerShell: Get-FileHash .\\floe-{version}-windows-x86_64.zip).
"""


def pe_check(exe: Path) -> None:
    data = exe.read_bytes()
    if data[:2] != b"MZ":
        sys.exit(f"{exe} is not a PE executable")
    (pe_offset,) = struct.unpack_from("<I", data, 0x3C)
    if data[pe_offset : pe_offset + 4] != b"PE\0\0":
        sys.exit(f"{exe} has no PE signature")
    (machine,) = struct.unpack_from("<H", data, pe_offset + 4)
    if machine != 0x8664:
        sys.exit(f"{exe} machine type is {machine:#x}, expected x86-64 (0x8664)")
    (magic,) = struct.unpack_from("<H", data, pe_offset + 24)
    if magic != 0x20B:
        sys.exit(f"{exe} is not a PE32+ image")
    (subsystem,) = struct.unpack_from("<H", data, pe_offset + 24 + 68)
    if subsystem != 2:
        sys.exit(f"{exe} subsystem is {subsystem}, expected 2 (Windows GUI); was it built in release mode?")

    # Follow PE resource IDs, not a filename/string search or a loose icon beside the exe.
    # PE32+ optional header data directory 2 is IMAGE_DIRECTORY_ENTRY_RESOURCE.
    section_count, = struct.unpack_from("<H", data, pe_offset + 6)
    optional_size, = struct.unpack_from("<H", data, pe_offset + 20)
    resource_rva, resource_size = struct.unpack_from("<II", data, pe_offset + 24 + 112 + 2 * 8)
    sections = [struct.unpack_from("<IIII", data, pe_offset + 24 + optional_size + i * 40 + 8)
                for i in range(section_count)]

    def at_rva(rva: int, size: int) -> memoryview:
        for _, start, raw_size, offset in sections:
            if start <= rva and rva + size <= start + raw_size:
                pos = offset + rva - start
                if pos + size <= len(data):
                    return memoryview(data)[pos:pos + size]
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
        return entry & 0x7fffffff

    def resource(kind: int, key: int) -> memoryview:
        languages = entries(subdir(subdir(0, kind), key))
        if not languages:
            raise ValueError(f"missing PE resource data for {kind}/{key}")
        leaf = next(iter(languages.values()))
        rva, size = struct.unpack_from("<II", directory, leaf)
        return at_rva(rva, size)

    ico = (ROOT / "crates/floe/assets/floe.ico").read_bytes()
    group = resource(14, 1)  # RT_GROUP_ICON, ID 1 is loaded by GPUI
    if group[:6] != ico[:6]:
        raise ValueError("embedded icon group does not match floe.ico")
    count, = struct.unpack_from("<H", ico, 4)
    for i in range(count):
        size, pos = struct.unpack_from("<II", ico, 6 + 16 * i + 8)
        frame_id, = struct.unpack_from("<H", group, 6 + 14 * i + 12)
        if resource(3, frame_id) != ico[pos:pos + size]:  # RT_ICON
            raise ValueError(f"embedded icon frame {i} differs from floe.ico")


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--version", required=True)
    parser.add_argument("--exe", type=Path, default=ROOT / "target" / "release" / "floe.exe")
    parser.add_argument("--out", type=Path, default=ROOT / "dist")
    parser.add_argument("--no-pe-check", action="store_true", help="testing only")
    args = parser.parse_args()

    if not args.exe.is_file():
        sys.exit(f"missing {args.exe}; run `cargo build --release --locked -p floe` first")
    if not args.no_pe_check:
        try:
            pe_check(args.exe)
        except (struct.error, ValueError) as err:
            sys.exit(f"{args.exe}: invalid Windows application resources: {err}")

    base = f"floe-{args.version}-windows-x86_64"
    files: dict[str, bytes] = {
        "floe.exe": args.exe.read_bytes(),
        "check-windows.ps1": (ROOT / "scripts" / "check-windows.ps1").read_bytes(),
        "install-ffmpeg-windows.ps1": (ROOT / "scripts" / "install-ffmpeg-windows.ps1").read_bytes(),
        "README.txt": README.format(version=args.version).replace("\n", "\r\n").encode("utf-8"),
    }
    for licence in sorted(ROOT.glob("LICENSE*")) + sorted(ROOT.glob("COPYING*")):
        if licence.is_file():
            files[licence.name] = licence.read_bytes()

    args.out.mkdir(parents=True, exist_ok=True)
    archive = args.out / f"{base}.zip"
    archive.unlink(missing_ok=True)
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for name in sorted(files):
            info = zipfile.ZipInfo(f"{base}/{name}", date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            zf.writestr(info, files[name])

    digest = sha256(archive)
    checksum = args.out / f"{archive.name}.sha256"
    checksum.write_text(f"{digest}  {archive.name}\n", encoding="utf-8", newline="\n")

    # Re-open what was written and check it round-trips.
    with zipfile.ZipFile(archive) as zf:
        if zf.testzip() is not None:
            sys.exit("archive failed its CRC test")
        names = zf.namelist()
        if any("\\" in n for n in names):
            sys.exit("archive contains backslash entry names")
        if set(names) != {f"{base}/{name}" for name in files}:
            sys.exit("archive does not contain the expected release files")
        if zf.read(f"{base}/floe.exe") != files["floe.exe"]:
            sys.exit("floe.exe in the archive differs from the input")

    print(f"{archive}  {archive.stat().st_size} bytes")
    print(f"sha256 {digest}")
    for name in names:
        print(f"  {name}")


if __name__ == "__main__":
    main()
