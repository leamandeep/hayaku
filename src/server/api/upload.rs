use std::io::{Cursor, Read};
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

fn unique_target(data_dir: &std::path::Path, name: &str) -> (String, std::path::PathBuf) {
    let target = data_dir.join(name);
    if !target.exists() {
        return (name.to_string(), target);
    }
    let (stem, ext) = name
        .rsplit_once('.')
        .map(|(s, e)| (s.to_string(), e.to_string()))
        .unwrap_or_else(|| (name.to_string(), String::new()));
    let mut n = 1;
    loop {
        let candidate = if ext.is_empty() { format!("{stem}-{n}") } else { format!("{stem}-{n}.{ext}") };
        let path = data_dir.join(&candidate);
        if !path.exists() {
            return (candidate, path);
        }
        n += 1;
    }
}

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
        if ext == "zip" {
            let mut bytes = Vec::new();
            let mut field = field;
            loop {
                match field.chunk().await {
                    Ok(Some(chunk)) => bytes.extend_from_slice(&chunk),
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
            match extract_zip(&data_dir, &bytes) {
                Ok(files) => saved.extend(files),
                Err(msg) => return (StatusCode::BAD_REQUEST, msg).into_response(),
            }
            continue;
        }
        if !UPLOAD_EXTENSIONS.contains(&ext.as_str()) {
            return (
                StatusCode::BAD_REQUEST,
                format!(
                    "unsupported file extension .{ext}; supported: {}, zip",
                    UPLOAD_EXTENSIONS.join(", ")
                ),
            )
                .into_response();
        }
        // Avoid clobbering existing uploads: append a numeric suffix when needed.
        let (unique_name, target) = unique_target(&data_dir, &name);
        name = unique_name;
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

fn extract_zip(data_dir: &std::path::Path, bytes: &[u8]) -> Result<Vec<serde_json::Value>, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|err| format!("invalid zip file: {err}"))?;
    let mut entries: Vec<(usize, String)> = Vec::new();
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|err| format!("cannot read zip entry: {err}"))?;
        let raw = file.name().to_string();
        if file.is_dir() || raw.ends_with('/') {
            continue;
        }
        let normalized = raw.replace('\\', "/");
        if normalized.starts_with("__MACOSX/") || normalized.split('/').any(|part| part == "__MACOSX") {
            continue;
        }
        let Some(name) = sanitize_filename(&raw) else { continue };
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !UPLOAD_EXTENSIONS.contains(&ext.as_str()) {
            return Err(format!(
                "zip contains unsupported file {name:?} (.{ext}); supported: {}",
                UPLOAD_EXTENSIONS.join(", ")
            ));
        }
        entries.push((i, name));
    }
    if entries.is_empty() {
        return Err("zip contains no supported files".into());
    }
    let mut saved = Vec::new();
    for (index, original) in entries {
        let mut file = archive.by_index(index).map_err(|err| format!("cannot read zip entry: {err}"))?;
        let (name, target) = unique_target(data_dir, &original);
        let mut out = std::fs::File::create(&target).map_err(|err| format!("cannot write {name}: {err}"))?;
        let mut content = Vec::new();
        file.read_to_end(&mut content).map_err(|err| format!("cannot decompress {original}: {err}"))?;
        std::io::Write::write_all(&mut out, &content).map_err(|err| format!("cannot write {name}: {err}"))?;
        saved.push(json!({
            "name": name,
            "path": format!("data/{name}"),
            "size": content.len() as u64,
        }));
    }
    Ok(saved)
}

