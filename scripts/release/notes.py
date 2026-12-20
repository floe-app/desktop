#!/usr/bin/env python3
"""Write GitHub release notes for the packages in a folder.

Usage: notes.py <version> <dist folder> [changes file]

Prints Markdown: the changes (the annotated tag message in the Release workflow), then the
download table and checksums.
"""
from __future__ import annotations

import sys
from pathlib import Path

REPO = "https://github.com/floe-app/desktop"

MACOS_MIN = (Path(__file__).resolve().parents[1] / "macos-deployment-target").read_text().strip().removesuffix(".0")

# (platform, suffix, what it is). Rows whose file is missing are left out.
DOWNLOADS = [
    ("Windows 10/11 x64", "windows-x86_64.msi", "Installer: Start menu entry, clean uninstall"),
    ("Windows 10/11 x64", "windows-x86_64.zip", "Portable: extract and run floe.exe"),
    ("Linux x86_64", "linux-x86_64.AppImage", "Any distribution: chmod +x, then run"),
    ("Linux x86_64", "linux-x86_64.deb", "Debian, Ubuntu, Mint, Pop!_OS"),
    ("Linux x86_64", "linux-x86_64.rpm", "Fedora, openSUSE, RHEL"),
    ("Linux x86_64", "linux-x86_64.tar.gz", "Portable archive: run bin/floe"),
    (f"macOS {MACOS_MIN}+ Apple silicon", "macos-arm64.dmg", "Experimental: drag Floe to Applications"),
    (f"macOS {MACOS_MIN}+ Intel", "macos-x86_64.dmg", "Experimental: drag Floe to Applications"),
]


def notes(version: str, dist: Path, changes: str = "") -> str:
    out: list[str] = []
    if changes.strip():
        out += [changes.strip(), ""]
    out += ["## Downloads", "", "| Platform | File | Notes |", "| --- | --- | --- |"]
    for platform, suffix, note in DOWNLOADS:
        name = f"floe-{version}-{suffix}"
        if (dist / name).is_file():
            out.append(f"| {platform} | [{name}]({REPO}/releases/download/v{version}/{name}) | {note} |")
    out += [
        "",
        (
            "Windows builds are unsigned. If SmartScreen warns, choose **More info**, then **Run anyway**. "
            "Mac builds are ad-hoc signed, not notarized. Open Floe once, then allow it in "
            "**System Settings > Privacy & Security** and grant **Screen Recording** when asked. "
            "Linux recording needs an X11 session."
        ),
        "",
        "Bundled FFmpeg is GPL v3; each package includes `THIRD-PARTY-NOTICES.txt`, its licence and build details.",
    ]
    sums = dist / "SHA256SUMS"
    if sums.is_file():
        out += ["", "Verify a download with `sha256sum --check --ignore-missing SHA256SUMS`:", "", "```",
                sums.read_text(encoding="utf-8").strip(), "```"]
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    changes = Path(sys.argv[3]).read_text(encoding="utf-8") if len(sys.argv) == 4 else ""
    sys.stdout.write(notes(sys.argv[1], Path(sys.argv[2]), changes))
