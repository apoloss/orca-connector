use std::net::SocketAddr;
use std::sync::Arc;

use axum::{Json, Router, middleware, routing::get};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::auth::{BearerToken, require_bearer_auth};
use crate::cli::OrcaCli;
use crate::server::OrcaMcpServer;

async fn health_handler() -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": env!("CARGO_PKG_NAME"),
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

/// Builds the Axum router with an unauthenticated `GET /health` endpoint and a
/// Bearer-protected `/mcp` Streamable HTTP MCP endpoint.
///
/// When `allowed_hosts` is non-empty, `rmcp` additionally enforces an inbound `Host` header
/// allowlist (automatically keeping loopback hosts allowed). When empty, any `Host` header is
/// accepted so reverse proxies like Cloudflare Tunnel and Tailscale Funnel work out of the box
/// while `/mcp` remains protected by fail-closed Bearer authentication.
pub fn build_router(
    cli: OrcaCli,
    expected_token: Arc<BearerToken>,
    allowed_hosts: Vec<String>,
    cancellation_token: CancellationToken,
) -> Router {
    let mut config =
        StreamableHttpServerConfig::default().with_cancellation_token(cancellation_token);
    if allowed_hosts.is_empty() {
        config = config.disable_allowed_hosts();
    } else {
        let mut hosts = vec![
            "localhost".to_string(),
            "127.0.0.1".to_string(),
            "::1".to_string(),
        ];
        hosts.extend(allowed_hosts);
        config = config.with_allowed_hosts(hosts);
    }

    let mcp_service = StreamableHttpService::new(
        move || Ok(OrcaMcpServer::new(cli.clone())),
        LocalSessionManager::default().into(),
        config,
    );

    let protected_mcp =
        Router::new()
            .route_service("/mcp", mcp_service)
            .layer(middleware::from_fn_with_state(
                expected_token,
                require_bearer_auth,
            ));

    Router::new()
        .route("/health", get(health_handler))
        .merge(protected_mcp)
}

/// Binds and serves the Streamable HTTP server until `SIGINT` / `SIGTERM`.
pub async fn serve_http(
    addr: SocketAddr,
    cli: OrcaCli,
    expected_token: Arc<BearerToken>,
    allowed_hosts: Vec<String>,
) -> std::io::Result<()> {
    let ct = CancellationToken::new();
    let router = build_router(cli, expected_token, allowed_hosts, ct.child_token());
    let listener = TcpListener::bind(addr).await?;
    let bound_addr = listener.local_addr()?;

    tracing::info!(
        address = %bound_addr,
        mcp_endpoint = "/mcp",
        health_endpoint = "/health",
        "orca-mcp Streamable HTTP server listening"
    );

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal(ct))
        .await
}

async fn shutdown_signal(ct: CancellationToken) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }

    tracing::info!("shutdown signal received, stopping orca-mcp server");
    ct.cancel();
}
