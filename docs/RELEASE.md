# Releasing Floe for Windows x64

## Test the candidate before tagging

1. On the candidate branch, set `[workspace.package].version`, refresh `Cargo.lock` and commit both. Check them locally with `python scripts/release/check-tag.py v0.2.0` (substitute the intended tag).
2. In **Actions → CI → Run workflow**, choose the **candidate branch** (for example `release/0.2.0`), not `main`. The manual branch run tests Windows, builds the release executable, validates its GUI subsystem and embedded Floe icon, packages the ZIP and checks its SHA-256. Download the `floe-candidate-<version>-<commit SHA>` artifact from that run. This does not sign, tag or publish anything.
3. Unpack the Actions artifact first. Compare `Get-FileHash .\floe-0.2.0-windows-x86_64.zip` to its `.zip.sha256` sibling, then extract the **inner ZIP**. Follow [Windows recording acceptance](WINDOWS-ACCEPTANCE.md) on a real desktop using that build. CI's device/encoder checks do not measure recording responsiveness. Record the tested commit SHA and rerun if the candidate changes.

Alternatively, from the checked-out candidate in a Windows x64 MSVC development environment (pinned Rust toolchain, Visual Studio C++ tools, Windows SDK with `fxc.exe` and `rc.exe`, Python 3.11+):

```powershell
# From the repository root, with the default Cargo target directory:
python scripts/release/check-tag.py v0.2.0
cargo test --workspace --locked
cargo build --release --locked -p floe
python scripts/package-windows.py --version 0.2.0 --exe target/release/floe.exe --out dist
Get-FileHash dist/floe-0.2.0-windows-x86_64.zip
```

Stop on any error. If `CARGO_TARGET_DIR` is set, pass the executable from its `release` folder instead. The icon uses the installed resource compiler (set `RC` to its executable path for a custom SDK). Do not use the packager's fixture-only `--no-pe-check` switch for a release. The unsigned ZIP includes the FFmpeg installer and read-only preflight, but not FFmpeg itself.

## Publish the accepted build

Only after native acceptance and passing CI, merge the tested changes to the default branch. For version-specific release notes, commit `docs/releases/<version>.md` before tagging. Push the corresponding `v<version>` tag on the accepted commit. The **Release (Windows)** workflow is tag-only: it rejects a version/lock mismatch or a commit not reachable from the default branch, runs the Windows tests, builds and validates the release executable, and verifies the checksum before and after artifact transfer. Only its publish job has write permission.

A plain tag such as `v0.2.0` creates a **regular GitHub release**. A tag with a prerelease suffix, such as `v0.2.0-rc.1`, creates a **GitHub prerelease**. Both publish the ZIP and matching SHA-256 file. If no version-specific notes exist, the release still includes Windows installation and checksum information.
