use axum::Json;
use serde_json::json;

pub(crate) async fn get_logs() -> Json<serde_json::Value> {
    Json(json!({ "entries": crate::logs::entries() }))
}
