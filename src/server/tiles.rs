use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use image::ImageFormat;

use crate::tiles::cache::{CachedTile, make_etag};
use crate::tiles::encode::encode_tile;
use super::AppState;

pub(super) async fn tile(
    State(state): State<std::sync::Arc<AppState>>,
    headers: HeaderMap,
    Path((ws_name, layer_name, z, x, y_ext)): Path<(String, String, u32, u32, String)>,
) -> Response {
    let Some((y_str, ext)) = y_ext.rsplit_once('.') else {
        return (StatusCode::BAD_REQUEST, "tile path must end in .png or .jpg").into_response();
    };
    let Ok(y) = y_str.parse::<u32>() else {
        return (StatusCode::BAD_REQUEST, "invalid tile y").into_response();
    };
    let (format, ext_norm) = match ext.to_ascii_lowercase().as_str() {
        "png" => (ImageFormat::Png, "png"),
        "jpg" | "jpeg" => (ImageFormat::Jpeg, "jpg"),
        _ => return (StatusCode::BAD_REQUEST, "unsupported format, use .png or .jpg").into_response(),
    };
    if z > 24 {
        return (StatusCode::BAD_REQUEST, "zoom level too high").into_response();
    }
    let max = 1u32 << z;
    if x >= max || y >= max {
        return (StatusCode::BAD_REQUEST, "tile out of range").into_response();
    }

    let key = format!("{ws_name}/{layer_name}/{z}/{x}/{y}/{ext_norm}");
    if let Ok(cache) = state.cache.lock() {
        if let Some(cached) = cache.get(&key) {
            return cached_response(cached, &headers, max_age_seconds(&state));
        }
    }

    let layer = {
        let registry = state.registry.read().await;
        let Some(ws) = registry.get(&ws_name) else {
            return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
        };
        ws.layers.get(&layer_name).cloned()
    };
    let Some(layer) = layer else {
        return (StatusCode::NOT_FOUND, "unknown layer").into_response();
    };
    let img = match layer.render_xyz(z, x, y).await {
        Ok(img) => img,
        Err(err) => {
            tracing::error!(workspace = %ws_name, layer = %layer_name, z, x, y, error = %err, "tile render failed");
            return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
        }
    };
    let (content_type, bytes) = match encode_tile(img, format) {
        Ok(v) => v,
        Err(err) => return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    };
    let cached = CachedTile {
        etag: make_etag(&bytes),
        bytes: std::sync::Arc::new(bytes),
        content_type,
    };
    if let Ok(mut cache) = state.cache.lock() {
        cache.insert(key, cached.clone());
    }
    cached_response(cached, &headers, max_age_seconds(&state))
}

fn max_age_seconds(state: &AppState) -> u64 {
    state
        .settings
        .read()
        .map(|s| s.cache.max_age_seconds)
        .unwrap_or(300)
}

fn cached_response(tile: CachedTile, req_headers: &HeaderMap, max_age: u64) -> Response {
    let cache_control = format!("public, max-age={max_age}");
    let not_modified = req_headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|s| s.trim() == tile.etag));
    if not_modified {
        return (
            StatusCode::NOT_MODIFIED,
            [
                (header::ETAG, tile.etag),
                (header::CACHE_CONTROL, cache_control.clone()),
            ],
        )
            .into_response();
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, tile.content_type.to_string()),
            (header::ETAG, tile.etag),
            (header::CACHE_CONTROL, cache_control),
        ],
        tile.bytes.as_ref().clone(),
    )
        .into_response()
}
