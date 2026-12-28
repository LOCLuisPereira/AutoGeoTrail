//! autogeo-server: the AutoGeo engine as a plain HTTP server.
//!
//!   autogeo-server [--data DIR] [--port 7878] [--host 127.0.0.1] [--web DIR]
//!
//! --web serves a built frontend (dist/) on the same port, so the whole app runs in a browser.

use std::path::PathBuf;
use std::sync::Arc;

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("autogeo-server [--data DIR] [--port 7878] [--host 127.0.0.1] [--web DIR]");
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut cands = vec![root.join("data"), PathBuf::from("data")];
    if let Some(d) = arg(&args, "--data") {
        cands.insert(0, PathBuf::from(d));
    }
    let Some(dir) = autogeo_core::find_data_dir(&cands) else {
        eprintln!("no data pack found (looked in $AUTOGEO_DATA and {:?}); run scripts/data.sh", cands);
        std::process::exit(2);
    };
    let port: u16 = arg(&args, "--port").or_else(|| std::env::var("AUTOGEO_PORT").ok()).and_then(|p| p.parse().ok()).unwrap_or(7878);
    let host = arg(&args, "--host").unwrap_or_else(|| "127.0.0.1".into());
    let web = arg(&args, "--web").map(PathBuf::from);
    eprintln!("loading data pack {} ...", dir.display());
    let app = match autogeo_core::App::load(&dir) {
        Ok(a) => Arc::new(a),
        Err(e) => {
            eprintln!("failed to load data: {e}");
            std::process::exit(1);
        }
    };
    eprintln!(
        "loaded in {} ms: {} nodes, {} ways, {} catalogue routes",
        app.load_ms,
        app.g.n(),
        app.g.ways.len(),
        app.catalog_names.len()
    );
    let listener = match tokio::net::TcpListener::bind((host.as_str(), port)).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot bind {host}:{port}: {e}");
            std::process::exit(1);
        }
    };
    eprintln!("AutoGeo API listening on http://{host}:{port}/api/meta{}", if web.is_some() { " (serving web UI at /)" } else { "" });
    if let Err(e) = autogeo_core::api::serve(listener, app, web).await {
        eprintln!("server error: {e}");
    }
}
