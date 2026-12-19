#!/bin/sh
set -eu

MARKET_RADAR_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
WEB_ROOT="$MARKET_RADAR_ROOT/web"
COMMAND=${1:-dev}

cd "$WEB_ROOT"

case "$COMMAND" in
  install)
    exec npm ci
    ;;
  check)
    npm ci
    npm run typecheck
    npm test
    exec npm run build
    ;;
  build)
    if [ ! -d node_modules ]; then
      npm ci
    fi
    exec npm run build
    ;;
  e2e)
    npm ci
    npx playwright install chromium
    exec npm run test:e2e
    ;;
  dev)
    if [ ! -d node_modules ]; then
      npm ci
    fi
    exec npm run dev
    ;;
  *)
    echo "Usage: scripts/web.sh [install|check|build|e2e|dev]" >&2
    exit 2
    ;;
esac
