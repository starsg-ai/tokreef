use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use std::sync::Arc;

use crate::auth::middleware::AdminAuth;
use crate::error::AppError;
use crate::state::AppState;

pub use crate::application::budget::AllocateReq;
pub async fn allocate(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(req): Json<AllocateReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    let g = crate::application::budget::allocate(
        state.stores.budget.as_ref(),
        crate::application::budget::Actor::Admin(&_admin.admin_id, _admin.role == "super_admin"),
        req,
    )
    .await?;
    Ok(Json(serde_json::to_value(g).unwrap()))
}

#[derive(Deserialize)]
pub struct ListGrantsQuery {
    pub owner_type: String,
    pub owner_id: String,
}

pub async fn list_owner_grants(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<ListGrantsQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    let grants = state
        .stores
        .budget
        .list_owner_grants(&q.owner_type, &q.owner_id)
        .await?;
    Ok(Json(grant_rows(&grants)))
}

pub(crate) fn grant_rows(grants: &[crate::grant::model::QuotaGrant]) -> serde_json::Value {
    let now = crate::tz::now();
    let rows: Vec<_> = grants
        .iter()
        .map(|g| {
            let mut row = serde_json::json!(g);
            row["effective"] = g.effective(&now).into();
            row["scheduled"] = (g.status != "frozen" && g.valid_from.as_deref() > Some(now.as_str())).into();
            row
        })
        .collect();
    serde_json::json!({"grants":rows})
}

pub async fn user_remaining(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(user_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let remaining = state.stores.budget.user_remaining(&user_id).await?;
    Ok(Json(
        serde_json::json!({ "user_id": user_id, "remaining_microcents": remaining }),
    ))
}

/// Remaining pool capacity limits each child allocation.
pub async fn node_allocatable(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(node_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let allocatable = state.stores.budget.allocatable_from(&node_id).await?;
    let (to_children, to_members, member_used) = state.stores.budget.outflow_from(&node_id).await?;
    Ok(Json(serde_json::json!({
        "node_id": node_id,
        "allocatable_microcents": allocatable,
        "allocated_children_microcents": to_children,
        "allocated_members_microcents": to_members,
        "member_used_microcents": member_used,
    })))
}

/// Settle a transfer between organizations as a super admin.
#[derive(Deserialize)]
pub struct TransferReq {
    pub user_id: String,
    pub from_org_node_id: String,
    pub to_org_node_id: Option<String>,
}

pub async fn transfer_user_org(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(req): Json<TransferReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    let frozen = state
        .stores
        .budget
        .transfer_user_org(
            &_admin.admin_id,
            &req.user_id,
            &req.from_org_node_id,
            req.to_org_node_id.as_deref(),
        )
        .await?;
    Ok(Json(serde_json::json!({ "ok": true, "frozen_grants": frozen })))
}

/// Soft-delete a top-up.
pub async fn void_grant(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(grant_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    if _admin.role != "super_admin" {
        return Err(AppError::Forbidden("Super administrator required".into()));
    }
    state
        .stores
        .budget
        .void_topup(&_admin.admin_id, &grant_id)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true, "grant_id": grant_id })))
}
