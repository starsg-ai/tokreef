use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use std::sync::Arc;

use crate::auth::middleware::AdminAuth;
use crate::error::AppError;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct CreateNodeReq {
    pub code: String,
    pub name: String,
    pub parent_id: Option<String>,
}

pub async fn create_node(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateNodeReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    let node = state
        .stores
        .organization
        .create_node(&req.code, &req.name, req.parent_id.as_deref())
        .await?;
    Ok(Json(serde_json::to_value(node).unwrap()))
}

/// Direct members with employee ID, name, email and quota mode.
pub async fn get_node_members(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(node_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let members = state.stores.organization.members_of_node(&node_id).await?;
    Ok(Json(serde_json::json!({ "members": members })))
}

/// Super admins can search all members by employee ID, name or email.
#[derive(Deserialize)]
pub struct MembersQuery {
    pub search: Option<String>,
}

/// List memberships with allocated and available balances as in node details.
pub async fn list_all_members(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<MembersQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    let rows = state
        .stores
        .organization
        .list_all_members(q.search.as_deref())
        .await?;
    let now = crate::tz::now();
    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        // Count only grants funded by the organization on this row.
        let grants = state.stores.budget.list_owner_grants("user", &r.id).await?;
        let allocated: i64 = grants
            .iter()
            .filter(|g| g.effective(&now) && g.source_org_node_id.as_deref() == Some(r.org_node_id.as_str()))
            .map(|g| g.amount_microcents)
            .sum();
        let remaining: i64 = grants
            .iter()
            .filter(|g| g.effective(&now) && g.source_org_node_id.as_deref() == Some(r.org_node_id.as_str()))
            .map(|g| g.remaining())
            .sum();
        let mut v = serde_json::to_value(r).unwrap();
        v["allocated_microcents"] = serde_json::json!(allocated);
        v["remaining_microcents"] = serde_json::json!(remaining);
        out.push(v);
    }
    Ok(Json(serde_json::json!({ "members": out })))
}

/// List children or roots if parent_id is omitted.
#[derive(Deserialize)]
pub struct ListChildrenQuery {
    pub parent_id: Option<String>,
}

pub async fn list_children(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<ListChildrenQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    let nodes = state
        .stores
        .organization
        .list_children(q.parent_id.as_deref())
        .await?;
    let now = crate::tz::now();
    let mut out = Vec::with_capacity(nodes.len());
    for n in &nodes {
        // Total funds sum active grants. Allocated funds include grants to children.
        let total = state.stores.budget.node_capacity(&n.id, &now).await?;
        let allocated = state.stores.budget.allocated_from(&n.id).await?;
        let mut v = serde_json::to_value(n).unwrap();
        v["total_microcents"] = serde_json::json!(total);
        v["allocated_microcents"] = serde_json::json!(allocated);
        out.push(v);
    }
    Ok(Json(serde_json::json!({ "nodes": out })))
}

/// Subtree including its root.
pub async fn get_subtree(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let nodes = state.stores.organization.subtree(&id).await?;
    Ok(Json(
        serde_json::json!({ "nodes": serde_json::to_value(nodes).unwrap() }),
    ))
}

#[derive(Deserialize)]
pub struct MoveNodeReq {
    pub new_parent_id: Option<String>,
}

pub async fn move_node(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<MoveNodeReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    state
        .stores
        .organization
        .move_node(&id, req.new_parent_id.as_deref())
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// List node managers.
pub async fn list_managers(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let managers = state.stores.organization.list_node_managers(&id).await?;
    Ok(Json(serde_json::json!({ "managers": managers })))
}

#[derive(Deserialize)]
pub struct ManagerReq {
    pub user_id: String,
}

/// Add a node manager.
pub async fn add_manager(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<ManagerReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    state.stores.organization.add_manager(&id, &req.user_id).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// Remove a node manager.
pub async fn remove_manager(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path((id, user_id)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, AppError> {
    state.stores.organization.remove_manager(&id, &user_id).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct MembershipReq {
    pub user_id: String,
    pub org_node_id: String,
}

pub async fn add_membership(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(req): Json<MembershipReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    state
        .stores
        .organization
        .add_membership(&req.user_id, &req.org_node_id)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn remove_membership(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(req): Json<MembershipReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    state
        .stores
        .budget
        .transfer_user_org(&_admin.admin_id, &req.user_id, &req.org_node_id, None)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// List id, code, name and depth in path order for selectors.
pub async fn list_all_nodes(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, AppError> {
    let nodes = state.stores.organization.list_all_nodes().await?;
    let out: Vec<_> = nodes
        .into_iter()
        .map(|n| serde_json::json!({ "id": n.id, "code": n.code, "name": n.name, "depth": n.depth }))
        .collect();
    Ok(Json(serde_json::json!({ "nodes": out })))
}

/// User memberships.
pub async fn list_user_nodes(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(user_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let nodes = state.stores.organization.list_user_nodes(&user_id).await?;
    Ok(Json(
        serde_json::json!({ "nodes": serde_json::to_value(nodes).unwrap() }),
    ))
}
