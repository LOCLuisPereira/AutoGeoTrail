# AutoGeo — shortcuts for scripts/*.sh
.PHONY: help setup data data-fetch data-export info dev web server serve build dmg build-server test test-quick stop clean clean-all

help:
	@echo "AutoGeo make targets"
	@echo "  setup         install toolchain + npm packages (scripts/setup.sh)"
	@echo "  data          fetch missing sources and export the data pack"
	@echo "  data-fetch    re-download OSM + DEM sources (--force)"
	@echo "  data-export   rebuild data/ from .cache/src and the stars catalogue"
	@echo "  info          describe the current data pack"
	@echo "  dev           desktop app with hot reload (tauri dev)"
	@echo "  web           browser mode: engine + Vite on http://localhost:5173"
	@echo "  server        engine API only on :7878 (foreground)"
	@echo "  serve         optimised single-process browser app on :7878"
	@echo "  build         release AutoGeo.app (data bundled)"
	@echo "  dmg           release AutoGeo.app + .dmg"
	@echo "  build-server  release headless server + dist/"
	@echo "  test          cargo tests + type-check + HTTP smoke test"
	@echo "  stop          stop background processes started by the scripts"
	@echo "  clean         remove target/ and dist/ (clean-all: also node_modules)"

setup: ; scripts/setup.sh
data: ; scripts/data.sh
data-fetch: ; scripts/data.sh fetch --force
data-export: ; scripts/data.sh export
info: ; scripts/data.sh info
dev: ; scripts/dev.sh
web: ; scripts/web.sh
server: ; scripts/server.sh
serve: ; scripts/serve.sh
build: ; scripts/build.sh
dmg: ; scripts/build.sh --dmg
build-server: ; scripts/build.sh --server
test: ; scripts/test.sh
test-quick: ; scripts/test.sh --quick
stop: ; scripts/stop.sh
clean: ; scripts/clean.sh
clean-all: ; scripts/clean.sh --all
