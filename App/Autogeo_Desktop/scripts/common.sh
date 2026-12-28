# shellcheck shell=bash
# Shared helpers for the AutoGeo scripts. Source it: . "$(dirname "$0")/common.sh"
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RUN="$ROOT/.run"
mkdir -p "$RUN"
cd "$ROOT"

# cargo from rustup, even in non-login shells
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

if [ -t 1 ]; then B=$'\033[1m'; G=$'\033[32m'; Y=$'\033[33m'; R=$'\033[31m'; N=$'\033[0m'; else B= G= Y= R= N=; fi
say()  { printf '%s==>%s %s\n' "$B$G" "$N" "$*"; }
warn() { printf '%s!!%s  %s\n' "$B$Y" "$N" "$*" >&2; }
die()  { printf '%sxx%s  %s\n' "$B$R" "$N" "$*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "$1 not found: $2"; }

PY="${PYTHON:-python3}"
PORT="${AUTOGEO_PORT:-7878}"

# free disk space in GB on the volume holding the project
free_gb() { df -k "$ROOT" | awk 'NR==2{printf "%d", $4/1024/1024}'; }
check_space() { # $1 = GB needed
  local f; f=$(free_gb)
  if [ "$f" -lt "$1" ]; then die "only ${f} GB free; this step needs about $1 GB (try scripts/clean.sh)"; fi
}

has_data() { [ -f "$ROOT/data/meta.json" ] && [ -f "$ROOT/data/dem.u16" ]; }
require_data() { has_data || die "no data pack in data/: run scripts/data.sh first"; }

# start a background process and remember its pid in .run/<name>.pid
bg() { # name, logfile, cmd...
  local name="$1" log="$2"; shift 2
  "$@" >"$log" 2>&1 &
  echo $! >"$RUN/$name.pid"
}
stop_pid() { # name
  local f="$RUN/$1.pid"
  if [ -f "$f" ]; then
    local p; p=$(cat "$f")
    if kill -0 "$p" 2>/dev/null; then kill "$p" 2>/dev/null || true; say "stopped $1 (pid $p)"; fi
    rm -f "$f"
  fi
}
wait_http() { # url, seconds
  local i
  for i in $(seq 1 $(( ${2:-60} * 4 ))); do curl -fs "$1" >/dev/null 2>&1 && return 0; sleep 0.25; done
  return 1
}
