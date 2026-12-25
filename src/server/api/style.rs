use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use super::super::AppState;
use super::workspaces::save_workspace_config;

pub(crate) async fn import_sld(
    State(state): State<Arc<AppState>>,
    Path((ws_name, layer_name)): Path<(String, String)>,
    body: Bytes,
) -> Response {
    let xml = match std::str::from_utf8(&body) {
        Ok(xml) => xml,
        Err(_) => return (StatusCode::BAD_REQUEST, "SLD file must be UTF-8 XML").into_response(),
    };
    let style = match crate::sld::parse_sld(xml) {
        Ok(style) => style,
        Err(err) => return (StatusCode::BAD_REQUEST, err.to_string()).into_response(),
    };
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
        return (StatusCode::BAD_REQUEST, "layer groups cannot have a style").into_response();
    }
    layer.style = Some(style.clone());
    match save_workspace_config(&state, &ws_name, cfg).await {
        Ok(()) => Json(json!({ "ok": true, "style": style })).into_response(),
        Err((status, msg)) => (status, msg).into_response(),
    }
}

pub(crate) async fn export_sld(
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
    let Some(layer) = crate::config::find_layer(&mut cfg.layers, &layer_name) else {
        return (StatusCode::NOT_FOUND, "unknown layer").into_response();
    };
    if !layer.layers.is_empty() {
        return (StatusCode::BAD_REQUEST, "layer groups cannot have a style").into_response();
    }
    let xml = match crate::sld::write_sld(&layer_name, layer.style.as_ref()) {
        Ok(xml) => xml,
        Err(err) => return (StatusCode::BAD_REQUEST, err.to_string()).into_response(),
    };
    (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                "application/vnd.ogc.sld+xml; charset=utf-8".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{layer_name}.sld\""),
            ),
        ],
        xml,
    )
        .into_response()
}
