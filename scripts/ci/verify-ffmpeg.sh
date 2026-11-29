#!/usr/bin/env bash
# Verify that ffmpeg and ffprobe on PATH can do what Floe asks of them:
#   * libx264 encoder present (capture: crates/floe-capture/src/lib.rs, export: export.rs)
#   * native AAC encoder present (microphone track in captures and exports)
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
  "$tool" -version | sed -n '1p'
done

encoders="$(ffmpeg -hide_banner -encoders 2>/dev/null)"  # not piped to grep -q: SIGPIPE + pipefail
if ! grep -Eq '^ V[.A-Z]+ +libx264 ' <<<"$encoders"; then
  echo "::error::this ffmpeg build has no libx264 encoder" >&2
  exit 1
fi
if ! grep -Eq '^ A[.A-Z]+ +aac ' <<<"$encoders"; then
  echo "::error::this ffmpeg build has no aac encoder" >&2
  exit 1
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# The color source can negotiate yuv420p and round 321x181 down before pad
# on FFmpeg 6. Use RGB testsrc and keep the pad input RGB; convert only after
# padding. Check the fixture as well as the encoded output to catch regressions.
fixture='testsrc=size=321x181:rate=30:duration=1,format=rgb24'
input_size="$(ffprobe -v error -f lavfi -i "$fixture" -select_streams v:0 \
  -show_entries stream=width,height -of csv=p=0:s=x | tr -d '\r')"
if [[ "$input_size" != 321x181 ]]; then
  echo "::error::odd-size fixture is $input_size (expected: 321x181)" >&2
  exit 1
fi
ffmpeg -hide_banner -loglevel error -n \
  -f lavfi -i "$fixture" \
  -an -vf 'format=rgb24,pad=ceil(iw/2)*2:ceil(ih/2)*2,format=yuv420p' \
  -c:v libx264 -preset ultrafast -crf 17 -pix_fmt yuv420p -threads 4 \
  "$work/source.mkv"

# Same invocation Floe uses (JSON with width/height/duration) must succeed and be parseable.
ffprobe -v error -show_entries 'stream=codec_type,width,height,duration:stream_tags=DURATION:format=duration' \
  -of json "$work/source.mkv" | tee "$work/probe.json"

fields="$(ffprobe -v error -select_streams v:0 -show_entries stream=codec_name,pix_fmt,width,height \
  -of default=noprint_wrappers=1 "$work/source.mkv" | tr -d '\r' | sort | tr '\n' ' ')"
expected='codec_name=h264 height=182 pix_fmt=yuv420p width=322 '
if [[ "$fields" != "$expected" ]]; then
  echo "::error::unexpected ffprobe stream fields: $fields (expected: $expected)" >&2
  exit 1
fi

ffmpeg -v error -nostdin -i "$work/source.mkv" -an -vf 'setpts=PTS-STARTPTS,fps=30,scale=322:182' \
    -pix_fmt rgba -threads 2 -f rawvideo pipe:1 \
  | ffmpeg -v error -n -f rawvideo -pix_fmt rgba -video_size 322x182 -framerate 30 -i pipe:0 \
    -an -c:v libx264 -threads 4 -preset veryfast -crf 18 -pix_fmt yuv420p -movflags +faststart \
    "$work/render.mp4"

# The final MP4 must contain all 30 frames, not just a nonempty container.
frames="$(ffprobe -v error -select_streams v:0 -count_frames -show_entries stream=nb_read_frames \
  -of default=nw=1:nk=1 "$work/render.mp4" | tr -d '\r')"
if [[ "$frames" != 30 ]]; then
  echo "::error::export produced $frames frames (expected: 30)" >&2
  exit 1
fi
# A microphone take: the export re-encodes its audio track next to the rendered video.
ffmpeg -hide_banner -loglevel error -n -f lavfi -i 'testsrc=size=160x90:rate=30:duration=1' \
  -f lavfi -i 'sine=frequency=440:duration=1' -c:v libx264 -preset ultrafast -c:a aac -b:a 160k \
  "$work/voice.mkv"
ffmpeg -v error -n -f lavfi -i 'testsrc=size=160x90:rate=30:duration=1' -i "$work/voice.mkv" \
  -map 0:v:0 -map 1:a:0 -c:a aac -b:a 160k -c:v libx264 -preset veryfast -movflags +faststart \
  "$work/voice.mp4"
types="$(ffprobe -v error -show_entries stream=codec_type -of csv=p=0 "$work/voice.mp4" | tr -d '\r' | sort | tr '\n' ' ')"
if [[ "$types" != 'audio video ' ]]; then
  echo "::error::audio export produced streams: $types (expected: audio video)" >&2
  exit 1
fi
echo "ffmpeg/ffprobe/libx264/aac OK"
