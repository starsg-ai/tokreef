use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, Request},
    http::HeaderValue,
    middleware::Next,
    response::Response,
};
use uuid::Uuid;

/// Middleware: ensure every request has an `X-Request-ID`.
///
/// - If the client provides one, use it.
/// - Otherwise, generate a new UUID v4.
/// - Inject into request extensions (for downstream handlers/logging).
/// - Include in response headers.
pub async fn request_id_middleware(mut req: Request, next: Next) -> Response {
    let request_id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    // Inject into extensions so handlers can access it
    req.extensions_mut().insert(RequestId(request_id.clone()));

    // Write the resolved id back into the request headers so upstream forwarding
    // (proxy/transport.rs) sees a single consistent id whether client-supplied or generated.
    if let Ok(val) = HeaderValue::from_str(&request_id) {
        req.headers_mut().insert("x-request-id", val);
    }

    let mut response = next.run(req).await;

    // Add to response headers
    if let Ok(val) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert("x-request-id", val);
    }

    response
}

/// Newtype wrapper for request ID stored in extensions.
#[derive(Debug, Clone)]
pub struct RequestId(pub String);

/// Middleware: inject TCP peer IP into `x-real-ip` header when no proxy headers are present.
pub async fn peer_ip_middleware(
    connect_info: ConnectInfo<SocketAddr>,
    mut req: Request,
    next: Next,
) -> Response {
    let headers = req.headers();
    let has_forwarded = headers.contains_key("x-forwarded-for")
        || headers.contains_key("x-real-ip");
    if !has_forwarded {
        if let Ok(val) = HeaderValue::from_str(&connect_info.0.ip().to_string()) {
            req.headers_mut().insert("x-real-ip", val);
        }
    }
    next.run(req).await
}

/// Middleware: log each request with tracing.
/// Uses tower_http::trace for structured access logs.
///
/// This is a thin wrapper; actual configuration is done via
/// `tower_http::trace::TraceLayer` in the router setup.
/// This module provides the request_id middleware that works alongside it.
///
/// Example router setup:
/// ```ignore
/// use tower_http::trace::TraceLayer;
/// use tracing::Level;
///
/// let app = Router::new()
///     .layer(axum::middleware::from_fn(request_id_middleware))
///     .layer(
///         TraceLayer::new_for_http()
///             .make_span_with(|req: &Request<Body>| {
///                 let request_id = req
///                     .extensions()
///                     .get::<RequestId>()
///                     .map(|r| r.0.clone())
///                     .unwrap_or_default();
///                 tracing::info_span!(
///                     "http_request",
///                     request_id = %request_id,
///                     method = %req.method(),
///                     uri = %req.uri().path(),
///                 )
///             })
///     );
/// ```
pub fn make_tracing_span(req: &axum::http::Request<axum::body::Body>) -> tracing::Span {
    let request_id = req
        .extensions()
        .get::<RequestId>()
        .map(|r| r.0.clone())
        .unwrap_or_default();

    tracing::info_span!(
        "http_request",
        request_id = %request_id,
        method = %req.method(),
        uri = %req.uri().path(),
    )
}
