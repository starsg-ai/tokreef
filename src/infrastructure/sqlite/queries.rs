use crate::error::AppError;
use crate::{tz, user};
use sqlx::SqlitePool;
pub async fn public_models(pool: &SqlitePool) -> Result<Vec<crate::model::model::PublicModelInfo>, AppError> {
    let models = sqlx::query_as::<_, crate::model::model::PublicModelInfo>(
        "SELECT model_name, display_name, COALESCE(NULLIF(currency, ''), 'USD') AS currency, \
            input_price_per_million_tokens_cents, output_price_per_million_tokens_cents FROM model_configs WHERE is_enabled = 1 ORDER BY model_name",
    )
    .fetch_all(pool)
    .await?;
    Ok(models)
}
pub async fn set_auditor(pool: &SqlitePool, actor: &str, id: &str, active: bool) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    let result =
        sqlx::query("UPDATE admin_users SET auth_version=auth_version+1,is_active = ?, updated_at = ? WHERE id = ? AND role = 'auditor'")
            .bind(active)
            .bind(crate::tz::now())
            .bind(&id)
            .execute(&mut *tx)
            .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound("Auditor not found".into()));
    }
    super::audit::record(
        &mut tx,
        Some(actor),
        if active {
            "enable_auditor"
        } else {
            "disable_auditor"
        },
        "admin",
        id,
        serde_json::json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
pub async fn profile(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<
    (
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    ),
    AppError,
> {
    let user_row =
        sqlx::query_as::<
            _,
            (
                String,
                String,
                String,
                Option<String>,
                Option<String>,
                Option<String>,
            ),
        >("SELECT id, employee_id, name, business_unit, department, team FROM users WHERE id = ?1")
        .bind(&user_id)
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("User '{}' not found", user_id)))?;

    Ok(user_row)
}
pub async fn purge_records(
    pool: &SqlitePool,
    retention: &crate::config::RetentionConfig,
) -> Result<(), AppError> {
    let cutoff = tz::now_minus_days(retention.request_logs_days);
    if let Err(e) = sqlx::query("DELETE FROM request_logs WHERE created_at < ?")
        .bind(&cutoff)
        .execute(pool)
        .await
    {
        tracing::error!("Failed to clean request_logs: {}", e);
    }

    // Clean audit_log
    let audit_cutoff = tz::now_minus_days(retention.audit_log_days);
    if let Err(e) = sqlx::query("DELETE FROM admin_audit_log WHERE created_at < ?")
        .bind(&audit_cutoff)
        .execute(pool)
        .await
    {
        tracing::error!("Failed to clean admin_audit_log: {}", e);
    }

    // Clean expired batch import results
    let now = tz::now();
    if let Err(e) = user::repository::clear_expired_batch_results(pool, &now).await {
        tracing::error!("Failed to clean expired batch results: {}", e);
    }

    // Incremental vacuum to reclaim space
    if let Err(e) = sqlx::query("PRAGMA incremental_vacuum").execute(pool).await {
        tracing::error!("Failed to run incremental vacuum: {}", e);
    }

    // Clean rotated log files past logging.retention_days (0 = keep forever)
    Ok(())
}
pub async fn request_logs(
    pool: &SqlitePool,
    query: crate::application::queries::RequestLogQuery,
    redact: bool,
) -> Result<serde_json::Value, AppError> {
    let mut query = query;
    query.page_size = query.page_size.clamp(1, 200);
    let offset = (query.page.max(1) - 1).saturating_mul(query.page_size);

    let mut conditions: Vec<String> = Vec::new();
    let mut bind_values: Vec<String> = Vec::new();
    let mut needs_join = false;

    if let Some(ref uid) = query.user_id {
        conditions.push("rl.user_id = ?".to_string());
        bind_values.push(uid.clone());
    }
    if let Some(ref search) = query.search {
        if !search.is_empty() {
            needs_join = true;
            conditions.push("(u.employee_id LIKE ? OR u.name LIKE ?)".to_string());
            let pattern = format!("%{}%", search);
            bind_values.push(pattern.clone());
            bind_values.push(pattern);
        }
    }
    if let Some(ref s) = query.start {
        conditions.push("rl.created_at >= ?".to_string());
        bind_values.push(s.clone());
    }
    if let Some(ref e) = query.end {
        let end_val = if e.len() == 10 {
            format!("{}T23:59:59", e)
        } else {
            e.clone()
        };
        conditions.push("rl.created_at <= ?".to_string());
        bind_values.push(end_val);
    }

    let join_clause = if needs_join {
        "LEFT JOIN users u ON rl.user_id = u.id"
    } else {
        ""
    };
    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    };

    let count_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT COUNT(*) FROM request_logs rl ")
        .push(join_clause)
        .push(" ")
        .push(&where_clause)
        .sql();
    let mut count_q = sqlx::query_scalar::<_, i64>(count_sql);
    for v in &bind_values {
        count_q = count_q.bind(v);
    }
    let total: i64 = count_q.fetch_one(pool).await?;

    let data_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT rl.id, rl.user_id, rl.request_method, rl.request_path, rl.request_model, \
         rl.request_stream, rl.request_message_count, rl.first_user_message, \
         rl.error_type, rl.error_detail, rl.upstream_latency_ms, rl.total_latency_ms, \
         rl.first_token_ms, \
         rl.client_ip, rl.user_agent, rl.request_body, rl.response_body, rl.created_at, \
         u.name as user_name, u.employee_id as employee_id, \
         ur.input_tokens, ur.output_tokens, ur.cache_hit_tokens, ur.cache_creation_tokens, ur.total_cost_cents, ur.currency \
         FROM request_logs rl LEFT JOIN users u ON rl.user_id = u.id \
         LEFT JOIN usage_records ur ON rl.usage_record_id = ur.request_id \
         ")
        .push(&where_clause)
        .push(" ORDER BY rl.created_at DESC LIMIT ? OFFSET ?").sql();

    let mut data_q = sqlx::query(data_sql);
    for v in &bind_values {
        data_q = data_q.bind(v);
    }
    data_q = data_q.bind(query.page_size).bind(offset);
    let rows = data_q.fetch_all(pool).await?;

    use sqlx::Row;
    let logs: Vec<serde_json::Value> = rows
        .iter()
        .map(|r| {
            let stream_val: i32 = r.get("request_stream");
            serde_json::json!({
                "id": r.get::<String, _>("id"),
                "user_id": r.get::<String, _>("user_id"),
                "request_method": r.get::<String, _>("request_method"),
                "request_path": r.get::<String, _>("request_path"),
                "request_model": r.get::<Option<String>, _>("request_model"),
                "request_stream": stream_val != 0,
                "request_message_count": r.get::<Option<i32>, _>("request_message_count"),
                "first_user_message": if redact{None}else{r.get::<Option<String>, _>("first_user_message")},
                "error_type": r.get::<Option<String>, _>("error_type"),
                "error_detail": if redact{None}else{r.get::<Option<String>, _>("error_detail")},
                "upstream_latency_ms": r.get::<Option<i64>, _>("upstream_latency_ms"),
                "total_latency_ms": r.get::<Option<i64>, _>("total_latency_ms"),
                "first_token_ms": r.get::<Option<i64>, _>("first_token_ms"),
                "client_ip": if redact{None}else{r.get::<Option<String>, _>("client_ip")},
                "user_agent": if redact{None}else{r.get::<Option<String>, _>("user_agent")},
                "request_body": if redact { None } else { r.get::<Option<String>, _>("request_body") },
                "response_body": if redact { None } else { r.get::<Option<String>, _>("response_body") },
                "created_at": r.get::<String, _>("created_at"),
                "user_name": r.get::<Option<String>, _>("user_name"),
                "employee_id": r.get::<Option<String>, _>("employee_id"),
                "input_tokens": r.get::<Option<i64>, _>("input_tokens"),
                "output_tokens": r.get::<Option<i64>, _>("output_tokens"),
                "cache_hit_tokens": r.get::<Option<i64>, _>("cache_hit_tokens"),
                "cache_creation_tokens": r.get::<Option<i64>, _>("cache_creation_tokens"),
                "total_cost_cents": r.get::<Option<i64>, _>("total_cost_cents"),
                "currency": r.try_get::<Option<String>, _>("currency").ok().flatten(),
            })
        })
        .collect();

    Ok(serde_json::json!({
        "logs": logs,
        "total": total,
        "page": query.page,
        "page_size": query.page_size,
    }))
}
pub async fn audit_logs(
    pool: &SqlitePool,
    query: crate::application::queries::AuditLogQuery,
) -> Result<serde_json::Value, AppError> {
    let mut query = query;
    query.page_size = query.page_size.clamp(1, 200);
    let offset = (query.page.max(1) - 1).saturating_mul(query.page_size);

    let mut conditions: Vec<String> = Vec::new();
    let mut bind_values: Vec<String> = Vec::new();

    if let Some(ref action) = query.action {
        conditions.push("a.action = ?".to_string());
        bind_values.push(action.clone());
    }
    if let Some(ref admin_id) = query.admin_user_id {
        conditions.push("a.admin_user_id = ?".to_string());
        bind_values.push(admin_id.clone());
    }

    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    };

    let count_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT COUNT(*) FROM admin_audit_log a ")
        .push(&where_clause)
        .sql();
    let mut count_q = sqlx::query_scalar::<_, i64>(count_sql);
    for v in &bind_values {
        count_q = count_q.bind(v);
    }
    let total: i64 = count_q.fetch_one(pool).await?;

    let data_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT a.id, a.admin_user_id, au.display_name AS admin_name, a.action, a.target_type, a.target_id, a.details, a.created_at \
         FROM admin_audit_log a LEFT JOIN admin_users au ON a.admin_user_id = au.id ")
        .push(&where_clause)
        .push(" ORDER BY a.created_at DESC LIMIT ? OFFSET ?").sql();
    let mut data_q = sqlx::query_as::<
        _,
        (
            String,
            Option<String>,
            Option<String>,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
        ),
    >(data_sql);
    for v in &bind_values {
        data_q = data_q.bind(v);
    }
    data_q = data_q.bind(query.page_size).bind(offset);
    let rows = data_q.fetch_all(pool).await?;

    let logs: Vec<serde_json::Value> = rows
        .into_iter()
        .map(
            |(id, admin_user_id, admin_name, action, target_type, target_id, details, created_at)| {
                serde_json::json!({
                    "id": id,
                    "admin_user_id": admin_user_id,
                    "admin_name": admin_name.unwrap_or_default(),
                    "action": action,
                    "target_type": target_type,
                    "target_id": target_id,
                    "details": details,
                    "created_at": created_at,
                })
            },
        )
        .collect();

    Ok(serde_json::json!({
        "logs": logs,
        "total": total,
        "page": query.page,
        "page_size": query.page_size,
    }))
}
