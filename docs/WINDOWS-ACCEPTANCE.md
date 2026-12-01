# Windows 11 acceptance

Run this on a real Windows 11 machine before tagging a release. A Linux build, an X11 capture or the hosted CI runner says nothing about recording performance on Windows.

## Setup

- Extract the candidate's portable zip (it includes FFmpeg). Close other recording software.
- Give each run its own empty takes folder with `$env:FLOE_LIBRARY` and, for anything that edits settings or caches, a throwaway `$env:FLOE_CONFIG_DIR`. Start `floe.exe` from that shell.
- Note the display size, refresh rate, scaling, monitor layout, CPU, GPU and power plan in the report.

## Recording

1. Record 10 s of scrolling, 10 s of dragging a window, then clicks at the centre and near all four edges. Stop. Say whether any lag was in the **desktop while recording**, in **`source.mkv`**, or **only in the exported MP4**; these are different problems.
2. The take folder has `source.mkv` and `take.json`. `source.mkv` plays outside Floe and has no pointer (Windows records it separately). Export, play the MP4, check pointer placement. If only the MP4 looks wrong, export again with Smooth cursor and Click to zoom off. A second export leaves the first export and the source untouched.
3. Repeat with a very short start/stop and with the studio at its minimum window size. Export a take from an older version, including one with a dither background; its files must not change.

## 1080p / 60 fps gate

At 1920 × 1080, 60 fps, High, microphone off, record 60 s of scrolling and window movement, three times per mode:

- **Auto** with Use GDI capture off, then **CPU**, then **CPU + Use GDI capture**.
- Pass: the last line of `capture.log` has `frames / media_s >= 57.0` (at least 3420 frames in 60 s) and the studio's FPS message agrees. Record the logged `capture`, `encoder`, `speed`, `dup_frames` and `drop_frames`, not the requested settings.
- Output fps counts encoded frames, not distinct screen updates. Check cadence with `scripts/inspect-take.py`.

## Monitors

With two monitors (one left of or above the primary, mixed DPI if possible), select the secondary and reopen Settings. DDA and GDI must both record only that display. Clicks in its four corners export; clicks on the other display do not. Disconnecting the selected monitor must give an error, never a recording of another display.

## Fallback

With a throwaway `FLOE_CONFIG_DIR`: run Auto once, close Floe, and in that folder's `capture-capabilities-v1.json` set `encoder` to one the machine cannot open (for example `"Nvenc"` on an AMD-only PC) and `auto_probed` to `true`. Restart in Auto with GDI off. `capture.log` must show the failed command, its exit reason and exactly one retry with `gdigrab`/`libx264` on the same display and microphone. `source.mkv` plays; a file from the first attempt is kept separately. Delete the test folder afterwards.

## Microphone

Repeat Auto and CPU + GDI with the microphone on: the DirectShow input opens and both tracks play; with it off there is no audio stream. Then record at least 10 minutes with an audible, visible cue near both ends and run `py -3 scripts\inspect-take.py <take> --av-sync --ffprobe <ffprobe.exe>`. It reports container start and end offsets, not perceived sync, so compare the cues in the source and export to tell fixed latency from drift.

## Reporting

Share `capture.log` from the take and `decode.log` and `render.log` from its export, the hardware details above, and which stage lagged. Remove user and device names from the logs. No video, screenshot or `take.json` is needed.

## CI and the bundled FFmpeg

The hosted `windows-2025` runner has 4 vCPUs and no GPU, so CI runs the 10 s capture test with `FLOE_CI_MIN_FPS=0`: it checks size, duration and frame accounting, not speed. The 57 fps gate applies on real hardware or a self-hosted runner.

`scripts/ffmpeg.sh` pins Gyan's FFmpeg 9.1 essentials build by SHA-256. A feature listed for that build is not proof that an encoder opens on a given driver. Change the pinned archive only after checking the needed encoders and filters on real hardware, and update the checksum, cache key and licence checks with it. Never change the Linux or macOS build for a Windows feature.
