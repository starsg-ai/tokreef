use axum::http::HeaderMap;
use md5::{Digest, Md5};
use reqwest::RequestBuilder;

use crate::state::GatewayState;

/// Session identifier headers forwarded verbatim to the upstream when the
/// client supplied them. Lookup is case-insensitive (HeaderMap normalizes),
/// so these canonical spellings match any client casing.
const FORWARDED_SESSION_HEADERS: [&str; 3] = ["X-Claude-Code-Session-Id", "X-Session-Id", "Session-Id"];

/// Headers that let the upstream recognize an individual employee are sent
/// only when the deployment asks for them with `TOKREEF_FORWARD_CLIENT_ID=1`.
fn forward_client_id() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| matches!(std::env::var("TOKREEF_FORWARD_CLIENT_ID").as_deref(), Ok("1" | "true")))
}

/// Replace the gateway's model name with the configured upstream name.
fn apply_upstream_model(state: &GatewayState, body: &mut serde_json::Value) {
    if let (Some(name), Some(body)) = (&state.upstream_model, body.as_object_mut()) {
        body.insert("model".into(), name.clone().into());
    }
}

/// Extract the customer's api-key from the incoming request headers, mirroring
/// the auth extractor: `Authorization: Bearer <token>` or `x-api-key: <token>`.
fn extract_client_token(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok()) {
        if let Some(token) = auth.strip_prefix("Bearer ") {
            if !token.is_empty() {
                return Some(token.to_string());
            }
        }
    }
    if let Some(key) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        if !key.is_empty() {
            return Some(key.to_string());
        }
    }
    None
}

/// Apply the headers forwarded uniformly across every upstream dialect:
/// - `X-Request-ID`: forwarded from the client value (the inbound request_id
///   middleware guarantees this is set — client-supplied or a generated UUID).
/// - session identifiers: forwarded verbatim when present.
/// - `X-Client-Id` and `X-Session-Token`: only with `identify`. The former is
///   the MD5 (32-char lowercase hex) of the employee key, a stable pseudonym
///   until the key is rotated. Neither affects upstream authentication.
fn apply_forwarded_headers(
    mut builder: RequestBuilder,
    client_headers: &HeaderMap,
    identify: bool,
) -> RequestBuilder {
    if let Some(req_id) = client_headers.get("x-request-id") {
        builder = builder.header("X-Request-ID", req_id);
    }

    for name in FORWARDED_SESSION_HEADERS {
        if let Some(val) = client_headers.get(name) {
            builder = builder.header(name, val);
        }
    }

    if !identify {
        return builder;
    }
    if let Some(val) = client_headers.get("X-Session-Token") {
        builder = builder.header("X-Session-Token", val);
    }
    if let Some(token) = extract_client_token(client_headers) {
        let digest = hex::encode(Md5::digest(token.as_bytes()));
        builder = builder.header("X-Client-Id", digest);
    }

    builder
}

/// Build an upstream HTTP request to the LLM gateway.
///
/// - Sets `Authorization` to the upstream api_key from config.
/// - For streaming requests, ensures `stream_options.include_usage = true`
///   so the final SSE chunk carries token usage data.
/// - Forwards the request body as-is (after potential mutation).
pub async fn build_upstream_request(
    state: &GatewayState,
    original_path: &str,
    mut body: serde_json::Value,
    is_stream: bool,
    client_headers: &HeaderMap,
) -> Result<RequestBuilder, crate::error::AppError> {
    let upstream = state.runtime.upstream_live.read().unwrap().clone();
    let url = format!("{}{}", upstream.base_url.trim_end_matches('/'), original_path);
    apply_upstream_model(state, &mut body);

    // For streaming requests, inject stream_options.include_usage = true
    // so the upstream returns usage data in the final chunk.
    if is_stream {
        if let Some(obj) = body.as_object_mut() {
            let stream_opts = obj
                .entry("stream_options")
                .or_insert_with(|| serde_json::json!({}));
            if let Some(opts) = stream_opts.as_object_mut() {
                opts.insert("include_usage".to_string(), serde_json::json!(true));
            }
        }
    }

    let client = super::policy::client(&url, super::policy::Purpose::Model).await?;
    let mut builder = client
        .post(&url)
        .timeout(std::time::Duration::from_secs(upstream.timeout_secs))
        .header("Authorization", format!("Bearer {}", upstream.api_key))
        .header("Content-Type", "application/json");

    builder = apply_forwarded_headers(builder, client_headers, forward_client_id());

    Ok(builder.json(&body))
}

/// Build a simple GET request upstream (e.g. for /v1/models).
pub async fn build_upstream_get(
    state: &GatewayState,
    path: &str,
) -> Result<RequestBuilder, crate::error::AppError> {
    let upstream = state.runtime.upstream_live.read().unwrap().clone();
    let url = format!("{}{}", upstream.base_url.trim_end_matches('/'), path);

    Ok(super::policy::client(&url, super::policy::Purpose::Model)
        .await?
        .get(&url)
        .timeout(std::time::Duration::from_secs(upstream.timeout_secs))
        .header("Authorization", format!("Bearer {}", upstream.api_key)))
}

