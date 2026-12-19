#!/bin/sh
set -eu

REPO_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

if command -v cargo >/dev/null 2>&1; then
  CARGO=cargo
elif [ -x /opt/homebrew/opt/rustup/bin/cargo ]; then
  CARGO=$(/opt/homebrew/opt/rustup/bin/rustup which cargo --toolchain 1.100.1)
  MARKET_RADAR_TOOLCHAIN_BIN=$(dirname "$CARGO")
  PATH="$MARKET_RADAR_TOOLCHAIN_BIN:$PATH"
  export PATH
else
  echo "Cargo is not installed. Install the pinned Rust toolchain first." >&2
  exit 1
fi

COMMAND=${1:-help}
if [ "$#" -gt 0 ]; then
  shift
fi

if [ "$COMMAND" = "build-release" ]; then
  # Some macOS rustup layouts cannot load rust-objcopy's private LLVM library.
  # The service artifact is local-only, so keep debug stripping disabled rather
  # than accepting a noisy best-effort warning from a globally configured profile.
  CARGO_PROFILE_RELEASE_STRIP=none
  export CARGO_PROFILE_RELEASE_STRIP
  exec "$CARGO" build --locked --release -p market-radar-api --bin market-radar-v2
fi

exec "$CARGO" run --locked -p market-radar-api --bin market-radar-v2 -- \
  "$COMMAND" --repo-root "$REPO_ROOT" "$@"

