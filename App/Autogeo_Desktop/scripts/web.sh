#!/usr/bin/env bash
# Browser mode with hot reload: engine API (background) + Vite dev server (foreground).
#   scripts/web.sh [--release] [-v]     then open http://localhost:5173
# Ctrl+C stops both.
. "$(dirname "$0")/common.sh"
require_data
[ -d node_modules ] || die "run scripts/setup.sh first"

PROFILE=debug; [ "${1:-}" = "--release" ] && PROFILE=release
[ "${1:-}" = "-v" ] || [ "${2:-}" = "-v" ] && export AUTOGEO_LOG=1

say "building autogeo-server ($PROFILE)"
if [ $PROFILE = release ]; then cargo build -q --release -p autogeo-server; else cargo build -q -p autogeo-server; fi

stop_pid server
bg server "$RUN/server.log" "$ROOT/target/$PROFILE/autogeo-server" --data "$ROOT/data" --port "$PORT"
trap 'stop_pid server' EXIT INT TERM
wait_http "http://127.0.0.1:$PORT/api/health" 60 || { cat "$RUN/server.log"; die "engine did not start"; }
say "engine on http://127.0.0.1:$PORT (log: .run/server.log)"
say "UI on http://localhost:5173"
AUTOGEO_API="http://127.0.0.1:$PORT" npx vite --port 5173
