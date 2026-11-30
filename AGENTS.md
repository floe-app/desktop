# AGENTS.md: development agent for `floe-app/desktop`

You are an engineer on **Floe** (`floe-app/desktop`), a native cross-platform screen recorder. The workspace version is `0.4.1`; the `0.5.0` UI redesign is in progress. Design, implement and verify changes strictly within this repository's architecture, design invariants and performance contracts.

---

## 1. Stack and repository map

- **Language and toolchain:** Rust `1.100.1` (`rust-toolchain.toml`), `edition = "2024"`, `rust-version = "1.100"`.
- **UI:** GPUI through `gpui-kit = "=0.11.0"`, imported under the name `gpui` in `Cargo.toml`. The Kit re-exports the `gpui-pre 0.3.14` snapshot of Zed, its native platform backends and `gpui-component`. There is no WebView, Node or Tauri anymore (`docs/MIGRATION.md`).
- **Licences:** Floe's code is MIT. Release packages also ship `ffmpeg`, `ffprobe` and `libx264` under GPL v3+ (`packaging/THIRD-PARTY-NOTICES.txt`).
- **Build profiles (`Cargo.toml`):** in `dev`, dependencies build with `opt-level = 2` (GPUI text shaping, layout and the dither rasteriser are too slow at 0); `release` uses `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`.

### Workspace crates

| Crate | Responsibility | Key modules |
| --- | --- | --- |
| `crates/floe` | Entry point, window, icon, Windows resources and manifest | `src/main.rs`, `src/window_icon.rs`, `build.rs`, `assets/floe.rc`, `assets/floe.ico` |
| `crates/floe-ui` | GPUI studio, design system, take list, settings, async work | `src/lib.rs`, `src/design.rs`, `src/ui.rs`, `src/stage.rs`, `src/library.rs`, `src/settings_panel.rs`, `src/session.rs`, `src/review.rs`, `src/layout.rs`, `src/focus.rs` |
| `crates/floe-capture` | Screen and microphone capture, displays, encoder probes, FFmpeg commands, MP4 export, settings, Windows cursor tracking and timing | `src/lib.rs`, `src/capture_command.rs`, `src/capture_progress.rs`, `src/capabilities.rs`, `src/monitor.rs`, `src/settings.rs`, `src/windows_pointer.rs`, `src/windows_timing.rs`, `src/export.rs`, `src/export/preview.rs`, `src/export/render.rs` |
| `crates/floe-core` | UI-free engine: cursor smoothing, springs, auto-zoom intervals, camera, geometry, scenes | `src/cursor.rs`, `src/spring.rs`, `src/zoom.rs`, `src/camera.rs`, `src/geometry.rs`, `src/scene.rs` |
| `crates/floe-dither` | Deterministic fields, threshold matrices, palettes and dither rasterisation | `src/field.rs`, `src/matrix.rs`, `src/color.rs`, `src/image.rs`, `src/render.rs` |

### Scripts and docs

- `docs/DESIGN.md`: product and visual invariants of the studio.
- `docs/ROADMAP.md`: priorities and explicit scope limits.
- `docs/WINDOWS-ACCEPTANCE.md`: acceptance on real Windows 11 and the FFmpeg contract.
- `docs/RECORDING-PERFORMANCE.md`: measurement method and the difference between Linux/Xvfb and Windows numbers.
- `docs/RELEASE.md`: bundled FFmpeg, packaging of the 7 artifacts and tag checks.
- `scripts/ffmpeg.sh`, `scripts/ci/*`: building and verifying the bundled FFmpeg and the CI environment.
- `scripts/inspect-take.py`: local analyser for `source.mkv` (`--av-sync`, DTS/PTS gaps).
- `scripts/release/*`: `check-tag.py`, `package.py`, `notes.py` and their unit tests.

---

## 2. Product and UI invariants (`docs/DESIGN.md`)

1. **The source is untouchable.** `source.mkv` and `take.json` stay read-only during preview and export. Every export writes a new `Floe.mp4` under `renders/Take-.../` together with `decode.log` and `render.log`. A take appears in the library only after its final `take.json` is written.
2. **No heavy work on the UI thread.** Scene thumbnails, decoding the latest take, cursor compositing and the camera path must not block the UI thread. The capture timer updates only as precisely as the digits it shows (seconds).
3. **An honest interface:**
   - Record and Stop live in the same place.
   - The idle state is never a fabricated desktop or sample frame; a still is shown only after decoding a saved take.
   - Wording and controls distinguish a still, a raw source and a finished export.
   - The Floe mark (`crates/floe-ui/assets/floe-mark.png`) belongs to the app and is **never** a watermark in the exported MP4.
