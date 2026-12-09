use std::{net::IpAddr, sync::Arc};
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut security = splendor_security::ViewerSecurityConfig::default();
    if let Ok(ip) = std::env::var("SPLENDOR_BIND") {
        security.bind_ip = ip.parse::<IpAddr>()?;
    }
    security.allow_non_loopback = std::env::var("SPLENDOR_ALLOW_REMOTE").as_deref() == Ok("1");
    if let Ok(host) = std::env::var("SPLENDOR_ALLOWED_HOST") {
        security.allowed_hosts.push(host);
    }
    security.validate_bind()?;
    let port: u16 = std::env::var("SPLENDOR_PORT")
        .unwrap_or_else(|_| "3210".into())
        .parse()?;
    let listener = tokio::net::TcpListener::bind((security.bind_ip, port)).await?;
    eprintln!(
        "Splendor local review server: http://{}",
        listener.local_addr()?
    );
    let engine = Arc::new(splendor_operations::Engine::open(
        std::env::var("SPLENDOR_DATA_DIR").unwrap_or_else(|_| ".splendor".into()),
    )?);
    axum_serve(listener, engine, security).await
}
async fn axum_serve(
    listener: tokio::net::TcpListener,
    engine: Arc<splendor_operations::Engine>,
    security: splendor_security::ViewerSecurityConfig,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    axum::serve(listener, splendor_api::router(engine, security)).await?;
    Ok(())
}
