#!/bin/sh
set -eu

REPO_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

if ! command -v uvx >/dev/null 2>&1; then
  echo "uvx is required for the pinned semantic validation toolchain." >&2
  exit 1
fi

export UV_CACHE_DIR=${UV_CACHE_DIR:-"$REPO_ROOT/target/uv-cache"}
export UV_TOOL_DIR=${UV_TOOL_DIR:-"$REPO_ROOT/target/uv-tools"}

uvx --from pyshacl==0.40.2 pyshacl \
  -s "$REPO_ROOT/ontology/market-radar-shapes.ttl" \
  -e "$REPO_ROOT/ontology/market-radar-core.ttl" \
  -i rdfs \
  -f human \
  "$REPO_ROOT/ontology/examples/fictional-demo.trig"

exec uvx --from pyshacl==0.40.2 python "$REPO_ROOT/scripts/export-ontology-map.py" --check
