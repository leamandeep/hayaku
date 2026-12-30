mod admin;
mod api;
mod guard;
mod preview;
mod tiles;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const SESSION_TTL_SECONDS: u64 = 60 * 60 * 24 * 7;

#[derive(Clone)]
pub struct Session {
    pub username: String,
    pub expires_at: Instant,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct SavedSession {
    token: String,
    username: String,
    expires_at_unix: u64,
}

fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn load_sessions(state: &AppState) {
    let Ok(text) = std::fs::read_to_string(state.root.join("sessions.json")) else {
        return;
    };
    let Ok(saved) = serde_json::from_str::<Vec<SavedSession>>(&text) else {
        return;
    };
    let now = now_unix();
    if let Ok(mut sessions) = state.sessions.lock() {
        for item in saved {
            if item.expires_at_unix > now {
                sessions.insert(
                    item.token,
                    Session {
                        username: item.username,
                        expires_at: Instant::now() + Duration::from_secs(item.expires_at_unix - now),
                    },
                );
            }
        }
    }
}

pub fn save_sessions(state: &AppState) {
    let Ok(sessions) = state.sessions.lock() else {
        return;
    };
    let now_unix = now_unix();
    let now_instant = Instant::now();
    let saved: Vec<SavedSession> = sessions
        .iter()
        .filter_map(|(token, session)| {
            let remaining = session.expires_at.saturating_duration_since(now_instant).as_secs();
            (remaining > 0).then(|| SavedSession {
                token: token.clone(),
                username: session.username.clone(),
                expires_at_unix: now_unix + remaining,
            })
        })
        .collect();
    if let Ok(text) = serde_json::to_string(&saved) {
        let _ = std::fs::write(state.root.join("sessions.json"), text);
    }
}

use axum::extract::{DefaultBodyLimit, Request};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{get, post};
use axum::Router;
use tokio::sync::RwLock;

use crate::config::settings::Settings;
use crate::config::workspace::Workspace;

pub use api::reload_settings;
pub use crate::tiles::cache::TileCache;

/// Process-lifetime counters exposed at `/metrics`.
#[derive(Default)]
pub struct Metrics {
    pub requests: AtomicU64,
    pub tile_cache_hits: AtomicU64,
    pub tile_cache_misses: AtomicU64,
    pub tiles_rendered: AtomicU64,
    pub auth_failures: AtomicU64,
}

pub struct AppState {
    pub root: PathBuf,
    pub registry: RwLock<std::collections::HashMap<String, Arc<Workspace>>>,
    pub port: u16,
    pub cache: Mutex<TileCache>,
    pub limiter: std::sync::RwLock<Arc<tokio::sync::Semaphore>>,
    pub started: Instant,
    pub settings: std::sync::RwLock<Settings>,
    pub settings_path: PathBuf,
    pub metrics: Metrics,
    /// In-memory login sessions: cookie token -> session with expiry.
    pub sessions: Mutex<HashMap<String, Session>>,
}

impl AppState {
    pub fn clear_cache(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
        crate::tiles::cache::disk_clear(&self.root, "");
    }

