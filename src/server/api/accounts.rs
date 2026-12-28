use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::accounts::{self, AccountError};
use super::super::guard::CurrentUser;
use super::super::{AppState, Session, SESSION_TTL_SECONDS};

const SESSION_COOKIE: &str = "hayaku_session";
const SESSION_MAX_AGE: u64 = SESSION_TTL_SECONDS;

#[derive(Deserialize)]
pub(crate) struct Credentials {
    username: String,
    password: String,
}

#[derive(Deserialize)]
pub(crate) struct CreateBody {
    username: String,
    password: String,
    #[serde(default)]
    permissions: BTreeMap<String, String>,
    #[serde(default)]
    workspaces: Vec<String>,
    #[serde(default)]
    layers: Vec<String>,
}

#[derive(Deserialize)]
pub(crate) struct UpdateBody {
    permissions: Option<BTreeMap<String, String>>,
    workspaces: Option<Vec<String>>,
    layers: Option<Vec<String>>,
}

#[derive(Deserialize)]
pub(crate) struct PasswordBody {
    current_password: String,
    new_password: String,
}

fn error_response(err: AccountError) -> Response {
    let status = match err {
        AccountError::AlreadyExists => StatusCode::CONFLICT,
        AccountError::InvalidUsername
        | AccountError::WeakPassword
        | AccountError::InvalidPassword => StatusCode::BAD_REQUEST,
        AccountError::NotFound => StatusCode::NOT_FOUND,
        AccountError::Database(_) => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, Json(json!({ "error": err.to_string() }))).into_response()
}

fn session_cookie(token: &str) -> String {
    format!("{SESSION_COOKIE}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={SESSION_MAX_AGE}")
}

fn clear_cookie() -> String {
    format!("{SESSION_COOKIE}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0")
}

pub(crate) async fn auth_me(user: Option<Extension<CurrentUser>>) -> Response {
    match user {
        Some(Extension(CurrentUser(account))) => Json(json!({
            "username": account.username,
            "role": account.role,
            "permissions": account.permissions,
        }))
        .into_response(),
        None => (StatusCode::UNAUTHORIZED, Json(json!({ "error": "not signed in" }))).into_response(),
    }
}

pub(crate) async fn list_accounts(State(state): State<Arc<AppState>>) -> Response {
    let db_path = state.auth_db_path();
    let registry = state.registry.read().await;
    let mut workspaces: Vec<serde_json::Value> = registry
        .values()
        .map(|ws| {
            let mut layers: Vec<&String> = ws.layers.keys().collect();
            layers.sort();
            json!({"name": ws.name, "layers": layers})
        })
        .collect();
    workspaces.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    drop(registry);
    match accounts::list_accounts(&db_path) {
        Ok(users) => Json(json!({
            "database": db_path.display().to_string(),
            "services": accounts::SERVICES,
            "workspaces": workspaces,
            "users": users,
        }))
        .into_response(),
        Err(err) => error_response(err),
    }
}

pub(crate) async fn create_account(
    State(state): State<Arc<AppState>>,
    Json(body): Json<CreateBody>,
) -> Response {
    let db_path = state.auth_db_path();
    match accounts::create_user(
        &db_path,
        &body.username,
        &body.password,
        body.permissions,
        body.workspaces,
        body.layers,
    ) {
        Ok(account) => {
            tracing::info!(username = %account.username, "local account created");
            (StatusCode::CREATED, Json(account)).into_response()
        }
        Err(err) => error_response(err),
    }
}

pub(crate) async fn update_account(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(body): Json<UpdateBody>,
) -> Response {
    let db_path = state.auth_db_path();
    match accounts::update_access(
        &db_path,
        id,
        body.permissions,
        body.workspaces,
        body.layers,
    ) {
        Ok(account) => {
            tracing::info!(username = %account.username, "account permissions updated");
            Json(account).into_response()
        }
        Err(err) => error_response(err),
    }
}

pub(crate) async fn delete_account(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> Response {
    match accounts::delete_user(&state.auth_db_path(), id) {
        Ok(username) => {
            if let Ok(mut sessions) = state.sessions.lock() {
                sessions.retain(|_, session| session.username != username);
            }
            super::super::save_sessions(&state);
            tracing::info!(username = %username, "local account deleted");
            Json(json!({ "ok": true })).into_response()
        }
        Err(err) => error_response(err),
    }
}

pub(crate) async fn login_account(
    State(state): State<Arc<AppState>>,
    Json(body): Json<Credentials>,
) -> Response {
    let Some(account) = accounts::authenticate(&state.auth_db_path(), &body.username, &body.password) else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "invalid username or password" })))
            .into_response();
    };
    let token = accounts::new_session_token();
    if let Ok(mut sessions) = state.sessions.lock() {
        let now = Instant::now();
        sessions.retain(|_, session| session.expires_at > now);
        sessions.insert(
            token.clone(),
            Session {
                username: account.username.clone(),
                expires_at: now + Duration::from_secs(SESSION_TTL_SECONDS),
            },
        );
    }
    super::super::save_sessions(&state);
    tracing::info!(username = %account.username, "user signed in");
    let mut response = Json(json!({
        "ok": true,
        "username": account.username,
        "role": account.role,
        "permissions": account.permissions,
        "token": token,
    }))
    .into_response();
    if let Ok(value) = header::HeaderValue::from_str(&session_cookie(&token)) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    response
}

pub(crate) async fn logout_account(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Response {
    let token = crate::server::guard::session_token(&headers).or_else(|| {
        headers
            .get("x-session-token")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    });
    if let Some(token) = token {
        if let Ok(mut sessions) = state.sessions.lock() {
            sessions.remove(&token);
        }
        super::super::save_sessions(&state);
    }
    let mut response = Json(json!({ "ok": true })).into_response();
    if let Ok(value) = header::HeaderValue::from_str(&clear_cookie()) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    response
}

pub(crate) async fn change_password(
    State(state): State<Arc<AppState>>,
    Extension(CurrentUser(account)): Extension<CurrentUser>,
    Json(body): Json<PasswordBody>,
) -> Response {
    match accounts::change_password(
        &state.auth_db_path(),
        &account.username,
        &body.current_password,
        &body.new_password,
    ) {
        Ok(()) => {
            let token = accounts::new_session_token();
            if let Ok(mut sessions) = state.sessions.lock() {
                sessions.retain(|_, session| session.username != account.username);
                sessions.insert(
                    token.clone(),
                    Session {
                        username: account.username.clone(),
                        expires_at: Instant::now() + Duration::from_secs(SESSION_TTL_SECONDS),
                    },
                );
            }
            super::super::save_sessions(&state);
            tracing::info!(username = %account.username, "password changed");
            let mut response = Json(json!({ "ok": true, "token": token })).into_response();
            if let Ok(value) = header::HeaderValue::from_str(&session_cookie(&token)) {
                response.headers_mut().insert(header::SET_COOKIE, value);
            }
            response
        }
        Err(err) => error_response(err),
    }
}
