#!/usr/bin/env bash
# Native packages needed to build and test the GPUI (Linux/X11 + Wayland) workspace on Debian/Ubuntu.
#
# Derived from gpui-pre 0.3.14's actual build graph (Cargo.lock):
#   * yeslogic-fontconfig-sys (via zed-font-kit)  -> pkg-config probe of fontconfig (libfontconfig-dev)
#   * freetype-sys (via zed-font-kit)             -> pkg-config freetype2, otherwise compiles the bundled
#                                                    copy with a C++ compiler (g++), so both are provided
#   * xkbcommon 0.8 (gpui-pre-linux)              -> links libxkbcommon and libxkbcommon-x11 at link time
#   * wayland-sys / wayland-backend               -> `dlopen` feature: no link-time libwayland, but the
#                                                    -dev package is kept so pkg-config probes cannot fail
#   * x11rb / xcb                                 -> X11 transport; xkbcommon-x11 needs libxcb headers
# Vulkan/GL are loaded at runtime by wgpu; tests never open a window, so no GPU stack is installed.
# The last group builds the FFmpeg that Floe bundles (scripts/ffmpeg.sh): NASM for x264/FFmpeg
# assembly, XCB for the x11grab capture device, ALSA for the microphone input, and zlib.
set -euo pipefail

sudo_cmd=()
if [[ $EUID -ne 0 ]]; then sudo_cmd=(sudo); fi

"${sudo_cmd[@]}" apt-get update
"${sudo_cmd[@]}" env DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
  build-essential \
  pkg-config \
  libfontconfig-dev \
  libfreetype-dev \
  libxkbcommon-dev \
  libxkbcommon-x11-dev \
  libxcb1-dev \
  libx11-xcb-dev \
  libwayland-dev \
  nasm \
  libxcb-shm0-dev \
  libxcb-xfixes0-dev \
  libxcb-shape0-dev \
  libasound2-dev \
  zlib1g-dev
