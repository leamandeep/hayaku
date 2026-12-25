mod admin;
mod api;
mod guard;
mod preview;
mod tiles;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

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

pub struct AppState {
    pub root: PathBuf,
    pub registry: RwLock<std::collections::HashMap<String, Arc<Workspace>>>,
    pub port: u16,
    pub cache: Mutex<TileCache>,
    pub limiter: std::sync::RwLock<Arc<tokio::sync::Semaphore>>,
    pub started: Instant,
    pub settings: std::sync::RwLock<Settings>,
    pub settings_path: PathBuf,
}

impl AppState {
    pub fn clear_cache(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.clear();
        }
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    let guard_state = state.clone();
    Router::new()
        .route("/health", get(api::health))
        .route("/api/status", get(api::api_status))
        .route("/api/reload", post(api::api_reload))
        .route(
            "/api/settings/config",
            get(api::get_settings_config).put(api::put_settings_config),
        )
        .route("/api/logs", get(api::get_logs))
        .route(
            "/api/workspaces",
            get(api::list_workspaces).post(api::create_workspace),
        )
        .route(
            "/api/workspaces/{ws}",
            get(api::get_workspace).delete(api::delete_workspace),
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
        .layer(middleware::from_fn(log_request))
        .with_state(state)
}

async fn log_request(req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let response = next.run(req).await;
    let status = response.status().as_u16();
    let quiet = path.starts_with("/w/")
        || path.starts_with("/admin/app/")
        || path == "/admin/styles.css";
    if quiet {
        tracing::debug!(method = %method, path = %path, status, "request");
    } else {
        tracing::info!(method = %method, path = %path, status, "request");
    }
    response
}

