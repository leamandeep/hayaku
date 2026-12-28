use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Extension;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::config::workspace::Workspace;
use crate::config::Config;
use super::super::AppState;
use super::super::guard::CurrentUser;
use super::workspaces::save_workspace_config;
use crate::accounts::Account;

pub(crate) async fn list_layers_ws(
    State(state): State<Arc<AppState>>,
    Path(ws_name): Path<String>,
    user: Option<Extension<CurrentUser>>,
) -> Response {
    let account = user.map(|Extension(CurrentUser(account))| account);
    list_layers_inner(&state, Some(&ws_name), account.as_ref()).await
}

pub(crate) async fn list_layers(
    State(state): State<Arc<AppState>>,
    Query(params): Query<HashMap<String, String>>,
    user: Option<Extension<CurrentUser>>,
) -> Response {
    let filter = params.get("workspace").map(String::as_str);
    let account = user.map(|Extension(CurrentUser(account))| account);
    list_layers_inner(&state, filter, account.as_ref()).await
}

async fn list_layers_inner(state: &AppState, filter: Option<&str>, account: Option<&Account>) -> Response {
    let registry = state.registry.read().await;
    if let Some(name) = filter {
        if !registry.contains_key(name) {
            return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
        }
        if let Some(account) = account {
            if !account.can_access_workspace(name) {
                return (StatusCode::FORBIDDEN, "workspace access denied").into_response();
            }
        }
    }
    let mut list: Vec<&Arc<Workspace>> = registry
        .values()
        .filter(|ws| filter.is_none_or(|name| ws.name == name))
        .filter(|ws| account.is_none_or(|a| a.can_access_workspace(&ws.name)))
        .collect();
    list.sort_by_key(|ws| ws.name.clone());
    let mut out = Vec::new();
    for ws in list {
        collect_layer_infos(ws, &ws.config.layers, None, 0, &mut out, account);
    }
    Json(serde_json::Value::Array(out)).into_response()
}

fn collect_layer_infos(
    ws: &Workspace,
    layers: &[crate::config::LayerConfig],
    parent: Option<&str>,
    depth: usize,
    out: &mut Vec<serde_json::Value>,
    account: Option<&Account>,
) {
    for lc in layers {
        if let Some(account) = account {
            if !account.can_access_layer(&ws.name, &lc.name) {
                continue;
            }
        }
        let live = ws.layers.get(&lc.name);
        let is_group = !lc.layers.is_empty();
        let kind = if is_group {
            "group"
        } else {
            live.map(|l| l.kind()).unwrap_or("unknown")
        };
        let bounds = live
            .and_then(|l| l.bounds_lonlat())
            .filter(|b| b.iter().all(|v| v.is_finite()));
        let epsg = live.and_then(|l| l.epsg()).or(lc.epsg);
        out.push(json!({
            "workspace": ws.name,
            "name": lc.name,
            "kind": kind,
            "source": lc.source,
            "epsg": epsg,
            "bounds": bounds,
            "parent": parent,
            "depth": depth,
            "group": is_group,
            "children": lc.layers.len(),
            "style": lc.style,
            "access": lc.access,
        }));
        collect_layer_infos(ws, &lc.layers, Some(&lc.name), depth + 1, out, account);
    }
}

#[derive(Deserialize)]
pub(crate) struct NewLayer {
    name: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    epsg: Option<u16>,
    #[serde(default)]
    style: Option<crate::config::StyleConfig>,
    #[serde(default)]
    access: Option<crate::config::AccessConfig>,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    children: Vec<String>,
}

