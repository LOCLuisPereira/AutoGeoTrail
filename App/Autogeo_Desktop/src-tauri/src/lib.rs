//! AutoGeo desktop shell (Tauri 2).
//!
//! The engine runs in-process: an axum server on a random 127.0.0.1 port serves the API and
//! DEM tiles, and the window gets that address through `window.__AUTOGEO_API__`.
//! Native extras (file dialogs for GPX) are Tauri commands.

use std::path::PathBuf;
use std::sync::Arc;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;

struct ApiPort(u16);

#[tauri::command]
fn api_base(state: tauri::State<ApiPort>) -> String {
    format!("http://127.0.0.1:{}", state.0)
}

/// Save text (GPX / GeoJSON) through the native save dialog. Returns the path or None if cancelled.
#[tauri::command]
async fn save_text(app: tauri::AppHandle, name: String, content: String, ext: Option<String>) -> Result<Option<String>, String> {
    let ext = ext.unwrap_or_else(|| "gpx".into());
    let picked = app.dialog().file().set_file_name(&name).add_filter(ext.to_uppercase(), &[ext.as_str()]).blocking_save_file();
    let Some(p) = picked else { return Ok(None) };
    let p = p.into_path().map_err(|e| e.to_string())?;
    std::fs::write(&p, content).map_err(|e| e.to_string())?;
    Ok(Some(p.display().to_string()))
}

/// Pick and read GPX / GeoJSON files through the native open dialog.
#[tauri::command]
async fn open_text(app: tauri::AppHandle) -> Result<Vec<(String, String)>, String> {
    let picked = app.dialog().file().add_filter("GPS tracks", &["gpx", "geojson", "json"]).blocking_pick_files();
    let mut out = Vec::new();
    for p in picked.unwrap_or_default() {
        let p = p.into_path().map_err(|e| e.to_string())?;
        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        out.push((name, std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?));
    }
    Ok(out)
}

fn data_candidates(app: &tauri::App) -> Vec<PathBuf> {
    let mut c = Vec::new();
    if let Ok(r) = app.path().resource_dir() {
        c.push(r.join("data"));
    }
    c.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data"));
    c
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![api_base, save_text, open_text])
        .setup(|app| {
            let dir = autogeo_core::find_data_dir(&data_candidates(app))
                .ok_or("AutoGeo data pack not found: run scripts/data.sh (or set AUTOGEO_DATA)")?;
            // bind first so the port is known before the window loads
            let std_listener = std::net::TcpListener::bind("127.0.0.1:0")?;
            std_listener.set_nonblocking(true)?;
            let port = std_listener.local_addr()?.port();
            app.manage(ApiPort(port));
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
                rt.block_on(async move {
                    let app = match autogeo_core::App::load(&dir) {
                        Ok(a) => Arc::new(a),
                        Err(e) => {
                            eprintln!("AutoGeo: failed to load data: {e}");
                            return;
                        }
                    };
                    eprintln!("AutoGeo engine ready in {} ms on 127.0.0.1:{port}", app.load_ms);
                    let listener = tokio::net::TcpListener::from_std(std_listener).expect("listener");
                    if let Err(e) = autogeo_core::api::serve(listener, app, None).await {
                        eprintln!("AutoGeo server error: {e}");
                    }
                });
            });
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title("AutoGeo — Serra da Estrela")
                .inner_size(1560.0, 980.0)
                .min_inner_size(960.0, 640.0)
                .initialization_script(&format!("window.__AUTOGEO_API__='http://127.0.0.1:{port}';window.__AUTOGEO_DESKTOP__=true;"))
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running AutoGeo");
}
