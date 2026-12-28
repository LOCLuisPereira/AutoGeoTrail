#!/usr/bin/env bash
# Free disk space.
#   scripts/clean.sh          Rust build cache (target/) + dist/
#   scripts/clean.sh --all    also node_modules/ (re-run scripts/setup.sh afterwards)
# The data pack (data/) and downloaded sources (.cache/src) are never deleted here.
. "$(dirname "$0")/common.sh"
before=$(free_gb)
"$ROOT/scripts/stop.sh" >/dev/null || true
say "removing target/ and dist/"
cargo clean 2>/dev/null || rm -rf target
rm -rf dist
if [ "${1:-}" = "--all" ]; then say "removing node_modules/"; rm -rf node_modules; fi
say "free space: ${before} GB → $(free_gb) GB"
