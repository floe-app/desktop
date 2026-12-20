#!/usr/bin/env bash
# Provide the ffmpeg and ffprobe that ship inside Floe's release packages, so users never
# install FFmpeg themselves. CI tests use the same binaries.
#
#   Linux, macOS: build pinned FFmpeg + x264 from source. x264 is linked statically and only
#                 system libraries stay dynamic (Linux: libc, libxcb for x11grab, libasound
#                 for the ALSA microphone input, zlib).
#   Windows:      download the pinned gyan.dev "essentials" build and check its SHA-256.
#
# Usage: scripts/ffmpeg.sh <output dir> [--github-path]
# Writes ffmpeg, ffprobe (.exe on Windows), LICENSE-FFmpeg.txt and BUILD-FFmpeg.txt. A complete
# output directory from the same recipe (for example a CI cache hit) is reused, then verified.
# The combined binaries are GPL v3; packages ship the licence and build information with them.
set -euo pipefail

FFMPEG_VERSION=9.1
FFMPEG_SHA256=1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
X264_COMMIT=b35605ace3ddf7c1a5d67a2eb553f034aef41d55 # code.videolan.org stable branch
WINDOWS_URL=https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip
WINDOWS_SHA256=b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd

[[ $# -ge 1 ]] || { echo "usage: $0 <output dir> [--github-path]" >&2; exit 2; }
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
mkdir -p "$1"
out="$(cd "$1" && pwd)"
recipe="ffmpeg $FFMPEG_VERSION x264 $X264_COMMIT windows $WINDOWS_SHA256 rev 3"

sha256_of() {
  if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}
check_sha256() {
  local actual
  actual="$(sha256_of "$1")"
  [[ $actual == "$2" ]] || { echo "::error::SHA-256 mismatch for $1: got $actual, expected $2" >&2; exit 1; }
}
ncpu() { getconf _NPROCESSORS_ONLN 2>/dev/null || sysctl -n hw.ncpu; }

case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) os=windows; exe=.exe ;;
  Darwin)
    os=macos; exe=
    MACOSX_DEPLOYMENT_TARGET=$(<"$root/scripts/macos-deployment-target")
    export MACOSX_DEPLOYMENT_TARGET
    recipe+=" macos $(uname -m) $MACOSX_DEPLOYMENT_TARGET"
    ;;
  Linux) os=linux; exe= ;;
  *) echo "::error::unsupported OS $(uname -s)" >&2; exit 1 ;;
esac

if [[ -x $out/ffmpeg$exe && -x $out/ffprobe$exe ]] && grep -qxF "recipe: $recipe" "$out/BUILD-FFmpeg.txt" 2>/dev/null; then
  echo "Reusing $out ($recipe)"
else
  work="$(mktemp -d)"
  trap 'rm -rf "$work"' EXIT
  if [[ $os == windows ]]; then
    curl -fsSL --retry 5 -o "$work/ffmpeg.zip" "$WINDOWS_URL"
    check_sha256 "$work/ffmpeg.zip" "$WINDOWS_SHA256"
    python - "$work/ffmpeg.zip" "$out" <<'PY'
import sys, zipfile
from pathlib import Path
archive, out = sys.argv[1], Path(sys.argv[2])
wanted = {"bin/ffmpeg.exe": "ffmpeg.exe", "bin/ffprobe.exe": "ffprobe.exe", "LICENSE": "LICENSE-FFmpeg.txt"}
with zipfile.ZipFile(archive) as z:
    for name in z.namelist():
        tail = name.split("/", 1)[-1]
        if tail in wanted:
            (out / wanted.pop(tail)).write_bytes(z.read(name))
if wanted:
    sys.exit(f"missing from the FFmpeg archive: {sorted(wanted)}")
