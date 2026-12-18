#!/bin/sh
set -eu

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

"$CARGO" test --locked -p market-radar-replay --test load -- --ignored --nocapture
