use sqlx::SqlitePool;

use crate::error::AppError;

use crate::user::model::{BatchImport, User, UserListQuery};

// ---------------------------------------------------------------------------
// User CRUD
// ---------------------------------------------------------------------------

pub async fn insert_user(pool: &mut sqlx::SqliteConnection, user: &User) -> Result<(), AppError> {
    sqlx::query(
        r#"
        INSERT INTO users (id, employee_id, email, name, business_unit, department, team, is_active, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(&user.id)
    .bind(&user.employee_id)
    .bind(&user.email)
    .bind(&user.name)
    .bind(&user.business_unit)
    .bind(&user.department)
    .bind(&user.team)
    .bind(user.is_active)
    .bind(&user.created_at)
    .bind(&user.updated_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn find_user_by_id(pool: &SqlitePool, id: &str) -> Result<Option<User>, AppError> {
    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(user)
}

pub async fn find_user_by_email(pool: &SqlitePool, email: &str) -> Result<Option<User>, AppError> {
    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE email = ?")
        .bind(email)
        .fetch_optional(pool)
        .await?;
    Ok(user)
}

pub async fn find_user_by_employee_id(
    pool: &SqlitePool,
    employee_id: &str,
) -> Result<Option<User>, AppError> {
    let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE employee_id = ?")
        .bind(employee_id)
        .fetch_optional(pool)
        .await?;
    Ok(user)
}

/// List users with pagination, search and filters.
/// Returns `(rows, total_count)`.
pub async fn list_users(pool: &SqlitePool, query: &UserListQuery) -> Result<(Vec<User>, i64), AppError> {
    // Build WHERE clauses dynamically
    let mut conditions: Vec<String> = Vec::new();
    let mut bind_values: Vec<String> = Vec::new();

    if let Some(ref search) = query.search {
        let like = format!("%{}%", search);
        conditions.push("(employee_id LIKE ? OR email LIKE ? OR name LIKE ?)".to_string());
        // We need three copies of the same value for the three LIKE comparisons.
        bind_values.push(like.clone());
        bind_values.push(like.clone());
        bind_values.push(like);
    }
    if let Some(ref bu) = query.business_unit {
        conditions.push("business_unit = ?".to_string());
        bind_values.push(bu.clone());
    }
    if let Some(ref dept) = query.department {
        conditions.push("department = ?".to_string());
        bind_values.push(dept.clone());
    }
    if let Some(ref team) = query.team {
        conditions.push("team = ?".to_string());
        bind_values.push(team.clone());
    }
    if let Some(ref node_id) = query.org_node_id {
        // Use materialized path prefixes to include members of child teams.
        conditions.push(
            "id IN (SELECT m.user_id FROM org_membership m JOIN org_node n ON n.id = m.org_node_id \
             WHERE n.path LIKE (SELECT path FROM org_node WHERE id = ?) || '%')"
                .to_string(),
        );
        bind_values.push(node_id.clone());
    }
    if let Some(is_active) = query.is_active {
        conditions.push("is_active = ?".to_string());
        bind_values.push(if is_active {
            "1".to_string()
        } else {
            "0".to_string()
        });
    }

    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    };

    // Count query
    let count_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT COUNT(*) as cnt FROM users ")
        .push(&where_clause)
        .sql();
    let mut count_query = sqlx::query_scalar::<_, i64>(count_sql);
    for v in &bind_values {
        count_query = count_query.bind(v);
    }
    let total: i64 = count_query.fetch_one(pool).await?;

    // Data query
    let offset = ((query.page.max(1) - 1) * query.page_size) as i64;
    let limit = query.page_size as i64;
    let data_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT * FROM users ")
        .push(&where_clause)
        .push(" ORDER BY created_at DESC LIMIT ? OFFSET ?")
        .sql();
    let mut data_query = sqlx::query_as::<_, User>(data_sql);
    for v in &bind_values {
        data_query = data_query.bind(v);
    }
    data_query = data_query.bind(limit).bind(offset);
    let users = data_query.fetch_all(pool).await?;

    Ok((users, total))
}

pub async fn update_user(
    pool: &SqlitePool,
    id: &str,
    name: Option<&str>,
    business_unit: Option<&str>,
    department: Option<&str>,
    team: Option<&str>,
    now: &str,
) -> Result<bool, AppError> {
    let mut sets: Vec<String> = Vec::new();
    let mut bind_values: Vec<String> = Vec::new();

    if let Some(v) = name {
        sets.push("name = ?".to_string());
        bind_values.push(v.to_string());
    }
    if let Some(v) = business_unit {
        sets.push("business_unit = ?".to_string());
        bind_values.push(v.to_string());
    }
    if let Some(v) = department {
        sets.push("department = ?".to_string());
        bind_values.push(v.to_string());
    }
    if let Some(v) = team {
        sets.push("team = ?".to_string());
        bind_values.push(v.to_string());
    }

    if sets.is_empty() {
        return Ok(false);
    }

    sets.push("updated_at = ?".to_string());
    bind_values.push(now.to_string());

    let sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new("UPDATE users SET ")
        .push(sets.join(", "))
        .push(" WHERE id = ?")
        .sql();
    let mut q = sqlx::query(sql);
    for v in &bind_values {
        q = q.bind(v);
    }
    q = q.bind(id);
    let result = q.execute(pool).await?;
    Ok(result.rows_affected() > 0)
}

// SK prefix helper (reads from secret_keys table)
// ---------------------------------------------------------------------------

pub async fn find_active_sk_prefix(pool: &SqlitePool, user_id: &str) -> Result<Option<String>, AppError> {
    let prefix = sqlx::query_scalar::<_, String>(
        "SELECT sk_prefix FROM secret_keys WHERE user_id = ? AND is_active = 1 LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(prefix)
}

pub async fn insert_batch_import(pool: &SqlitePool, batch: &BatchImport) -> Result<(), AppError> {
    sqlx::query(
        r#"
        INSERT INTO batch_imports (id, admin_user_id, file_name, total_rows, success_count, skipped_count, failed_count, result_csv, result_expires_at, status, created_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(&batch.id)
    .bind(&batch.admin_user_id)
    .bind(&batch.file_name)
    .bind(batch.total_rows)
    .bind(batch.success_count)
    .bind(batch.skipped_count)
    .bind(batch.failed_count)
    .bind(&batch.result_csv)
    .bind(&batch.result_expires_at)
    .bind(&batch.status)
    .bind(&batch.created_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_batch_import(
    pool: &SqlitePool,
    id: &str,
    success_count: i64,
    skipped_count: i64,
    failed_count: i64,
    result_csv: &str,
    refs: &str,
    result_expires_at: &str,
    status: &str,
) -> Result<(), AppError> {
    sqlx::query(
        r#"
        UPDATE batch_imports
        SET success_count = ?, skipped_count = ?, failed_count = ?,
            result_csv = ?, issued_key_refs=?, result_expires_at = ?, status = ?
        WHERE id = ?
        "#,
    )
    .bind(success_count)
    .bind(skipped_count)
    .bind(failed_count)
    .bind(result_csv)
    .bind(refs)
    .bind(result_expires_at)
    .bind(status)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn find_batch_import(pool: &SqlitePool, id: &str) -> Result<Option<BatchImport>, AppError> {
    let row = sqlx::query_as::<_, BatchImport>("SELECT * FROM batch_imports WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn list_batch_imports(
    pool: &SqlitePool,
    page: u32,
    page_size: u32,
) -> Result<(Vec<BatchImport>, i64), AppError> {
    let total: i64 = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM batch_imports")
        .fetch_one(pool)
        .await?;

    let offset = ((page.max(1) - 1) * page_size) as i64;
    let limit = page_size as i64;
    let rows = sqlx::query_as::<_, BatchImport>(
        "SELECT * FROM batch_imports ORDER BY created_at DESC LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok((rows, total))
}

/// Clear result_csv for batches whose result_expires_at has passed.
pub async fn clear_expired_batch_results(pool: &SqlitePool, now: &str) -> Result<u64, AppError> {
    let result = sqlx::query(
        "UPDATE batch_imports SET result_csv = NULL, issued_key_refs='[]' WHERE result_expires_at IS NOT NULL AND result_expires_at < ? AND result_csv IS NOT NULL",
    )
    .bind(now)
    .execute(pool)
    .await?;
    Ok(result.rows_affected())
}
