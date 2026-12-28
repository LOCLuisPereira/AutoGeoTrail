#!/usr/bin/env bash
# Build the release desktop app (data pack bundled inside).
#   scripts/build.sh            AutoGeo.app
#   scripts/build.sh --dmg      AutoGeo.app + a .dmg installer
#   scripts/build.sh --server   only the optimised headless server + web UI (no desktop bundle)
. "$(dirname "$0")/common.sh"
require_data
[ -d node_modules ] || die "run scripts/setup.sh first"

case "${1:-}" in
  --server)
    check_space 2
    say "web UI → dist/"; npm run build
    say "autogeo-server (release)"; cargo build --release -p autogeo-server
    say "done: target/release/autogeo-server --web dist   (or scripts/serve.sh)"
    exit 0 ;;
  --dmg) BUNDLES=app,dmg ;;
  "") BUNDLES=app ;;
  *) die "usage: scripts/build.sh [--dmg|--server]" ;;
esac

check_space 3
say "release build ($BUNDLES) — compiles with LTO, takes several minutes"
npx tauri build --bundles "$BUNDLES"
OUT="$ROOT/target/release/bundle"
say "bundles:"
find "$OUT" -maxdepth 2 \( -name '*.app' -o -name '*.dmg' \) -exec du -sh {} \;
say "open it with: open \"$OUT/macos/AutoGeo.app\""
