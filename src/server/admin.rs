use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse, Response};

const MODULES: &[(&str, &str)] = &[
    ("main.js", include_str!("../../web/app/main.js")),
    ("api.js", include_str!("../../web/app/api.js")),
    ("utils.js", include_str!("../../web/app/utils.js")),
    ("nav.js", include_str!("../../web/app/nav.js")),
    ("style-editor.js", include_str!("../../web/app/style-editor.js")),
    ("ui.js", include_str!("../../web/app/ui.js")),
    ("pages/welcome.js", include_str!("../../web/app/pages/welcome.js")),
    ("pages/status.js", include_str!("../../web/app/pages/status.js")),
    ("pages/about.js", include_str!("../../web/app/pages/about.js")),
    ("pages/placeholders.js", include_str!("../../web/app/pages/placeholders.js")),
    ("pages/workspaces.js", include_str!("../../web/app/pages/workspaces.js")),
    ("pages/workspace-edit.js", include_str!("../../web/app/pages/workspace-edit.js")),
    ("pages/layers.js", include_str!("../../web/app/pages/layers.js")),
    ("pages/layer-edit.js", include_str!("../../web/app/pages/layer-edit.js")),
    ("pages/layer-groups.js", include_str!("../../web/app/pages/layer-groups.js")),
    ("pages/stores.js", include_str!("../../web/app/pages/stores.js")),
    ("pages/preview.js", include_str!("../../web/app/pages/preview.js")),
    ("pages/logs.js", include_str!("../../web/app/pages/logs.js")),
    ("pages/services.js", include_str!("../../web/app/pages/services.js")),
    ("pages/settings.js", include_str!("../../web/app/pages/settings.js")),
    ("pages/login.js", include_str!("../../web/app/pages/login.js")),
];

pub(super) async fn index() -> Html<&'static str> {
    Html(include_str!("../../web/index.html"))
}

pub(super) async fn path(Path(rest): Path<String>) -> Response {
    if rest == "styles.css" {
        return (
            [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
            include_str!("../../web/styles.css"),
        )
            .into_response();
    }
    if let Some(module) = rest.strip_prefix("app/") {
        if let Some((_, body)) = MODULES.iter().find(|(name, _)| *name == module) {
            return (
                [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                *body,
            )
                .into_response();
        }
        return (StatusCode::NOT_FOUND, "module not found").into_response();
    }
    index().await.into_response()
}
