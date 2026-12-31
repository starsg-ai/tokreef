use sqlx::SqlitePool;

use crate::error::AppError;
use crate::tz;

use crate::billing::model::{UsageQuery, UsageRecord, UsageSummary};

pub async fn insert_usage_record(
    pool: &SqlitePool,
    id: &str,
    user_id: &str,
    model_name: &str,
    request_id: &str,
    input_tokens: i64,
    output_tokens: i64,
    total_cost_cents: i64,
    response_latency_ms: Option<i64>,
    status_code: Option<i32>,
    error_message: Option<&str>,
    cache_creation_1h_tokens: i64,
) -> Result<(), AppError> {
    sqlx::query(
        r#"
        INSERT INTO usage_records (
            id, user_id, model_name, request_id,
            input_tokens, output_tokens,
            total_cost_cents,
            request_timestamp, response_latency_ms, status_code, error_message,
            cache_creation_1h_tokens,
            created_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(id)
    .bind(user_id)
    .bind(model_name)
    .bind(request_id)
    .bind(input_tokens)
    .bind(output_tokens)
    .bind(total_cost_cents)
    .bind(tz::now())
    .bind(response_latency_ms)
    .bind(status_code)
    .bind(error_message)
    .bind(cache_creation_1h_tokens)
    .bind(tz::now())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_usage_records(
    pool: &SqlitePool,
    query: &UsageQuery,
) -> Result<(Vec<UsageRecord>, i64), AppError> {
    let page = query.page.unwrap_or(1).max(1);
    let page_size = query.page_size.unwrap_or(20).min(100).max(1);
    list_usage_records_inner(pool, query, page_size, (page - 1) * page_size).await
}

pub async fn export_usage_records(
    pool: &SqlitePool,
    query: &UsageQuery,
) -> Result<Vec<UsageRecord>, AppError> {
    let (records, total) = list_usage_records_inner(pool, query, 10_000, 0).await?;
    if total > 10_000 {
        return Err(AppError::BadRequest(
            "Export exceeds 10000 rows. Narrow the date range.".into(),
        ));
    }
    Ok(records)
}

async fn list_usage_records_inner(
    pool: &SqlitePool,
    query: &UsageQuery,
    page_size: i64,
    offset: i64,
) -> Result<(Vec<UsageRecord>, i64), AppError> {
    let mut conditions = Vec::new();
    let mut bind_values: Vec<String> = Vec::new();

    if let Some(status) = query.settlement_status.as_deref() {
        match status {
            "review" => conditions.push("ur.settlement_status='review'".into()),
            "settled" | "historical" | "no_charge" => {
                conditions.push("ur.settlement_status = ?".into());
                bind_values.push(status.to_owned());
            }
            _ => return Err(AppError::BadRequest("Invalid settlement status".into())),
        }
    }
    if let Some(ref uid) = query.user_id {
        conditions.push("ur.user_id = ?".to_string());
        bind_values.push(uid.clone());
    }
    if let Some(ref search) = query.search {
        if !search.is_empty() {
            conditions.push("(u.employee_id LIKE ? OR u.name LIKE ?)".to_string());
            let pattern = format!("%{}%", search);
            bind_values.push(pattern.clone());
            bind_values.push(pattern);
        }
    }
    if let Some(ref mn) = query.model_name {
        conditions.push("ur.model_name = ?".to_string());
        bind_values.push(mn.clone());
    }
    if let Some(ref s) = query.start {
        conditions.push("ur.request_timestamp >= ?".to_string());
        bind_values.push(s.clone());
    }
    if let Some(ref e) = query.end {
        let end_val = if e.len() == 10 {
            format!("{}T23:59:59", e)
        } else {
            e.clone()
        };
        conditions.push("ur.request_timestamp <= ?".to_string());
        bind_values.push(end_val);
    }

    let join_clause = "LEFT JOIN users u ON ur.user_id = u.id";

    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    };

    let count_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT COUNT(*) as cnt FROM usage_records ur ")
        .push(join_clause)
        .push(" ")
        .push(&where_clause)
        .sql();
    let mut count_query = sqlx::query_scalar::<_, i64>(count_sql);
    for v in &bind_values {
        count_query = count_query.bind(v);
    }
    let total = count_query.fetch_one(pool).await?;

    let data_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "SELECT ur.*, u.name as user_name, u.employee_id as employee_id FROM usage_records ur ",
    )
    .push(join_clause)
    .push(" ")
    .push(&where_clause)
    .push(" ORDER BY ur.request_timestamp DESC, ur.id DESC LIMIT ? OFFSET ?")
    .sql();
    let mut data_query = sqlx::query_as::<_, UsageRecord>(data_sql);
    for v in &bind_values {
        data_query = data_query.bind(v);
    }
    data_query = data_query.bind(page_size).bind(offset);
    let records = data_query.fetch_all(pool).await?;

    Ok((records, total))
}

pub async fn get_usage_summary(
    pool: &SqlitePool,
    user_id: Option<&str>,
    start: Option<&str>,
    end: Option<&str>,
) -> Result<UsageSummary, AppError> {
    let mut conditions = Vec::new();
    let mut bind_values: Vec<String> = Vec::new();

    if let Some(uid) = user_id {
        conditions.push("user_id = ?".to_string());
        bind_values.push(uid.to_string());
    }
    if let Some(s) = start {
        conditions.push("request_timestamp >= ?".to_string());
        bind_values.push(s.to_string());
    }
    if let Some(e) = end {
        conditions.push("request_timestamp <= ?".to_string());
        bind_values.push(e.to_string());
    }

    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    };

    let sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT
            COALESCE(COUNT(*), 0) as total_requests,
            COALESCE(SUM(input_tokens), 0) as total_input_tokens,
            COALESCE(SUM(output_tokens), 0) as total_output_tokens,
            COALESCE(SUM(total_cost_cents), 0) as total_cost_cents
        FROM usage_records "#,
    )
    .push(&where_clause)
    .push(
        r#"
        "#,
    )
    .sql();

    let mut q = sqlx::query_as::<_, UsageSummary>(sql);
    for v in &bind_values {
        q = q.bind(v);
    }
    let summary = q.fetch_one(pool).await?;
    Ok(summary)
}

pub async fn get_user_usage(
    pool: &SqlitePool,
    user_id: &str,
    page: i64,
    page_size: i64,
) -> Result<(Vec<UsageRecord>, i64), AppError> {
    let query = UsageQuery {
        settlement_status: None,
        user_id: Some(user_id.to_string()),
        search: None,
        model_name: None,
        start: None,
        end: None,
        page: Some(page),
        page_size: Some(page_size),
    };
    list_usage_records(pool, &query).await
}
