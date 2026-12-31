use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use std::sync::Arc;

use crate::auth::middleware::AdminAuth;
use crate::error::AppError;
use crate::state::AppState;

// User model lists

pub async fn get_user_models(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(user_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let models = state.stores.models.list_user_models(&user_id).await?;
    Ok(Json(serde_json::json!({ "user_id": user_id, "models": models })))
}

#[derive(Deserialize)]
pub struct ModelReq {
    pub model: String,
}

pub async fn add_user_model(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(user_id): Path<String>,
    Json(req): Json<ModelReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    state
        .stores
        .models
        .add_user_model(
            crate::application::budget::Actor::Admin(&_admin.admin_id, _admin.role == "super_admin"),
            &user_id,
            &req.model,
        )
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn remove_user_model(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path((user_id, model)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, AppError> {
    state
        .stores
        .models
        .remove_user_model(
            crate::application::budget::Actor::Admin(&_admin.admin_id, _admin.role == "super_admin"),
            &user_id,
            &model,
        )
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// Presets

#[derive(Deserialize)]
pub struct CreatePresetReq {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// Only the creator may manage a preset.
async fn require_own_preset(state: &Arc<AppState>, preset_id: &str, creator: &str) -> Result<(), AppError> {
    let p = state
        .stores
        .models
        .get_preset(preset_id)
        .await?
        .ok_or_else(|| AppError::NotFound("预设不存在".into()))?;
    if p.created_by != creator {
        return Err(AppError::Forbidden("只能操作自己创建的预设".into()));
    }
    Ok(())
}

pub async fn create_preset(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreatePresetReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    let p = state
        .stores
        .models
        .create_preset(&req.name, &req.description, &admin.admin_id)
        .await?;
    Ok(Json(serde_json::to_value(p).unwrap()))
}

pub async fn list_presets(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
) -> Result<Json<serde_json::Value>, AppError> {
    let presets = state
        .stores
        .models
        .list_presets_by_creator(&admin.admin_id)
        .await?;
    Ok(Json(
        serde_json::json!({ "presets": serde_json::to_value(presets).unwrap() }),
    ))
}

pub async fn add_preset_item(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(preset_id): Path<String>,
    Json(req): Json<ModelReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_own_preset(&state, &preset_id, &admin.admin_id).await?;
    state
        .stores
        .models
        .add_preset_item(&preset_id, &req.model)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn remove_preset_item(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path((preset_id, model)): Path<(String, String)>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_own_preset(&state, &preset_id, &admin.admin_id).await?;
    state.stores.models.remove_preset_item(&preset_id, &model).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn delete_preset(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(preset_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_own_preset(&state, &preset_id, &admin.admin_id).await?;
    state.stores.models.delete_preset(&preset_id).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

pub async fn list_preset_items(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(preset_id): Path<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_own_preset(&state, &preset_id, &admin.admin_id).await?;
    let items = state.stores.models.list_preset_items(&preset_id).await?;
    Ok(Json(
        serde_json::json!({ "preset_id": preset_id, "models": items }),
    ))
}

#[derive(Deserialize)]
pub struct ApplyPresetReq {
    pub preset_id: String,
}

pub async fn apply_preset(
    admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    Path(user_id): Path<String>,
    Json(req): Json<ApplyPresetReq>,
) -> Result<Json<serde_json::Value>, AppError> {
    require_own_preset(&state, &req.preset_id, &admin.admin_id).await?;
    let n = state
        .stores
        .models
        .apply_preset_to_user(
            crate::application::budget::Actor::Admin(&admin.admin_id, admin.role == "super_admin"),
            &req.preset_id,
            &user_id,
        )
        .await?;
    Ok(Json(serde_json::json!({ "ok": true, "applied": n })))
}
