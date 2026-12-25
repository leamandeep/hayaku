mod accounts;
mod config;
mod crs;
mod layer;
mod logs;
mod ogc;
mod server;
mod sld;
mod vector;
mod tiles;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use tokio::sync::RwLock;

use crate::config::BoxError;
use crate::server::{AppState, TileCache};
use crate::config::settings::Settings;

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    logs::init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let default_root = std::env::var("HAYAKU_WORKSPACES").unwrap_or_else(|_| "workspaces".into());

    if args.first().map(String::as_str) == Some("new") {
        let name = args.get(1).ok_or("usage: hayaku new <workspace-name>")?;
        let root = args.get(2).cloned().unwrap_or(default_root);
        let dir = crate::config::workspace::create(Path::new(&root), name)?;
        println!("created workspace {name:?} in {}", dir.display());
        return Ok(());
    }

    let mut port_override: Option<u16> = std::env::var("HAYAKU_PORT")
        .ok()
        .and_then(|p| p.parse().ok());
    let mut root: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--port" {
            let value = args.get(i + 1).ok_or("--port needs a value")?;
            port_override = Some(value.parse()?);
            i += 2;
        } else if root.is_none() {
            root = Some(PathBuf::from(&args[i]));
            i += 1;
        } else {
            return Err(format!("unexpected argument {:?}", args[i]).into());
        }
    }
    let root = root.unwrap_or_else(|| PathBuf::from(&default_root));
    std::fs::create_dir_all(&root)?;
    let root = std::fs::canonicalize(&root)?;
    let (settings, settings_path) = Settings::load_or_create(&root)?;
    let port = port_override.unwrap_or(settings.server.port);

    let mut initial = HashMap::new();
    crate::config::workspace::sync(&root, &mut initial).await;
    if initial.is_empty() {
        tracing::info!(dir = %root.display(), "no workspaces yet");
    }

    let state = Arc::new(AppState {
        root: root.clone(),
        registry: RwLock::new(initial),
        port,
        cache: std::sync::Mutex::new(TileCache::new(settings.cache.max_tiles)),
        limiter: std::sync::RwLock::new(Arc::new(tokio::sync::Semaphore::new(
            settings.server.max_concurrency,
        ))),
        started: std::time::Instant::now(),
        settings: std::sync::RwLock::new(settings),
        settings_path,
        metrics: crate::server::Metrics::default(),
    });

    spawn_workspace_watcher(state.clone())?;

    let app = server::router(state);
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    tracing::info!(port, dir = %root.display(), "Hayaku listening on http://127.0.0.1:{port}");
    axum::serve(listener, app).await?;
    Ok(())
}

fn spawn_workspace_watcher(state: Arc<AppState>) -> Result<(), BoxError> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut watcher = notify::recommended_watcher(
        move |res: Result<notify::Event, notify::Error>| {
            let Ok(event) = res else { return };
            // Only config files matter for live reload; ignore tile-cache/data writes.
            let relevant = event.paths.iter().any(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name == "workspace.toml" || name == "settings.toml")
            });
            if relevant {
                let _ = tx.send(());
            }
        },
    )?;
    watcher.watch(&state.root, RecursiveMode::Recursive)?;

    tokio::spawn(async move {
        let _watcher = watcher;
        while rx.recv().await.is_some() {
            tokio::time::sleep(Duration::from_millis(200)).await;
            while rx.try_recv().is_ok() {}
            let changed = {
                let mut registry = state.registry.write().await;
                crate::config::workspace::sync(&state.root, &mut registry).await
            };
            let settings_changed = server::reload_settings(&state);
            if changed || settings_changed {
                state.clear_cache();
            }
            if changed {
                tracing::info!("workspaces reloaded");
            }
        }
    });
    Ok(())
}
