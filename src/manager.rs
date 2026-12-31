//! Department manager portal.
//! Reuse portal UserAuth and authorize by manager assignments and subtrees.
//! Limit grants and member model lists to managed subtrees.

use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;

use crate::auth::middleware::UserAuth;
use crate::error::AppError;
use crate::state::PortalState;

async fn require_manage_node(state: &PortalState, manager: &str, node_id: &str) -> Result<(), AppError> {
    if state
        .stores
        .organization
        .user_manages_node(manager, node_id)
        .await?
    {
        Ok(())
    } else {
        Err(AppError::Forbidden("你不是该组织节点的部门管理员".into()))
    }
}

async fn require_manage_user(state: &PortalState, manager: &str, target_user: &str) -> Result<(), AppError> {
    if state
        .stores
        .organization
        .manager_can_manage_user(manager, target_user)
        .await?
    {
        Ok(())
    } else {
        Err(AppError::Forbidden("该成员不在你的管辖范围内".into()))
    }
}

/// GET /user/v1/manager/nodes returns directly managed nodes.
pub async fn my_nodes(
    State(state): State<PortalState>,
    user: UserAuth,
) -> Result<Json<serde_json::Value>, AppError> {
    let nodes = state
        .stores
        .organization
        .list_manager_nodes(&user.user_id)
        .await?;
    Ok(Json(
        serde_json::json!({ "nodes": serde_json::to_value(nodes).unwrap() }),
    ))
}

/// GET /user/v1/manager/subtree returns managed nodes with total and allocated funds.
/// The UI builds the tree and subtracts allocations from each total.
pub async fn subtree(
    State(state): State<PortalState>,
    user: UserAuth,
) -> Result<Json<serde_json::Value>, AppError> {
    let nodes = state
        .stores
        .organization
        .list_manager_subtree_nodes(&user.user_id)
        .await?;
    let now = crate::tz::now();
    let mut out = Vec::with_capacity(nodes.len());
    for n in &nodes {
        let total = state.stores.budget.node_capacity(&n.id, &now).await?;
        let allocated = state.stores.budget.allocated_from(&n.id).await?;
        let mut v = serde_json::to_value(n).unwrap();
        v["total_microcents"] = serde_json::json!(total);
        v["allocated_microcents"] = serde_json::json!(allocated);
        out.push(v);
    }
    Ok(Json(serde_json::json!({ "nodes": out })))
}

