# Windows acceptance

Run this on a real Windows 11 machine before tagging a release. A Linux build, an X11 capture or the hosted CI runner tells you nothing about recording performance on Windows.

## Setup

- Extract the candidate's portable `.zip` and close other recording software.
- Give each run its own empty projects folder with `$env:FLOE_LIBRARY`. For anything that changes settings or cached capabilities, also set a throwaway `$env:FLOE_CONFIG_DIR`. Start `floe.exe` from that shell.
- Note the display size, refresh rate, scaling, monitor layout, CPU, GPU and power plan for the report.

## Start screen and editor

1. Start with an empty folder. Check the recording details and Tab through Record screen, Open project and Settings. Ctrl+Alt+B, C, Z and E must not open or change anything. Open Settings, change the frame rate and check the start screen again.
2. Open a recording. At 1000 × 600, make a cut and check that the timecodes, kept duration, resolution and frame rate are readable. Zoom the timeline, activate its scale to fit, then try Cut and Reset with Tab and Enter. Undo the reset.
3. Select Cursor, then open a take without a pointer track. Look should be selected, its tab should fold the panel on the first click, and manual zooms should still work. Aim a manual zoom, click Manual again and verify the target stays put.
4. Start recording with a project open. No editor controls or details of the old project should remain. After stopping, the new recording should open with the inspector available again.

## Recording

1. Record 10 s of scrolling, 10 s of dragging a window, then clicks in the centre and near all four edges. Stop. If anything lags, say whether it was the **desktop while recording**, **`source.mkv`**, or **only the exported MP4**.
2. Check that the new `.floe` folder has `source.mkv` and `take.json`, and that `source.mkv` plays outside Floe without a pointer. Export, play the MP4 and check where the pointer is drawn. If only the MP4 looks wrong, export again with Smooth cursor and Click to zoom off. The second export must leave the first export and the source unchanged.
3. Repeat with a very short recording and with the studio at its minimum window size. Export a take from an older version, including one with a dither background, and check that its files don't change.

## Project folders

1. At minimum window size, check that the project title ends in `.floe`, the folder and trash buttons are visible, and the preview extends to the left of the window. Ctrl+Alt+B should still fold the inspector.
2. Close Floe. Copy a test project elsewhere, give it a long name ending in `.floe` and open it with Ctrl+O. The extension stays visible. Check playback, edit a zoom, reopen the copy and export it. The original project stays unchanged. Cancelling Open or selecting an unrelated directory must leave the current scene intact.
3. On the copy, cancel the trash confirmation, then confirm it. Check that the start screen returns and the entire folder, including exports, appears in `Floe Trash` next to its old location. Move it back, reopen it, and check that the edit and export survived. Repeat with an old `Take-…` folder. Delete and Backspace on a selected zoom must never remove the recording.

## 1080p, 60 fps

At 1920 × 1080, 60 fps, High quality, microphone off, record 60 s of scrolling and window movement three times in each mode:

- **Auto** with Use GDI capture off
- **CPU**
- **CPU** with Use GDI capture on

To pass, the last line of `capture.log` must show `frames / media_s >= 57.0` (at least 3420 frames in 60 s), and the frame rate the studio reports must agree. Report the logged `capture`, `encoder`, `speed`, `dup_frames` and `drop_frames` values, not the requested settings.

The output frame rate counts encoded frames, not distinct screen updates. Check the cadence with `scripts/inspect-take.py`.

## Monitors

With two monitors (one to the left of or above the primary, mixed DPI if possible), select the secondary monitor and reopen Settings. Desktop Duplication and GDI must both record only that display. Clicks in its four corners appear in the export; clicks on the other display don't. Disconnecting the selected monitor must give an error, never a recording of another display.

## Fallback

With a throwaway `FLOE_CONFIG_DIR`, run Auto once and close Floe. In that folder's `capture-capabilities-v1.json`, set `encoder` to one the machine can't open (for example `"Nvenc"` on an AMD-only PC) and `auto_probed` to `true`. Restart in Auto with GDI off.

`capture.log` must show the failed command, its exit reason and exactly one retry with `gdigrab` and `libx264` on the same display and microphone. `source.mkv` plays, and the file from the first attempt is kept as `source-attempt-1.mkv`. Delete the test folder afterwards.

## Microphone

Repeat Auto and CPU with GDI with the microphone on: the DirectShow input opens and both tracks play. With the microphone off, there is no audio stream.

Then record at least 10 minutes with an audible and visible cue near both ends, and run:

```powershell
py -3 scripts\inspect-take.py <take> --av-sync --ffprobe <path to ffprobe.exe>
```

It reports container start and end offsets, not perceived sync. Compare the cues in the source and the export to tell a fixed delay from drift.

## Report

Share `capture.log` from the take, `decode.log` and `render.log` from its export, the hardware details above, and which stage lagged. Remove user and device names from the logs. No video, screenshot or `take.json` is needed.

## CI and the bundled FFmpeg

The hosted `windows-2025` runner has 4 vCPUs and no GPU, so CI runs the 10 s capture test with `FLOE_CI_MIN_FPS=0`. It checks size, duration and frame accounting, not speed. The 57 fps gate applies only on real hardware or a self-hosted runner.

`scripts/ffmpeg.sh` pins Gyan's FFmpeg 9.1 essentials build by SHA-256. An encoder listed in that build may still fail to open on a given driver. Change the pinned archive only after checking the needed encoders and filters on real hardware, and update the checksum, cache key and licence checks with it. Don't change the Linux or macOS build for a Windows feature.
