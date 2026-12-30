use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{json, Value};

use super::super::AppState;

pub(crate) async fn landing(
    State(state): State<Arc<AppState>>,
    Path(ws): Path<String>,
) -> Response {
    {
        let registry = state.registry.read().await;
        let Some(workspace) = registry.get(&ws) else {
            return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
        };
        if !workspace.service_enabled("ogcapi") {
            return (StatusCode::NOT_FOUND, "OGC API - Features is disabled for this workspace").into_response();
        }
    }
    let base = format!("/ogc/{ws}");
    json_response(
        StatusCode::OK,
        "application/json",
        json!({
            "title": format!("Hayaku OGC API - Features ({ws})"),
            "links": [
                {"rel": "self", "type": "application/json", "href": base},
                {"rel": "data", "type": "application/json", "href": format!("{base}/collections")},
            ],
        }),
    )
}

pub(crate) async fn collections(
    State(state): State<Arc<AppState>>,
    Path(ws): Path<String>,
) -> Response {
    let registry = state.registry.read().await;
    let Some(workspace) = registry.get(&ws) else {
        return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
    };
    if !workspace.service_enabled("ogcapi") {
        return (StatusCode::NOT_FOUND, "OGC API - Features is disabled for this workspace").into_response();
    }
    let mut names: Vec<&String> = workspace.layers.keys().collect();
    names.sort();
    let mut collections = Vec::new();
    for name in names {
        let layer = &workspace.layers[name];
        if layer.as_vector().is_none() {
            continue;
        }
        collections.push(collection_json(&ws, name, layer.as_ref(), layer.as_vector()));
    }
    json_response(
        StatusCode::OK,
        "application/json",
        json!({
            "links": [{"rel": "self", "type": "application/json", "href": format!("/ogc/{ws}/collections")}],
            "collections": collections,
        }),
    )
}

pub(crate) async fn collection(
    State(state): State<Arc<AppState>>,
    Path((ws, layer_name)): Path<(String, String)>,
) -> Response {
    let registry = state.registry.read().await;
    let Some(workspace) = registry.get(&ws) else {
        return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
    };
    if !workspace.service_enabled("ogcapi") {
        return (StatusCode::NOT_FOUND, "OGC API - Features is disabled for this workspace").into_response();
    }
    let Some(layer) = workspace.layers.get(&layer_name) else {
        return (StatusCode::NOT_FOUND, "unknown collection").into_response();
    };
    if layer.as_vector().is_none() {
        return (StatusCode::NOT_FOUND, "unknown collection").into_response();
    }
    json_response(
        StatusCode::OK,
        "application/json",
        collection_json(&ws, &layer_name, layer.as_ref(), layer.as_vector()),
    )
}

#[derive(Deserialize)]
pub(crate) struct ItemsQuery {
    bbox: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
    f: Option<String>,
}

pub(crate) async fn items(
    State(state): State<Arc<AppState>>,
    Path((ws, layer_name)): Path<(String, String)>,
    Query(params): Query<ItemsQuery>,
) -> Response {
    let registry = state.registry.read().await;
    let Some(workspace) = registry.get(&ws) else {
        return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
    };
    if !workspace.service_enabled("ogcapi") {
        return (StatusCode::NOT_FOUND, "OGC API - Features is disabled for this workspace").into_response();
    }
    let Some(layer) = workspace.layers.get(&layer_name) else {
        return (StatusCode::NOT_FOUND, "unknown collection").into_response();
    };
    let Some(vector) = layer.as_vector() else {
        return (StatusCode::NOT_FOUND, "unknown collection").into_response();
    };
    let bbox = match params.bbox.as_deref() {
        Some(raw) => match parse_bbox(raw) {
            Ok(bbox) => Some(bbox),
            Err(msg) => return (StatusCode::BAD_REQUEST, msg).into_response(),
        },
        None => None,
    };
    let limit = params.limit.unwrap_or(10).min(1000);
    let offset = params.offset.unwrap_or(0);
    let (matched, features) = vector.feature_collection(bbox, offset, limit);
    if params.f.as_deref().is_some_and(|f| f.eq_ignore_ascii_case("csv")) {
        return (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
                (header::CONTENT_DISPOSITION, "inline".to_string()),
            ],
            vector.features_csv(&features),
        )
            .into_response();
    }
    json_response(
        StatusCode::OK,
        "application/geo+json",
        json!({
            "type": "FeatureCollection",
            "numberMatched": matched,
            "numberReturned": features.len(),
            "features": features,
            "links": [
                {"rel": "self", "type": "application/geo+json", "href": format!("/ogc/{ws}/collections/{layer_name}/items")},
                {"rel": "collection", "type": "application/json", "href": format!("/ogc/{ws}/collections/{layer_name}")},
            ],
        }),
    )
}

fn collection_json(
    ws: &str,
    name: &str,
    layer: &crate::layer::Layer,
    vector: Option<&crate::vector::VectorLayer>,
) -> Value {
    let mut out = json!({
        "id": name,
        "title": name,
        "description": "",
        "links": [
            {"rel": "self", "type": "application/json", "href": format!("/ogc/{ws}/collections/{name}")},
            {"rel": "items", "type": "application/geo+json", "href": format!("/ogc/{ws}/collections/{name}/items")},
        ],
        "itemType": "feature",
    });
    if let Some(bounds) = layer.bounds_lonlat() {
        out["extent"] = json!({"spatial": {"bbox": [bounds]}});
    }
    if let Some(vector) = vector {
        out["numberOfFeatures"] = json!(vector.feature_count());
    }
    out
}

fn parse_bbox(raw: &str) -> Result<[f64; 4], &'static str> {
    let nums: Vec<f64> = raw
        .split(',')
        .filter_map(|s| s.trim().parse::<f64>().ok())
        .collect();
    let bbox = match nums.as_slice() {
        [minx, miny, maxx, maxy] => [*minx, *miny, *maxx, *maxy],
        [minx, miny, _, maxx, maxy, _] => [*minx, *miny, *maxx, *maxy],
        _ => return Err("bbox must be minLon,minLat,maxLon,maxLat"),
    };
    if !bbox.iter().all(|v| v.is_finite()) || bbox[0] > bbox[2] || bbox[1] > bbox[3] {
        return Err("invalid bbox");
    }
    Ok(bbox)
}

fn json_response(status: StatusCode, content_type: &'static str, value: Value) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, content_type.to_string()),
            (header::CONTENT_DISPOSITION, "inline".to_string()),
        ],
        value.to_string(),
    )
        .into_response()
}