/// GET /user/v1/manager/nodes/:id/detail returns pool balances and direct members.
pub async fn node_detail(
    State(state): State<PortalState>,
    user: UserAuth,
    Path(node_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_manage_node(&state, &user.user_id, &node_id).await?;
    let grants = state
        .stores
        .budget
        .list_owner_grants("org_node", &node_id)
        .await?;
    let allocatable = state.stores.budget.allocatable_from(&node_id).await?;
    let (to_children, to_members, member_used) = state.stores.budget.outflow_from(&node_id).await?;
    let raw_members = state.stores.organization.members_of_node(&node_id).await?;
    let now = crate::tz::now();
    let mut members = Vec::with_capacity(raw_members.len());
    for m in &raw_members {
        // Include only active allocations and available balances funded by this node.
        // Exclude other sources as in my_members.
        let mgrants = state.stores.budget.list_owner_grants("user", &m.id).await?;
        let allocated: i64 = mgrants
            .iter()
            .filter(|g| g.effective(&now) && g.source_org_node_id.as_deref() == Some(node_id.as_str()))
            .map(|g| g.amount_microcents)
            .sum();
        let remaining: i64 = mgrants
            .iter()
            .filter(|g| g.effective(&now) && g.source_org_node_id.as_deref() == Some(node_id.as_str()))
            .map(|g| g.remaining())
            .sum();
        let mut v = serde_json::to_value(m).unwrap();
        v["allocated_microcents"] = serde_json::json!(allocated);
        v["remaining_microcents"] = serde_json::json!(remaining);
        members.push(v);
    }
    Ok(Json(serde_json::json!({
        "grants": grants,
        "allocatable_microcents": allocatable,
        "allocated_children_microcents": to_children,
        "allocated_members_microcents": to_members,
        "member_used_microcents": member_used,
        "members": members,
    })))
}

/// POST /user/v1/tl/grants allocates within managed nodes.
#[derive(Deserialize)]
pub struct TlAllocateReq {
    pub source_org_node_id: String,
    pub owner_type: String, // 'user' | 'org_node'
    pub owner_id: String,
    pub amount_microcents: i64,
    #[serde(default = "default_kind")]
    pub grant_kind: String,
    pub valid_from: Option<String>,
    pub valid_to: Option<String>,
    #[serde(default = "default_priority")]
    pub priority: i64,
    #[serde(default)]
    pub source_label: String,
    #[serde(default = "default_category")]
    pub category: String,
}
fn default_kind() -> String {
    String::new()
}
fn default_priority() -> i64 {
    100
}
fn default_category() -> String {
    "base".to_string()
}

pub async fn allocate(
    State(state): State<PortalState>,
    user: UserAuth,
    Json(req): Json<TlAllocateReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    // Require authority over the funding node.
    require_manage_node(&state, &user.user_id, &req.source_org_node_id).await?;
    // Require the target to belong to the subtree.
    match req.owner_type.as_str() {
        "user" => require_manage_user(&state, &user.user_id, &req.owner_id).await?,
        "org_node" => require_manage_node(&state, &user.user_id, &req.owner_id).await?,
        _ => return Err(AppError::BadRequest("owner_type 必须是 user 或 org_node".into())),
    }
    let g = crate::application::budget::allocate(
        state.stores.budget.as_ref(),
        crate::application::budget::Actor::Manager(&user.user_id),
        crate::application::budget::AllocateReq {
            transition: Default::default(),
            source_org_node_id: Some(req.source_org_node_id),
            owner_type: req.owner_type,
            owner_id: req.owner_id,
            amount_microcents: req.amount_microcents,
            grant_kind: req.grant_kind,
            valid_from: req.valid_from,
            valid_to: req.valid_to,
            priority: req.priority,
            source_label: req.source_label,
            category: req.category,
        },
    )
    .await?;
    Ok(Json(serde_json::to_value(g).unwrap()))
}

/// GET /user/v1/tl/users/:user_id/models
pub async fn get_member_models(
    State(state): State<PortalState>,
    user: UserAuth,
    Path(target): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_manage_user(&state, &user.user_id, &target).await?;
    let models = state.stores.models.list_user_models(&target).await?;
    Ok(Json(serde_json::json!({ "user_id": target, "models": models })))
}

#[derive(Deserialize)]
pub struct ModelReq {
    pub model: String,
}

/// POST /user/v1/tl/users/:user_id/models
pub async fn add_member_model(
    State(state): State<PortalState>,
    user: UserAuth,
    Path(target): Path<String>,
    Json(req): Json<ModelReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_manage_user(&state, &user.user_id, &target).await?;
    state
        .stores
        .models
        .add_user_model(
            crate::application::budget::Actor::Manager(&user.user_id),
            &target,
            &req.model,
        )
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// DELETE /user/v1/tl/users/:user_id/models/:model
pub async fn remove_member_model(
    State(state): State<PortalState>,
    user: UserAuth,
    Path((target, model)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_manage_user(&state, &user.user_id, &target).await?;
    state
        .stores
        .models
        .remove_user_model(
            crate::application::budget::Actor::Manager(&user.user_id),
            &target,
            &model,
        )
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct ApplyPresetReq {
    pub preset_id: String,
}

/// POST /user/v1/manager/users/:user_id/apply-preset
pub async fn apply_preset(
    State(state): State<PortalState>,
    user: UserAuth,
    Path(target): Path<String>,
    Json(req): Json<ApplyPresetReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_manage_user(&state, &user.user_id, &target).await?;
    require_own_preset(&state, &user.user_id, &req.preset_id).await?;
    let n = state
        .stores
        .models
        .apply_preset_to_user(
            crate::application::budget::Actor::Manager(&user.user_id),
            &req.preset_id,
            &target,
        )
        .await?;
    Ok(Json(serde_json::json!({ "ok": true, "applied": n })))
}

#[derive(Deserialize)]
pub struct MembersQuery {
    pub search: Option<String>,
}

/// GET /user/v1/manager/members lists managed memberships and balances.
/// Search by partial employee ID, name or email.
pub async fn my_members(
    State(state): State<PortalState>,
    user: UserAuth,
    axum::extract::Query(q): axum::extract::Query<MembersQuery>,
) -> Result<Json<serde_json::Value>, AppError> {
    let rows = state
        .stores
        .organization
        .list_manager_members(&user.user_id, q.search.as_deref())
        .await?;
    let now = crate::tz::now();
    let mut out = Vec::with_capacity(rows.len());
    for r in &rows {
        // Each membership row counts only its own funding source.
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

/// GET /user/v1/manager/presets lists the caller's private presets.
pub async fn list_presets(
    State(state): State<PortalState>,
    user: UserAuth,
) -> Result<Json<serde_json::Value>, AppError> {
    let presets = state.stores.models.list_presets_by_creator(&user.user_id).await?;
    Ok(Json(serde_json::json!({ "presets": presets })))
}

/// GET /user/v1/manager/users/:user_id/usage returns a managed user's usage.
pub async fn get_member_usage(
    State(state): State<PortalState>,
    user: UserAuth,
    Path(target): Path<String>,
    axum::extract::Query(query): axum::extract::Query<UsagePageReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_manage_user(&state, &user.user_id, &target).await?;
    let page = query.page.unwrap_or(1);
    let page_size = query.page_size.unwrap_or(20);
    let (records, total) = state
        .stores
        .usage
        .get_user_usage(&target, page, page_size)
        .await?;
    Ok(Json(serde_json::json!({
        "records": records, "total": total, "page": page, "page_size": page_size,
    })))
}

#[derive(Deserialize)]
pub struct UsagePageReq {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

/// GET /user/v1/manager/users/:user_id/grants returns a managed user's grants.
pub async fn get_member_grants(
    State(state): State<PortalState>,
    user: UserAuth,
    Path(target): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_manage_user(&state, &user.user_id, &target).await?;
    let managed = state
        .stores
        .organization
        .list_manager_subtree_nodes(&user.user_id)
        .await?;
    let mut grants = state.stores.budget.list_owner_grants("user", &target).await?;
    grants.retain(|g| {
        managed
            .iter()
            .any(|n| g.source_org_node_id.as_deref() == Some(n.id.as_str()))
    });
    Ok(Json(crate::grant::handler::grant_rows(&grants)))
}

#[derive(Deserialize)]
pub struct CreatePresetReq {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// POST /user/v1/manager/presets creates a private preset.
pub async fn create_preset(
    State(state): State<PortalState>,
    user: UserAuth,
    Json(req): Json<CreatePresetReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    // Require at least one managed node.
    let nodes = state
        .stores
        .organization
        .list_manager_nodes(&user.user_id)
        .await?;
    if nodes.is_empty() {
        return Err(AppError::Forbidden("你不是任何部门的管理员,不能创建预设".into()));
    }
    let p = state
        .stores
        .models
        .create_preset(&req.name, &req.description, &user.user_id)
        .await?;
    Ok(Json(serde_json::to_value(p).unwrap()))
}

/// Only the creator may modify a preset.
async fn require_own_preset(state: &PortalState, manager: &str, preset_id: &str) -> Result<(), AppError> {
    let preset = state
        .stores
        .models
        .get_preset(preset_id)
        .await?
        .ok_or_else(|| AppError::NotFound("预设不存在".into()))?;
    if preset.created_by != manager {
        return Err(AppError::Forbidden("只能维护自己创建的预设".into()));
    }
    Ok(())
}

/// GET /user/v1/manager/presets/:id/items
pub async fn list_preset_items(
    State(state): State<PortalState>,
    user: UserAuth,
    Path(preset_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_own_preset(&state, &user.user_id, &preset_id).await?;
    let items = state.stores.models.list_preset_items(&preset_id).await?;
    Ok(Json(
        serde_json::json!({ "preset_id": preset_id, "models": items }),
    ))
}

/// POST /user/v1/manager/presets/:id/items adds a model to an owned preset.
pub async fn add_preset_item(
    State(state): State<PortalState>,
    user: UserAuth,
    Path(preset_id): Path<String>,
    Json(req): Json<ModelReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_own_preset(&state, &user.user_id, &preset_id).await?;
    state
        .stores
        .models
        .add_preset_item(&preset_id, &req.model)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// DELETE /user/v1/manager/presets/:id/items/:model removes a model from an owned preset.
pub async fn remove_preset_item(
    State(state): State<PortalState>,
    user: UserAuth,
    Path((preset_id, model)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_own_preset(&state, &user.user_id, &preset_id).await?;
    state.stores.models.remove_preset_item(&preset_id, &model).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// DELETE /user/v1/manager/presets/:id deletes an owned preset without affecting applied copies.
pub async fn delete_preset(
    State(state): State<PortalState>,
    user: UserAuth,
    Path(preset_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_own_preset(&state, &user.user_id, &preset_id).await?;
    state.stores.models.delete_preset(&preset_id).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
