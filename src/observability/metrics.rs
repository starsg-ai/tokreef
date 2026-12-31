mod recorder;
mod window;

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::{
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};
use bytes::Bytes;
use metrics::{counter, gauge, histogram};
use recorder::{Adapter, Registry};
use tokio::sync::Semaphore;

struct Endpoint {
    digest: String,
    registry: Arc<Registry>,
    rendering: Semaphore,
    last: Mutex<Option<(Instant, Bytes)>>,
}

static ENDPOINT: OnceLock<Endpoint> = OnceLock::new();

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Without an authenticated endpoint, leave the metrics facade on its no-op recorder.
pub fn init_metrics() {
    let digest = match std::env::var("TOKREEF_METRICS_TOKEN_SHA256") {
        Ok(v) if valid_digest(&v) => v,
        Err(std::env::VarError::NotPresent) => return,
        Ok(v) if v.is_empty() => return,
        _ => {
            tracing::warn!("Invalid TOKREEF_METRICS_TOKEN_SHA256, monitoring disabled");
            return;
        }
    };
    let registry = Arc::new(Registry::new());
    metrics::set_global_recorder(Adapter(registry.clone())).expect("Metrics already initialized");
    assert!(ENDPOINT
        .set(Endpoint {
            digest,
            registry,
            rendering: Semaphore::new(1),
            last: Mutex::new(None)
        })
        .is_ok());
}

pub(crate) fn authorized(token: &str) -> bool {
    !token.is_empty()
        && ENDPOINT
            .get()
            .is_some_and(|endpoint| crate::auth::service::hash_sk(token) == endpoint.digest)
}

fn exposition(bytes: Bytes) -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response()
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "1")],
        "Metrics unavailable",
    )
        .into_response()
}

pub async fn metrics_handler(
    axum::extract::State(state): axum::extract::State<Arc<crate::state::AppState>>,
) -> Response {
    let Some(endpoint) = ENDPOINT.get() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(permit) = endpoint.rendering.try_acquire() else {
        let last = endpoint.last.lock().unwrap_or_else(|e| e.into_inner());
        return match last.as_ref() {
            Some((at, bytes)) if at.elapsed() <= Duration::from_secs(1) => exposition(bytes.clone()),
            _ => unavailable(),
        };
    };
    let (depth, age) = state.runtime.queue_slots.snapshot();
    gauge!("tokreef_admission_waiters").set(depth as f64);
    gauge!("tokreef_admission_oldest_wait_seconds").set(age);
    let live = state
        .runtime
        .inflight
        .lock()
        .unwrap()
        .values()
        .filter(|s| s.strong_count() > 0)
        .count();
    gauge!("tokreef_dispatched_inflight").set(live as f64);
    // Keep the permit even if the requesting client disconnects.
    match tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let bytes = Bytes::from(endpoint.registry.render()?);
        *endpoint.last.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), bytes.clone()));
        Some(bytes)
    })
    .await
    {
        Ok(Some(body)) => exposition(body),
        _ => unavailable(),
    }
}

// ─────────────────────────────────────────────
// Recording helpers
// ─────────────────────────────────────────────

/// Record a completed proxy request.
pub fn record_request(model: &str, status_code: u16, duration: Duration) {
    if ENDPOINT.get().is_none() {
        return;
    }
    counter!(
        "tokreef_proxy_requests_total",
        "model" => model.to_string(),
        "status_code" => status_code.to_string()
    )
    .increment(1);

    histogram!(
        "tokreef_proxy_request_duration_seconds",
        "model" => model.to_string()
    )
    .record(duration.as_secs_f64());
}

/// Record token counts for a request.
pub fn record_tokens(model: &str, input_tokens: i32, output_tokens: i32) {
    if ENDPOINT.get().is_none() {
        return;
    }
    counter!(
        "tokreef_proxy_input_tokens_total",
        "model" => model.to_string()
    )
    .increment(input_tokens as u64);

    counter!(
        "tokreef_proxy_output_tokens_total",
        "model" => model.to_string()
    )
    .increment(output_tokens as u64);
}

/// Record cost in cents.
pub fn record_cost(model: &str, cost_cents: i64) {
    if ENDPOINT.get().is_none() {
        return;
    }
    counter!(
        "tokreef_proxy_cost_cents_total",
        "model" => model.to_string()
    )
    .increment(cost_cents as u64);
}

/// Record a quota-exceeded rejection.
pub fn record_quota_exceeded() {
    counter!("tokreef_quota_exceeded_total").increment(1);
}

/// Record an authentication failure.
pub fn record_auth_failure(reason: &str) {
    if ENDPOINT.get().is_none() {
        return;
    }
    counter!(
        "tokreef_auth_failures_total",
        "reason" => reason.to_string()
    )
    .increment(1);
}

/// Record an upstream error.
pub fn record_upstream_error(model: &str, error_type: &str) {
    if ENDPOINT.get().is_none() {
        return;
    }
    counter!(
        "tokreef_upstream_errors_total",
        "model" => model.to_string(),
        "error_type" => error_type.to_string()
    )
    .increment(1);
}

/// Update the DB size gauge (call periodically).
pub fn set_db_size_bytes(size: u64) {
    gauge!("tokreef_db_size_bytes").set(size as f64);
}
