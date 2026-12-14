//! Model Context Protocol (MCP) endpoint.
//!
//! Serves an MCP server over the Streamable HTTP transport at `/mcp` on the API interface. A
//! request is authenticated with the same Bearer token as the gRPC API, and each tool calls the
//! existing gRPC service implementation with the caller's `AuthID`, so that every tool is subject
//! to exactly the same permission checks as the corresponding API method.

use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    extract::Request,
    middleware::{self, Next},
    response::Response,
};
use http::{StatusCode, header};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
};
use tracing::{debug, info};

use super::auth::{AuthID, auth_id_from_header};
use crate::config;

mod server;
#[cfg(test)]
mod test;
mod tools;

pub use server::ChirpStackMcp;

pub const PATH: &str = "/mcp";

/// Adds the MCP endpoint to the given router, when enabled.
pub fn merge_into(web: Router, conf: &config::ApiMcp) -> Router {
    if !conf.enabled {
        return web;
    }

    info!(
        path = PATH,
        allow_writes = conf.allow_writes,
        "Setting up MCP endpoint"
    );
    web.merge(router(conf))
}

/// Returns the router serving the MCP endpoint.
pub fn router(conf: &config::ApiMcp) -> Router {
    let allow_writes = conf.allow_writes;
    let max_list_limit = conf.max_list_limit;

    let mut http_conf = StreamableHttpServerConfig::default()
        // Stateless: every request is authenticated on its own and no session state is kept,
        // which also works behind a load-balancer.
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_sse_keep_alive(None)
        .with_allowed_hosts(conf.allowed_hosts.clone())
        .with_allowed_origins(conf.allowed_origins.clone())
        .enforce_origin_validation();
    if conf.allowed_hosts.is_empty() {
        http_conf = http_conf.disable_allowed_hosts();
    }

    let service = StreamableHttpService::new(
        move || Ok(ChirpStackMcp::new(allow_writes, max_list_limit)),
        Arc::new(NeverSessionManager::default()),
        http_conf,
    );

    Router::new()
        .route_service(PATH, service)
        .layer(middleware::from_fn(auth_middleware))
}

/// Authenticates the request using the API Bearer token.
///
/// Unlike the gRPC interceptor, a request without credentials is rejected here as the MCP
/// authorization spec requires a 401 response with a WWW-Authenticate header.
async fn auth_middleware(mut req: Request, next: Next) -> Response {
    let header_value = match req.headers().get(header::AUTHORIZATION) {
        Some(v) => match v.to_str() {
            Ok(v) => Some(v.to_string()),
            Err(_) => return unauthorized("invalid authorization header"),
        },
        None => None,
    };

    let auth_id =
        match auth_id_from_header(header_value.as_deref(), config::get().api.secret.as_ref()) {
            Ok(AuthID::None) => return unauthorized("authorization required"),
            Ok(v) => v,
            Err(e) => return unauthorized(e.message()),
        };

    debug!(auth_id = ?auth_id, "MCP request authenticated");
    req.extensions_mut().insert(auth_id);
    next.run(req).await
}

fn unauthorized(msg: &str) -> Response {
    Response::builder()
        .status(StatusCode::UNAUTHORIZED)
        .header(header::WWW_AUTHENTICATE, r#"Bearer realm="chirpstack""#)
        .header(header::CONTENT_TYPE, "text/plain")
        .body(Body::from(msg.to_string()))
        .unwrap()
}