    /// Resolve the configured account database path against the workspaces root.
    pub fn auth_db_path(&self) -> PathBuf {
        let configured = self
            .settings
            .read()
            .map(|s| s.auth.database.trim().to_string())
            .unwrap_or_default();
        let configured = if configured.is_empty() {
            "auth.sqlite".to_string()
        } else {
            configured
        };
        let path = PathBuf::from(&configured);
        if path.is_absolute() {
            path
        } else {
            self.root.join(path)
        }
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    let guard_state = state.clone();
    let log_state = state.clone();
    Router::new()
        .route("/health", get(api::health))
        .route("/api/status", get(api::api_status))
        .route("/api/update", get(api::check_update))
        .route("/api/reload", post(api::api_reload))
        .route(
            "/api/settings/config",
            get(api::get_settings_config).put(api::put_settings_config),
        )
        .route("/api/logs", get(api::get_logs))
        .route("/api/cache", get(tiles::cache_status).delete(tiles::cache_clear))
        .route(
            "/api/cache/{ws}/{layer}",
            axum::routing::delete(tiles::cache_clear_layer),
        )
        .route("/api/cache/seed", post(tiles::cache_seed))
        .route("/metrics", get(api::metrics))
        .route(
            "/api/accounts",
            get(api::list_accounts).post(api::create_account),
        )
        .route(
            "/api/accounts/{id}",
            axum::routing::put(api::update_account).delete(api::delete_account),
        )
        .route("/api/accounts/login", post(api::login_account))
        .route("/api/accounts/logout", post(api::logout_account))
        .route("/api/accounts/password", post(api::change_password))
        .route("/api/auth/me", get(api::auth_me))
        .route(
            "/api/workspaces",
            get(api::list_workspaces).post(api::create_workspace),
        )
        .route(
            "/api/workspaces/{ws}",
            get(api::get_workspace)
                .put(api::update_workspace)
                .delete(api::delete_workspace),
        )
        .route(
            "/api/workspaces/{ws}/config",
            get(api::get_config).put(api::put_config),
        )
        .route(
            "/api/workspaces/{ws}/layers",
            get(api::list_layers_ws).post(api::create_layer),
        )
        .route(
            "/api/workspaces/{ws}/layers/{layer}",
            axum::routing::put(api::update_layer).delete(api::delete_layer),
        )
        .route(
            "/api/workspaces/{ws}/layers/{layer}/style/import",
            post(api::import_sld),
        )
        .route(
            "/api/workspaces/{ws}/layers/{layer}/style/export",
            get(api::export_sld),
        )
        .route("/api/layers", get(api::list_layers))
        .route(
            "/api/workspaces/{ws}/upload",
            post(api::upload_files).layer(DefaultBodyLimit::max(1024 * 1024 * 1024)),
        )
        .route("/w/{ws}", get(preview::preview))
        .route("/w/{ws}/", get(preview::preview))
        .route("/w/{ws}/tiles/{layer}/{z}/{x}/{y}", get(tiles::tile))
        .route("/tms/{ws}/{layer}/{z}/{x}/{y}", get(tiles::tms_tile))
        .route("/w/{ws}/query/{layer}", get(api::query_layer))
        .route("/ogc/{ws}", get(api::landing))
        .route("/ogc/{ws}/collections", get(api::collections))
        .route("/ogc/{ws}/collections/{layer}", get(api::collection))
        .route("/ogc/{ws}/collections/{layer}/items", get(api::items))
        .route("/ows/{ws}/wms", get(crate::ogc::wms::handle))
        .route("/ows/{ws}/wmts", get(crate::ogc::wmts::handle))
        .route("/ows/{ws}/wfs", get(crate::ogc::wfs::handle))
        .route("/ows/{ws}/wcs", get(crate::ogc::wcs::handle))
        .route("/admin", get(admin::index))
        .route("/admin/", get(admin::index))
        .route("/admin/{*rest}", get(admin::path))
        .layer(middleware::from_fn_with_state(guard_state, guard::data_guard))
        .layer(middleware::from_fn_with_state(log_state, log_request))
        .with_state(state)
}

async fn log_request(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    state.metrics.requests.fetch_add(1, Ordering::Relaxed);
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert("x-content-type-options", axum::http::HeaderValue::from_static("nosniff"));
    headers.insert("x-frame-options", axum::http::HeaderValue::from_static("DENY"));
    headers.insert("referrer-policy", axum::http::HeaderValue::from_static("no-referrer"));
    let status = response.status().as_u16();
    let quiet = path.starts_with("/w/")
        || path.starts_with("/tms/")
        || path.starts_with("/admin/app/")
        || path == "/admin/styles.css";
    if quiet {
        tracing::debug!(method = %method, path = %path, status, "request");
    } else {
        tracing::info!(method = %method, path = %path, status, "request");
    }
    response
}

