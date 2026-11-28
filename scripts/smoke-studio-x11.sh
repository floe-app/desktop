#!/usr/bin/env bash
# End-to-end GUI check on a PRIVATE virtual desktop. Never records the caller's desktop.
# Usage: scripts/smoke-studio-x11.sh /absolute/path/to/floe /new/output/directory
# Requires Xvfb, xauth, xdotool, ImageMagick (import and convert), FFmpeg/ffprobe, Python and a GPUI-capable GPU/driver.
set -euo pipefail
if [[ ${1:-} != --isolated ]]; then
  [[ $# == 2 ]] || { echo 'Usage: smoke-studio-x11.sh <floe executable> <new output dir>' >&2; exit 2; }
  app=$(realpath "$1"); [[ -x $app ]]
  mkdir "$2"; out=$(realpath "$2")
  # Xvfb chooses a free server number; unsetting Wayland prevents GPUI opening the host compositor.
  exec env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET XDG_SESSION_TYPE=x11 xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' "$0" --isolated "$app" "$out"
fi
app=$2; out=$3
export FLOE_LIBRARY="$out/library" XDG_RUNTIME_DIR="$out/runtime"
mkdir -m 700 "$XDG_RUNTIME_DIR"
"$app" >"$out/studio.log" 2>&1 & app_pid=$!
trap 'kill "$app_pid" 2>/dev/null || true; wait "$app_pid" 2>/dev/null || true' EXIT
id=''; for ((i=0; i<150; i++)); do
  id=$(xdotool search --onlyvisible --name '^Floe \| Capture studio$' 2>/dev/null | head -1 || true)
  [[ -z $id ]] || break; kill -0 "$app_pid"; sleep .1
done
[[ -n $id ]] || { echo 'Studio window did not open' >&2; exit 1; }
xdotool windowfocus --sync "$id"
# A mapped window can still be a blank framebuffer while the GPU pipeline warms up.
painted=0
for ((i=0; i<80; i++)); do
  import -window "$id" "$out/studio.png"
  colors=$(convert "$out/studio.png" -sample 64x64 -format '%k' info:)
  if ((colors > 16)); then painted=1; break; fi
  kill -0 "$app_pid"; sleep .1
done
((painted)) || { echo 'Studio never painted its first frame' >&2; exit 1; }
# Compare only the monitor, not a live timer, footer message or PNG metadata.
stage_pixels() { convert "$1" -crop 400x100+50+245 +repage -depth 8 "RGB:$2"; }
wait_stage() {
  local mode=$1 baseline=$2 dest=$3
  for ((i=0; i<80; i++)); do
    kill -0 "$app_pid"
    import -window "$id" "$dest.png"; stage_pixels "$dest.png" "$dest.rgb"
    if cmp -s "$baseline" "$dest.rgb"; then
      if [[ $mode == same ]]; then return 0; fi
    elif [[ $mode == different ]]; then return 0; fi
    sleep .1
  done
  echo "Stage did not become $mode: $dest" >&2; return 1
}
stage_pixels "$out/studio.png" "$out/studio.rgb"
xdotool key Right; wait_stage different "$out/studio.rgb" "$out/alternate"
xdotool key Left; wait_stage same "$out/studio.rgb" "$out/reset"
xdotool key r; sleep 3; xdotool key r
wait_for() {
  local name=$1
  for ((i=0; i<300; i++)); do
    if compgen -G "$FLOE_LIBRARY/$name" >/dev/null; then return 0; fi
    kill -0 "$app_pid" || return 1; sleep .1
  done
  echo "Timed out waiting for $name" >&2; return 1
}
wait_for 'Take-*/take.json'; sleep .4
xdotool key e; wait_for 'Take-*/renders/Take-*/Floe.mp4'; sleep .4
mp4=("$FLOE_LIBRARY"/Take-*/renders/Take-*/Floe.mp4)
ffprobe -v error -show_entries stream=codec_name,codec_type,width,height,r_frame_rate,nb_frames -of json "${mp4[0]}" >"$out/probe.json"
python3 - "$out/probe.json" <<'PY'
import json, sys
streams = json.load(open(sys.argv[1]))['streams']
assert len(streams) == 1
video = streams[0]
assert (video['codec_name'], video['r_frame_rate']) == ('h264', '30/1')
assert int(video['nb_frames']) > 1 and 0 < video['width'] <= 1280 and 0 < video['height'] <= 720
print('Export:', video)
PY
import -window "$id" "$out/before.png"; stage_pixels "$out/before.png" "$out/before.rgb"
xdotool key p; wait_stage different "$out/before.rgb" "$out/preview"
xdotool key p; wait_stage same "$out/before.rgb" "$out/after"
rm "$out/"*.rgb
echo "Scene switching, capture, styled export and preview/reset passed. Inspect files in $out."
