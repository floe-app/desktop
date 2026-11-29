#!/usr/bin/env bash
# macOS runner tools: the Metal compiler GPUI's build script calls, plus pkg-config for the
# bundled FFmpeg build (scripts/ffmpeg.sh). Apple-silicon x264 needs no NASM.
set -euo pipefail

# gpui-pre-apple's build.rs runs `xcrun -sdk macosx metal` / `metallib`. Xcode 26+ ships the
# Metal toolchain as a separate component, so fetch it if this image lacks it.
if ! xcrun -sdk macosx metal --version; then
  xcodebuild -downloadComponent MetalToolchain
  xcrun -sdk macosx metal --version
fi

if ! command -v pkg-config >/dev/null; then
  HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1 brew install pkgconf
fi
pkg-config --version
