use std::sync::Arc;

use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::config::settings::Settings;
use super::super::AppState;

pub fn reload_settings(state: &AppState) -> bool {
    let text = match std::fs::read_to_string(&state.settings_path) {
        Ok(text) => text,
        Err(err) => {
            tracing::warn!(error = %err, "cannot read settings.toml");
            return false;
        }
    };
    let new_settings = match Settings::parse(&text) {
        Ok(settings) => settings,
        Err(err) => {
            tracing::warn!(error = %err, "settings.toml reload failed, keeping current settings");
            return false;
        }
    };
    let old_concurrency = state
        .settings
        .read()
        .ok()
        .map(|s| s.server.max_concurrency);
    let changed = {
        let mut current = match state.settings.write() {
            Ok(guard) => guard,
            Err(_) => return false,
        };
        if *current == new_settings {
            false
        } else {
            *current = new_settings.clone();
            true
        }
    };
    if changed {
        if old_concurrency != Some(new_settings.server.max_concurrency) {
            if let Ok(mut limiter) = state.limiter.write() {
                *limiter = Arc::new(tokio::sync::Semaphore::new(
                    new_settings.server.max_concurrency,
                ));
            }
        }
        if new_settings.server.port != state.port {
            tracing::warn!(
                current = state.port,
                configured = new_settings.server.port,
                "server.port change in settings.toml requires a restart; ignoring"
            );
        }
        if let Ok(mut cache) = state.cache.lock() {
            cache.set_max(new_settings.cache.max_tiles);
        }
        tracing::info!(
            max_tiles = new_settings.cache.max_tiles,
            max_age_seconds = new_settings.cache.max_age_seconds,
            max_concurrency = new_settings.server.max_concurrency,
            auth_enabled = new_settings.auth.enabled,
            "settings.toml reloaded"
        );
    }
    changed
}


pub(crate) async fn get_settings_config(State(state): State<Arc<AppState>>) -> Response {
    match std::fs::read_to_string(&state.settings_path) {
        Ok(text) => (
            [(header::CONTENT_TYPE, "text/toml; charset=utf-8")],
            text,
        )
            .into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

pub(crate) async fn put_settings_config(
    State(state): State<Arc<AppState>>,
    body: String,
) -> Response {
    let new_settings = match Settings::parse(&body) {
        Ok(settings) => settings,
        Err(err) => {
            return (StatusCode::BAD_REQUEST, format!("invalid settings: {err}")).into_response()
        }
    };
    if let Err(err) = std::fs::write(&state.settings_path, &body) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    let changed = reload_settings(&state);
    let restart_required = new_settings.server.port != state.port;
    tracing::info!(changed, restart_required, "settings.toml saved via API");
    Json(json!({
        "ok": true,
        "changed": changed,
        "restart_required": restart_required,
    }))
    .into_response()
}
