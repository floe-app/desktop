#!/usr/bin/env python3
"""Fail unless a release tag matches the version Cargo will actually build.

Usage: check-tag.py <tag>      (e.g. v0.2.0 or v0.2.0-rc.1)
       check-tag.py --workspace-version   (untagged candidate or CI check)

Checks, using only the standard library (no cargo/rustup needed):
  * tag is `v` + a SemVer 2.0.0 version
  * [workspace.package].version in Cargo.toml equals that version
  * every workspace member either inherits it (`version.workspace = true`) or equals it
  * Cargo.lock lists every workspace crate at that version (i.e. it is not stale)

Writes `version=<x>` and `prerelease=true|false` to $GITHUB_OUTPUT when set.
"""
from __future__ import annotations

import glob
import os
import re
import sys
import tomllib
from pathlib import Path

SEMVER = re.compile(
    r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?"
    r"(?:\+([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?$"
)


def fail(message: str) -> None:
    print(f"::error::{message}", file=sys.stderr)
    sys.exit(1)


def main(argv: list[str]) -> None:
    if len(argv) != 2:
        fail("usage: check-tag.py <tag> | --workspace-version")
    tag = argv[1].removeprefix("refs/tags/")
    root = Path(__file__).resolve().parents[2]

    manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    cargo_version = manifest.get("workspace", {}).get("package", {}).get("version")
    if not cargo_version:
        fail("Cargo.toml has no [workspace.package].version")
    if argv[1] == "--workspace-version":
        tag = f"v{cargo_version}"

    if not tag.startswith("v") or not SEMVER.match(tag[1:]):
        fail(f"tag {tag!r} must be 'v' followed by a SemVer version, e.g. v0.1.0 or v0.1.0-alpha.1")
    tag_version = tag[1:]
    if "+" in tag_version:
        fail(f"tag {tag!r} must not carry build metadata (+...); Cargo versions and release names would disagree")

    if cargo_version != tag_version:
        fail(f"tag {tag!r} does not match Cargo workspace version {cargo_version!r} (expected tag v{cargo_version})")

    members: dict[str, str] = {}
    patterns = manifest["workspace"].get("members", [])
    for pattern in patterns:
        for directory in sorted(glob.glob(str(root / pattern))):
            path = Path(directory) / "Cargo.toml"
            if not path.is_file():
                continue
            package = tomllib.loads(path.read_text(encoding="utf-8")).get("package", {})
            version = package.get("version")
            if isinstance(version, dict) and version.get("workspace") is True:
                version = cargo_version
            if version != cargo_version:
                fail(f"{path.relative_to(root)} has version {version!r}, expected {cargo_version!r}")
            members[package["name"]] = version
    if "floe" not in members:
        fail("workspace member 'floe' (the shipped binary) was not found")

    lock = tomllib.loads((root / "Cargo.lock").read_text(encoding="utf-8"))
    locked = {p["name"]: p["version"] for p in lock.get("package", []) if "source" not in p}
    for name, version in members.items():
        if locked.get(name) != version:
            fail(f"Cargo.lock has {name} {locked.get(name)!r}, expected {version!r}; run cargo update -w and commit")

    print(f"tag {tag} matches Cargo version {cargo_version} ({len(members)} workspace crates, Cargo.lock in sync)")
    output = os.environ.get("GITHUB_OUTPUT")
    if output:
        with open(output, "a", encoding="utf-8") as handle:
            handle.write(f"version={cargo_version}\n")
            handle.write("prerelease=true\n" if "-" in cargo_version else "prerelease=false\n")


if __name__ == "__main__":
    main(sys.argv)
