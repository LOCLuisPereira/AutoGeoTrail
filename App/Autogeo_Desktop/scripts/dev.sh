#!/usr/bin/env bash
# Desktop app in development mode: native window, frontend hot reload (Vite),
# Rust changes recompile and restart the app automatically.
#   scripts/dev.sh [-v]      (-v logs every engine request to this terminal)
. "$(dirname "$0")/common.sh"
require_data
[ -d node_modules ] || die "run scripts/setup.sh first"
[ "${1:-}" = "-v" ] && export AUTOGEO_LOG=1
if busy=$(lsof -nP -iTCP:5173 -sTCP:LISTEN -t 2>/dev/null) && [ -n "$busy" ]; then
  die "port 5173 is busy (pid $(echo $busy | tr '\n' ' ')— $(ps -o command= -p "${busy%%$'\n'*}" | cut -c1-90)): stop it first"
fi
check_space 2
say "starting AutoGeo (tauri dev) — first build takes a few minutes"
exec npx tauri dev