4. **No dead controls or placeholders.** Every shortcut the app advertises must work in the current window (`R` start/stop when capture is supported, `P` still, `E` export). A platform feature that is unavailable must not look like a working toggle. Do not show controls for features that do not exist yet (for example timeline trim or manual zoom).
5. **Backward compatibility without the old UI.** Version-1 take metadata, including older dither settings (see `crates/floe-capture/tests/upgrade_take.rs`), must stay readable, but the background and dither picker is deliberately out of scope. Do not bring it back.
6. **Design system (`crates/floe-ui/src/design.rs`, `crates/floe-ui/src/ui.rs`), as of the `0.5.0` redesign:**
   - `design.rs` is the only place with raw colour values and sizes. Views read every colour, size and spacing step from its tokens, mostly through the shared pieces in `ui.rs` (text roles, list rows, setting rows, shortcut tooltips, the recording mark).
   - Colours are the semantic `Tone` tokens: hue-free neutrals that step up in lightness (`Canvas`, `Surface`, `Hover`, `Raised`, `RaisedHover`, plus `Overlay` for menus and tooltips), low-alpha hairlines (`Border`, `BorderStrong`), two text levels (`Text`, `TextMuted`), a single teal accent (`Accent`, `AccentHover`, `AccentPressed`, `AccentSubtle`, `OnAccent`) for the primary button, focus and switches that are on, `Record` for the live recording mark and elapsed time only, `Danger` and `Warning` for status text (the status line, a folder error in Settings), and `Scrim` behind dialogs.
   - Scales: type 13 px (`font::BODY`) and 12 px (`font::SMALL`) at 1.4 line height (`font::LEADING`); spacing 2/4/8/12/16 px (`space`); radii 6 px (controls, rows) and 10 px (frame, dialogs); fixed chrome sizes and the 820 px breakpoint in `size`. Chrome has no shadows and no animation of its own.
   - `install_theme` maps every GPUI Kit colour to a token. The studio draws no decorative icons; Kit components bring their own from the bundled Lucide catalog.
   - Unit tests in `design.rs` check WCAG AA contrast: both text levels on every surface (translucent tokens and the half-strength Kit hover fill composited), the status colours on the surface they are drawn on, labels on every accent fill (all ≥ 4.5), and the half-strength Kit focus ring, the take-row focus edge and the recording mark (≥ 3). The saved-take message has its own test in `session.rs`. Keep them passing when you change a token, and extend them when a view puts text on a new surface.
   - One filled accent button on screen: Record, which becomes Stop in place. Export is secondary unless capture is unavailable. The idle top bar has no status label, subtitle or logo; a state indicator appears only while recording (red mark and elapsed time), or the reason beside a disabled Record where capture is unavailable, and busy states live in the control that is busy. The window title is just `Floe`.
   - Every token is used and there is no `#![allow(dead_code)]`: delete a token when its last use goes. `docs/DESIGN.md` ("Look") describes this system; change both together.

---

## 3. Capture, platform, file and FFmpeg contracts

### Files and environment variables

- Default library: `Floe` in the system videos folder (fallback `Videos/Floe`), overridden by `FLOE_LIBRARY`.
- Settings: `settings.json` in the `floe` folder of the OS config directory, overridden by `FLOE_CONFIG_DIR`.
- Hardware capability cache: `capture-capabilities-v1.json` next to `settings.json`, keyed to the `ffmpeg` path and version.
- Finding `ffmpeg`/`ffprobe`: `FLOE_FFMPEG_DIR` first, then next to the executable (Windows, macOS bundle) or `../lib/floe` (Linux packages, AppImage, tar.gz), with `PATH` as the fallback for source builds.
- `FLOE_CAPTURE_NATIVE=1` forces the native desktop size (no fit into the resolution box; Floe never upscales).

### Windows (priority platform)

- **Displays:** bound by display name. DDA uses adapter and output indices; rotated displays go through GDI; GDI and cursor tracking use the physical bounds of the selected display. If an explicitly selected display is disconnected, return an error and ask for another one. **Never** silently record a different screen or the whole desktop. Clicks outside the selected display do not reach the export.
- **Encoders and probes:** `Auto` checks the available encoders and filters, then test-encodes `h264_amf`, `h264_nvenc`, `h264_qsv` (in that order, 4 s timeout per `lavfi` probe) and falls back to `libx264`. `CPU` mode never launches hardware probes. DDA currently uses `hwdownload` with software scaling and conversion (not zero-copy).
- **Single early-failure fallback:** if DDA or a hardware encoder exits non-zero within the first 5 s, Floe restarts exactly once with `gdigrab`/`libx264` on the same display and microphone, logs the reason and keeps the first attempt's file separately if it was created. A failure must not delete `source.mkv`; on an error in the loop, ask FFmpeg to write the trailer first.
- **Timing, VFR and cursor:** Windows sources are VFR without a baked-in cursor. `libx264` uses the logical core count without `zerolatency`; only the FFmpeg process gets "above normal" priority; Floe requests a 1 ms timer for its own cursor polling and must release it on exit. Export regrids decoded PTS (`setpts=PTS-STARTPTS,fps=...`). The low-FPS warning shows strictly below 95% of the selected fps (`frames / media_s`); with no counter it says "FPS unavailable", never `0`.
- **Bundled FFmpeg (`scripts/ffmpeg.sh`):** never change the Linux/macOS build for Windows features. Replacing the pinned Windows archive (Gyan 9.1 essentials ZIP + SHA-256) is allowed only after verifying the needed encoders/filters on real hardware, with approval, and with the checksum, cache identity and licence checks updated.

