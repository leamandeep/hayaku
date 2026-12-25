use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde_json::json;

use crate::config::workspace;
use super::super::AppState;
use super::settings::reload_settings;

pub(crate) async fn health(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let registry = state.registry.read().await;
    let mut names: Vec<&String> = registry.keys().collect();
    names.sort();
    Json(json!({
        "status": "ok",
        "workspaces": names,
        "port": state.port,
    }))
}


pub(crate) async fn api_status(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let registry = state.registry.read().await;
    let mut names: Vec<&String> = registry.keys().collect();
    names.sort();
    let layer_count: usize = registry.values().map(|ws| ws.layers.len()).sum();
    let (cache_entries, cache_max) = state
        .cache
        .lock()
        .map(|c| (c.len(), c.max()))
        .unwrap_or((0, 0));
    let max_age = state
        .settings
        .read()
        .map(|s| s.cache.max_age_seconds)
        .unwrap_or(300);
    let (max_concurrency, auth_enabled) = state
        .settings
        .read()
        .map(|s| (s.server.max_concurrency, s.auth.enabled))
        .unwrap_or((64, false));
    let available = state
        .limiter
        .read()
        .map(|s| s.available_permits())
        .unwrap_or(max_concurrency);
    let display_path = |p: &std::path::Path| {
        p.display()
            .to_string()
            .trim_start_matches(r"\\?\")
            .to_string()
    };
    Json(json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "port": state.port,
        "workspace_dir": display_path(&state.root),
        "settings_file": display_path(&state.settings_path),
        "workspaces": names,
        "workspace_count": names.len(),
        "layer_count": layer_count,
        "cache": {
            "entries": cache_entries,
            "max": cache_max,
            "max_age_seconds": max_age,
        },
        "concurrency": {
            "limit": max_concurrency,
            "in_flight": max_concurrency.saturating_sub(available),
        },
        "auth": { "enabled": auth_enabled },
        "uptime_seconds": state.started.elapsed().as_secs(),
    }))
}

pub(crate) async fn api_reload(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let changed = {
        let mut registry = state.registry.write().await;
        workspace::sync(&state.root, &mut registry).await
    };
    let settings_changed = reload_settings(&state);
    state.clear_cache();
    tracing::info!(changed, settings_changed, "configuration reloaded via API");
    Json(json!({ "ok": true, "changed": changed || settings_changed }))
}
