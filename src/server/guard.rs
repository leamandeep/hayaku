use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{Method, header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::accounts::{self, Account};
use crate::config::find_layer_ref;
use super::AppState;

#[derive(Clone)]
pub(crate) struct CurrentUser(pub Account);

pub(super) async fn data_guard(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    let query = req.uri().query().unwrap_or("").to_string();
    let method = req.method().clone();
    if path == "/health" {
        return next.run(req).await;
    }

    // The admin app shell and its assets load without auth so the login screen can render.
    if method == Method::GET && (path == "/admin" || path == "/admin/" || path.starts_with("/admin/")) {
        return next.run(req).await;
    }

    let account = resolve_account(&state, req.headers());
    if let Some(account) = &account {
        req.extensions_mut().insert(CurrentUser(account.clone()));
    }

    let is_api = path.starts_with("/api/");
    let public_api = (path == "/api/accounts/login" && method == Method::POST)
        || path == "/api/auth/me"
        || (path == "/api/accounts/logout" && method == Method::POST);
    if is_api && !public_api {
        let Some(account) = &account else {
            return unauthorized_json();
        };
        if is_admin_only(&path, &method) && !account.is_admin() {
            return (
                StatusCode::FORBIDDEN,
                axum::Json(json!({ "error": "administrator access required" })),
            )
                .into_response();
        }
        if !account.is_admin() {
            if let Some(ws) = api_workspace_target(&path) {
                if !account.can_access_workspace(ws) {
                    return (
                        StatusCode::FORBIDDEN,
                        axum::Json(json!({ "error": "workspace access denied" })),
                    )
                        .into_response();
                }
            }
        }
        return next.run(req).await;
    }
    if is_api || public_api {
        return next.run(req).await;
    }

    let is_data = path.starts_with("/w/")
        || path.starts_with("/tms/")
        || path.starts_with("/ogc/")
        || path.starts_with("/ows/");
    if !is_data {
        return next.run(req).await;
    }

    let auth_enabled = state.settings.read().map(|s| s.auth.enabled).unwrap_or(true);
    if !auth_enabled {
        return next.run(req).await;
    }

    let public = is_public(&state, &path).await;
    if !public {
        let Some(account) = &account else {
            state.metrics.auth_failures.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return (
                StatusCode::UNAUTHORIZED,
                [(header::WWW_AUTHENTICATE, "Basic realm=\"Hayaku\"")],
                axum::Json(json!({ "error": "authentication required" })),
            )
                .into_response();
        };
        if let Some(service) = service_for(&path) {
            let action = action_for(&method);
            let (workspace, path_layer) = route_target(&path);
            let workspace_opt = (!workspace.is_empty()).then_some(workspace);
            let requested_layers = match path_layer {
                Some(layer) => vec![layer.to_string()],
                None if path.starts_with("/ows/") => requested_layers(service, &query),
                None => Vec::new(),
            };
            let allowed = if requested_layers.is_empty() {
                account.allows_resource(service, action, workspace_opt, None)
            } else {
                requested_layers.iter().all(|layer| {
                    account.allows_resource(service, action, workspace_opt, Some(layer))
                })
            };
            if !allowed {
                state.metrics.auth_failures.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return (
                    StatusCode::FORBIDDEN,
                    axum::Json(json!({ "error": format!("no {action} access to {service} for this workspace/layer") })),
                )
                    .into_response();
            }
        }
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

fn unauthorized_json() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        axum::Json(json!({ "error": "authentication required" })),
    )
        .into_response()
}

fn is_admin_only(path: &str, method: &Method) -> bool {
    let is_read = matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS);
    if path == "/api/accounts/password" {
        return false;
    }
    if path == "/api/accounts" || path.starts_with("/api/accounts/") {
        return true;
    }
    if path.starts_with("/api/settings") || path.starts_with("/api/logs") {
        return true;
    }
    if path.starts_with("/api/workspaces/") && path.ends_with("/config") {
        return true;
    }
    // Mutating admin operations require an administrator; read-only views are open to signed-in users.
    !is_read
}

fn api_workspace_target(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("/api/workspaces/")?;
    let ws = rest.split('/').next().unwrap_or("");
    (!ws.is_empty()).then_some(ws)
}

fn action_for(method: &Method) -> &'static str {
    match *method {
        Method::POST | Method::PUT | Method::PATCH => "write",
        Method::DELETE => "delete",
        _ => "read",
    }
}

fn service_for(path: &str) -> Option<&'static str> {
    if let Some(rest) = path.strip_prefix("/ows/") {
        let mut parts = rest.split('/');
        let _workspace = parts.next();
        return match parts.next() {
            Some("wms") => Some("wms"),
            Some("wmts") => Some("wmts"),
            Some("wfs") => Some("wfs"),
            Some("wcs") => Some("wcs"),
            _ => None,
        };
    }
    if path.starts_with("/ogc/") {
        return Some("ogcapi");
    }
    if path.starts_with("/w/") || path.starts_with("/tms/") {
        return Some("tiles");
    }
    None
}