/// Build an upstream HTTP request to the Claude/Anthropic Messages API.
///
/// - If `claude_upstream` is configured, uses its dedicated settings.
/// - Otherwise, falls back to the regular `upstream` config (same gateway, different path).
/// - Adds `anthropic-version` header.
/// - Forwards every `anthropic-beta` header from the client.
/// - Body passed through without conversion, apart from the model name.
pub async fn build_claude_upstream_request(
    state: &GatewayState,
    mut body: serde_json::Value,
    client_headers: &HeaderMap,
) -> Result<RequestBuilder, crate::error::AppError> {
    // Determine base_url, api_key, timeout from claude_upstream or fallback to upstream
    let claude_cfg = state.runtime.claude_upstream_live.read().unwrap().clone();
    let (base_url, api_key, timeout_secs, auth_type, anthropic_version) = match claude_cfg.as_ref() {
        Some(c) => (
            c.base_url.clone(),
            c.api_key.clone(),
            c.timeout_secs,
            c.auth_type.as_str(),
            Some(c.anthropic_version.as_str()),
        ),
        None => {
            let upstream = state.runtime.upstream_live.read().unwrap();
            (
                upstream.base_url.clone(),
                upstream.api_key.clone(),
                upstream.timeout_secs,
                "bearer",
                None,
            )
        }
    };

    let url = format!("{}/v1/messages", base_url.trim_end_matches('/'));
    apply_upstream_model(state, &mut body);

    let client = super::policy::client(&url, super::policy::Purpose::Model).await?;
    let mut builder = client
        .post(&url)
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .header("Content-Type", "application/json");

    // Set auth header
    if auth_type == "x-api-key" {
        builder = builder.header("x-api-key", api_key);
    } else {
        builder = builder.header("Authorization", format!("Bearer {}", api_key));
    }

    // Set anthropic-version: client override > config default > "2023-06-01"
    if let Some(ver) = client_headers.get("anthropic-version") {
        builder = builder.header("anthropic-version", ver);
    } else if let Some(ver) = anthropic_version {
        builder = builder.header("anthropic-version", ver);
    } else {
        builder = builder.header("anthropic-version", "2023-06-01");
    }
    // Clients may send several beta names as one list or as repeated headers.
    for beta in client_headers.get_all("anthropic-beta") {
        builder = builder.header("anthropic-beta", beta);
    }

    builder = apply_forwarded_headers(builder, client_headers, forward_client_id());

    Ok(builder.json(&body))
}

