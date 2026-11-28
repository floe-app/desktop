#!/usr/bin/env bash
# Install the exact toolchain pinned in rust-toolchain.toml plus the CI components.
# Works on Linux, macOS and Windows (Git Bash) runners. No third-party action needed.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
channel="$(sed -n 's/^channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$root/rust-toolchain.toml")"
if [[ -z "$channel" ]]; then
  echo "::error::could not read channel from rust-toolchain.toml" >&2
  exit 1
fi

rustup set profile minimal
rustup toolchain install "$channel" --profile minimal --component rustfmt --component clippy --no-self-update
rustup default "$channel"
rustc --version --verbose
cargo --version
