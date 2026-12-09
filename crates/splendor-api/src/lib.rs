//! Local HTTP review transport. Write endpoints require same-origin and a session token.
use axum::{
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use splendor_operations::Engine;
use splendor_security::ViewerSecurityConfig;
use std::sync::Arc;
#[derive(Clone)]
pub struct AppState {
    pub engine: Arc<Engine>,
    pub security: Arc<ViewerSecurityConfig>,
}
fn value(h: &HeaderMap, key: &str) -> Option<String> {
    h.get(key).and_then(|s| s.to_str().ok()).map(str::to_owned)
}
async fn guard(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let h = req.headers();
    let host = value(h, "host");
    if s.security.verify_host(host.as_deref()).is_err() {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !matches!(req.method().as_str(), "GET" | "HEAD") {
        let origin = value(h, "origin");
        let token = value(h, "x-splendor-session");
        // Browser writes must have an exact same-origin authority (including port).
        if origin.as_ref().is_some_and(|o| {
            o.strip_prefix("http://")
                .or_else(|| o.strip_prefix("https://"))
                != host.as_deref()
        }) || s
            .security
            .verify_write_request(host.as_deref(), origin.as_deref(), token.as_deref())
            .is_err()
        {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let mut response = next.run(req).await;
    response.headers_mut().insert(header::CONTENT_SECURITY_POLICY, "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; connect-src 'self'; img-src 'self' data: blob:; object-src 'none'; base-uri 'none'".parse().unwrap());
    response
        .headers_mut()
        .insert("x-content-type-options", "nosniff".parse().unwrap());
    response
}
pub fn router(engine: Arc<Engine>, security: ViewerSecurityConfig) -> Router {
    let state = AppState {
        engine,
        security: Arc::new(security),
    };
    Router::new()
        .route("/", get(index))
        .route("/viewer.js", get(js))
        .route("/viewer.css", get(css))
        .route("/api/v1/session", get(session))
        .route("/api/v1/tools/{name}", post(invoke))
        .route("/api/v1/bundles", get(bundles))
        .route("/api/v1/bundles/{asset}/{file}", get(bundle_file))
        .layer(DefaultBodyLimit::max(1_048_576))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}
async fn index() -> Html<&'static str> {
    Html(include_str!("../../../viewer/bundle/index.html"))
}
async fn js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript")],
        include_str!("../../../viewer/bundle/viewer.js"),
    )
}
async fn css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css")],
        include_str!("../../../viewer/bundle/viewer.css"),
    )
}
async fn session(State(s): State<AppState>) -> Json<Value> {
    Json(json!({"token": s.security.session_token}))
}
async fn invoke(
    State(s): State<AppState>,
    Path(name): Path<String>,
    Json(args): Json<Value>,
) -> Response {
    match tokio::task::spawn_blocking(move || s.engine.invoke(&name, args)).await {
        Ok(result) => Json(result).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
async fn bundles(State(s): State<AppState>) -> Response {
    match s.engine.store.list_review_bundles() {
        Ok(b) => Json(b).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}
async fn bundle_file(
    State(s): State<AppState>,
    Path((asset, file)): Path<(String, String)>,
) -> Response {
    let media = match file.as_str() {
        "manifest.json" | "report.json" => "application/json",
        "model.glb" => "model/gltf-binary",
        "contact_sheet.svg" => "image/svg+xml",
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    match s.engine.store.read_bundle_file(&asset, &file) {
        Ok(bytes) => ([(header::CONTENT_TYPE, media)], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
