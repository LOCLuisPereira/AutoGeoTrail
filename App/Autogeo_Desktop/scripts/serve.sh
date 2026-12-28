#!/usr/bin/env bash
# Production-style browser app: one optimised process serving the UI and the API.
#   scripts/serve.sh [--port 8080] [--host 0.0.0.0]     then open http://127.0.0.1:PORT
. "$(dirname "$0")/common.sh"
require_data
[ -d node_modules ] || die "run scripts/setup.sh first"
say "building web UI"
npm run build --silent
exec "$ROOT/scripts/server.sh" --release --web "$@"
