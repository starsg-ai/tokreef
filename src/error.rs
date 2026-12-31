use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Gateway busy before dispatch")]
    GatewayBusy,
    #[error("Uncertain upstream result ({0})")]
    Uncertain(String),
    #[error("Unauthorized: {0}")]
    Unauthorized(String),
    #[error("Request blocked by prompt policy")]
    PromptBlocked(String),
    #[error("Review capacity exceeded")]
    ReviewLimit,
    #[error("Reviewer unavailable")]
    ReviewUnavailable,
    #[error("Forbidden: {0}")]
    Forbidden(String),
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Conflict: {0}")]
    Conflict(String),
    #[error("Bad request: {0}")]
    BadRequest(String),
    #[error("Quota exceeded: used {used} of {limit} cents")]
    QuotaExceeded { used: i64, limit: i64 },
    #[error("Policy unavailable")]
    PolicyUnavailable,
    #[error("Invalid policy configuration")]
    PolicyInvalid,
    #[error("Credential store unavailable")]
    CredentialUnavailable,
    #[error("Internal error: {0}")]
    Internal(String),
    #[error("Upstream error: {0}")]
    UpstreamError(String),
    #[error("Upstream timeout")]
    UpstreamTimeout,
    /// Customer-SSO-side failure (5xx or unreachable), surfaced to the client
    /// as 500 per the exchange contract.
    #[error("SSO upstream error: {0}")]
    SsoUpstreamError(String),
}

#[derive(Serialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Serialize)]
struct ErrorDetail {
    message: String,
    #[serde(rename = "type")]
    error_type: String,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, error_type, message) = match &self {
            AppError::ReviewLimit | AppError::ReviewUnavailable => {
                let (status, code) = if matches!(self, AppError::ReviewLimit) {
                    (StatusCode::BAD_REQUEST, "prompt_policy_context_too_large")
                } else {
                    (StatusCode::SERVICE_UNAVAILABLE, "prompt_policy_unavailable")
                };
                let mut response=(status,axum::Json(serde_json::json!({"error":{"type":code,"code":code,"message":self.to_string(),"forwarded":false}}))).into_response();
                if status == StatusCode::SERVICE_UNAVAILABLE {
                    response.headers_mut().insert(
                        axum::http::header::RETRY_AFTER,
                        axum::http::HeaderValue::from_static("1"),
                    );
                }
                return response;
            }
            AppError::PromptBlocked(request_id) => {
                return (StatusCode::FORBIDDEN, axum::Json(serde_json::json!({
                    "error": {"type": "prompt_blocked", "code": "prompt_blocked",
                        "message": "Request blocked by prompt policy", "request_id":request_id,"forwarded": false}
                }))).into_response()
            }
            AppError::GatewayBusy => {
                return (
                    StatusCode::SERVICE_UNAVAILABLE,
                    [(axum::http::header::RETRY_AFTER, "1")],
                    axum::Json(
                        serde_json::json!({"error":{"code":"gateway_busy","type":"gateway_busy",
                    "message":"Gateway busy before dispatch","forwarded":false}}),
                    ),
                )
                    .into_response()
            }
            AppError::Uncertain(id) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "settlement_pending",
                format!("Upstream may have executed. Do not retry. Reference: {id}"),
            ),
            AppError::Unauthorized(m) => (StatusCode::UNAUTHORIZED, "unauthorized", m.clone()),
            AppError::Forbidden(m) => (StatusCode::FORBIDDEN, "forbidden", m.clone()),
            AppError::NotFound(m) => (StatusCode::NOT_FOUND, "not_found", m.clone()),
            AppError::Conflict(m) => (StatusCode::CONFLICT, "conflict", m.clone()),
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, "invalid_request", m.clone()),
            AppError::QuotaExceeded { used, limit } => (
                StatusCode::TOO_MANY_REQUESTS,
                "quota_exceeded",
                format!(
                    "Monthly quota exceeded. Used ${:.2} of ${:.2}.",
                    *used as f64 / 100.0,
                    *limit as f64 / 100.0
                ),
            ),
            AppError::PolicyUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "policy_unavailable",
                "Access policy temporarily unavailable".into(),
            ),
            AppError::PolicyInvalid => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "policy_invalid",
                "Invalid access policy".into(),
            ),
            AppError::CredentialUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "credential_unavailable",
                "Credential store unavailable".into(),
            ),
            AppError::Internal(m) => {
                tracing::error!("Internal error: {}", m);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "Internal server error".to_string(),
                )
            }
            AppError::UpstreamError(m) => (StatusCode::BAD_GATEWAY, "bad_gateway", m.clone()),
            AppError::SsoUpstreamError(m) => (StatusCode::INTERNAL_SERVER_ERROR, "upstream_error", m.clone()),
            AppError::UpstreamTimeout => (
                StatusCode::GATEWAY_TIMEOUT,
                "gateway_timeout",
                "Upstream gateway timeout".to_string(),
            ),
        };
        let body = ErrorBody {
            error: ErrorDetail {
                message,
                error_type: error_type.to_string(),
            },
        };
        (status, axum::Json(body)).into_response()
    }
}

impl From<anyhow::Error> for AppError {
    fn from(e: anyhow::Error) -> Self {
        AppError::Internal(e.to_string())
    }
}
