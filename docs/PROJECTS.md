# Floe projects

**A `.floe` project is a folder you can move as one unit.** It contains a recording and the instructions for editing it. An exported MP4 or GIF is a finished copy for viewers. It is not the project.

## Open, move or share a project

- **New recordings** go in **Settings → Folder for new projects**, normally `Videos/Floe`. `FLOE_LIBRARY` overrides that choice. Changing the destination does not move or close the project on screen.
- **Open** with **Open project** on the [start screen](assets/start.png), the folder button in the editor or Ctrl+O (Cmd+O on macOS). Select the individual `.floe` folder, not its parent or `source.mkv`. Older `Take-…` folders open the same way. The title shows the actual name, including the extension when present. Click it to reveal the source or the latest export from this session.
- **Move or rename** a project after closing it. Keep the files together. You can add `.floe` to an older take's name yourself, but you do not have to. Opening it does not convert it.
- **Share a video** by sending the export. **Share an editable project** by zipping the entire folder after closing Floe. Unzip before opening. The project includes the uncut source, any microphone audio, pointer data, logs and previous exports. A cut in the timeline does not redact those files.

## On disk

The library is just the parent folder. Each project has its own root. No central catalogue, original absolute path or project ID is needed to open a copy.

```text
Videos/Floe/
├── Floe 2026-12-25 21.24.00.floe/
│   ├── source.mkv          original screen and optional microphone audio
│   ├── take.json           version, scene, pointer track, duration and frame rate
│   ├── capture.log         capture diagnostics
│   └── renders/            optional; one Take-… job folder per export
├── Walkthrough.floe/       a renamed project
└── Take-1764500000000-002/ an older project, still readable in place
```

- **Create.** Reserve `Floe YYYY-MM-DD HH.MM.SS.floe` in local time. Dots work on Windows. If a name is taken, try ` (2)`, ` (3)` and so on before the extension. Only a successful directory creation claims the name. A project itself is not a destination for new recordings.
- **Publish.** Capture writes the source directly. On stop, Floe finalizes the media and atomically publishes `take.json` last. A folder left over from interrupted capture is not a finished project just because it ends in `.floe`.
- **Open.** Require a directory with regular `source.mkv` and `take.json` files and readable version-1 metadata. Probe and decode the selected source separately. At startup, try direct children of the configured folder in descending order of the source file's modification time. An edit changes the document, not that timestamp. Skip folders with missing files or unreadable metadata rather than hiding an older project. This check does not verify that the video decodes. Copying a source can change its timestamp; use Open to select a specific project.
- **Edit.** `take.json` is still the only document. `save_scene` replaces its `scene` field through a temporary file and rename. It preserves the other top-level fields, including unknown ones. There is no second manifest to keep in sync. The source never changes. An export adds a job under `renders/`, not a nested `.floe` project. See [Architecture](ARCHITECTURE.md) for capture retries and export publication.

The implementation is split between [project discovery and moves](../crates/floe-capture/src/project.rs), [the take document](../crates/floe-capture/src/take.rs) and [studio selection](../crates/floe-ui/src/project.rs).

## Remove and restore

The trash button asks before moving the **whole project**, including its exports. Cancel or Escape leaves it in place. The button is unavailable during another operation, an unfinished edit or an outstanding or failed save for that project. A renamed legacy folder without `.floe` can be opened, but only `.floe` and original `Take-<millis>-<nnn>` names are eligible for removal.

Floe checks the recording again and moves its directory in a single rename to `Floe Trash/<local timestamp>-<nnn>/<original name>` beside the project. Each move gets its own slot. A locked file or failed rename does not start a file-by-file deletion. Only a successful move returns you to the start screen. The toast's folder button reveals the moved project.

**Floe Trash is not the system trash.** It is not emptied automatically and does not free space. To restore, move the project folder back out of its slot, choose a different name if necessary, and open it. To free space, permanently remove the unwanted project from Floe Trash in the file manager.

## Why a folder with an extension?

Floe already kept the right things together in one folder per take. The missing part was a name people could recognize and a way to open that folder as a document. A single flat directory for all recordings would need a separate rule to match each video with its edits, logs and exports. An archive as the working format would add extraction or archive updates to a workflow where FFmpeg can already seek in the source and the editor only needs to save JSON.

The extension identifies the unit to copy, open or remove. It is not compression, encryption or a file association. File managers can still show a normal folder. On macOS, showing a directory as a single document in Finder requires [registering a document package](https://developer.apple.com/library/archive/documentation/CoreFoundation/Conceptual/CFBundles/DocumentPackages/DocumentPackages.html). Floe uses the folder picker and does not rely on OS registration.

### What other editors do

- **Cap Studio.** A [local `.cap` project](https://cap.so/docs/recording/studio-mode) stays editable after export. In Cap's desktop source at `b5cf6ad`, the Mac app [declares a document package](https://github.com/CapSoftware/Cap/blob/b5cf6ad77f2dec457d58ae3ac6893f65496e6164/apps/desktop-gpui/Info.plist). [Recording metadata](https://github.com/CapSoftware/Cap/blob/b5cf6ad77f2dec457d58ae3ac6893f65496e6164/crates/project/src/meta.rs) resolves paths from the opened project. The [path tests](https://github.com/CapSoftware/Cap/blob/b5cf6ad77f2dec457d58ae3ac6893f65496e6164/crates/project/tests/metadata_paths.rs) show single and multi-segment layouts with separate media and input tracks. Edits go to [an independently replaced `project-config.json`](https://github.com/CapSoftware/Cap/blob/b5cf6ad77f2dec457d58ae3ac6893f65496e6164/crates/project/src/configuration.rs). Cap's [deletion code](https://github.com/CapSoftware/Cap/blob/b5cf6ad77f2dec457d58ae3ac6893f65496e6164/apps/desktop-gpui/src/library.rs) explains why moving a directory first matters on Windows: removing files in place can stop halfway. Floe keeps the moved directory recoverable.
- **Screen Studio.** The app separates the [default save folder, Save As and recent projects](https://screen.studio/guide/saving-your-project) from the editor. Its [sharing guide](https://screen.studio/guide/sharing-your-project) recommends zipping `.screenstudio` because other software may upload the contents as separate files. Users can [extract the original tracks](https://screen.studio/guide/extracting-raw-recording-files) independently. A [third-party description of 3.7.x packages](https://github.com/vignesh-sabhahit/screenstudio-export/blob/main/docs/format.md) reports `project.json` for edits and `recording/` for fragmented media, cursor assets and timed events. That layout is an observation, not a public compatibility contract.

### If the format grows

Version 1 keeps a single recording and scene. Its tradeoff is that saving a small edit also serializes the pointer data in `take.json`. If large tracks or multiple clips make this expensive, a future version could separate immutable recording data from a small, atomically replaced scene and use project-relative paths for additional tracks. That would need explicit version handling and tests against unmodified older projects. None of those changes are required to use `.floe` today.
