# Studio design

How the studio looks and behaves. Tokens live in `crates/floe-ui/src/design.rs`, and the shared pieces built from them (text roles, list rows, setting rows, shortcut tooltips) live in `crates/floe-ui/src/ui.rs`.

## Principles

- The studio does three things: start and stop a recording, show a take, and export it without changing the original.
- The recording is the content. New takes have no background, padding or watermark, and the Floe mark never appears in an export.
- Only show real frames. Before a take is decoded, the stage stays empty instead of showing a sample image. Labels distinguish a preview still, the raw source and a finished export.
- A shortcut shown in the app works in the current window. A feature the platform can't support is disabled with its reason, not shown as a working toggle.
- Slow work stays off the UI thread. Recording does not generate thumbnails, decode takes, draw the pointer or compute the camera path. The elapsed time updates only as often as its displayed digits change.

## Layout

- One window with no cards: a top bar, the takes list, the frame with one row of actions under it, and a status line.
- From 820 px wide, the takes list is a sidebar next to the frame and only the list scrolls. In narrower windows the frame, its actions and the takes stack in one scrolling column, with the frame at 16:9.
- Nothing shifts when state changes. Record has one fixed width for Record, Cancel, Stop and Saving…. The three take actions share one fixed width, so Show MP4, Reading…, Clear frame and Exporting… don't push their neighbours. The status line keeps its height when empty and wraps long messages. List rows reserve the edge that keyboard focus colours.
- Floe adds no animations of its own. State changes are drawn immediately.

## Colour

- Surfaces are neutral near-black and step up in lightness: Canvas behind the frame, Surface for the window, then Hover, Raised (the selected take, secondary buttons) and RaisedHover. Menus and tooltips use Overlay.
- Regions are separated by a single hairline, never by shadows.
- Text has two levels: Text and TextMuted.
- Teal is the only accent: the primary button, keyboard focus and switches that are on.
- Red marks a live recording and nothing else. Errors (muted red) and warnings (amber) appear only as text, in the status line or, for a folder error, in Settings.
- GPUI Kit components get the palette through `install_theme`, which maps every Kit colour to a token. A unit test checks every text and background pair the studio draws: 4.5:1 for text, 3:1 for the focus edge and the recording mark. Disabled controls are exempt.

## Controls

- There is one filled accent button on screen: Record, which becomes Stop in the same place.
- Export is a secondary button. Where recording is unavailable, Export becomes the primary action and Record stays in place, disabled, with the reason next to it.
- A selected take is shown by its fill alone, without a check mark or icon. There are no decorative icons.

## Type and spacing

- The platform UI font (Segoe UI on Windows, the system font on macOS, Inter on Linux when installed) at 13 px. Notes and the status line use 12 px. Medium weight is used only for setting names. Line height is 1.4× the size.
- The elapsed time and the takes folder path use a monospace font.
- Spacing steps are 2, 4, 8, 12 and 16 px. Controls and rows have a 6 px radius, the frame and dialogs 10 px.

## Text

- Say each thing once. Regions have no headings that repeat what the layout already shows, and the app doesn't describe state the window already shows.
- The status line reports events: a saved take with its measured frame rate, a finished export, an error. Error messages say what happened and what to do next.
- Controls with a shortcut have a tooltip that shows it.

## Keyboard

- R starts and stops recording where capture is supported. P previews or clears a frame. E exports. Ctrl+, (Cmd+, on macOS) opens Settings.
- The takes list is a single tab stop. Up, Down, Home and End move the selection.
