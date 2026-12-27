use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::config::find_layer_ref;
use super::AppState;

pub(super) async fn data_guard(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    if path == "/health" {
        return next.run(req).await;
    }
    let is_data = path.starts_with("/w/")
        || path.starts_with("/tms/")
        || path.starts_with("/ogc/")
        || path.starts_with("/ows/");

    let auth_enabled = state
        .settings
        .read()
        .map(|s| s.auth.enabled)
        .unwrap_or(false);
    if auth_enabled {
        // Data routes may be public by config; admin UI and /api always require auth.
        let allowed = is_data && is_public(&state, &path).await;
        if !allowed && !authorized(&state, req.headers()) {
            state.metrics.auth_failures.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, "Basic realm=\"Hayaku\"")],
                "authentication required",
            )
                .into_response();
        }
    }

    if !is_data {
        return next.run(req).await;
    }

    let semaphore = match state.limiter.read() {
        Ok(limiter) => limiter.clone(),
        Err(_) => {
            return (StatusCode::SERVICE_UNAVAILABLE, "concurrency limiter unavailable")
                .into_response();
        }
    };
    let _permit = match semaphore.acquire_owned().await {
        Ok(permit) => permit,
        Err(_) => {
            return (StatusCode::SERVICE_UNAVAILABLE, "server is shutting down").into_response();
        }
    };
    next.run(req).await
}

async fn is_public(state: &AppState, path: &str) -> bool {
    let (ws_name, layer_name) = route_target(path);
    if ws_name.is_empty() {
        return true;
    }
    let registry = state.registry.read().await;
    let Some(workspace) = registry.get(ws_name) else {
        return true;
    };
    if !workspace.config.access.public {
        return false;
    }
    if path.starts_with("/ows/") {
        return !has_private_layer(&workspace.config.layers);
    }
    if layer_name.is_none() && path.starts_with("/ogc/") && path.ends_with("/collections") {
        return !has_private_layer(&workspace.config.layers);
    }
    match layer_name {
        Some(name) => find_layer_ref(&workspace.config.layers, name).is_none_or(|lc| lc.access.public),
        None => true,
    }
}

fn has_private_layer(layers: &[crate::config::LayerConfig]) -> bool {
    layers
        .iter()
        .any(|layer| !layer.access.public || has_private_layer(&layer.layers))
}

fn route_target(path: &str) -> (&str, Option<&str>) {
    if let Some(rest) = path.strip_prefix("/w/") {
        let parts: Vec<&str> = rest.split('/').collect();
        let ws = parts.first().copied().unwrap_or("");
        let layer = match parts.get(1).copied() {
            Some("tiles") | Some("query") => parts.get(2).copied(),
            _ => None,
        };
        return (ws, layer);
    }
    if let Some(rest) = path.strip_prefix("/tms/") {
        let parts: Vec<&str> = rest.split('/').collect();
        let ws = parts.first().copied().unwrap_or("");
        let layer = parts.get(1).copied();
        return (ws, layer);
    }
    if let Some(rest) = path.strip_prefix("/ogc/") {
        let parts: Vec<&str> = rest.split('/').collect();
        let ws = parts.first().copied().unwrap_or("");
        let layer = if parts.get(1) == Some(&"collections") {
            parts.get(2).copied()
        } else {
            None
        };
        return (ws, layer);
    }
    if let Some(rest) = path.strip_prefix("/ows/") {
        let ws = rest.split('/').next().unwrap_or("");
        return (ws, None);
    }
    ("", None)
}

fn authorized(state: &AppState, headers: &HeaderMap) -> bool {
    let Ok(settings) = state.settings.read() else {
        return false;
    };
    let auth = &settings.auth;
    if !auth.enabled {
        return true;
    }
    let key_matches = |candidate: &str| {
        auth.api_keys
            .iter()
            .any(|key| !key.is_empty() && constant_time_eq(key.as_bytes(), candidate.as_bytes()))
    };
    if let Some(key) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        if key_matches(key.trim()) {
            return true;
        }
    }
    if let Some(value) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(token) = value
            .strip_prefix("Bearer ")
            .or_else(|| value.strip_prefix("bearer "))
        {
            if key_matches(token.trim()) {
                return true;
            }
        }
        if let Some(encoded) = value
            .strip_prefix("Basic ")
            .or_else(|| value.strip_prefix("basic "))
        {
            let Some(decoded) = decode_base64(encoded.trim()) else {
                return false;
            };
            let decoded = String::from_utf8_lossy(&decoded);
            let Some((user, pass)) = decoded.split_once(':') else {
                return false;
            };
            if !pass.is_empty() && !auth.password.is_empty() {
                let user_ok = constant_time_eq(auth.username.as_bytes(), user.as_bytes());
                let pass_ok = constant_time_eq(auth.password.as_bytes(), pass.as_bytes());
                if user_ok && pass_ok {
                    return true;
                }
            }
            return crate::accounts::verify_account(&state.auth_db_path(), user, pass);
        }
    }
    false
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= (x ^ y) as usize;
    }
    diff == 0
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u32;
    for byte in input.bytes() {
        if byte == b'=' {
            break;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_basic_credentials() {
        assert_eq!(decode_base64("YWRtaW46c2VjcmV0").unwrap(), b"admin:secret");
        assert!(decode_base64("!!not-base64!!").is_none());
    }

    #[test]
    fn extracts_workspace_and_layer_from_data_paths() {
        assert_eq!(
            route_target("/w/demo/tiles/roads/1/2/3.png"),
            ("demo", Some("roads"))
        );
        assert_eq!(route_target("/w/demo"), ("demo", None));
        assert_eq!(
            route_target("/ogc/demo/collections/roads/items"),
            ("demo", Some("roads"))
        );
        assert_eq!(route_target("/ogc/demo/collections"), ("demo", None));
    }

    #[test]
    fn compares_without_early_exit_branching() {
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(!constant_time_eq(b"secret", b"secrex"));
        assert!(!constant_time_eq(b"secret", b"secret-longer"));
    }
}
