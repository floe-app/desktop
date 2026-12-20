#!/usr/bin/env bash
# macOS runner tools: the Metal compiler GPUI's build script calls, plus pkg-config for the
# bundled FFmpeg build (scripts/ffmpeg.sh).
set -euo pipefail

# Use the same minimum for Cargo (including GPUI) as for the bundled FFmpeg and Info.plist.
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
minimum=$(<"$root/scripts/macos-deployment-target")
echo "MACOSX_DEPLOYMENT_TARGET=$minimum" >>"$GITHUB_ENV"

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

# x264 and FFmpeg need a modern NASM on Intel, not Apple's legacy /usr/bin/nasm.
if [[ $(uname -m) == x86_64 ]]; then
  if ! command -v nasm >/dev/null || [[ $(command -v nasm) == /usr/bin/nasm ]]; then
    HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1 brew install nasm
    bin="$(brew --prefix nasm)/bin"
    echo "$bin" >>"$GITHUB_PATH"
    export PATH="$bin:$PATH"
  fi
  nasm -v
fi
