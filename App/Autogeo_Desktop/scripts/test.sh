#!/usr/bin/env bash
# Checks: Rust unit + engine tests, TypeScript type-check, HTTP smoke test.
#   scripts/test.sh            everything
#   scripts/test.sh --quick    skip the HTTP smoke test
. "$(dirname "$0")/common.sh"

say "cargo test (engine tests use the data pack)"
cargo test -q -p autogeo-core

say "TypeScript"
npx tsc --noEmit -p .

[ "${1:-}" = "--quick" ] && { say "all good"; exit 0; }

require_data
say "HTTP smoke test"
cargo build -q -p autogeo-server
TP=$((PORT + 11))
stop_pid smoke
bg smoke "$RUN/smoke.log" "$ROOT/target/debug/autogeo-server" --data "$ROOT/data" --port "$TP"
trap 'stop_pid smoke' EXIT
wait_http "http://127.0.0.1:$TP/api/health" 60 || { cat "$RUN/smoke.log"; die "server did not start"; }
A="http://127.0.0.1:$TP/api"; J='content-type: application/json'
fail=0
t() { # name, curl args...
  local name="$1"; shift
  if out=$(curl -fsS "$@" 2>&1); then printf '   %-10s ok  %s\n' "$name" "$(printf '%s' "$out" | head -c 90 | tr '\n' ' ')"; else printf '   %-10s %sFAIL%s %s\n' "$name" "$R" "$N" "$out"; fail=1; fi
}
t meta      "$A/meta"
t point     "$A/point?lat=40.3217&lon=-7.6114"
t route     -XPOST "$A/route" -H "$J" -d '{"waypoints":[[40.3258,-7.6898],[40.3217,-7.6114]],"opts":{"profile":"trail"}}' -o /dev/null -w '%{size_download} bytes'
t climbs    -XPOST "$A/climbs" -H "$J" -d '{"lat":40.2960,"lon":-7.6669,"min_gain":300}' -o /dev/null -w '%{size_download} bytes'
t vk        -XPOST "$A/vk" -H "$J" -d '{"lat":40.2962,"lon":-7.6565}' -o /dev/null -w '%{size_download} bytes'
t reach     -XPOST "$A/reach" -H "$J" -d '{"lat":40.3217,"lon":-7.6114,"minutes":60}' -o /dev/null -w '%{size_download} bytes'
t viewshed  -XPOST "$A/viewshed" -H "$J" -d '{"lat":40.3217,"lon":-7.6114,"radius":5000}' -o /dev/null -w '%{size_download} bytes'
t tile      "$A/tiles/slope/13/3922/3091.png" -o /dev/null -w '%{content_type} %{size_download} bytes'
t network   "$A/network" -o /dev/null -w '%{size_download} bytes'
t routes    "$A/routes/tree" -o /dev/null -w '%{size_download} bytes'
t gpx       "$A/routes/file?path=serra-da-estrela/vk/vk01_alvoco-da-serra-planalto-da-torre.gpx" -o /dev/null -w '%{size_download} bytes'
[ $fail = 0 ] && say "all good" || die "smoke test failed"
