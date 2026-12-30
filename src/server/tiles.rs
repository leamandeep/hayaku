use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::Json;
use image::ImageFormat;
use serde::Deserialize;
use serde_json::json;

use crate::tiles::cache::{CachedTile, disk_clear, disk_key_prefix, disk_read, disk_write, make_etag};
use crate::tiles::encode::encode_tile;
use super::AppState;

fn split_y(y_ext: &str) -> Option<(u32, &str)> {
    let (y_str, ext) = y_ext.rsplit_once('.')?;
    Some((y_str.parse::<u32>().ok()?, ext))
}

fn parse_format(ext: &str) -> Option<(ImageFormat, &'static str)> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some((ImageFormat::Png, "png")),
        "jpg" | "jpeg" => Some((ImageFormat::Jpeg, "jpg")),
        _ => None,
    }
}

pub(super) async fn tile(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((ws_name, layer_name, z, x, y_ext)): Path<(String, String, u32, u32, String)>,
) -> Response {
    let Some((y, ext)) = split_y(&y_ext) else {
        return (StatusCode::BAD_REQUEST, "tile path must end in .png or .jpg").into_response();
    };
    let Some((format, ext_norm)) = parse_format(ext) else {
        return (StatusCode::BAD_REQUEST, "unsupported format, use .png or .jpg").into_response();
    };
    if z > 24 {
        return (StatusCode::BAD_REQUEST, "zoom level too high").into_response();
    }
    let max = 1u32 << z;
    if x >= max || y >= max {
        return (StatusCode::BAD_REQUEST, "tile out of range").into_response();
    }
    match render_cached_tile(&state, &ws_name, &layer_name, z, x, y, format, ext_norm).await {
        Ok((cached, _)) => cached_response(cached, &headers, max_age_seconds(&state)),
        Err((status, msg)) => (status, msg).into_response(),
    }
}

/// TMS path uses a flipped Y axis compared to XYZ; shared cache key uses XYZ coords.
pub(super) async fn tms_tile(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path((ws_name, layer_name, z, x, y_ext)): Path<(String, String, u32, u32, String)>,
) -> Response {
    let Some((y_tms, ext)) = split_y(&y_ext) else {
        return (StatusCode::BAD_REQUEST, "tile path must end in .png or .jpg").into_response();
    };
    let Some((format, ext_norm)) = parse_format(ext) else {
        return (StatusCode::BAD_REQUEST, "unsupported format, use .png or .jpg").into_response();
    };
    if z > 24 {
        return (StatusCode::BAD_REQUEST, "zoom level too high").into_response();
    }
    let max = 1u32 << z;
    if x >= max || y_tms >= max {
        return (StatusCode::BAD_REQUEST, "tile out of range").into_response();
    }
    let y = max - 1 - y_tms;
    match render_cached_tile(&state, &ws_name, &layer_name, z, x, y, format, ext_norm).await {
        Ok((cached, _)) => cached_response(cached, &headers, max_age_seconds(&state)),
        Err((status, msg)) => (status, msg).into_response(),
    }
}

