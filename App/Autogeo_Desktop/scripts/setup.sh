#!/usr/bin/env bash
# One-time setup: toolchains, npm packages, data pack check.
#   scripts/setup.sh            install everything that is missing
#   scripts/setup.sh --check    only report what is missing
. "$(dirname "$0")/common.sh"

CHECK=0; [ "${1:-}" = "--check" ] && CHECK=1
ok=1

say "checking tools"
for t in rustup cargo node npm "$PY" curl; do
  if command -v "$t" >/dev/null 2>&1; then printf '   %-8s %s\n' "$t" "$($t --version 2>/dev/null | head -1)"; else warn "$t missing"; ok=0; fi
done
command -v rustup >/dev/null || warn "install Rust: https://rustup.rs"
command -v node >/dev/null || warn "install Node.js 20+: https://nodejs.org (or brew install node)"
if [ "$(uname)" = "Darwin" ] && ! xcode-select -p >/dev/null 2>&1; then warn "Xcode command line tools missing: xcode-select --install"; ok=0; fi
"$PY" -c "import numpy, PIL" 2>/dev/null || { warn "python packages numpy + pillow missing (pip install numpy pillow) — needed only for scripts/data.sh"; }

if [ $CHECK = 1 ]; then
  has_data && say "data pack present ($(du -sh data | cut -f1))" || warn "no data pack: scripts/data.sh"
  [ -d node_modules ] && say "node_modules present" || warn "npm packages missing"
  [ $ok = 1 ] && say "tools ok" || die "missing tools"
  exit 0
fi

[ $ok = 1 ] || die "install the missing tools above, then re-run"

say "Rust toolchain pinned by rust-toolchain.toml ($(grep channel rust-toolchain.toml | cut -d'"' -f2), minimal profile)"
rustup show active-toolchain >/dev/null 2>&1 || rustup toolchain install "$(grep channel rust-toolchain.toml | cut -d'"' -f2)" --profile minimal
rustc --version

say "npm packages"
if [ -f package-lock.json ]; then npm ci --no-audit --no-fund; else npm install --no-audit --no-fund; fi

if has_data; then
  say "data pack present ($(du -sh data | cut -f1))"
else
  warn "no data pack yet — building it now (scripts/data.sh)"
  "$ROOT/scripts/data.sh"
fi

say "fetching Rust crates"
cargo fetch -q
say "setup done. Next: scripts/dev.sh (desktop, hot reload) or scripts/web.sh (browser)"