PY
    source="$WINDOWS_URL (sha256 $WINDOWS_SHA256), gyan.dev essentials build"
  else
    prefix="$work/prefix"
    curl -fsSL --retry 5 -o "$work/ffmpeg.tar.xz" "https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz"
    check_sha256 "$work/ffmpeg.tar.xz" "$FFMPEG_SHA256"
    git clone --quiet https://code.videolan.org/videolan/x264.git "$work/x264"
    git -C "$work/x264" -c advice.detachedHead=false checkout --quiet "$X264_COMMIT"
    (
      cd "$work/x264"
      ./configure --prefix="$prefix" --enable-static --enable-pic --disable-cli --disable-opencl
      make -j"$(ncpu)"
      make install
    )
    tar -xf "$work/ffmpeg.tar.xz" -C "$work"
    platform=(--enable-pthreads --enable-zlib)
    if [[ $os == linux ]]; then
      platform+=(--enable-libxcb --enable-libxcb-shm --enable-libxcb-xfixes --enable-libxcb-shape --enable-indev=xcbgrab)
      platform+=(--enable-alsa --enable-indev=alsa)
      indevs=(XCBGRAB ALSA) # FFmpeg's configure names for the x11grab and microphone devices
    else
      platform+=(--enable-avfoundation --enable-indev=avfoundation)
      indevs=(AVFOUNDATION) # screen and microphone
    fi
    (
      cd "$work/ffmpeg-$FFMPEG_VERSION"
      PKG_CONFIG_PATH="$prefix/lib/pkgconfig" ./configure \
        --prefix="$prefix" --pkg-config-flags=--static \
        --enable-gpl --enable-version3 --enable-libx264 \
        --disable-autodetect --disable-shared --enable-static \
        --disable-doc --disable-debug --disable-ffplay --disable-network \
        --disable-outdevs --disable-indevs --enable-indev=lavfi \
        "${platform[@]}" || { tail -n 80 ffbuild/config.log >&2; exit 1; }
      # configure quietly drops a device whose libraries it cannot find; stop before compiling.
      for indev in "${indevs[@]}"; do
        grep -q "^#define CONFIG_${indev}_INDEV 1" config_components.h || {
          grep -n -i -E -A8 'xcb|alsa|avfoundation' ffbuild/config.log | tail -n 80 >&2
          echo "::error::FFmpeg configure disabled a capture device (CONFIG_${indev}_INDEV)" >&2
          exit 1
        }
      done
      make -j"$(ncpu)"
      cp ffmpeg ffprobe "$out/"
      cp COPYING.GPLv3 "$out/LICENSE-FFmpeg.txt"
    )
    strip "$out/ffmpeg" "$out/ffprobe"
    source="https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz (sha256 $FFMPEG_SHA256) and https://code.videolan.org/videolan/x264 commit $X264_COMMIT"
  fi
  {
    echo "FFmpeg bundled with Floe"
    echo "recipe: $recipe"
    echo "source: $source"
    echo "built by: scripts/ffmpeg.sh in https://github.com/floe-app/desktop"
    echo
    "$out/ffmpeg$exe" -hide_banner -buildconf | tr -d '\r'
  } > "$out/BUILD-FFmpeg.txt"
fi

case $os in
  windows) wanted=(gdigrab dshow) ;;
  macos) wanted=(avfoundation) ;;
  linux) wanted=(x11grab alsa) ;;
esac
devices="$("$out/ffmpeg$exe" -hide_banner -devices 2>/dev/null | tr -d '\r')"
for device in "${wanted[@]}"; do
  grep -Eq "^ D. +$device " <<<"$devices" || { echo "::error::bundled ffmpeg lacks the $device capture device" >&2; exit 1; }
done
PATH="$out:$PATH" "$root/scripts/ci/verify-ffmpeg.sh"
ls -l "$out"

if [[ ${2:-} == --github-path ]]; then
  if [[ $os == windows ]]; then cygpath -w "$out" >>"$GITHUB_PATH"; else echo "$out" >>"$GITHUB_PATH"; fi
fi
