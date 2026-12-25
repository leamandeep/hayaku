use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::accounts::{self, AccountError};
use super::super::AppState;

#[derive(Deserialize)]
pub(crate) struct Credentials {
    username: String,
    password: String,
}

fn error_response(err: AccountError) -> Response {
    let status = match err {
        AccountError::AlreadyExists => StatusCode::CONFLICT,
        AccountError::InvalidUsername | AccountError::WeakPassword => StatusCode::BAD_REQUEST,
        AccountError::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, Json(json!({ "error": err.to_string() }))).into_response()
}

pub(crate) async fn list_accounts(State(state): State<Arc<AppState>>) -> Response {
    let db_path = state.auth_db_path();
    match accounts::list_accounts(&db_path) {
        Ok(users) => Json(json!({
            "database": db_path.display().to_string(),
            "users": users,
        }))
        .into_response(),
        Err(err) => error_response(err),
    }
}

pub(crate) async fn create_account(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Credentials>,
) -> Response {
    let db_path = state.auth_db_path();
    match accounts::create_account(&db_path, &body.username, &body.password) {
        Ok(account) => {
            tracing::info!(username = %account.username, "local account created");
            (StatusCode::CREATED, Json(account)).into_response()
        }
        Err(err) => error_response(err),
    }
}

pub(crate) async fn login_account(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Credentials>,
) -> Response {
    if accounts::verify_account(&state.auth_db_path(), &body.username, &body.password) {
        Json(json!({ "ok": true, "username": body.username.trim() })).into_response()
    } else {
        (StatusCode::UNAUTHORIZED, Json(json!({ "error": "invalid username or password" })))
            .into_response()
    }
}
