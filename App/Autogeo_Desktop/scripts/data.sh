#!/usr/bin/env bash
# Build the data pack (data/) the engine loads.
#   scripts/data.sh                fetch what is missing, then export
#   scripts/data.sh fetch [--force]   download OSM (Overpass) + DEM tiles into .cache/src
#   scripts/data.sh export          convert .cache/src (+ ../stars catalogue) into data/
#   scripts/data.sh info            show what the current pack contains
# Env: AUTOGEO_BBOX="S,W,N,E" (default Serra da Estrela + Gardunha 40.02,-7.82,40.65,-7.28)
#      AUTOGEO_CATALOG=path/to/mapa-caminhos.html (default ../../../stars/mapa-caminhos.html)
. "$(dirname "$0")/common.sh"

BBOX="${AUTOGEO_BBOX:-40.02,-7.82,40.65,-7.28}"
CATALOG="${AUTOGEO_CATALOG:-$ROOT/../../../stars/mapa-caminhos.html}"
SRC="$ROOT/.cache/src"
cmd="${1:-all}"; shift || true

fetch() {
  need "$PY" "python 3 is required"
  check_space 1
  say "OSM data from Overpass → $SRC (bbox $BBOX)"
  "$PY" tools/fetch_osm.py --out "$SRC" --bbox "$BBOX" "$@"
  say "DEM tiles (AWS Terrain Tiles, z14) → $SRC/dem"
  "$PY" tools/fetch_dem.py --out "$SRC/dem" --bbox "$BBOX"
}

export_pack() {
  "$PY" -c "import numpy, PIL" 2>/dev/null || die "pip install numpy pillow"
  [ -f "$CATALOG" ] || warn "catalogue $CATALOG not found: the pack will have an empty route catalogue"
  check_space 1
  say "exporting data pack → data/"
  "$PY" tools/export_data.py --src "$SRC" --catalog "$CATALOG" --out "$ROOT/data"
  # AWS has empty z14 tiles in places: fill them from the coarser zooms
  "$PY" tools/repair_dem.py --data "$ROOT/data"
  info
}

info() {
  has_data || die "no data pack"
  "$PY" - "$ROOT/data/meta.json" <<'EOF'
import json, sys
m = json.load(open(sys.argv[1]))
print(f"  area      {m.get('name')}  (created {m.get('created')})")
print(f"  bbox      {m.get('bbox')}")
d = m['dem']; print(f"  DEM       {d['w']}x{d['h']} px at z{d['z']} from {d['tiles']} tiles")
g = m['graph']; print(f"  graph     {g['nodes']:,} nodes · {g['edges']:,} edges · {g['ways']:,} ways · {g['relations']} marked routes")
print(f"  places    {m.get('places')}   catalogue {m.get('catalog')} routes")
EOF
  du -sh "$ROOT/data" | awk '{print "  size      "$1}'
}

case "$cmd" in
  fetch) fetch "$@" ;;
  export) export_pack ;;
  info) info ;;
  all)
    if [ ! -f "$SRC/ways_big.json" ] || [ ! -d "$SRC/dem" ]; then fetch "$@"; else say "sources present in .cache/src (use 'fetch --force' to refresh)"; fi
    export_pack ;;
  *) die "usage: scripts/data.sh [all|fetch [--force]|export|info]" ;;
esac
