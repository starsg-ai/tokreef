use crate::application::queries::{AuditLogQuery, RequestLogQuery};
use crate::{auth, error, state::AppState};
use axum::extract::State;
use axum::Json;
use std::sync::Arc;
pub(super) async fn list_request_logs_handler(
    State(state): State<Arc<AppState>>,
    _admin: auth::middleware::AdminAuth,
    axum::extract::Query(query): axum::extract::Query<RequestLogQuery>,
) -> Result<Json<serde_json::Value>, error::AppError> {
    Ok(Json(
        state
            .stores
            .audit
            .request_logs(query, _admin.role != "super_admin")
            .await?,
    ))
}

// ─── Audit Log ───

pub(super) async fn list_audit_log_handler(
    State(state): State<Arc<AppState>>,
    _admin: auth::middleware::AdminAuth,
    axum::extract::Query(query): axum::extract::Query<AuditLogQuery>,
) -> Result<Json<serde_json::Value>, error::AppError> {
    Ok(Json(state.stores.audit.audit_logs(query).await?))
}
