#[cfg(test)]
use crate::config;
use crate::{auth, error, state::AppState};
use axum::extract::State;

use axum::Json;
use serde::Deserialize;
use std::sync::Arc;
#[derive(Debug, Deserialize)]
pub(super) struct LoginRequest {
    username: String,
    password: String,
}

pub(super) async fn admin_login_handler(
    State(state): State<Arc<AppState>>,
    Json(req): Json<LoginRequest>,
) -> Result<axum::response::Response, error::AppError> {
    let admin = state
        .stores
        .identity
        .find_admin_by_username(&req.username)
        .await?
        .ok_or_else(|| error::AppError::Unauthorized("Invalid credentials".into()))?;

    if admin.is_active == 0 {
        return Err(error::AppError::Unauthorized("Invalid credentials".into()));
    }

    let valid = auth::service::verify_password(&req.password, &admin.password_hash)?;
    if !valid {
        return Err(error::AppError::Unauthorized("Invalid credentials".into()));
    }

    let jwt = state.runtime.auth_live.read().unwrap().clone();
    let token = auth::service::create_jwt(
        admin.auth_version,
        &admin.id,
        &admin.username,
        &admin.role,
        &jwt.jwt_secret,
        jwt.jwt_expire_hours,
    )?;

    // Update last login time
    let _ = state.stores.identity.update_admin_login_time(&admin.id).await;

    use axum::response::IntoResponse;
    Ok(Json(serde_json::json!({
        "token": token,
        "admin": {
            "id": admin.id,
            "username": admin.username,
            "display_name": admin.display_name,
            "role": admin.role,
        }
    }))
    .into_response())
}

// ─── Change Password ───

#[derive(Debug, Deserialize)]
pub(super) struct ChangePasswordRequest {
    old_password: String,
    new_password: String,
}

pub(super) async fn change_password_handler(
    admin: auth::middleware::AdminAuth,
    State(state): State<Arc<AppState>>,
    Json(req): Json<ChangePasswordRequest>,
) -> Result<Json<serde_json::Value>, error::AppError> {
    if req.new_password.chars().count() < 8 {
        return Err(error::AppError::BadRequest(
            "New password must be at least 8 characters".into(),
        ));
    }

    let admin_user = state
        .stores
        .identity
        .find_admin_by_id(&admin.admin_id)
        .await?
        .ok_or_else(|| error::AppError::NotFound("Admin not found".into()))?;

    let valid = auth::service::verify_password(&req.old_password, &admin_user.password_hash)?;
    if !valid {
        return Err(error::AppError::Unauthorized("Old password is incorrect".into()));
    }

    let _guard = state.runtime.config_write_lock.lock().await;
    let config = &state.runtime.config;
    let path = config.config_override_path();
    if admin.username == config.auth.init_admin_username && path.is_file() {
        let mut table = state.file.read(&path)?;
        if let Some(auth) = table.get_mut("auth").and_then(|v| v.as_table_mut()) {
            auth.insert("init_admin_password".into(), toml::Value::String(String::new()));
            state.file.save(&path, &table)?;
        }
    }
    let new_hash = auth::service::hash_password(&req.new_password)?;
    state
        .stores
        .identity
        .update_admin_password(&admin.admin_id, &new_hash, admin_user.auth_version)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}
#[cfg(test)]
mod password_tests {
    use super::*;

    #[tokio::test]
    async fn change_password_enforces_eight_character_minimum() {
        let db = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query(include_str!("../../migrations/sqlite/0001_initial.sql"))
            .execute(&db)
            .await
            .unwrap();
        let original_hash = auth::service::hash_password("old-password").unwrap();
        sqlx::query("INSERT INTO admin_users (id, username, display_name, password_hash, role) VALUES ('owner', 'owner', 'Owner', ?, 'super_admin')")
            .bind(&original_hash).execute(&db).await.unwrap();
        let cfg = config::AppConfig::default();
        let tmp = tempfile::tempdir().unwrap();
        crate::infrastructure::keyfile::FileKeys::generate(&tmp.path().join("keys"), 1).unwrap();
        let keys =
            Arc::new(crate::infrastructure::keyfile::FileKeys::load(&tmp.path().join("keys"), 1).unwrap());
        let state = Arc::new(AppState::new(
            Box::new(crate::infrastructure::settings::TomlFile),
            cfg,
            crate::infrastructure::sqlite::stores(db, keys),
            crate::infrastructure::moka::local_caches(),
            7.0,
            "USD".into(),
        ));
        let admin = || auth::middleware::AdminAuth {
            admin_id: "owner".into(),
            username: "owner".into(),
            role: "super_admin".into(),
        };
        for short in ["123456", "1234567", "中文密码", "🔑🔑"] {
            let result = change_password_handler(
                admin(),
                State(state.clone()),
                Json(ChangePasswordRequest {
                    old_password: "old-password".into(),
                    new_password: short.into(),
                }),
            )
            .await;
            assert!(matches!(result, Err(error::AppError::BadRequest(_))));
            let account = state
                .stores
                .identity
                .find_admin_by_id("owner")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(account.password_hash, original_hash);
        }
        let _ = change_password_handler(
            admin(),
            State(state.clone()),
            Json(ChangePasswordRequest {
                old_password: "old-password".into(),
                new_password: "12345678".into(),
            }),
        )
        .await
        .unwrap();
        let account = state
            .stores
            .identity
            .find_admin_by_id("owner")
            .await
            .unwrap()
            .unwrap();
        assert!(auth::service::verify_password("12345678", &account.password_hash).unwrap());
        assert!(!auth::service::verify_password("old-password", &account.password_hash).unwrap());
    }
}
