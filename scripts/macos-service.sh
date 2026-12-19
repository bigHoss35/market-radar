#!/bin/sh
set -eu

SERVICE_LABEL=com.marketradar.local
REPO_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
SERVICE_ROOT="$REPO_ROOT/.radar/service"
LOG_ROOT="$REPO_ROOT/.radar/logs"
SERVICE_BINARY="$SERVICE_ROOT/market-radar-v2"
ARCHIVE_ROOT="$REPO_ROOT/archives/generated/fictional-day"
TEMPLATE="$REPO_ROOT/deploy/macos/$SERVICE_LABEL.plist.template"
RENDERED_PLIST="$SERVICE_ROOT/$SERVICE_LABEL.plist"
LAUNCH_AGENTS="$HOME/Library/LaunchAgents"
LAUNCH_AGENT="$LAUNCH_AGENTS/$SERVICE_LABEL.plist"
USER_ID=$(id -u)
DOMAIN="gui/$USER_ID"
SERVICE_TARGET="$DOMAIN/$SERVICE_LABEL"
COMMAND=${1:-status}

require_macos() {
  if [ "$(uname -s)" != "Darwin" ]; then
    echo "The Market Radar LaunchAgent is available only on macOS." >&2
    exit 1
  fi
}

render_plist() {
  ESCAPED_REPO=$(printf '%s' "$REPO_ROOT" | sed 's/[&|]/\\&/g')
  ESCAPED_BINARY=$(printf '%s' "$SERVICE_BINARY" | sed 's/[&|]/\\&/g')
  ESCAPED_ARCHIVE=$(printf '%s' "$ARCHIVE_ROOT" | sed 's/[&|]/\\&/g')
  ESCAPED_STDOUT=$(printf '%s' "$LOG_ROOT/service.log" | sed 's/[&|]/\\&/g')
  ESCAPED_STDERR=$(printf '%s' "$LOG_ROOT/service-error.log" | sed 's/[&|]/\\&/g')
  sed \
    -e "s|__REPO_ROOT__|$ESCAPED_REPO|g" \
    -e "s|__SERVICE_BINARY__|$ESCAPED_BINARY|g" \
    -e "s|__ARCHIVE_ROOT__|$ESCAPED_ARCHIVE|g" \
    -e "s|__STDOUT_PATH__|$ESCAPED_STDOUT|g" \
    -e "s|__STDERR_PATH__|$ESCAPED_STDERR|g" \
    "$TEMPLATE" > "$RENDERED_PLIST"
  plutil -lint "$RENDERED_PLIST" >/dev/null
}

health_check() {
  ATTEMPT=0
  while [ "$ATTEMPT" -lt 30 ]; do
    if curl --fail --silent --show-error --max-time 2 \
      http://127.0.0.1:4173/health >/dev/null 2>&1; then
      return 0
    fi
    ATTEMPT=$((ATTEMPT + 1))
    sleep 1
  done
  return 1
}

install_service() {
  mkdir -p "$SERVICE_ROOT" "$LOG_ROOT" "$LAUNCH_AGENTS"
  chmod 700 "$SERVICE_ROOT" "$LOG_ROOT"

  "$REPO_ROOT/scripts/web.sh" build
  "$REPO_ROOT/scripts/v2.sh" build-release
  install -m 700 "$REPO_ROOT/target/release/market-radar-v2" "$SERVICE_BINARY"
  render_plist
  install -m 600 "$RENDERED_PLIST" "$LAUNCH_AGENT"

  launchctl bootout "$SERVICE_TARGET" >/dev/null 2>&1 || true
  BOOTSTRAP_ATTEMPT=0
  until launchctl bootstrap "$DOMAIN" "$LAUNCH_AGENT"; do
    BOOTSTRAP_ATTEMPT=$((BOOTSTRAP_ATTEMPT + 1))
    if [ "$BOOTSTRAP_ATTEMPT" -ge 5 ]; then
      echo "Market Radar could not be loaded after 5 launchd attempts." >&2
      exit 1
    fi
    sleep 1
  done
  launchctl enable "$SERVICE_TARGET"
  launchctl kickstart -k "$SERVICE_TARGET"

  if ! health_check; then
    echo "Market Radar did not become healthy. See $LOG_ROOT/service-error.log" >&2
    launchctl print "$SERVICE_TARGET" >&2 || true
    exit 1
  fi
  echo "Market Radar is healthy at http://127.0.0.1:4173/"
}

uninstall_service() {
  launchctl bootout "$SERVICE_TARGET" >/dev/null 2>&1 || true
  if [ -f "$LAUNCH_AGENT" ]; then
    rm "$LAUNCH_AGENT"
  fi
  echo "Market Radar LaunchAgent is stopped and uninstalled. Local data was preserved."
}

service_status() {
  if launchctl print "$SERVICE_TARGET" >/dev/null 2>&1; then
    launchctl print "$SERVICE_TARGET"
    if health_check; then
      echo "Market Radar is healthy at http://127.0.0.1:4173/"
    else
      echo "Market Radar is loaded but its health endpoint is unavailable." >&2
      exit 1
    fi
  else
    echo "Market Radar LaunchAgent is not installed."
    exit 1
  fi
}

require_macos
case "$COMMAND" in
  install)
    install_service
    ;;
  uninstall)
    uninstall_service
    ;;
  status)
    service_status
    ;;
  *)
    echo "Usage: scripts/macos-service.sh [install|status|uninstall]" >&2
    exit 2
    ;;
esac
