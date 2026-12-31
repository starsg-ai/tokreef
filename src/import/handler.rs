use axum::extract::{Multipart, State};
use axum::Json;
use std::sync::Arc;

use crate::auth::middleware::AdminAuth;
use crate::error::AppError;
use crate::state::AppState;

async fn read_file_field(mut mp: Multipart) -> Result<Vec<u8>, AppError> {
    while let Ok(Some(field)) = mp.next_field().await {
        if field.name() == Some("file") {
            let bytes = field
                .bytes()
                .await
                .map_err(|e| AppError::BadRequest(format!("读取上传失败: {}", e)))?;
            if bytes.is_empty() {
                return Err(AppError::BadRequest("文件为空".into()));
            }
            return Ok(bytes.to_vec());
        }
    }
    Err(AppError::BadRequest("缺少 file 字段".into()))
}

pub async fn import_orgs(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    mp: Multipart,
) -> Result<Json<serde_json::Value>, AppError> {
    let data = read_file_field(mp).await?;
    let r = state.stores.imports.import_orgs(&data).await?;
    Ok(Json(serde_json::to_value(r).unwrap()))
}

pub async fn import_members(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    mp: Multipart,
) -> Result<Json<serde_json::Value>, AppError> {
    let data = read_file_field(mp).await?;
    let r = state
        .stores
        .imports
        .import_members(&data, &_admin.admin_id)
        .await?;
    Ok(Json(serde_json::to_value(r).unwrap()))
}

pub async fn import_managers(
    _admin: AdminAuth,
    State(state): State<Arc<AppState>>,
    mp: Multipart,
) -> Result<Json<serde_json::Value>, AppError> {
    let data = read_file_field(mp).await?;
    let r = state.stores.imports.import_managers(&data).await?;
    Ok(Json(serde_json::to_value(r).unwrap()))
}