async fn render_cached_tile(
    state: &Arc<AppState>,
    ws_name: &str,
    layer_name: &str,
    z: u32,
    x: u32,
    y: u32,
    format: ImageFormat,
    ext_norm: &str,
) -> Result<(CachedTile, bool), (StatusCode, String)> {
    let key = format!("{ws_name}/{layer_name}/{z}/{x}/{y}/{ext_norm}");
    if let Ok(cache) = state.cache.lock() {
        if let Some(cached) = cache.get(&key) {
            state.metrics.tile_cache_hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Ok((cached, false));
        }
    }
    let cache_settings = state
        .settings
        .read()
        .map(|s| s.cache.clone())
        .unwrap_or_default();
    let disk_max_mb = cache_settings.disk_max_mb;
    if disk_max_mb > 0 {
        if let Some(bytes) = disk_read(&state.root, &key) {
            let content_type = if ext_norm == "jpg" { "image/jpeg" } else { "image/png" };
            let cached = CachedTile {
                etag: make_etag(&bytes),
                bytes: Arc::new(bytes),
                content_type,
            };
            if let Ok(mut cache) = state.cache.lock() {
                cache.insert(key, cached.clone());
            }
            state.metrics.tile_cache_hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Ok((cached, false));
        }
    }

    state.metrics.tile_cache_misses.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let layer = {
        let registry = state.registry.read().await;
        let Some(ws) = registry.get(ws_name) else {
            return Err((StatusCode::NOT_FOUND, "unknown workspace".to_string()));
        };
        if !ws.service_enabled("tiles") {
            return Err((StatusCode::NOT_FOUND, "workspace is disabled".to_string()));
        }
        ws.layers.get(layer_name).cloned()
    };
    let Some(layer) = layer else {
        return Err((StatusCode::NOT_FOUND, "unknown layer".to_string()));
    };
    let img = match layer.render_xyz(z, x, y).await {
        Ok(img) => img,
        Err(err) => {
            tracing::error!(workspace = %ws_name, layer = %layer_name, z, x, y, error = %err, "tile render failed");
            return Err((StatusCode::INTERNAL_SERVER_ERROR, err.to_string()));
        }
    };
    let (content_type, bytes) = match encode_tile(img, format) {
        Ok(v) => v,
        Err(err) => return Err((StatusCode::INTERNAL_SERVER_ERROR, err.to_string())),
    };
    disk_write(&state.root, &key, &bytes, disk_max_mb);
    let cached = CachedTile {
        etag: make_etag(&bytes),
        bytes: Arc::new(bytes),
        content_type,
    };
    if let Ok(mut cache) = state.cache.lock() {
        cache.insert(key, cached.clone());
    }
    state.metrics.tiles_rendered.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Ok((cached, true))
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

pub(super) async fn cache_status(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let (entries, max) = state
        .cache
        .lock()
        .map(|c| (c.len(), c.max()))
        .unwrap_or((0, 0));
    let cache_settings = state
        .settings
        .read()
        .map(|s| s.cache.clone())
        .unwrap_or_default();
    Json(json!({
        "entries": entries,
        "max": max,
        "max_age_seconds": cache_settings.max_age_seconds,
        "disk_max_mb": cache_settings.disk_max_mb,
    }))
}

pub(super) async fn cache_clear(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    let memory = if let Ok(mut cache) = state.cache.lock() {
        let count = cache.len();
        cache.clear();
        count
    } else {
        0
    };
    let disk = disk_clear(&state.root, "");
    Json(json!({ "ok": true, "cleared_memory": memory, "cleared_disk": disk }))
}

pub(super) async fn cache_clear_layer(
    State(state): State<Arc<AppState>>,
    Path((ws, layer)): Path<(String, String)>,
) -> Json<serde_json::Value> {
    let memory = if let Ok(mut cache) = state.cache.lock() {
        cache.remove_prefix(&format!("{ws}/{layer}/"))
    } else {
        0
    };
    let disk = disk_clear(&state.root, &disk_key_prefix(&ws, &layer));
    Json(json!({ "ok": true, "cleared_memory": memory, "cleared_disk": disk }))
}

#[derive(Deserialize)]
pub(super) struct SeedRequest {
    workspace: String,
    layer: String,
    min_zoom: Option<u32>,
    max_zoom: Option<u32>,
    /// Optional lon/lat bbox `[minLon, minLat, maxLon, maxLat]`; defaults to layer bounds.
    bbox: Option<[f64; 4]>,
    /// `png` (default) or `jpg`/`jpeg`.
    format: Option<String>,
}

const MAX_SEED_TILES: usize = 2048;

pub(super) async fn cache_seed(
    State(state): State<Arc<AppState>>,
    Json(req): Json<SeedRequest>,
) -> Response {
    let layer = {
        let registry = state.registry.read().await;
        let Some(ws) = registry.get(&req.workspace) else {
            return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
        };
        ws.layers.get(&req.layer).cloned()
    };
    let Some(layer) = layer else {
        return (StatusCode::NOT_FOUND, "unknown layer").into_response();
    };
    let min_zoom = req.min_zoom.unwrap_or(0);
    let max_zoom = req.max_zoom.unwrap_or(min_zoom.saturating_add(2));
    if max_zoom < min_zoom || max_zoom > 22 {
        return (StatusCode::BAD_REQUEST, "invalid zoom range (max_zoom must be >= min_zoom and <= 22)").into_response();
    }
    let bbox = match req.bbox {
        Some(bbox) => {
            if !bbox.iter().all(|v| v.is_finite()) || bbox[0] >= bbox[2] || bbox[1] >= bbox[3] {
                return (StatusCode::BAD_REQUEST, "invalid bbox").into_response();
            }
            bbox
        }
        None => match layer.bounds_lonlat() {
            Some(b) if b.iter().all(|v| v.is_finite()) => b,
            _ => return (StatusCode::BAD_REQUEST, "layer has no bounds; supply bbox").into_response(),
        },
    };
    let format_name = req.format.as_deref().unwrap_or("png").to_ascii_lowercase();
    let (format, ext_norm) = if format_name.contains("jpg") || format_name.contains("jpeg") {
        (ImageFormat::Jpeg, "jpg")
    } else if format_name.contains("png") {
        (ImageFormat::Png, "png")
    } else {
        return (StatusCode::BAD_REQUEST, "format must be png or jpg").into_response();
    };
    let ranges = match seed_ranges(bbox, min_zoom, max_zoom) {
        Ok(ranges) => ranges,
        Err(msg) => return (StatusCode::BAD_REQUEST, msg).into_response(),
    };
    let total: usize = ranges.iter().map(|(_, x0, x1, y0, y1)| ((x1 - x0 + 1) * (y1 - y0 + 1)) as usize).sum();
    if total > MAX_SEED_TILES {
        return (
            StatusCode::BAD_REQUEST,
            format!("seed would render {total} tiles; limit is {MAX_SEED_TILES} — narrow bbox or zoom range"),
        )
            .into_response();
    }
    let mut seeded = 0usize;
    let mut skipped = 0usize;
    for (z, x0, x1, y0, y1) in ranges {
        for y in y0..=y1 {
            for x in x0..=x1 {
                match render_cached_tile(&state, &req.workspace, &req.layer, z, x, y, format, ext_norm).await {
                    Ok((_, created)) => {
                        if created {
                            seeded += 1;
                        } else {
                            skipped += 1;
                        }
                    }
                    Err((status, msg)) => {
                        return (
                            status,
                            format!("seed failed at z={z} x={x} y={y}: {msg}"),
                        )
                            .into_response();
                    }
                }
            }
        }
    }
    Json(json!({
        "ok": true,
        "workspace": req.workspace,
        "layer": req.layer,
        "seeded": seeded,
        "skipped": skipped,
        "total": total,
    }))
    .into_response()
}

fn seed_ranges(
    bbox: [f64; 4],
    min_zoom: u32,
    max_zoom: u32,
) -> Result<Vec<(u32, u32, u32, u32, u32)>, String> {
    let (minx, miny) = crate::crs::lonlat_to_merc(bbox[0], bbox[1]);
    let (maxx, maxy) = crate::crs::lonlat_to_merc(bbox[2], bbox[3]);
    let world = crate::ogc::WORLD;
    let half = crate::crs::WEB_MERC_MAX;
    let mut ranges = Vec::new();
    for z in min_zoom..=max_zoom {
        let n = (1u64 << z) as f64;
        let clamp = |v: f64| -> u32 { v.floor().clamp(0.0, n - 1.0) as u32 };
        let x0 = clamp((minx + half) / world * n);
        let x1 = clamp((maxx + half) / world * n);
        let y0 = clamp((half - maxy) / world * n);
        let y1 = clamp((half - miny) / world * n);
        ranges.push((z, x0, x1, y0, y1));
    }
    Ok(ranges)
}
