use std::sync::Arc;

use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use axum::Json;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::config::workspace;
use super::super::AppState;

const UPLOAD_EXTENSIONS: &[&str] = &[
    "tif", "tiff", "gpkg", "geojson", "json", "shp", "shx", "dbf", "prj", "cpg", "qix", "sbn",
    "sbx",
];

fn sanitize_filename(raw: &str) -> Option<String> {
    let name = raw.rsplit(['/', '\\']).next().unwrap_or("").trim();
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.starts_with('.') {
        return None;
    }
    Some(cleaned)
}

pub(crate) async fn upload_files(
    State(state): State<Arc<AppState>>,
    Path(ws_name): Path<String>,
    mut multipart: Multipart,
) -> Response {
    if workspace::validate_name(&ws_name).is_err() {
        return (StatusCode::BAD_REQUEST, "invalid workspace name").into_response();
    }
    let ws_dir = state.root.join(&ws_name);
    if !ws_dir.is_dir() || !state.registry.read().await.contains_key(&ws_name) {
        return (StatusCode::NOT_FOUND, "unknown workspace").into_response();
    }
    let data_dir = ws_dir.join("data");
    if let Err(err) = std::fs::create_dir_all(&data_dir) {
        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
    }
    let mut saved = Vec::new();
    loop {
        let field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            Err(err) => {
                return (StatusCode::BAD_REQUEST, format!("upload failed: {err}")).into_response();
            }
        };
        let Some(raw_name) = field.file_name().map(str::to_string) else {
            continue;
        };
        let Some(mut name) = sanitize_filename(&raw_name) else {
            return (
                StatusCode::BAD_REQUEST,
                format!("invalid file name {raw_name:?}"),
            )
                .into_response();
        };
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !UPLOAD_EXTENSIONS.contains(&ext.as_str()) {
            return (
                StatusCode::BAD_REQUEST,
                format!(
                    "unsupported file extension .{ext}; supported: {}",
                    UPLOAD_EXTENSIONS.join(", ")
                ),
            )
                .into_response();
        }
        // Avoid clobbering existing uploads: append a numeric suffix when needed.
        let mut target = data_dir.join(&name);
        if target.exists() {
            let (stem, ext) = name
                .rsplit_once('.')
                .map(|(s, e)| (s.to_string(), e.to_string()))
                .unwrap();
            let mut n = 1;
            loop {
                let candidate = format!("{stem}-{n}.{ext}");
                if !data_dir.join(&candidate).exists() {
                    name = candidate;
                    target = data_dir.join(&name);
                    break;
                }
                n += 1;
            }
        }
        let mut file = match tokio::fs::File::create(&target).await {
            Ok(file) => file,
            Err(err) => {
                return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
            }
        };
        let mut size = 0u64;
        let mut field = field;
        loop {
            match field.chunk().await {
                Ok(Some(chunk)) => {
                    size += chunk.len() as u64;
                    if let Err(err) = file.write_all(&chunk).await {
                        return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
                            .into_response();
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    return (
                        StatusCode::BAD_REQUEST,
                        format!("upload interrupted: {err}"),
                    )
                        .into_response();
                }
            }
        }
        if let Err(err) = file.flush().await {
            return (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response();
        }
        saved.push(json!({
            "name": name,
            "path": format!("data/{name}"),
            "size": size,
        }));
    }
    if saved.is_empty() {
        return (StatusCode::BAD_REQUEST, "no files were uploaded").into_response();
    }
    tracing::info!(workspace = %ws_name, files = saved.len(), "files uploaded");
    Json(json!({ "files": saved })).into_response()
}

