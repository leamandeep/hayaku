use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::config::workspace::{self, CONFIG_FILE};
use crate::config::Config;
use super::super::AppState;
use super::super::guard::CurrentUser;

pub(crate) async fn list_workspaces(
    State(state): State<Arc<AppState>>,
    user: Option<Extension<CurrentUser>>,
) -> Json<serde_json::Value> {
    let registry = state.registry.read().await;
    let account = user.map(|Extension(CurrentUser(account))| account);
    let mut names: Vec<&String> = registry
        .keys()
        .filter(|name| account.as_ref().is_none_or(|a| a.can_access_workspace(name)))
        .collect();
    names.sort();
    Json(json!({ "workspaces": names }))
}

pub(crate) async fn get_workspace(
    State(state): State<Arc<AppState>>,
    Path(ws_name): Path<String>,
    user: Option<Extension<CurrentUser>>,
) -> Response {
    let registry = state.registry.read().await;
    let Some(ws) = registry.get(&ws_name) else {
        return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
    };
    let account = user.map(|Extension(CurrentUser(account))| account);
    if let Some(account) = &account {
        if !account.can_access_workspace(&ws_name) {
            return (StatusCode::FORBIDDEN, "workspace access denied").into_response();
        }
    }
    let mut layers: Vec<&String> = ws
        .layers
        .keys()
        .filter(|layer| account.as_ref().is_none_or(|a| a.can_access_layer(&ws_name, layer)))
        .collect();
    layers.sort();
    Json(json!({ "name": ws.name, "layers": layers })).into_response()
}

#[derive(Deserialize)]
pub(crate) struct CreateWorkspace {
    name: String,
}

pub(crate) async fn create_workspace(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreateWorkspace>,
) -> Response {
    if workspace::validate_name(&body.name).is_err() {
        return (
            StatusCode::BAD_REQUEST,
            "invalid workspace name: use letters, digits, '-' or '_'",
        )
            .into_response();
    }
    if state.root.join(&body.name).exists() {
        return (StatusCode::CONFLICT, "workspace already exists").into_response();
    }
    match workspace::create(&state.root, &body.name) {
        Ok(dir) => {
            let text = std::fs::read_to_string(dir.join(CONFIG_FILE)).unwrap_or_default();
            match workspace::build(&body.name, &dir, text).await {
                Ok(ws) => {
                    state
                        .registry
                        .write()
                        .await
                        .insert(body.name.clone(), Arc::new(ws));
                    state.clear_cache();
                    tracing::info!(workspace = %body.name, "workspace created");
                    (StatusCode::CREATED, Json(json!({ "name": body.name }))).into_response()
                }
                Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
            }
        }
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

pub(crate) async fn get_config(State(state): State<Arc<AppState>>, Path(ws_name): Path<String>) -> Response {
    let text = {
        let registry = state.registry.read().await;
        registry.get(&ws_name).map(|ws| ws.config_text.clone())
    };
    let text = match text {
        Some(t) => t,
        None => {
            let path = state.root.join(&ws_name).join(CONFIG_FILE);
            match std::fs::read_to_string(path) {
                Ok(t) => t,
                Err(_) => return (StatusCode::NOT_FOUND, "unknown workspace").into_response(),
            }
        }
    };
    ([(header::CONTENT_TYPE, "text/toml; charset=utf-8")], text).into_response()
}

pub(crate) async fn put_config(
    State(state): State<Arc<AppState>>,
    Path(ws_name): Path<String>,
    body: String,
) -> Response {
    if workspace::validate_name(&ws_name).is_err() {
        return (StatusCode::BAD_REQUEST, "invalid workspace name").into_response();
    }
    let dir = state.root.join(&ws_name);
    if !dir.is_dir() {
        return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
    }
    if let Err(err) = crate::config::Config::parse(&body) {
        return (StatusCode::BAD_REQUEST, format!("invalid config: {err}")).into_response();
    }
    let ws = match workspace::build(&ws_name, &dir, body.clone()).await {
        Ok(ws) => ws,
        Err(err) => {
            return (
                StatusCode::BAD_REQUEST,
                format!("cannot load layers: {err}"),
            )
                .into_response();
        }
    };
    if let Err(err) = std::fs::write(dir.join(CONFIG_FILE), body) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    state.registry.write().await.insert(ws_name, Arc::new(ws));
    state.clear_cache();
    tracing::info!("workspace config updated");
    Json(json!({ "ok": true })).into_response()
}



pub(crate) async fn delete_workspace(
    State(state): State<Arc<AppState>>,
    Path(ws_name): Path<String>,
) -> Response {
    if workspace::validate_name(&ws_name).is_err() {
        return (StatusCode::BAD_REQUEST, "invalid workspace name").into_response();
    }
    let dir = state.root.join(&ws_name);
    let exists = state.registry.read().await.contains_key(&ws_name) || dir.is_dir();
    if !exists {
        return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
    }
    if dir.is_dir() {
        if let Err(err) = std::fs::remove_dir_all(&dir) {
            return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
        }
    }
    state.registry.write().await.remove(&ws_name);
    state.clear_cache();
    tracing::info!(workspace = %ws_name, "workspace deleted");
    Json(json!({ "ok": true })).into_response()
}

pub(crate) async fn save_workspace_config(
    state: &AppState,
    ws_name: &str,
    cfg: Config,
) -> Result<(), (StatusCode, String)> {
    let dir = state.root.join(ws_name);
    if !dir.is_dir() {
        return Err((StatusCode::NOT_FOUND, "unknown workspace".into()));
    }
    let text = cfg
        .to_text()
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("invalid config: {e}")))?;
    let ws = workspace::build(ws_name, &dir, text.clone())
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("cannot load layers: {e}")))?;
    std::fs::write(dir.join(CONFIG_FILE), &text)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    state
        .registry
        .write()
        .await
        .insert(ws_name.to_string(), Arc::new(ws));
    state.clear_cache();
    Ok(())
}

