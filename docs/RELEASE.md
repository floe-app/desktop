# Releasing floe

Releases are built by `.github/workflows/release-windows.yml`. It starts only when a tag is pushed.

1. Merge the work to the default branch (`main`). The workflow refuses tags that are not reachable
   from it.
2. Set `[workspace.package].version` in `Cargo.toml`, refresh `Cargo.lock` (`cargo update -w`) and
   commit with `chore(release): v0.1.0`.
3. Tag and push: `git tag v0.1.0 && git push origin v0.1.0`. Use a pre-release suffix such as
   `v0.1.0-alpha.1` while the app is not stable.
4. The workflow checks the tag against Cargo (`scripts/release/check-tag.py`), installs FFmpeg, runs
   the whole test suite on `windows-2025`, builds `floe.exe`, packages a zip with a SHA-256 file and
   publishes a GitHub **prerelease**.

There is no manual trigger. If a step fails, nothing is published.
