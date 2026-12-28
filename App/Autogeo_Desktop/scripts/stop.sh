#!/usr/bin/env bash
# Stop background processes started by the scripts (tracked in .run/*.pid).
. "$(dirname "$0")/common.sh"
shopt -s nullglob
any=0
for f in "$RUN"/*.pid; do any=1; stop_pid "$(basename "$f" .pid)"; done
[ $any = 1 ] || say "nothing running"
