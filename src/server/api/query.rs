use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::crs::{lonlat_to_merc, WEB_MERC_MAX};
use super::super::AppState;

#[derive(Deserialize)]
pub(crate) struct QueryParams {
    lon: Option<f64>,
    lat: Option<f64>,
    tolerance: Option<f64>,
    limit: Option<usize>,
}

pub(crate) async fn query_layer(
    State(state): State<Arc<AppState>>,
    Path((ws_name, layer_name)): Path<(String, String)>,
    Query(params): Query<QueryParams>,
) -> Response {
    let (Some(lon), Some(lat)) = (params.lon, params.lat) else {
        return (StatusCode::BAD_REQUEST, "lon and lat are required").into_response();
    };
    if !lon.is_finite() || !lat.is_finite() || !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
        return (StatusCode::BAD_REQUEST, "invalid lon/lat").into_response();
    }
    let layer = {
        let registry = state.registry.read().await;
        let Some(ws) = registry.get(&ws_name) else {
            return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
        };
        match ws.layers.get(&layer_name) {
            Some(layer) => layer.clone(),
            None => return (StatusCode::NOT_FOUND, "unknown layer").into_response(),
        }
    };

    match layer.as_ref() {
        crate::layer::Layer::Vector(vector) => {
            let tolerance = params.tolerance.unwrap_or(0.01).clamp(0.0, 10.0);
            let limit = params.limit.unwrap_or(20).min(1000);
            let features = vector.query_features(lon, lat, tolerance, limit);
            Json(json!({
                "layer": layer_name,
                "kind": "vector",
                "lon": lon,
                "lat": lat,
                "features": features,
            }))
            .into_response()
        }
        crate::layer::Layer::Raster(raster) => {
            let z = 12u32;
            let n = (1u64 << z) as f64;
            let (mx, my) = lonlat_to_merc(lon, lat);
            let wx = (mx + WEB_MERC_MAX) / (2.0 * WEB_MERC_MAX) * 256.0 * n;
            let wy = (WEB_MERC_MAX - my) / (2.0 * WEB_MERC_MAX) * 256.0 * n;
            let tx = (wx / 256.0).floor();
            let ty = (wy / 256.0).floor();
            if tx < 0.0 || ty < 0.0 || tx >= n || ty >= n {
                return Json(json!({
                    "layer": layer_name,
                    "kind": "raster",
                    "lon": lon,
                    "lat": lat,
                    "pixel": null,
                }))
                .into_response();
            }
            let (tx, ty) = (tx as u32, ty as u32);
            let px = ((wx - tx as f64 * 256.0).floor() as u32).min(255);
            let py = ((wy - ty as f64 * 256.0).floor() as u32).min(255);
            match raster.render_xyz(z, tx, ty).await {
                Ok(img) => {
                    let p = img.get_pixel(px, py);
                    Json(json!({
                        "layer": layer_name,
                        "kind": "raster",
                        "lon": lon,
                        "lat": lat,
                        "pixel": [p[0], p[1], p[2], p[3]],
                    }))
                    .into_response()
                }
                Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
            }
        }
        crate::layer::Layer::Group(_) => {
            (StatusCode::BAD_REQUEST, "query a leaf layer, not a group").into_response()
        }
    }
}
