use crate::{application::intents::Filter, auth::middleware::AdminAuth, error::AppError, state::AppState};
use axum::{
    extract::{Path, Query, State},
    Json,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) async fn list(
    State(app): State<Arc<AppState>>,
    _admin: AdminAuth,
    Query(filter): Query<Filter>,
) -> Result<Json<Value>, AppError> {
    let (records, total) = app.stores.gateway.receipts(filter).await?;
    Ok(Json(json!({"records":records,"total":total})))
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Evidence {
    reference: String,
}
pub(super) async fn close(
    State(app): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    Json(input): Json<Evidence>,
) -> Result<Json<Value>, AppError> {
    if admin.role != "super_admin" {
        return Err(AppError::Forbidden("Super administrator required".into()));
    }
    app.stores
        .gateway
        .close_unbilled(&id, &admin.admin_id, &input.reference)
        .await?;
    Ok(Json(json!({"state":"closed"})))
}
