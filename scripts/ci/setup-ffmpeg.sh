#!/usr/bin/env bash
# Install ffmpeg + ffprobe (with libx264) for the current runner OS and verify them.
# Linux: Ubuntu/Debian `ffmpeg` package (built with libx264).
# macOS: Homebrew `ffmpeg` formula (built with x264).
# Windows: pinned gyan.dev GPL build via scripts/install-ffmpeg-windows.ps1 (SHA-256 verified).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

case "$(uname -s)" in
  Linux)
    sudo_cmd=()
    if [[ $EUID -ne 0 ]]; then sudo_cmd=(sudo); fi
    "${sudo_cmd[@]}" apt-get update
    "${sudo_cmd[@]}" env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends ffmpeg
    ;;
  Darwin)
    HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1 brew install ffmpeg
    ;;
  MINGW*|MSYS*|CYGWIN*)
    dest="${RUNNER_TEMP:-${TEMP:-/tmp}}/ffmpeg"
    powershell_exe="$(command -v pwsh || command -v powershell)"
    "$powershell_exe" -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$root/scripts/install-ffmpeg-windows.ps1")" \
      -Destination "$(cygpath -w "$dest")" -GitHubPath
    export PATH="$(cygpath -u "$dest"):$PATH"
    ;;
  *)
    echo "::error::unsupported OS $(uname -s)" >&2
    exit 1
    ;;
esac

"$root/scripts/ci/verify-ffmpeg.sh"
