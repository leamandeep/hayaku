use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Extension;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::config::workspace::{self, CONFIG_FILE};
use crate::config::{Config, WorkspaceSettings};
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
    let mut settings = ws.config.workspace.clone();
    if settings.namespace_uri.trim().is_empty() {
        settings.namespace_uri = format!("http://{ws_name}");
    }
    Json(json!({ "name": ws.name, "layers": layers, "workspace": settings })).into_response()
}

#[derive(Deserialize)]
pub(crate) struct UpdateWorkspace {
    name: String,
    workspace: WorkspaceSettings,
}

pub(crate) async fn update_workspace(
    State(state): State<Arc<AppState>>,
    Path(ws_name): Path<String>,
    Json(body): Json<UpdateWorkspace>,
) -> Response {
    if workspace::validate_name(&ws_name).is_err() || workspace::validate_name(&body.name).is_err() {
        return (
            StatusCode::BAD_REQUEST,
            "invalid workspace name: use letters, digits, '-' or '_'",
        )
            .into_response();
    }
    let existing = {
        let registry = state.registry.read().await;
        registry.get(&ws_name).cloned()
    };
    let Some(existing) = existing else {
        return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
    };
    let new_name = body.name.trim().to_string();
    let old_dir = state.root.join(&ws_name);
    let new_dir = state.root.join(&new_name);
    let renamed = new_name != ws_name;
    if renamed && new_dir.exists() {
        return (StatusCode::CONFLICT, "workspace name already exists").into_response();
    }
    let mut cfg = existing.config.clone();
    drop(existing);
    let mut settings = body.workspace;
    let namespace = settings.namespace_uri.trim().to_string();
    settings.namespace_uri = if namespace.is_empty() { format!("http://{new_name}") } else { namespace };
    cfg.workspace = settings;
    let text = match cfg.to_text() {
        Ok(text) => text,
        Err(err) => return (StatusCode::BAD_REQUEST, format!("invalid config: {err}")).into_response(),
    };
    let ws_dir = if renamed {
        if let Err(err) = copy_dir_all(&old_dir, &new_dir) {
            let _ = std::fs::remove_dir_all(&new_dir);
            return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
        }
        new_dir.clone()
    } else {
        old_dir.clone()
    };
    let ws = match workspace::build(&new_name, &ws_dir, text.clone()).await {
        Ok(ws) => ws,
        Err(err) => {
            if renamed {
                let _ = std::fs::remove_dir_all(&new_dir);
            }
            return (StatusCode::BAD_REQUEST, format!("cannot load layers: {err}")).into_response();
        }
    };
    if let Err(err) = std::fs::write(ws_dir.join(CONFIG_FILE), &text) {
        if renamed {
            let _ = std::fs::remove_dir_all(&new_dir);
        }
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    let clear_default = cfg.workspace.default;
    let others: Vec<String> = if clear_default {
        let registry = state.registry.read().await;
        registry
            .iter()
            .filter(|(name, other)| name.as_str() != ws_name && other.config.workspace.default)
            .map(|(name, _)| name.clone())
            .collect()
    } else {
        Vec::new()
    };
    for other in others {
        let other_dir = state.root.join(&other);
        let mut other_cfg = {
            let registry = state.registry.read().await;
            registry.get(&other).map(|ws| ws.config.clone())
        };
        let Some(other_cfg_ref) = other_cfg.as_mut() else { continue };
        other_cfg_ref.workspace.default = false;
        let Ok(other_text) = other_cfg_ref.to_text() else { continue };
        let Ok(other_ws) = workspace::build(&other, &other_dir, other_text.clone()).await else { continue };
        if std::fs::write(other_dir.join(CONFIG_FILE), &other_text).is_ok() {
            state.registry.write().await.insert(other, Arc::new(other_ws));
        }
    }
    {
        let mut registry = state.registry.write().await;
        if renamed {
            registry.remove(&ws_name);
        }
        registry.insert(new_name.clone(), Arc::new(ws));
    }
    if renamed {
        let _ = std::fs::remove_file(old_dir.join(CONFIG_FILE));
        let _ = std::fs::remove_dir_all(&old_dir);
    }
    state.clear_cache();
    tracing::info!(workspace = %new_name, previous = %ws_name, "workspace settings updated");
    Json(json!({ "ok": true, "name": new_name })).into_response()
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



fn copy_dir_all(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&from, &to)?;
        } else if entry.file_type()?.is_file() {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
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

