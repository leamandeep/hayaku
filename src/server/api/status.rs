use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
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

/// Minimal Prometheus text-format metrics.
pub(crate) async fn metrics(State(state): State<Arc<AppState>>) -> Response {
    let registry = state.registry.read().await;
    let workspace_count = registry.len();
    let layer_count: usize = registry.values().map(|ws| ws.layers.len()).sum();
    drop(registry);
    let (cache_entries, cache_max) = state
        .cache
        .lock()
        .map(|c| (c.len(), c.max()))
        .unwrap_or((0, 0));
    let (max_concurrency, disk_max_mb) = state
        .settings
        .read()
        .map(|s| (s.server.max_concurrency, s.cache.disk_max_mb))
        .unwrap_or((64, 0));
    let available = state
        .limiter
        .read()
        .map(|s| s.available_permits())
        .unwrap_or(max_concurrency);
    let in_flight = max_concurrency.saturating_sub(available);
    let m = &state.metrics;
    let body = format!(
        "# HELP hayaku_requests_total Total HTTP requests\n\
# TYPE hayaku_requests_total counter\n\
hayaku_requests_total {}\n\
# HELP hayaku_tile_cache_hits_total Tile requests served from cache\n\
# TYPE hayaku_tile_cache_hits_total counter\n\
hayaku_tile_cache_hits_total {}\n\
# HELP hayaku_tile_cache_misses_total Tile requests missed cache\n\
# TYPE hayaku_tile_cache_misses_total counter\n\
hayaku_tile_cache_misses_total {}\n\
# HELP hayaku_tiles_rendered_total Tiles rendered\n\
# TYPE hayaku_tiles_rendered_total counter\n\
hayaku_tiles_rendered_total {}\n\
# HELP hayaku_auth_failures_total Unauthorized data requests\n\
# TYPE hayaku_auth_failures_total counter\n\
hayaku_auth_failures_total {}\n\
# HELP hayaku_workspaces Current workspaces\n\
# TYPE hayaku_workspaces gauge\n\
hayaku_workspaces {}\n\
# HELP hayaku_layers Current layers\n\
# TYPE hayaku_layers gauge\n\
hayaku_layers {}\n\
# HELP hayaku_tile_cache_entries Current in-memory tile cache entries\n\
# TYPE hayaku_tile_cache_entries gauge\n\
hayaku_tile_cache_entries {}\n\
# HELP hayaku_tile_cache_max Configured in-memory tile cache max\n\
# TYPE hayaku_tile_cache_max gauge\n\
hayaku_tile_cache_max {}\n\
# HELP hayaku_tile_cache_disk_max_mb Configured disk cache max MiB\n\
# TYPE hayaku_tile_cache_disk_max_mb gauge\n\
hayaku_tile_cache_disk_max_mb {}\n\
# HELP hayaku_in_flight_requests Active data requests holding a concurrency permit\n\
# TYPE hayaku_in_flight_requests gauge\n\
hayaku_in_flight_requests {}\n\
# HELP hayaku_uptime_seconds Process uptime\n\
# TYPE hayaku_uptime_seconds gauge\n\
hayaku_uptime_seconds {}\n",
        m.requests.load(Ordering::Relaxed),
        m.tile_cache_hits.load(Ordering::Relaxed),
        m.tile_cache_misses.load(Ordering::Relaxed),
        m.tiles_rendered.load(Ordering::Relaxed),
        m.auth_failures.load(Ordering::Relaxed),
        workspace_count,
        layer_count,
        cache_entries,
        cache_max,
        disk_max_mb,
        in_flight,
        state.started.elapsed().as_secs(),
    );
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")],
        body,
    )
        .into_response()
}
