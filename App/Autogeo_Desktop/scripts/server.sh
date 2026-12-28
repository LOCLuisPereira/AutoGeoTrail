#!/usr/bin/env bash
# Run the engine as a standalone HTTP API (foreground).
#   scripts/server.sh                 debug build, port 7878
#   scripts/server.sh --release       optimised build
#   scripts/server.sh --web           also serve the built UI (dist/) at http://127.0.0.1:PORT/
#   scripts/server.sh --port 9000 --host 0.0.0.0 -v   (-v logs every request)
. "$(dirname "$0")/common.sh"
require_data

PROFILE=debug; FLAGS=(); WEB=0; HOST=127.0.0.1
while [ $# -gt 0 ]; do
  case "$1" in
    --release) PROFILE=release ;;
    --web) WEB=1 ;;
    --port) PORT="$2"; shift ;;
    --host) HOST="$2"; shift ;;
    -v|--verbose) export AUTOGEO_LOG=1 ;;
    *) die "unknown option $1" ;;
  esac
  shift
done

if [ $WEB = 1 ]; then
  [ -f dist/index.html ] || { say "building the web UI"; npm run build; }
  FLAGS+=(--web "$ROOT/dist")
fi

say "building autogeo-server ($PROFILE)"
if [ $PROFILE = release ]; then cargo build -q --release -p autogeo-server; else cargo build -q -p autogeo-server; fi
[ "$HOST" != 127.0.0.1 ] && warn "listening on $HOST: the API has no authentication"
exec "$ROOT/target/$PROFILE/autogeo-server" --data "$ROOT/data" --port "$PORT" --host "$HOST" "${FLAGS[@]}"
