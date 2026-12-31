use sqlx::SqlitePool;

use crate::error::AppError;
use crate::tz;

pub use crate::application::queries::AdminUser;
pub async fn find_active_sk_by_hash(
    pool: &SqlitePool,
    digest: &str,
) -> Result<Option<(String, bool)>, AppError> {
    Ok(sqlx::query_as("SELECT k.user_id,k.is_active FROM secret_keys k JOIN users u ON k.user_id=u.id WHERE k.sk_hash=? AND k.is_active=1 AND u.is_active=1").bind(digest).fetch_optional(pool).await?)
}

pub async fn find_admin_by_username(
    pool: &SqlitePool,
    username: &str,
) -> Result<Option<AdminUser>, AppError> {
    let user = sqlx::query_as::<_, AdminUser>(
        "SELECT auth_version,id, username, password_hash, display_name, role, is_active, \
         last_login_at, created_at, updated_at FROM admin_users WHERE username = ?",
    )
    .bind(username)
    .fetch_optional(pool)
    .await?;
    Ok(user)
}

/// Find an admin user by id.
pub async fn find_admin_by_id(pool: &SqlitePool, id: &str) -> Result<Option<AdminUser>, AppError> {
    let user = sqlx::query_as::<_, AdminUser>(
        "SELECT auth_version,id, username, password_hash, display_name, role, is_active, \
         last_login_at, created_at, updated_at FROM admin_users WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(user)
}

/// Insert a new admin user.
pub async fn insert_admin(pool: impl sqlx::SqliteExecutor<'_>, user: &AdminUser) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO admin_users (id, username, password_hash, display_name, role, \
         is_active, last_login_at, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&user.id)
    .bind(&user.username)
    .bind(&user.password_hash)
    .bind(&user.display_name)
    .bind(&user.role)
    .bind(user.is_active)
    .bind(&user.last_login_at)
    .bind(&user.created_at)
    .bind(&user.updated_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// List all admin users.
pub async fn list_admins(pool: &SqlitePool) -> Result<Vec<AdminUser>, AppError> {
    let users = sqlx::query_as::<_, AdminUser>(
        "SELECT auth_version,id, username, password_hash, display_name, role, is_active, \
         last_login_at, created_at, updated_at FROM admin_users ORDER BY created_at",
    )
    .fetch_all(pool)
    .await?;
    Ok(users)
}

/// Delete an admin user by id.
pub async fn delete_admin(pool: &SqlitePool, id: &str) -> Result<(), AppError> {
    sqlx::query("DELETE FROM admin_users WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Update an admin user's password hash.
pub async fn update_admin_password(
    pool: &SqlitePool,
    id: &str,
    new_hash: &str,
    expected: i64,
) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    let changed=sqlx::query("UPDATE admin_users SET password_hash=?,auth_version=auth_version+1,updated_at=? WHERE id=? AND auth_version=? AND is_active=1")
 .bind(new_hash).bind(tz::now()).bind(id).bind(expected).execute(&mut *tx).await?;
    if changed.rows_affected() != 1 {
        return Err(AppError::Conflict("Account changed".into()));
    }
    super::audit::record(
        &mut tx,
        Some(id),
        "change_password",
        "admin",
        id,
        serde_json::json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Update an admin user's last login timestamp.
pub async fn update_admin_login_time(pool: &SqlitePool, id: &str) -> Result<(), AppError> {
    let now = tz::now();
    sqlx::query("UPDATE admin_users SET last_login_at = ?, updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}
