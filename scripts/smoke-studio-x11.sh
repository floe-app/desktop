#!/usr/bin/env bash
# PRIVATE X11 smoke test. Usage: smoke-studio-x11.sh <floe> <new-output-directory>
# Requires Xvfb/xauth, xdotool, ImageMagick, FFmpeg/ffprobe, Python 3 and a GPUI-capable driver.
set -euo pipefail
if [[ ${1:-} != --isolated ]]; then
  [[ $# == 2 ]] || { echo 'Usage: smoke-studio-x11.sh <floe executable> <new output dir>' >&2; exit 2; }
  app=$(realpath "$1"); [[ -x $app ]]
  mkdir "$2"; out=$(realpath "$2")
  exec env -u DISPLAY -u WAYLAND_DISPLAY -u WAYLAND_SOCKET XDG_SESSION_TYPE=x11 FLOE_SMOKE_PRIVATE="$out" xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' "$0" --isolated "$app" "$out"
fi
app=$2; out=$3
[[ ${FLOE_SMOKE_PRIVATE:-} == "$out" ]] || { echo 'Run the public two-argument form to create a private Xvfb.' >&2; exit 2; }
export FLOE_LIBRARY="$out/library" XDG_RUNTIME_DIR="$out/runtime"
mkdir -m 700 "$XDG_RUNTIME_DIR"
"$app" >"$out/studio.log" 2>&1 & app_pid=$!
trap 'kill "$app_pid" 2>/dev/null || true; wait "$app_pid" 2>/dev/null || true' EXIT
id=''; for ((i=0;i<150;i++)); do
  id=$(xdotool search --onlyvisible --name '^Floe \| Capture studio$' 2>/dev/null | head -1 || true)
  [[ -z $id ]] || break; kill -0 "$app_pid"; sleep .1
done
[[ -n $id ]] || { echo 'Studio did not open' >&2; exit 1; }
xdotool windowsize --sync "$id" 1050 710 windowfocus --sync "$id"
shot(){ import -window "$id" "$1"; }
click(){ xdotool mousemove --window "$id" "$1" "$2" click 1; }
wait_for(){
  for ((i=0;i<300;i++)); do
    if compgen -G "$FLOE_LIBRARY/$1" >/dev/null; then return; fi
    kill -0 "$app_pid"; sleep .1
  done
  echo "Timed out waiting for $1" >&2; return 1
}
painted=0; for ((i=0;i<80;i++)); do
  shot "$out/studio.png"; colors=$(convert "$out/studio.png" -sample 64x64 -format '%k' info:)
  if ((colors>16)); then painted=1; break; fi
  kill -0 "$app_pid"; sleep .1
done
((painted)) || { echo 'Studio did not paint' >&2; exit 1; }

# Retired commands must not capture or create files. Tab and Return activate the
# actual Record button. A distinctive private root color identifies the REAL desktop
# in the source, MP4 corners and decoded frame. It is not part of the application.
xdotool key r Right Left p e; sleep .3
[[ ! -e $FLOE_LIBRARY ]] || { echo 'Unexpected take from a retired shortcut' >&2; exit 1; }
display -window root -size 1280x800 'xc:#479b76' || : # ImageMagick 7 can exit 1 after setting the root pixmap.
xdotool windowsize --sync "$id" 550 430 windowmove --sync "$id" 365 185
sleep .3; shot "$out/narrow.png"
xdotool key Tab; sleep .15; xdotool key Return
wait_for 'Take-*/capture.log'
sleep 2.5
# Scroll the narrow desk; Stop remains at its fixed command-strip position.
xdotool mousemove --window "$id" 200 286 click --repeat 7 5
sleep .2; shot "$out/recording.png"; click 478 32
wait_for 'Take-*/take.json'
xdotool windowsize --sync "$id" 1050 710 windowmove --sync "$id" 115 45
xdotool mousemove --window "$id" 320 250 click --repeat 10 4
sleep .5
# Focus the saved library row and then narrow the window. Tab must reveal
# the next available command below the fold; Space activates it without a shortcut.
click 260 590
xdotool windowsize --sync "$id" 550 430; sleep .2
xdotool key Tab; sleep .2; shot "$out/keyboard-export.png"; xdotool key space
wait_for 'Take-*/renders/Take-*/Floe.mp4'; sleep .3
xdotool windowsize --sync "$id" 1050 710
xdotool mousemove --window "$id" 320 250 click --repeat 10 4; sleep .3
mp4=("$FLOE_LIBRARY"/Take-*/renders/Take-*/Floe.mp4)
src=("$FLOE_LIBRARY"/Take-*/source.mkv)
ffprobe -v error -show_entries stream=codec_name,codec_type,width,height,r_frame_rate,nb_frames -of json "${mp4[0]}" >"$out/probe.json"
# Decode the full video, not just container metadata. Also compare downsampled
# frames with the source so an empty, decorated or otherwise incorrect export fails.
ffmpeg -v error -xerror -nostdin -i "${mp4[0]}" -f null -
frame(){ ffmpeg -v error -xerror -nostdin -ss 1 -i "$1" -frames:v 1 -vf scale=80:50 -threads 1 -pix_fmt rgb24 -f rawvideo "$2"; }
frame "${mp4[0]}" "$out/export.rgb"; frame "${src[0]}" "$out/source.rgb"

surface(){ convert "$1" -crop 676x316+31+136 +repage -depth 8 "RGB:$2"; }
shot "$out/before.png"; surface "$out/before.png" "$out/before.rgb"
# These are native buttons, not playback/preview shortcuts. Wait specifically for
# the desktop marker; a transient 'Reading…' label is not a recorded frame.
click 641 480
seen=0; for ((i=0;i<80;i++)); do
  shot "$out/preview.png"
  seen=$(convert "$out/preview.png" -crop 1x1+140+160 -format '%[fx:(g>0.52&&r<0.37&&b<0.55)?1:0]' info:)
  if [[ $seen == 1 ]]; then break; fi
  kill -0 "$app_pid"; sleep .1
done
[[ $seen == 1 ]] || { echo 'Real desktop not found in preview' >&2; exit 1; }
surface "$out/preview.png" "$out/preview.rgb"
# The decoder temporarily disabled its control. Focus must have returned to
# the studio; traverse Record → Reset preview and activate with Space.
xdotool key --delay 100 Tab Tab space
reset=0; for ((i=0;i<80;i++)); do
  shot "$out/after.png"; surface "$out/after.png" "$out/after.rgb"
  if cmp -s "$out/before.rgb" "$out/after.rgb"; then reset=1; break; fi
  kill -0 "$app_pid"; sleep .1
done
((reset)) || { echo 'Monitor did not reset' >&2; exit 1; }
python3 - "$out" <<'PY'
import json, pathlib, subprocess, sys
out = pathlib.Path(sys.argv[1]); streams = json.loads((out/'probe.json').read_bytes())['streams']
assert len(streams) == 1
v = streams[0]; assert (v['codec_type'], v['codec_name'], v['r_frame_rate']) == ('video','h264','30/1')
assert (v['width'],v['height']) == (1152,720) and int(v['nb_frames']) > 30
(meta,) = (out/'library').glob('Take-*/take.json'); scene = json.loads(meta.read_bytes())['scene']
assert scene['padding'] == scene['corner_radius'] == scene['shadow'] == 0 and scene['background']['type']=='solid'
marker = (71,155,118)
def green(pixel): return max(abs(a-b) for a,b in zip(pixel,marker)) < 15
source = (out/'source.rgb').read_bytes(); export = (out/'export.rgb').read_bytes()
def check(frame):
    assert len(source)==len(frame)==80*50*3
    assert all(green(frame[3*p:3*p+3]) for p in [0,79,80*49,80*50-1]), 'matte at frame edge'
    assert sum(abs(x-y) for x,y in zip(source, frame))/len(frame) < 5, 'decoded pixels differ from source'
check(export)
# Locate the actual 16:10 image inside the UI's letterbox, then compare the
# entire displayed still with the independently decoded source (not just color).
surface = (out/'preview.rgb').read_bytes(); width = 676
hit = [i for i in range(len(surface)//3) if green(surface[3*i:3*i+3])]
assert hit
xs,ys = [i%width for i in hit], [i//width for i in hit]; x,y = min(xs),min(ys)
w,h = max(xs)-x+1,max(ys)-y+1
assert abs(w/h-1.6)<.04 and h>285
preview = subprocess.check_output(['convert',str(out/'preview.png'),'-crop',f'{w}x{h}+{x+31}+{y+136}','+repage','-resize','80x50!','-depth','8','RGB:-'])
check(preview)
print(f"Verified {v['nb_frames']} H.264 frames at {v['width']}×{v['height']}, full-bleed export and source-matched preview/reset.")
PY
rm "$out/"*.rgb
echo "Keyboard activation and narrow Record/Stop passed. Studio screenshot: $out/studio.png"