fn requested_layers(service: &str, query: &str) -> Vec<String> {
    let keys: &[&str] = match service {
        "wms" => &["layers", "layer"],
        "wfs" => &["typenames", "typename"],
        "wcs" => &["coverageid", "identifier"],
        "wmts" => &["layer"],
        _ => &[],
    };
    let mut out = Vec::new();
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if !keys.iter().any(|k| key.eq_ignore_ascii_case(k)) {
            continue;
        }
        for part in value.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let name = part.rsplit(':').next().unwrap_or(part);
            if !out.iter().any(|existing| existing == name) {
                out.push(name.to_string());
            }
        }
    }
    out
}

fn synthetic_admin(username: &str) -> Account {
    Account {
        id: 0,
        username: username.to_string(),
        role: "admin".into(),
        permissions: BTreeMap::new(),
        workspaces: Vec::new(),
        layers: Vec::new(),
        created_at: String::new(),
    }
}

fn resolve_account(state: &AppState, headers: &HeaderMap) -> Option<Account> {
    let token = session_token(headers).or_else(|| {
        headers
            .get("x-session-token")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    });
    if let Some(token) = token {
        let username = state.sessions.lock().ok().and_then(|mut sessions| {
            let expired = sessions
                .get(&token)
                .is_some_and(|s| s.expires_at <= std::time::Instant::now());
            if expired {
                sessions.remove(&token);
                return None;
            }
            sessions.get(&token).map(|s| s.username.clone())
        });
        if let Some(username) = username {
            if let Ok(Some(account)) = accounts::find_account(&state.auth_db_path(), &username) {
                return Some(account);
            }
        }
    }

    let auth = state.settings.read().ok()?.auth.clone();
    let key_matches = |candidate: &str| {
        auth.api_keys
            .iter()
            .any(|key| !key.is_empty() && constant_time_eq(key.as_bytes(), candidate.as_bytes()))
    };
    if let Some(key) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        if key_matches(key.trim()) {
            return Some(synthetic_admin("api-key"));
        }
    }
    if let Some(value) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(token) = value
            .strip_prefix("Bearer ")
            .or_else(|| value.strip_prefix("bearer "))
        {
            if key_matches(token.trim()) {
                return Some(synthetic_admin("api-key"));
            }
        }
        if let Some(encoded) = value
            .strip_prefix("Basic ")
            .or_else(|| value.strip_prefix("basic "))
        {
            let Some(decoded) = decode_base64(encoded.trim()) else {
                return None;
            };
            let decoded = String::from_utf8_lossy(&decoded);
            let Some((user, pass)) = decoded.split_once(':') else {
                return None;
            };
            if !pass.is_empty() && !auth.password.is_empty() {
                let user_ok = constant_time_eq(auth.username.as_bytes(), user.as_bytes());
                let pass_ok = constant_time_eq(auth.password.as_bytes(), pass.as_bytes());
                if user_ok && pass_ok {
                    return Some(synthetic_admin(&auth.username));
                }
            }
            return accounts::authenticate(&state.auth_db_path(), user, pass);
        }
    }
    None
}

pub(crate) fn session_token(headers: &HeaderMap) -> Option<String> {
    for value in headers.get_all(header::COOKIE) {
        let Ok(text) = value.to_str() else { continue };
        for part in text.split(';') {
            if let Some(token) = part.trim().strip_prefix("hayaku_session=") {
                if !token.is_empty() {
                    return Some(token.to_string());
                }
            }
        }
    }
    None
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
    fn maps_paths_to_services() {
        assert_eq!(service_for("/ows/demo/wms"), Some("wms"));
        assert_eq!(service_for("/ows/demo/wfs"), Some("wfs"));
        assert_eq!(service_for("/ogc/demo/collections"), Some("ogcapi"));
        assert_eq!(service_for("/w/demo/tiles/a/1/2/3.png"), Some("tiles"));
        assert_eq!(service_for("/api/status"), None);
    }

    #[test]
    fn extracts_requested_layers_from_query() {
        assert_eq!(
            requested_layers("wms", "SERVICE=WMS&LAYERS=demo%3Aroads,rivers"),
            vec!["roads", "rivers"]
        );
        assert_eq!(requested_layers("wfs", "TYPENAMES=roads"), vec!["roads"]);
        assert!(requested_layers("wmts", "SERVICE=WMTS&REQUEST=GetCapabilities").is_empty());
    }

    #[test]
    fn parses_session_cookie() {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, "a=1; hayaku_session=abc123; b=2".parse().unwrap());
        assert_eq!(session_token(&headers).as_deref(), Some("abc123"));
    }

    #[test]
    fn compares_without_early_exit_branching() {
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(!constant_time_eq(b"secret", b"secrex"));
        assert!(!constant_time_eq(b"secret", b"secret-longer"));
    }
}