pub(crate) async fn create_layer(
    State(state): State<Arc<AppState>>,
    Path(ws_name): Path<String>,
    Json(body): Json<NewLayer>,
) -> Response {
    let cfg = {
        let registry = state.registry.read().await;
        let Some(ws) = registry.get(&ws_name) else {
            return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
        };
        ws.config.clone()
    };
    let mut cfg = cfg;
    let is_group = body.kind.as_deref() == Some("group") || !body.children.is_empty();
    if is_group {
        if body.children.is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                "a layer group needs at least one child layer",
            )
                .into_response();
        }
        let mut children = Vec::new();
        for child_name in &body.children {
            match crate::config::remove_layer(&mut cfg.layers, child_name) {
                Some(child) => children.push(child),
                None => {
                    return (
                        StatusCode::BAD_REQUEST,
                        format!("child layer {child_name:?} not found"),
                    )
                        .into_response();
                }
            }
        }
        let group = crate::config::LayerConfig {
            name: body.name,
            source: String::new(),
            epsg: None,
            layers: children,
            style: None,
            access: body.access.unwrap_or_default(),
        };
        match Config::parent_layers_mut(&mut cfg.layers, body.parent.as_deref()) {
            Ok(parent) => parent.push(group),
            Err(err) => return (StatusCode::BAD_REQUEST, err.to_string()).into_response(),
        }
    } else {
        if body.source.trim().is_empty() {
            return (StatusCode::BAD_REQUEST, "a layer needs a source").into_response();
        }
        let layer = crate::config::LayerConfig {
            name: body.name,
            source: body.source,
            epsg: body.epsg,
            layers: Vec::new(),
            style: body.style,
            access: body.access.unwrap_or_default(),
        };
        match Config::parent_layers_mut(&mut cfg.layers, body.parent.as_deref()) {
            Ok(parent) => parent.push(layer),
            Err(err) => return (StatusCode::BAD_REQUEST, err.to_string()).into_response(),
        }
    }
    match save_workspace_config(&state, &ws_name, cfg).await {
        Ok(()) => (StatusCode::CREATED, Json(json!({ "ok": true }))).into_response(),
        Err((status, msg)) => (status, msg).into_response(),
    }
}

#[derive(Deserialize)]
pub(crate) struct UpdateLayer {
    name: String,
    source: String,
    #[serde(default)]
    epsg: Option<u16>,
    /// Missing field keeps the existing style; explicit `null` clears it.
    #[serde(default, deserialize_with = "deserialize_double_option")]
    style: Option<Option<crate::config::StyleConfig>>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    access: Option<Option<crate::config::AccessConfig>>,
}

fn deserialize_double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

pub(crate) async fn update_layer(
    State(state): State<Arc<AppState>>,
    Path((ws_name, layer_name)): Path<(String, String)>,
    Json(body): Json<UpdateLayer>,
) -> Response {
    let mut cfg = {
        let registry = state.registry.read().await;
        let Some(ws) = registry.get(&ws_name) else {
            return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
        };
        ws.config.clone()
    };
    let Some(layer) = crate::config::find_layer(&mut cfg.layers, &layer_name) else {
        return (StatusCode::NOT_FOUND, "unknown layer").into_response();
    };
    if !layer.layers.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            "layer groups cannot be edited as a leaf layer",
        )
            .into_response();
    }
    if body.source.trim().is_empty() {
        return (StatusCode::BAD_REQUEST, "a layer needs a source").into_response();
    }
    layer.name = body.name;
    layer.source = body.source;
    layer.epsg = body.epsg;
    if let Some(style) = body.style {
        layer.style = style;
    }
    if let Some(access) = body.access {
        layer.access = access.unwrap_or_default();
    }
    match save_workspace_config(&state, &ws_name, cfg).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err((status, msg)) => (status, msg).into_response(),
    }
}

pub(crate) async fn delete_layer(
    State(state): State<Arc<AppState>>,
    Path((ws_name, layer_name)): Path<(String, String)>,
) -> Response {
    let mut cfg = {
        let registry = state.registry.read().await;
        let Some(ws) = registry.get(&ws_name) else {
            return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
        };
        ws.config.clone()
    };
    if crate::config::remove_layer(&mut cfg.layers, &layer_name).is_none() {
        return (StatusCode::NOT_FOUND, "unknown layer").into_response();
    }
    match save_workspace_config(&state, &ws_name, cfg).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err((status, msg)) => (status, msg).into_response(),
    }
}
