use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use std::sync::Arc;
use tower::ServiceExt;
#[tokio::test]
async fn http_host_origin_session_and_csp() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(splendor_operations::Engine::open(dir.path()).unwrap());
    let security = splendor_security::ViewerSecurityConfig::default();
    let token = security.session_token.clone();
    let app = splendor_api::router(engine, security);
    let foreign = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .header("host", "evil.invalid")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::FORBIDDEN);
    let index = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .header("host", "127.0.0.1:3210")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(index.status(), StatusCode::OK);
    assert!(index.headers().contains_key("content-security-policy"));
    for (origin, auth, expected) in [
        ("http://evil.invalid", "", 403),
        ("http://127.0.0.1:3211", token.as_str(), 403),
        ("http://127.0.0.1:3210", "", 403),
        ("http://127.0.0.1:3210", token.as_str(), 200),
    ] {
        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/tools/scene.create")
            .header("host", "127.0.0.1:3210")
            .header("origin", origin)
            .header("x-splendor-session", auth)
            .header("content-type", "application/json")
            .body(Body::from("{\"id\":\"security_scene\"}"))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(req).await.unwrap().status().as_u16(),
            expected
        );
    }
}
