/// Insert an audit log entry. Fire-and-forget: errors are logged but not propagated.
pub async fn write_audit_log(
    pool: &sqlx::SqlitePool,
    admin_user_id: &str,
    action: &str,
    target_type: &str,
    target_id: &str,
    details: Option<&str>,
) {
    let id = uuid::Uuid::new_v4().to_string();
    let now = crate::tz::now();
    if let Err(e) = sqlx::query(
        "INSERT INTO admin_audit_log (id, admin_user_id, action, target_type, target_id, details, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)"
    )
    .bind(&id)
    .bind(admin_user_id)
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(details)
    .bind(&now)
    .execute(pool)
    .await
    {
        tracing::error!("Failed to write audit log: {}", e);
    }
}

pub(super) async fn record(
    conn: &mut sqlx::SqliteConnection,
    admin: Option<&str>,
    action: &str,
    kind: &str,
    target: &str,
    details: serde_json::Value,
) -> Result<String, crate::error::AppError> {
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO admin_audit_log(id,admin_user_id,action,target_type,target_id,details,created_at) VALUES(?,?,?,?,?,?,?)")
        .bind(&id).bind(admin).bind(action).bind(kind).bind(target).bind(details.to_string()).bind(crate::tz::now()).execute(conn).await?;
    Ok(id)
}
