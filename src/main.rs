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
use std::path::PathBuf;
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
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help();
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("hayaku {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let default_root = default_root();

    if args.first().map(String::as_str) == Some("new") {
        let name = args.get(1).ok_or("usage: hayaku new <workspace-name> [root]")?;
        let root = args.get(2).map(PathBuf::from).unwrap_or_else(|| default_root.clone());
        let dir = crate::config::workspace::create(&root, name)?;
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
    let root = root.unwrap_or(default_root);
    std::fs::create_dir_all(&root)?;
    let root = std::fs::canonicalize(&root)?;
    let (settings, settings_path) = Settings::load_or_create(&root)?;
    let port = port_override.unwrap_or(settings.server.port);

    if crate::config::demo::seed_if_empty(&root)? {
        tracing::info!(dir = %root.display(), "created bundled demo workspace");
    } else if crate::config::demo::upgrade_legacy_demo(&root)? {
        tracing::info!(dir = %root.display(), "upgraded bundled demo workspace to India sample data");
    }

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
        sessions: std::sync::Mutex::new(HashMap::new()),
    });
    crate::server::load_sessions(&state);

    let default_admin = accounts::ensure_default_admin(&state.auth_db_path())?;
    if let Some((account, password)) = default_admin {
        let custom = std::env::var("HAYAKU_ADMIN_PASSWORD").is_ok_and(|p| p.len() >= 6);
        if custom {
            tracing::warn!(username = %account.username, "bootstrap admin account created with HAYAKU_ADMIN_PASSWORD — change it after signing in");
        } else {
            tracing::warn!(username = %account.username, password = %password, "bootstrap admin account created — change this default password after signing in");
        }
    }

    spawn_workspace_watcher(state.clone())?;

    let app = server::router(state.clone());
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    let mut names: Vec<String> = state.registry.read().await.keys().cloned().collect();
    names.sort();
    let auth_enabled = state.settings.read().map(|s| s.auth.enabled).unwrap_or(false);
    logs::startup_banner(port, &root, auth_enabled, &names);
    axum::serve(listener, app).await?;
    Ok(())
}

fn default_root() -> PathBuf {
    if let Some(dir) = std::env::var_os("HAYAKU_WORKSPACES") {
        return PathBuf::from(dir);
    }
    match std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        Some(home) => PathBuf::from(home).join(".hayaku"),
        None => PathBuf::from(".hayaku"),
    }
}

fn print_help() {
    println!(
        "Hayaku {}\n\n\
Usage:\n  \
  hayaku [root] [--port <port>]\n  \
  hayaku new <workspace-name> [root]\n\n\
Data root defaults to ~/.hayaku (override with HAYAKU_WORKSPACES).\n\n\
Options:\n  \
  --port <port>   Listen port (or HAYAKU_PORT)\n  \
  -h, --help      Show this help\n  \
  -V, --version   Show version",
        env!("CARGO_PKG_VERSION")
    );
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
