# The Floe studio

The desktop is the content. Floe should not impose a frame on it. In 0.2.0 there's no collection of tiles to browse before recording and no patterned surface behind the controls. The product keeps its name and uses the Floe mark; the mark is part of the app, never a watermark in the exported MP4.

The studio has three jobs: start or stop a capture; inspect a recording; export without touching the original. Record and Stop belong in the same place. The idle state is deliberately not a fabricated desktop or sample frame. A still should have a source: show it only after decoding a saved take. Wording and controls must distinguish a still, a raw source, and a finished export. A keyboard shortcut advertised in the app must do something in the current window, and an inaccessible platform feature must not look like a working toggle.

Keep off-screen work off the UI thread. Capturing does not require generating scene thumbnails, decoding the latest take, compositing a cursor, or computing the camera path. Capture time should update only as precisely as the digits we display. During export the caller streams decoded frames; the source and take metadata remain read-only. Version-1 metadata, including older dither settings, stays readable; backward compatibility is not a reason to expose the old picker.
