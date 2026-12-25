# Studio design

How the studio looks and behaves. Tokens live in `crates/floe-ui/src/design.rs`, and the shared pieces built from them (text roles, list rows, setting rows, shortcut tooltips) live in `crates/floe-ui/src/ui.rs`.

## Principles

- The studio does three things: start and stop a recording, show a take, and export it without changing the original.
- The recording is the content. New takes have no background, padding or watermark, and the Floe mark never appears in an export.
- Only show real frames. Before a take is decoded, the frame area pulses quietly instead of showing a sample image.
- A shortcut shown in the app works in the current window. A feature the platform can't support is disabled with its reason, not shown as a working toggle.
- Slow work stays off the UI thread. Opening a take, decoding frames and planning zooms run in the background. Recording does not generate thumbnails, decode takes, draw the pointer or compute the camera path. The elapsed time updates only as often as its displayed digits change.

## Layout

- One window, one project. The frame with its transport row starts at the left edge of the workspace. The rail and inspector sit to its right. The timeline spans the full window below them. There is no permanent library panel or background thumbnail pass.
- The 48 px top bar starts with Open project folder, a trash button when a project is open, then the real project name. The stem truncates first; the muted `.floe` extension stays visible. Older folders keep their actual name. The title reveals the source or the last export from this session in its folder. The right end holds Undo, Redo, Settings, Record and Export.
- Open chooses a single project folder. Until it succeeds the editor keeps the previous scene. Settings chooses where **new** recordings go, without changing the open project. The trash button asks before moving the entire folder, including exports, to [Floe Trash](PROJECTS.md#remove-and-restore). It never shares a shortcut with deleting a zoom.
- The window minimum is 1000 × 600 px. At minimum width the frame column has 664 px, the rail 32 px and the inspector 272 px, with four 8 px gaps. Ctrl+Alt+B folds the inspector and the frame gets its width.
- The rail is a slim, transparent column on the window's ground, to the left of the inspector panel. At its top each page of the inspector, Look, Cursor and Zoom, is an unboxed icon tab; the open page draws its icon in the accent with no dot or line beside it. A tab opens its page and unfolds the inspector; the open page's tab folds it (and shows Ctrl+Alt+B in its tooltip). The rail never folds. Up and Down move between the tabs, Home and End go to the first and last. Where the pointer is not recorded, Cursor is disabled and its tooltip says why; Zoom stays available for manual zooms. The bottom of the rail is kept for tools that act on the whole take.
- The inspector pins the current page title in a 48 px header over a hairline divider, with scrollable content below. The inspector separates sections with hairlines, and each page scrolls cleanly when a short window holds extra controls such as the manual zoom target pad.
- The transport row under the frame has three groups: the playhead timestamp (with kept duration in compact units like `12s` when edited) and take facts on the left, Go to start, Play and Go to end centred, and Reset (when edited), the unboxed Scissors cut tool (C, accented like a rail tab when active) and the horizontal timeline zoom slider (`1×`–`8×`) on the right. The middle stays centred; new tools for the frame join one of the groups.
- The timeline sits under a hairline and shows a ruler, a multi-segment clip lane and a zoom lane in matching recessed track wells, with a rounded-cap playhead needle through all three. Zooming the timeline (`1×`–`8×` via the transport slider or cursor-anchored Ctrl+Scroll) scales the tracks horizontally and reveals a draggable 6 px horizontal scrollbar underneath; users can also pan with the mouse wheel, trackpad swipe, or middle-mouse drag, and playback/stepping automatically follows the playhead. Dragging or clicking start and end in Cut mode removes any fragment non-destructively; neighbouring clip edges adjust the cut and clicking a cut gap restores it. Clip lengths and other durations use compact human units (`4s`, `1m 45s`) so they read apart from fixed-width playback timestamps (`0:06.95`). Zoom blocks can be selected to edit their depth and focus (Auto or Manual aim point) in the Zoom inspector, dragged horizontally to move, resized from either edge, removed with Backspace or Delete, and inserted via a single hover `+` ghost that appears only over open spots inside kept clip segments.
- Export opens a dialog with a live preview card (take thumbnail, filename, exact resolution, frame rate, duration and estimated size), MP4 Video and Animated GIF format cards, and output controls that only offer sizes fitting the recording without upscaling.
- Events are reported in a toast over the bottom of the frame: a saved take with its measured frame rate, export progress, a finished export, an error.
- When the window cannot open, a system dialog says why, and Floe closes.
- Nothing shifts when state changes. Record and Export have fixed widths, so Stop, Cancel and Saving… don't push their neighbours.
- While recording, nothing of the take open before stays on screen. The frame area says which key ends the recording and what it holds: size, frame rate and microphone. The transport row and the timeline keep their height, the lanes empty. The recording mark and elapsed time replace the project controls. The newly saved project opens automatically. Cancelling restores the previous frame.

## Motion

- Motion is short and only shows that something changed. The still fades in over 150 ms, and the frame area pulses slowly while a still is read.
- The inspector folds and unfolds smoothly over 180 ms, switching inspector pages crossfades directionally over 160 ms, and switch thumbs glide on critically damped springs. All respect Reduce Motion.
- Nothing animates while recording.

## Colour

- Surfaces are neutral near-black and step up in lightness: Canvas behind the frame, Surface for the panels, then Hover, Raised (secondary buttons) and RaisedHover. Menus, tooltips and toasts use Overlay.
- Regions are separated by space and a single hairline. Toasts are the only element with a shadow.
- Text has two levels: Text and TextMuted.
- Teal is the only accent: the primary button, keyboard focus, sliders and switches that are on, and zoom blocks on the timeline.
- The clip on the timeline is the one warm colour, so the kept span reads apart from the zooms under it.
- Red means recording and nothing else: Record is tinted dark red with a red mark, Stop is solid red while a recording runs, and the elapsed time has a red mark. Errors (muted red) and warnings (amber) appear only as text, in toasts, in the frame area for a missing requirement, or, for a folder error, in Settings.
- GPUI Kit components get the palette through `install_theme`, which maps every Kit colour to a token. A unit test checks every text and background pair the studio draws: 4.5:1 for text, 3:1 for the focus edge, the recording mark, Stop and timeline blocks. Disabled controls are exempt.

## Controls

- There is one filled accent button on screen: Export. Where recording is unavailable, Record stays in place, disabled. With no take open, the frame area explains why and what to do; with a take open, the reason sits next to Record.
- Record is tinted dark red with a red mark, so it reads as the button that records without competing with Export. It becomes a solid red Stop in the same place while recording.
- The trash icon uses the same neutral treatment as Open. Its confirmation names the project; the confirmation button must be activated explicitly. The success toast can reveal the moved project.

## Type and spacing

- The platform UI font (Segoe UI Variable or Segoe UI on Windows, the system font on macOS, Inter on Linux when installed) at 13 px. Notes use 12 px. Medium weight is used only for setting names. Line height is 1.4× the size.
- The elapsed time, timecodes and the projects folder path use a monospace font.
- Spacing steps are 2, 4, 8, 12 and 16 px. Controls and rows have a 6 px radius, the frame, toasts and dialogs 10 px, panels 12 px.

## Text

- Say each thing once. The app doesn't describe state the window already shows.
- Error messages say what happened and what did not change, then what to do next.
- Controls with a shortcut have a tooltip that shows it.

## Keyboard

- Ctrl+O (Cmd+O on macOS) opens a project folder. Escape cancels the trash confirmation.
- R starts and stops recording where capture is supported. E exports, and Escape cancels a running export, exits Cut mode, or clears a selected zoom. Ctrl+, (Cmd+, on macOS) opens Settings.
- Space plays and pauses. Left and Right move one frame, one second with Shift. Home and End go to the start and the end. I and O trim the start and the end at the playhead. C toggles the Scissors cut tool, Z adds a zoom at the playhead, and Backspace or Delete removes the selected zoom.
- Ctrl+Z undoes and Shift+Ctrl+Z or Ctrl+Y redoes a change to the look, zooms or trim. Ctrl+Alt+B folds the inspector. On macOS use Cmd in place of Ctrl.
