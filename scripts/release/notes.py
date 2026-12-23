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

MACOS_MIN = (
    (Path(__file__).resolve().parents[1] / "macos-deployment-target").read_text().strip().removesuffix(".0")
)

# Platform key, display label, filename suffix and installation hint. Also the package allowlist.
DOWNLOADS = [
    ("windows", "Windows 10/11 x64", "windows-x86_64.msi", "Installer: Start menu entry, clean uninstall"),
    ("windows", "Windows 10/11 x64", "windows-x86_64.zip", "Portable: extract and run floe.exe"),
    ("linux", "Linux x86_64", "linux-x86_64.AppImage", "Any distribution: chmod +x, then run"),
    ("linux", "Linux x86_64", "linux-x86_64.deb", "Debian, Ubuntu, Mint, Pop!_OS"),
    ("linux", "Linux x86_64", "linux-x86_64.rpm", "Fedora, openSUSE, RHEL"),
    ("linux", "Linux x86_64", "linux-x86_64.tar.gz", "Portable archive: run bin/floe"),
    (
        "macos-arm64",
        f"macOS {MACOS_MIN}+ Apple silicon",
        "macos-arm64.dmg",
        "Experimental: drag Floe to Applications",
    ),
    (
        "macos-x86_64",
        f"macOS {MACOS_MIN}+ Intel",
        "macos-x86_64.dmg",
        "Experimental: drag Floe to Applications",
    ),
]


PLATFORMS = tuple(dict.fromkeys(row[0] for row in DOWNLOADS))


def packages(version: str, platform: str | None = None) -> list[str]:
    return [f"floe-{version}-{suffix}" for key, _, suffix, _ in DOWNLOADS if platform in (None, key)]


def downloads(version: str, files: set[str], repo: str = REPO, run_url: str = "") -> str:
    """Render only real links, with one placeholder per platform still missing files."""

    def link(name: str) -> str:
        return f"[{name}]({repo}/releases/download/v{version}/{name})"

    out = ["## Downloads", ""]
    if run_url and "SHA256SUMS" not in files:
        out += [f"Downloads appear as each build passes its checks. [Build status]({run_url})", ""]
    out += ["| Platform | File | Notes |", "| --- | --- | --- |"]
    for key in PLATFORMS:
        pending = []
        for group, label, suffix, note in DOWNLOADS:
            if group != key:
                continue
            name = f"floe-{version}-{suffix}"
            if name in files:
                out.append(f"| {label} | {link(name)} | {note} |")
            else:
                pending.append((label, suffix.split(".", 1)[1]))
        if pending and run_url:
            formats = ", ".join(ext for _, ext in pending)
            out.append(f"| {pending[0][0]} | Not yet available | {formats} |")
    manifests = [f"SHA256SUMS-{key}" for key in PLATFORMS]
    available = [link(name) for name in ["SHA256SUMS", *manifests] if name in files]
    if available:
        out += ["", "**Checksums:** " + " · ".join(available)]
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
    return "\n".join(out) + "\n"


def notes(version: str, dist: Path, changes: str = "") -> str:
    out = [changes.strip(), ""] if changes.strip() else []
    out.append(downloads(version, {f.name for f in dist.iterdir() if f.is_file()}).rstrip())
    sums = dist / "SHA256SUMS"
    if sums.is_file():
        out += [
            "",
            "Verify a download with `sha256sum --check --ignore-missing SHA256SUMS`:",
            "",
            "```",
            sums.read_text(encoding="utf-8").strip(),
            "```",
        ]
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    changes = Path(sys.argv[3]).read_text(encoding="utf-8") if len(sys.argv) == 4 else ""
    sys.stdout.write(notes(sys.argv[1], Path(sys.argv[2]), changes))