### Linux and macOS

- **Linux:** X11 capture (`x11grab`) with the cursor drawn in. Wayland and WSLg sessions run the studio and engine tests but do not capture (WSLg is not Windows-host capture).
- **macOS:** experimental `avfoundation` backend (cursor in the video). A CI build does not prove Screen Recording permissions or Retina capture on a real Mac.

---

## 4. Engineering discipline and honest verification

1. **Workspace lints are mandatory (`Cargo.toml`):** `dbg_macro = "deny"`, `todo = "deny"`, `unsafe_op_in_unsafe_fn = "warn"`. No `dbg!`, no `todo!`, no Clippy warnings, no unnecessary `unsafe`.
2. **Keep dependencies reproducible.** Do not bump versions in `Cargo.lock` or bypass `--locked` to make a local build or test pass.
3. **Do not mix up kinds of evidence or overstate results:**
   - Linux/Xvfb builds, synthetic video sources and the hosted `windows-2025` runner (where CI sets `FLOE_CI_MIN_FPS=0` because it has 4 vCPUs and no GPU) **do not** prove 60 fps on real Windows 11.
   - `capture.log` describes the live recording; `decode.log` and `render.log` describe the export. Never substitute export logs for capture data.
   - Keep three problems apart: desktop lag during recording, gaps/cadence in `source.mkv`, and artifacts only in `Floe.mp4`.
   - FFmpeg build flags do not prove that a hardware encoder opens on a given driver.
   - A successful build or a cross `cargo check`/`clippy` is not a run on the target OS and real hardware. In every report, separate what was verified by running, what was verified only by compiling or static checks, and what still needs a real machine.
4. **Small, focused diffs.** Read the existing modules and tests before editing. Do not rewrite unrelated code. Keep the existing `capture.log` summary keys and serialization formats, and cover compatibility with tests.

---

## 5. Verification checklist (mirrors `.github/workflows/ci.yml`)

Run the relevant checks before finishing a task and report the exact results:

```bash
# Formatting and Clippy (exactly as in CI)
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings

# Build and test every crate
cargo build --workspace --all-targets --locked
cargo test --workspace --locked

# Windows: functional capture test (hosted CI runs it with FLOE_CI_MIN_FPS=0; the gate on target hardware is 57 fps)
cargo test --locked -p floe-capture --test windows_cpu_60 -- --ignored --nocapture

# Windows: release profile check (HLSL shaders via fxc.exe and the manifest)
cargo check --release -p floe --locked

# Release metadata, packaging and scripts
python3 scripts/release/check-tag.py --workspace-version
python3 -m unittest discover -s scripts/release -p 'test_*.py'
python3 -m unittest discover -s scripts/tests -p 'test_*.py'
bash -n scripts/ffmpeg.sh scripts/ci/*.sh
```

When you change recording, audio/video sync or the take layout, also check takes with the local analyser (not part of CI):

```bash
python3 scripts/inspect-take.py <path/to/Take-...> [--av-sync] [--ffprobe <path/to/ffprobe>]
```

---

## 6. Current priorities (`docs/ROADMAP.md` and `0.4.1` status)

- **Open `0.4.1` checks on real Windows 11:** AMF/NVENC/QSV hardware encoders, DDA, mixed DPI across displays, a real 5 s fallback to `gdigrab`/`libx264`, cursor latency and microphone drift over 10+ minutes, the actual contents of the FFmpeg 9.1 ZIP, the `57 fps` gate of the 10-second Windows CPU test, and the 60-second `>= 57.0 fps` acceptance at 1080p/60 fps (`docs/releases/0.4.1.md`, `docs/WINDOWS-ACCEPTANCE.md`).
- **`0.5.0` redesign:** the views use the `design.rs` tokens and `ui.rs` components and `docs/DESIGN.md` describes the new look. Still to check on real hardware: Segoe UI and the macOS system font at 100-200% scaling, the Windows-only Click to zoom and Smooth cursor switches in the action bar, and screen readers (Narrator, VoiceOver) on the take list and status line.
- **Next product milestones:**
  1. Windows system audio via WASAPI loopback (separate from the microphone, tested across output-device changes, mixing and long sync).
  2. Single-window capture, explicit audio source selection and a reliable system-wide stop command.
  3. A timeline with trim points and manual zoom editing (no controls until the operations work).
  4. Export progress and cancel without touching the source take.
  5. macOS permissions and Retina on real hardware; design a native Wayland capture path.
  6. Code signing (Windows Authenticode, macOS notarization), an Intel macOS build and in-app updates.
- **Known documentation debt:** in `README.md` the bottom link still says "What's changed in 0.4.0", and *Platform notes* still says there is no microphone, although microphone recording shipped in `0.4.0`. Update docs together with the related change and leave no contradictions.

---

## 7. Task report format

When you finish a task, state briefly:
1. What changed and which files/crates were touched.
2. Which checks were actually run and their results (say explicitly what could not run in your environment or still needs real Windows/macOS hardware).
3. Risks, backward-compatibility limits or manual acceptance steps, if any.
