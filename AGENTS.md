# Working on Floe

Rust workspace, toolchain pinned in `rust-toolchain.toml`. The UI is GPUI through GPUI Kit, imported as `gpui`.

| Crate | What it does |
| --- | --- |
| `crates/floe` | Binary: window, icon, Windows resources |
| `crates/floe-ui` | The studio. `design.rs` holds every colour and size, `ui.rs` the shared pieces |
| `crates/floe-capture` | Capture, FFmpeg commands, export, settings, Windows pointer and timing |
| `crates/floe-core` | UI-free engine: cursor smoothing, auto-zoom, camera, scenes, version-1 dither backgrounds |

`docs/DESIGN.md` is the product and visual spec; `docs/WINDOWS-ACCEPTANCE.md` is the hardware test; `docs/RELEASE.md` covers packaging.

## Checks (same as CI)

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python3 -m unittest discover -s scripts/release -p 'test_*.py'
python3 -m unittest discover -s scripts/tests -p 'test_*.py'
python3 scripts/release/check-tag.py --workspace-version
```

Tests need `ffmpeg` and `ffprobe` with libx264 (`scripts/ffmpeg.sh` builds the bundled ones). Do not change `Cargo.lock` versions or drop `--locked` to get a build through.

## Rules the code relies on

- `source.mkv` and `take.json` are never written after a take is saved. Exports go to a new `renders/Take-…/` folder.
- Version-1 takes, including dither backgrounds, must keep loading and exporting (`crates/floe-capture/tests/upgrade_take.rs`). Their pickers stay removed.
- Decoding, export and capture control run off the UI thread.
- Every advertised shortcut works; an unavailable feature is disabled with its reason, not shown as working.
- Colours and sizes come only from `design.rs` tokens. Remove a token with its last use. The contrast tests there must pass.
- Windows capture never silently records a different display. A hardware path that fails in its first 5 s falls back once to `gdigrab`/`libx264`.
- Keep `capture.log` keys and file formats stable; cover format changes with tests.

## Reporting

Say which checks ran and where. A Linux build or a cross-compiled check is not a run on Windows or macOS, and CI on the hosted Windows runner is not a performance result.