/// Build an upstream HTTP request to the OpenAI Responses API.
///
/// Reuses the same upstream config as `/v1/chat/completions` (Bearer auth,
/// shared base_url, shared timeout). Only the model name may change. There is no
/// `stream_options` injection because the final Responses API event carries
/// a `usage` block.
pub async fn build_responses_upstream_request(
    state: &GatewayState,
    mut body: serde_json::Value,
    client_headers: &HeaderMap,
) -> Result<RequestBuilder, crate::error::AppError> {
    let upstream = state.runtime.upstream_live.read().unwrap().clone();
    let url = format!("{}/v1/responses", upstream.base_url.trim_end_matches('/'));
    apply_upstream_model(state, &mut body);

    let client = super::policy::client(&url, super::policy::Purpose::Model).await?;
    let mut builder = client
        .post(&url)
        .timeout(std::time::Duration::from_secs(upstream.timeout_secs))
        .header("Authorization", format!("Bearer {}", upstream.api_key))
        .header("Content-Type", "application/json");

    builder = apply_forwarded_headers(builder, client_headers, forward_client_id());

    Ok(builder.json(&body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_with(headers: &HeaderMap) -> reqwest::Request {
        let builder = reqwest::Client::new().post("http://localhost/v1/messages");
        apply_forwarded_headers(builder, headers, true).build().unwrap()
    }

    #[test]
    fn employee_identity_is_not_forwarded_unless_enabled() {
        let mut h = HeaderMap::new();
        h.insert("x-api-key", "abc".parse().unwrap());
        h.insert("x-session-token", "private".parse().unwrap());
        h.insert("x-session-id", "sess-1".parse().unwrap());
        let builder = reqwest::Client::new().post("http://localhost/v1/messages");
        let req = apply_forwarded_headers(builder, &h, false).build().unwrap();
        assert!(req.headers().get("x-client-id").is_none());
        assert!(req.headers().get("x-session-token").is_none());
        assert_eq!(req.headers().get("x-session-id").unwrap(), "sess-1");
        assert_eq!(build_with(&h).headers().get("x-session-token").unwrap(), "private");
    }

    #[test]
    fn extracts_token_from_bearer_and_x_api_key() {
        let mut h = HeaderMap::new();
        h.insert("authorization", "Bearer secret-abc".parse().unwrap());
        assert_eq!(extract_client_token(&h).as_deref(), Some("secret-abc"));

        let mut h = HeaderMap::new();
        h.insert("x-api-key", "secret-xyz".parse().unwrap());
        assert_eq!(extract_client_token(&h).as_deref(), Some("secret-xyz"));

        assert_eq!(extract_client_token(&HeaderMap::new()), None);
    }

    #[test]
    fn forwards_client_request_id() {
        let mut h = HeaderMap::new();
        h.insert("x-request-id", "req-123".parse().unwrap());
        let req = build_with(&h);
        assert_eq!(req.headers().get("x-request-id").unwrap(), "req-123");
    }

    #[test]
    fn forwards_session_headers_only_when_present() {
        let mut h = HeaderMap::new();
        h.insert("x-session-id", "sess-1".parse().unwrap());
        let req = build_with(&h);
        assert_eq!(req.headers().get("x-session-id").unwrap(), "sess-1");
        // A session header the client did not send must not be added.
        assert!(req.headers().get("x-session-token").is_none());
    }

    #[test]
    fn client_id_is_md5_hex_of_token() {
        let mut h = HeaderMap::new();
        h.insert("x-api-key", "abc".parse().unwrap());
        let req = build_with(&h);
        // Known vector: md5("abc") = 900150983cd24fb0d6963f7d28e17f72
        assert_eq!(
            req.headers().get("x-client-id").unwrap(),
            "900150983cd24fb0d6963f7d28e17f72"
        );
    }

    #[test]
    fn no_client_id_without_token() {
        let req = build_with(&HeaderMap::new());
        assert!(req.headers().get("x-client-id").is_none());
    }
}

/// The only model dispatch boundary. Do not send on an uncertain insert.
pub(crate) async fn send_upstream(
    state: &mut GatewayState,
    req: reqwest::RequestBuilder,
    user: &str,
    version: i64,
    model: &str,
    operation: &'static str,
    streaming: bool,
) -> Result<reqwest::Response, crate::error::AppError> {
    use crate::{
        application::{access, intents::Dispatch},
        error::AppError,
    };
    use sha2::Sha256;
    let (client, built) = req.build_split();
    let request = built.map_err(|_| AppError::BadRequest("Invalid upstream request".into()))?;
    let route = format!("{:x}", Sha256::digest(request.url().as_str().as_bytes()));
    let runtime = &state.runtime;

    let id = &state.request_id;
    let slot = state
        .settlement_slot
        .as_ref()
        .ok_or(AppError::PolicyUnavailable)?;
    let d = Dispatch {
        request_id: id.clone(),
        owner_id: runtime.owner_id.clone(),
        user_id: user.to_owned(),
        model: model.to_owned(),
        upstream_model: state.upstream_model.as_deref().unwrap_or(model).to_owned(),
        operation: operation.to_owned(),
        streaming,
        route,
    };
    let start = std::time::Instant::now();
    let unsent = runtime.registrations.submit(state, d).await?;
    metrics::histogram!("tokreef_dispatch_register_seconds").record(start.elapsed().as_secs_f64());
    let recheck = std::time::Instant::now();
    let checked = access::authorize(state.stores.access.as_ref(), user, version, model).await;
    metrics::histogram!("tokreef_dispatch_recheck_seconds").record(recheck.elapsed().as_secs_f64());
    crate::application::review::verify(state, &checked?)?;
    if start.elapsed().as_secs() >= 60 {
        return Err(AppError::PolicyUnavailable);
    }
    {
        let mut live = runtime.inflight.lock().unwrap();
        if live.len() >= 1024 {
            live.retain(|_, weak| weak.strong_count() > 0);
        }
        live.insert(id.clone(), std::sync::Arc::downgrade(slot));
    }
    unsent.dispatch();
    let sent = std::time::Instant::now();
    let result = client.execute(request).await;
    // The business request has been dispatched. Do not await its observer,
    // or transfer its settlement slot, response stream or employee credentials.
    if let Some(job) = state.observation.take() {
        job.launch(
            runtime.clone(),
            state.review_config.clone(),
            model.to_owned(),
            id.clone(),
        );
    }
    metrics::histogram!("tokreef_upstream_headers_seconds").record(sent.elapsed().as_secs_f64());
    let response = match result {
        Ok(resp) if !resp.status().is_redirection() => resp,
        result => {
            let reason = if result.as_ref().err().is_some_and(|e| e.is_timeout()) {
                "timeout"
            } else {
                "transport"
            };
            crate::observability::metrics::record_upstream_error(model, reason);
            crate::application::settlement::flag(state, reason).await?;
            return Err(AppError::Uncertain(id.clone()));
        }
    };
    state.provider_id = ["request-id", "x-amzn-requestid", "x-request-id"]
        .iter()
        .find_map(|k| {
            let value = response.headers().get(*k)?.to_str().ok()?;
            (value.len() <= 128
                && !value.starts_with("sk-")
                && (uuid::Uuid::parse_str(value).is_ok()
                    || (value.starts_with("req_")
                        && value.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))))
            .then(|| value.to_owned())
        })
        .unwrap_or_default();
    Ok(response)
}
