use super::{middleware::AdminAuth, repository, AppState};
use crate::error::AppError;
use axum::{
    extract::{Path, State},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

fn require_super_admin(admin: &AdminAuth) -> Result<(), AppError> {
    if admin.role != "super_admin" {
        return Err(AppError::Forbidden("Super administrator required".into()));
    }
    Ok(())
}

pub async fn list(admin: AdminAuth, State(state): State<Arc<AppState>>) -> Result<Json<Value>, AppError> {
    require_super_admin(&admin)?;
    let accounts: Vec<Value> = state
        .stores
        .identity
        .list_admins()
        .await?
        .into_iter()
        .filter(|a| a.role == "auditor")
        .map(|a| {
            json!({"id": a.id, "username": a.username, "display_name": a.display_name,
            "role": a.role, "is_active": a.is_active != 0, "last_login_at": a.last_login_at})
        })
        .collect();
    Ok(Json(json!({"accounts": accounts})))
}

#[derive(Deserialize)]
pub struct CreateAuditor {
    pub username: String,
    pub display_name: String,
    pub password: String,
}

pub async fn create(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateAuditor>,
) -> Result<Json<Value>, AppError> {
    require_super_admin(&admin)?;
    if req.username.trim().is_empty()
        || req.display_name.trim().is_empty()
        || req.password.chars().count() < 8
    {
        return Err(AppError::BadRequest(
            "Username, display name and password of at least 8 characters required".into(),
        ));
    }
    if state
        .stores
        .identity
        .find_admin_by_username(req.username.trim())
        .await?
        .is_some()
    {
        return Err(AppError::BadRequest("Username already exists".into()));
    }
    let now = crate::tz::now();
    let account = repository::AdminUser {
        auth_version: 1,
        id: uuid::Uuid::new_v4().to_string(),
        username: req.username.trim().into(),
        display_name: req.display_name.trim().into(),
        password_hash: super::service::hash_password(&req.password)?,
        role: "auditor".into(),
        is_active: 1,
        last_login_at: None,
        created_at: now.clone(),
        updated_at: now,
    };
    state
        .stores
        .identity
        .insert_admin(&admin.admin_id, &account)
        .await?;
    Ok(Json(json!({"id": account.id})))
}

#[derive(Deserialize)]
pub struct SetActive {
    pub is_active: bool,
}

pub async fn set_active(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<SetActive>,
) -> Result<Json<Value>, AppError> {
    require_super_admin(&admin)?;
    state
        .stores
        .identity
        .set_auditor(&admin.admin_id, &id, req.is_active)
        .await?;
    Ok(Json(json!({"is_active": req.is_active})))
}
