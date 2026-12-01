# Working on Floe

Before changing code, read:

- [.github/CONTRIBUTING.md](.github/CONTRIBUTING.md): setup, checks, project layout, commit and pull request rules.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): the recording and export pipeline and the rules the code relies on.
- [docs/DESIGN.md](docs/DESIGN.md): the studio UI spec, for any UI change.

The UI is GPUI through GPUI Kit, imported as `gpui`.

## Checks (same as CI)

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 -m unittest discover -s scripts/release -p 'test_*.py'
python3 -m unittest discover -s scripts/tests -p 'test_*.py'
python3 scripts/release/check-tag.py --workspace-version
```

Tests need `ffmpeg` and `ffprobe` with libx264 (`scripts/ffmpeg.sh` builds them). Don't change `Cargo.lock` versions or drop `--locked` to get a build through.

## Reporting

Say which checks ran and where. A Linux build or a cross-compiled check is not a run on Windows or macOS, and CI on the hosted Windows runner is not a performance result.
