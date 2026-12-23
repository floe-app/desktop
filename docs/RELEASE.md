# Releasing Floe

For maintainers. A complete release has these files:

| Platform | Files |
| --- | --- |
| Linux x86_64 | `floe-<version>-linux-x86_64.AppImage`, `.deb`, `.rpm`, `.tar.gz` |
| Windows x64 | `floe-<version>-windows-x86_64.msi` (installer), `.zip` (portable) |
| macOS Apple silicon | `floe-<version>-macos-arm64.dmg` |
| macOS Intel | `floe-<version>-macos-x86_64.dmg` |
| Per platform | `SHA256SUMS-windows`, `SHA256SUMS-linux`, `SHA256SUMS-macos-arm64`, `SHA256SUMS-macos-x86_64` |
| All four platforms | `SHA256SUMS` |

## How packages are built

- `scripts/ffmpeg.sh <dir>` provides the `ffmpeg` and `ffprobe` that go into every package. Linux and macOS build pinned FFmpeg and x264 sources (SHA-256 and commit checked). Windows downloads a pinned gyan.dev build (SHA-256 checked). CI caches the result per runner image and recipe and runs the tests against the same binaries.
- `scripts/release/package.py` assembles the packages. Linux packages are built on Ubuntu 22.04, so they need glibc 2.35 or newer. `.deb` and `.rpm` dependencies come from the linked libraries (`dpkg-shlibdeps` and ELF `NEEDED` entries). The MSI uses WiX Toolset 5 and a fixed upgrade code, so a newer MSI replaces an older one.
- The [Package matrix](../.github/workflows/package.yml) calls [one workflow per platform](../.github/workflows/platform.yml). Each runs the tests, builds the release binary and the packages on each platform, then checks every package: it installs and uninstalls the MSI, installs the `.deb` in clean Ubuntu 22.04 and Debian 13 containers and the `.rpm` in Fedora, unpacks the AppImage, and mounts each DMG to verify the app signature.

### macOS targets and checks

CI and Package build natively on `macos-15` (Apple silicon) and `macos-15-intel` (Intel). Both use the macOS 12.0 deployment target in `scripts/macos-deployment-target` for Rust, x264, FFmpeg and `LSMinimumSystemVersion`. The runner version is not the minimum macOS version.

The app in each DMG is ad-hoc signed, not notarized. The packager reads the architecture from `floe` and checks that `ffmpeg` and `ffprobe` match it. All three binaries must declare the same minimum OS as the app. Package mounts the expected DMG, checks the signature and minimum OS, runs all three executables and checks for AVFoundation. The combined `SHA256SUMS` requires both DMGs. Neither Mac blocks Windows or Linux.

These checks do not launch the studio or test older systems. Before tagging, try each DMG on its matching Mac, including the oldest available macOS version. Copy Floe to Applications, launch it, grant Screen Recording and Microphone access, record a short take with audio, play it and export an MP4. Check the video and sound outside Floe. Record the macOS version and CPU with the result.

## Test a release candidate

1. On the release branch, set `[workspace.package].version` in `Cargo.toml`, refresh `Cargo.lock` and commit both. Check them:

   ```bash
   python3 scripts/release/check-tag.py v<version>
   ```

2. Push the branch as `release/<version>`, or run **Actions → Package → Run workflow** on any branch. Download the `floe-<version>-<platform>` artifacts from that run. For macOS choose `floe-<version>-macos-arm64` or `floe-<version>-macos-x86_64`. Nothing is tagged or published.
3. Try the packages on real machines. On Windows, follow [Windows acceptance](WINDOWS-ACCEPTANCE.md). CI checks the tools and packages, not recording performance.

To build packages locally on Linux:

```bash
scripts/ffmpeg.sh .ffmpeg
cargo build --release --locked -p floe
python3 scripts/release/package.py linux --version <version> --exe target/release/floe --ffmpeg .ffmpeg --out dist
```

This produces the `.tar.gz`. Add `--appimagetool`, `--runtime` and `--nfpm` to also build the AppImage, `.deb` and `.rpm`; the Package workflow shows the pinned downloads for these tools.

## Publish

Merge the tested changes into `main`, then push an annotated tag. The tag message becomes the change list at the top of the release notes, followed by a download table and the checksums:

```bash
git tag -a v<version> --cleanup=verbatim -F changes.md   # or -m "..." for a one-line note
git push origin v<version>
```

`--cleanup=verbatim` keeps Markdown headings: without it git drops every line that starts with `#` as a comment.

The [Release workflow](../.github/workflows/release.yml) checks the version against Cargo and the lockfile, and verifies that the tagged commit is reachable from `main`. It then opens a **public** release page with the tag message, a build link and pending downloads. Keep immutable releases disabled: assets are added after publication.

- Each platform builds with read-only permissions. Only its successful tests and package checks unlock its separate Linux publisher. Branch and manual Package runs never publish.
- Publishers queue one at a time across tags. Each attests the packages and platform checksum file before uploading. Verify a file with `gh attestation verify <file> --repo floe-app/desktop`. Until all platforms finish, use the matching `SHA256SUMS-<platform>` file. The last publisher also attests and uploads the combined `SHA256SUMS`.
- After each file the publisher reads back the uploaded assets and rebuilds **Downloads**, including the checksum links. Only edit text outside the `floe:downloads` comments. Missing files have no download links. Follow **Build status** to distinguish a queued runner from a failed build.
- A stable release becomes **Latest** once both Windows files and all four Linux files have their matching platform checksums. A delayed older release cannot supersede a newer Latest. Prereleases such as `v0.3.0-rc.1` never become Latest.

If a publisher fails, re-run that job on the same run so it reuses the tested artifact. Identical files are skipped; an existing file with conflicting contents stops that upload. Never overwrite or delete an asset. If the binaries need a correction, release a new version. A red run can mean only one platform is missing; the other downloads remain available.

## When GitHub cannot allocate a Mac

[Retry macOS runner allocation](../.github/workflows/retry-infrastructure.yml) watches failed Release tag pushes and CI pushes to `main`, not pull requests. It retries only when the sole unsuccessful job (apart from skipped jobs) is macOS arm64, no runner or step started and GitHub reports `The job was not acquired by Runner of type hosted even after multiple attempts`. It does not retry test failures, failed builds or cancelled workflows.

The delays before attempts 2 through 5 are 2, 5, 10 and 20 minutes. Manual attempts count too. The controller checks the current tag or branch and attempt again before retrying. It watches each intermediate retry for up to 35 minutes; stopping the controller never cancels the build. Only the affected job and its dependants run again. On a release, a successful retry adds the missing Mac download to the existing page.

If capacity is still unavailable, check the latest **Release** attempt in Actions. Once no retry is pending, use **Re-run failed jobs** on that run. Do not move the tag or start a separate Package run. A retry of CI alone cannot publish the release.
