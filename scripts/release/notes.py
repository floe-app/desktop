#!/usr/bin/env python3
"""Write GitHub release notes for the packages in a folder.

Usage: notes.py <version> <dist folder>   (prints Markdown; reads docs/releases/<version>.md if present)
"""
from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REPO = "https://github.com/floe-app/desktop"

# (platform, suffix, what it is). Rows whose file is missing are left out.
DOWNLOADS = [
    ("Windows 10/11 x64", "windows-x86_64.msi", "Installer: Start menu entry, clean uninstall"),
    ("Windows 10/11 x64", "windows-x86_64.zip", "Portable: extract and run floe.exe"),
    ("Linux x86_64", "linux-x86_64.AppImage", "Any distribution: chmod +x, then run"),
    ("Linux x86_64", "linux-x86_64.deb", "Debian, Ubuntu, Mint, Pop!_OS"),
    ("Linux x86_64", "linux-x86_64.rpm", "Fedora, openSUSE, RHEL"),
    ("Linux x86_64", "linux-x86_64.tar.gz", "Portable archive: run bin/floe"),
    ("macOS 12+ Apple silicon", "macos-arm64.dmg", "Experimental: drag Floe to Applications"),
]


def notes(version: str, dist: Path) -> str:
    out: list[str] = []
    changes = ROOT / "docs" / "releases" / f"{version}.md"
    if changes.is_file():
        out += [changes.read_text(encoding="utf-8").strip(), ""]
    out += ["## Downloads", "", "FFmpeg is included in every package. There is nothing else to install.", "",
            "| Platform | File | Notes |", "| --- | --- | --- |"]
    for platform, suffix, note in DOWNLOADS:
        name = f"floe-{version}-{suffix}"
        if (dist / name).is_file():
            out.append(f"| {platform} | [{name}]({REPO}/releases/download/v{version}/{name}) | {note} |")
    out += [
        "",
        "Builds are not code-signed yet. On Windows, SmartScreen may warn: choose **More info**, then "
        "**Run anyway**. On macOS, open Floe once, then allow it in **System Settings > Privacy & Security** "
        "(and grant **Screen Recording** when asked). Linux recording needs an X11 session.",
        "",
        "Bundled FFmpeg is GPL v3; each package includes `THIRD-PARTY-NOTICES.txt`, its licence and build details.",
    ]
    sums = dist / "SHA256SUMS"
    if sums.is_file():
        out += ["", "Verify a download with `sha256sum --check --ignore-missing SHA256SUMS`:", "", "```",
                sums.read_text(encoding="utf-8").strip(), "```"]
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    sys.stdout.write(notes(sys.argv[1], Path(sys.argv[2])))
