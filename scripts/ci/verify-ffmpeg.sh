#!/usr/bin/env bash
# Verify that ffmpeg and ffprobe on PATH can do what Floe asks of them:
#   * libx264 encoder present (capture: crates/floe-capture/src/lib.rs, export: export.rs)
#   * capture-style libx264 encode to Matroska
#   * ffprobe JSON probe with the exact entries Floe parses
#   * export-style pipeline: decode to raw RGBA -> libx264 mp4 (+faststart)
set -euo pipefail

for tool in ffmpeg ffprobe; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "::error::$tool not found on PATH" >&2
    exit 1
  fi
  echo "$tool: $(command -v "$tool")"
  "$tool" -version | head -n 1
done

encoders="$(ffmpeg -hide_banner -encoders 2>/dev/null)"  # not piped to grep -q: SIGPIPE + pipefail
if ! grep -Eq '^ V[.A-Z]+ +libx264 ' <<<"$encoders"; then
  echo "::error::this ffmpeg build has no libx264 encoder" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Odd dimensions on purpose: Floe pads to even sizes before libx264.
ffmpeg -hide_banner -loglevel error -n \
  -f lavfi -i 'color=c=0x336699:size=321x181:rate=30:duration=1' \
  -an -vf 'pad=ceil(iw/2)*2:ceil(ih/2)*2' \
  -c:v libx264 -preset ultrafast -crf 17 -pix_fmt yuv420p -threads 4 \
  "$work/source.mkv"

# Same invocation Floe uses (JSON with width/height/duration) must succeed and be parseable.
ffprobe -v error -select_streams v:0 -show_entries 'stream=width,height:format=duration' -of json "$work/source.mkv" | tee "$work/probe.json"

fields="$(ffprobe -v error -select_streams v:0 -show_entries stream=codec_name,pix_fmt,width,height \
  -of default=noprint_wrappers=1 "$work/source.mkv" | tr -d '\r' | sort | tr '\n' ' ')"
expected='codec_name=h264 height=182 pix_fmt=yuv420p width=322 '
if [[ "$fields" != "$expected" ]]; then
  echo "::error::unexpected ffprobe stream fields: $fields (expected: $expected)" >&2
  exit 1
fi

ffmpeg -v error -nostdin -i "$work/source.mkv" -an -vf 'fps=30,scale=322:182' \
    -pix_fmt rgba -threads 2 -f rawvideo pipe:1 \
  | ffmpeg -v error -n -f rawvideo -pix_fmt rgba -video_size 322x182 -framerate 30 -i pipe:0 \
    -an -c:v libx264 -threads 4 -preset veryfast -crf 18 -pix_fmt yuv420p -movflags +faststart \
    "$work/render.mp4"

test -s "$work/render.mp4"
echo "ffmpeg/ffprobe/libx264 OK"
