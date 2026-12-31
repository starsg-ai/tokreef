use std::sync::Arc;

use axum::extract::{Multipart, Path, Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;

use crate::auth::middleware::AdminAuth;
use crate::error::AppError;
use crate::state::AppState;

use super::model::*;
use crate::application::credentials::Change;

#[derive(Deserialize)]
pub struct Mutation {
    pub auth_version: i64,
    #[serde(default)]
    pub password: String,
}
#[derive(Deserialize)]
pub struct Confirmation {
    pub password: String,
}
#[derive(Deserialize)]
pub struct Create {
    #[serde(flatten)]
    pub employee: CreateUserRequest,
    pub opening: Option<crate::application::budget::Opening>,
    #[serde(default)]
    pub password: String,
}
async fn confirm(state: &AppState, admin: &AdminAuth, password: &str) -> Result<(), AppError> {
    if admin.role != "super_admin" {
        state
            .stores
            .audit
            .write_audit_log(
                &admin.admin_id,
                "credential_denied",
                "admin",
                &admin.admin_id,
                Some("role"),
            )
            .await;
        return Err(AppError::Forbidden("Super administrator required".into()));
    }
    let account = state
        .stores
        .identity
        .find_admin_by_id(&admin.admin_id)
        .await?
        .ok_or_else(|| AppError::Forbidden("Account unavailable".into()))?;
    if account.role != "super_admin"
        || account.is_active == 0
        || !crate::auth::service::verify_password(password, &account.password_hash)?
    {
        state
            .stores
            .audit
            .write_audit_log(
                &admin.admin_id,
                "credential_denied",
                "admin",
                &admin.admin_id,
                Some("confirmation"),
            )
            .await;
        return Err(AppError::Forbidden("Administrator confirmation failed".into()));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// POST /admin/v1/users
// ---------------------------------------------------------------------------

pub async fn create_user_handler(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Json(req): Json<Create>,
) -> Result<Json<UserResponse>, AppError> {
    let deliver = admin.role == "super_admin";
    if req.opening.is_some() && !deliver {
        return Err(AppError::Forbidden("Super administrator required".into()));
    }
    if deliver {
        confirm(&state, &admin, &req.password).await?;
    }
    let mut resp = state
        .stores
        .employees
        .create_user(req.employee, &admin.admin_id, req.opening.as_ref())
        .await?;
    if !deliver {
        resp.secret_key = None;
    }
    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// GET /admin/v1/users
// ---------------------------------------------------------------------------

pub async fn list_users_handler(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Query(query): Query<UserListQuery>,
) -> Result<Json<UserListResponse>, AppError> {
    let mut resp = state.stores.employees.list_users(query).await?;
    if admin.role == "auditor" {
        for user in &mut resp.users {
            user.secret_key = None;
            user.sk_prefix = None;
        }
    }
    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// GET /admin/v1/users/:id
// ---------------------------------------------------------------------------

pub async fn get_user_handler(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Path(id): Path<String>,
) -> Result<Json<UserResponse>, AppError> {
    let mut resp = state.stores.employees.get_user_detail(&id).await?;
    if _admin.role == "auditor" {
        resp.secret_key = None;
        resp.sk_prefix = None;
    }
    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// PATCH /admin/v1/users/:id
// ---------------------------------------------------------------------------

pub async fn update_user_handler(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    Json(req): Json<UpdateUserRequest>,
) -> Result<Json<UserResponse>, AppError> {
    let resp = state.stores.employees.update_user(&id, req).await?;
    state
        .stores
        .audit
        .write_audit_log(&admin.admin_id, "update_user", "user", &id, None)
        .await;
    Ok(Json(resp))
}

// ---------------------------------------------------------------------------
// DELETE /admin/v1/users/:id
// ---------------------------------------------------------------------------

pub async fn deactivate_user_handler(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    Json(req): Json<Mutation>,
) -> Result<Json<UserResponse>, AppError> {
    confirm(&state, &admin, &req.password).await?;
    Ok(Json(
        state
            .stores
            .credentials
            .change(&admin.admin_id, &id, req.auth_version, Change::Disable)
            .await?,
    ))
}

// ---------------------------------------------------------------------------
// POST /admin/v1/users/:id/activate
// ---------------------------------------------------------------------------

pub async fn activate_user_handler(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    Json(req): Json<Mutation>,
) -> Result<Json<UserResponse>, AppError> {
    confirm(&state, &admin, &req.password).await?;
    Ok(Json(
        state
            .stores
            .credentials
            .change(&admin.admin_id, &id, req.auth_version, Change::Enable)
            .await?,
    ))
}

// ---------------------------------------------------------------------------
// POST /admin/v1/users/:id/rotate-key
// ---------------------------------------------------------------------------

pub async fn rotate_key_handler(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    Json(req): Json<Mutation>,
) -> Result<Json<UserResponse>, AppError> {
    confirm(&state, &admin, &req.password).await?;
    Ok(Json(
        state
            .stores
            .credentials
            .change(&admin.admin_id, &id, req.auth_version, Change::Rotate)
            .await?,
    ))
}

// ---------------------------------------------------------------------------
// POST /admin/v1/users/:id/revoke-key
// ---------------------------------------------------------------------------

pub async fn revoke_key_handler(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    Json(req): Json<Mutation>,
) -> Result<Json<UserResponse>, AppError> {
    confirm(&state, &admin, &req.password).await?;
    Ok(Json(
        state
            .stores
            .credentials
            .change(&admin.admin_id, &id, req.auth_version, Change::Revoke)
            .await?,
    ))
}

// ---------------------------------------------------------------------------
// POST /admin/v1/users/import  (multipart)
// ---------------------------------------------------------------------------

pub async fn import_users_handler(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    mut multipart: Multipart,
) -> Result<Json<BatchImportResult>, AppError> {
    let mut file_name = String::from("import.csv");
    let mut expected: Option<usize> = None;
    let mut opening: Option<crate::application::budget::Opening> = None;
    let mut csv_data: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("Multipart error: {}", e)))?
    {
        let name = field.name().unwrap_or("").to_string();
        if name == "count" {
            expected = Some(
                field
                    .text()
                    .await
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| AppError::BadRequest("Invalid employee count".into()))?,
            );
        } else if name == "opening" {
            if admin.role != "super_admin" {
                return Err(AppError::Forbidden("Super administrator required".into()));
            }
            opening = Some(
                serde_json::from_slice(
                    &field
                        .bytes()
                        .await
                        .map_err(|_| AppError::BadRequest("Invalid opening".into()))?,
                )
                .map_err(|_| AppError::BadRequest("Invalid budget or model list".into()))?,
            );
        } else if name == "file" {
            if let Some(fname) = field.file_name() {
                file_name = fname.to_string();
            }
            let data = field
                .bytes()
                .await
                .map_err(|e| AppError::BadRequest(format!("Failed to read file: {}", e)))?;
            csv_data = Some(data.to_vec());
        }
    }

    let csv_data = csv_data.ok_or_else(|| AppError::BadRequest("No file field in multipart body".into()))?;

    if csv_data.is_empty() {
        return Err(AppError::BadRequest("Uploaded CSV file is empty".into()));
    }

    if let Some(expected) = expected {
        let count = csv::ReaderBuilder::new()
            .flexible(true)
            .from_reader(csv_data.as_slice())
            .records()
            .count();
        if count != expected {
            return Err(AppError::BadRequest(
                "CSV rows differ from the confirmed count".into(),
            ));
        }
    }
    let (result, _csv_content) = state
        .stores
        .employees
        .import_users_from_csv(&admin.admin_id, &file_name, &csv_data, opening.as_ref())
        .await?;

    Ok(Json(result))
}

// ---------------------------------------------------------------------------
// GET /admin/v1/users/import/:batch_id/result
// ---------------------------------------------------------------------------

pub async fn get_import_result_handler(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Path(batch_id): Path<String>,
) -> Result<impl IntoResponse, AppError> {
    let (file_name, csv_content) = state.stores.employees.get_batch_result(&batch_id).await?;

    let disposition = format!("attachment; filename=\"result_{}\"", file_name.replace('"', "_"));

    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        csv_content,
    ))
}

// ---------------------------------------------------------------------------
// GET /admin/v1/users/import/history
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ImportHistoryQuery {
    #[serde(default = "default_page")]
    pub page: u32,
    #[serde(default = "default_page_size")]
    pub page_size: u32,
}

fn default_page() -> u32 {
    1
}
fn default_page_size() -> u32 {
    20
}

pub async fn list_imports_handler(
    State(state): State<Arc<AppState>>,
    _admin: AdminAuth,
    Query(query): Query<ImportHistoryQuery>,
) -> Result<Json<BatchImportListResponse>, AppError> {
    let (imports, total) = state
        .stores
        .employees
        .list_batch_imports(query.page, query.page_size)
        .await?;

    let now = crate::tz::now();

    let summaries = imports
        .into_iter()
        .map(|b| {
            let result_expired = b.result_csv.is_none()
                || b.result_expires_at
                    .as_ref()
                    .map(|exp| now >= *exp)
                    .unwrap_or(true);

            BatchImportSummary {
                id: b.id,
                file_name: b.file_name,
                total_rows: b.total_rows,
                success_count: b.success_count,
                skipped_count: b.skipped_count,
                failed_count: b.failed_count,
                status: b.status,
                result_expired,
                can_download_keys: !result_expired
                    && _admin.role == "super_admin"
                    && _admin.admin_id == b.admin_user_id,
                created_at: b.created_at,
            }
        })
        .collect();

    Ok(Json(BatchImportListResponse {
        imports: summaries,
        total,
    }))
}

pub async fn download_keys(
    State(state): State<Arc<AppState>>,
    admin: AdminAuth,
    Path(id): Path<String>,
    Json(req): Json<Confirmation>,
) -> Result<impl IntoResponse, AppError> {
    confirm(&state, &admin, &req.password).await?;
    let csv = state.stores.credentials.download(&admin.admin_id, &id).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=employee-keys.csv",
            ),
        ],
        csv,
    ))
}
