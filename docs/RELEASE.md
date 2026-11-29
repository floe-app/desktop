# Releasing Floe

Every release publishes these files, each with FFmpeg (`ffmpeg`, `ffprobe`, libx264) inside:

| Platform | Files |
| --- | --- |
| Linux x86_64 | `floe-<v>-linux-x86_64.AppImage`, `.deb`, `.rpm`, `.tar.gz` |
| Windows x64 | `floe-<v>-windows-x86_64.msi` (installer), `.zip` (portable) |
| macOS arm64 | `floe-<v>-macos-arm64.dmg` (ad-hoc signed, not notarized) |
| All | `SHA256SUMS` |

## How it is built

- `scripts/ffmpeg.sh <dir>` provides the bundled FFmpeg. Linux and macOS build pinned FFmpeg and x264 sources (SHA-256 and commit checked); Windows downloads a pinned gyan.dev build (SHA-256 checked). CI caches the result per runner image and recipe, and the CI tests run against the same binaries.
- Floe finds the bundled tools next to its executable (Windows, macOS app bundle) or in `../lib/floe` (Linux packages, AppImage, tar.gz). `FLOE_FFMPEG_DIR` overrides this; `PATH` is the fallback for source builds.
- `scripts/release/package.py` assembles the packages. Linux packages are built on Ubuntu 22.04, so they need glibc 2.35 or newer; `.deb` and `.rpm` dependencies come from the linked libraries (`dpkg-shlibdeps` and ELF `NEEDED` entries). The MSI uses WiX Toolset 5 and a fixed upgrade code, so a newer MSI replaces an older one.
- The [Package workflow](../.github/workflows/package.yml) runs the tests, builds the release binary and packages on each platform, then checks every package: the MSI is installed and uninstalled, the `.deb` is installed in clean Ubuntu 22.04 and Debian 13 containers, the `.rpm` in Fedora, the AppImage is unpacked, and the DMG is mounted and its signature verified.

## Test a candidate

1. On the candidate branch, set `[workspace.package].version`, refresh `Cargo.lock` and commit both. Check them with:

   ```bash
   python3 scripts/release/check-tag.py v0.3.0   # substitute the intended tag
   ```

2. Push the branch as `release/<version>` (or use **Actions → Package → Run workflow** on any branch). Download the `floe-<version>-<platform>` artifacts from that run. Nothing is tagged or published.
3. Try the packages on real machines, and follow [Windows recording acceptance](WINDOWS-ACCEPTANCE.md) on Windows. CI checks the tools and packages, not recording responsiveness.

To build packages locally on Linux:

```bash
scripts/ffmpeg.sh .ffmpeg
cargo build --release --locked -p floe
python3 scripts/release/package.py linux --version 0.3.0 --exe target/release/floe --ffmpeg .ffmpeg --out dist
```

Add `--appimagetool`, `--runtime` and `--nfpm` (see the Package workflow for the pinned downloads) to also build the AppImage, `.deb` and `.rpm`. Without them you get the `.tar.gz`.

## Publish

Merge the tested changes to the default branch. For version-specific notes, commit `docs/releases/<version>.md` first; it becomes the top of the release text, followed by a download table and the checksums. Then push the tag:

```bash
git tag -a v0.3.0 -m "Floe 0.3.0"
git push origin v0.3.0
```

The **Release** workflow rejects a tag that does not match the Cargo version or is not reachable from the default branch, runs the Package workflow, and publishes only when every package passed. A plain tag such as `v0.3.0` becomes the **latest** release. A tag with a prerelease suffix, such as `v0.3.0-rc.1`, becomes a **prerelease** and is never marked latest. Only the publish job has write permission.
