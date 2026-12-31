pub use crate::statistics::model::*;
use sqlx::SqlitePool;

use crate::error::AppError;

// Queries
// ─────────────────────────────────────────────

pub async fn query_overview(
    db: &SqlitePool,
    start: &str,
    end: &str,
    display: &str,
    usd_to_cny_rate: f64,
) -> Result<OverviewStats, AppError> {
    let cost_expr =
        crate::billing::service::display_cost_sql("total_cost_cents", "currency", display, usd_to_cny_rate);
    let sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT
            COUNT(*) as total_requests,
            COALESCE(SUM(input_tokens), 0) as total_input_tokens,
            COALESCE(SUM(output_tokens), 0) as total_output_tokens,
            COALESCE(SUM("#,
    )
    .push(&cost_expr)
    .push(
        r#"), 0) as total_cost_cents,
            COUNT(DISTINCT user_id) as active_users,
            COUNT(DISTINCT model_name) as active_models
        FROM usage_records
        WHERE request_timestamp BETWEEN ?1 AND ?2
        "#,
    )
    .sql();
    let row = sqlx::query_as::<_, (i64, i64, i64, i64, i64, i64)>(sql)
        .bind(start)
        .bind(end)
        .fetch_one(db)
        .await?;

    let avg_latency: (Option<i64>,) = sqlx::query_as(
        r#"
        SELECT CAST(AVG(response_latency_ms) AS INTEGER)
        FROM usage_records
        WHERE request_timestamp BETWEEN ?1 AND ?2
          AND response_latency_ms IS NOT NULL
        "#,
    )
    .bind(start)
    .bind(end)
    .fetch_one(db)
    .await?;

    let avg_cost = if row.0 > 0 { row.3 / row.0 } else { 0 };

    Ok(OverviewStats {
        total_requests: row.0,
        total_input_tokens: row.1,
        total_output_tokens: row.2,
        total_cost_cents: row.3,
        active_users: row.4,
        active_models: row.5,
        avg_cost_per_request_cents: avg_cost,
        avg_latency_ms: avg_latency.0.unwrap_or(0),
    })
}

pub async fn query_model_ranking(
    db: &SqlitePool,
    start: &str,
    end: &str,
    sort_by: &str,
) -> Result<Vec<ModelRankingRow>, AppError> {
    // We need total cost for percentage calculation
    let (total_cost,): (i64,) = sqlx::query_as(
        "SELECT COALESCE(SUM(total_cost_cents), 0) FROM usage_records WHERE request_timestamp BETWEEN ?1 AND ?2",
    )
    .bind(start)
    .bind(end)
    .fetch_one(db)
    .await?;

    let (total_requests,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM usage_records WHERE request_timestamp BETWEEN ?1 AND ?2")
            .bind(start)
            .bind(end)
            .fetch_one(db)
            .await?;

    let order_clause = match sort_by {
        "requests" => "total_requests DESC",
        "tokens" => "(total_input_tokens + total_output_tokens) DESC",
        _ => "total_cost_cents DESC", // default: cost
    };

    let query = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT
            ur.model_name,
            mc.display_name,
            COUNT(*) as total_requests,
            COALESCE(SUM(ur.input_tokens), 0) as total_input_tokens,
            COALESCE(SUM(ur.output_tokens), 0) as total_output_tokens,
            COALESCE(SUM(ur.cache_hit_tokens), 0) as total_cache_hit_tokens,
            COALESCE(SUM(ur.cache_creation_tokens), 0) as total_cache_creation_tokens,
            COALESCE(SUM(ur.total_cost_cents), 0) as total_cost_cents,
            CAST(COALESCE(AVG(ur.response_latency_ms), 0) AS INTEGER) as avg_latency_ms,
            mc.currency as currency
        FROM usage_records ur
        LEFT JOIN model_configs mc ON ur.model_name = mc.model_name
        WHERE ur.request_timestamp BETWEEN ?1 AND ?2
        GROUP BY ur.model_name
        ORDER BY "#,
    )
    .push(order_clause)
    .push(
        r#"
        "#,
    )
    .sql();

    let rows = sqlx::query_as::<
        _,
        (
            String,
            Option<String>,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
            Option<String>,
        ),
    >(query)
    .bind(start)
    .bind(end)
    .fetch_all(db)
    .await?;

    let result = rows
        .into_iter()
        .map(
            |(
                model_name,
                display_name,
                reqs,
                inp,
                out,
                cache_hit,
                cache_creation,
                cost,
                latency,
                currency,
            )| {
                ModelRankingRow {
                    model_name,
                    display_name,
                    total_requests: reqs,
                    total_input_tokens: inp,
                    total_output_tokens: out,
                    total_cache_hit_tokens: cache_hit,
                    total_cache_creation_tokens: cache_creation,
                    total_cost_cents: cost,
                    cost_percentage: if total_cost > 0 {
                        (cost as f64 / total_cost as f64) * 100.0
                    } else {
                        0.0
                    },
                    request_percentage: if total_requests > 0 {
                        (reqs as f64 / total_requests as f64) * 100.0
                    } else {
                        0.0
                    },
                    avg_latency_ms: latency,
                    currency,
                }
            },
        )
        .collect();

    Ok(result)
}

pub async fn query_model_detail(
    db: &SqlitePool,
    model_name: &str,
    start: &str,
    end: &str,
) -> Result<Option<ModelDetailSummary>, AppError> {
    let row = sqlx::query_as::<_, (String, Option<String>, i64, i64, i64, i64, i64, i64, i64)>(
        r#"
        SELECT
            mc.model_name,
            mc.display_name,
            mc.input_price_per_million_tokens_cents,
            mc.output_price_per_million_tokens_cents,
            COALESCE(COUNT(ur.id), 0),
            COALESCE(SUM(ur.input_tokens), 0),
            COALESCE(SUM(ur.output_tokens), 0),
            COALESCE(SUM(ur.total_cost_cents), 0),
            CAST(COALESCE(AVG(ur.response_latency_ms), 0) AS INTEGER)
        FROM model_configs mc
        LEFT JOIN usage_records ur
            ON ur.model_name = mc.model_name
            AND ur.request_timestamp BETWEEN ?2 AND ?3
        WHERE mc.model_name = ?1
        GROUP BY mc.model_name
        "#,
    )
    .bind(model_name)
    .bind(start)
    .bind(end)
    .fetch_optional(db)
    .await?;

    Ok(row.map(|r| ModelDetailSummary {
        model_name: r.0,
        display_name: r.1,
        input_price: r.2,
        output_price: r.3,
        total_requests: r.4,
        total_input_tokens: r.5,
        total_output_tokens: r.6,
        total_cost_cents: r.7,
        avg_latency_ms: r.8,
    }))
}

pub async fn query_model_top_users(
    db: &SqlitePool,
    model_name: &str,
    start: &str,
    end: &str,
    limit: i64,
) -> Result<Vec<ModelTopUser>, AppError> {
    let rows = sqlx::query_as::<_, (String, String, i64, i64)>(
        r#"
        SELECT
            ur.user_id,
            u.name,
            COUNT(*) as requests,
            COALESCE(SUM(ur.total_cost_cents), 0) as cost_cents
        FROM usage_records ur
        JOIN users u ON ur.user_id = u.id
        WHERE ur.model_name = ?1
          AND ur.request_timestamp BETWEEN ?2 AND ?3
        GROUP BY ur.user_id
        ORDER BY cost_cents DESC
        LIMIT ?4
        "#,
    )
    .bind(model_name)
    .bind(start)
    .bind(end)
    .bind(limit)
    .fetch_all(db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(user_id, name, requests, cost_cents)| ModelTopUser {
            user_id,
            name,
            requests,
            cost_cents,
        })
        .collect())
}

pub async fn query_model_daily_trend(
    db: &SqlitePool,
    model_name: &str,
    start: &str,
    end: &str,
) -> Result<Vec<ModelDailyTrendPoint>, AppError> {
    let rows = sqlx::query_as::<_, (String, i64, i64, i64, i64)>(
        r#"
        SELECT
            DATE(request_timestamp) as date,
            COUNT(*) as requests,
            COALESCE(SUM(input_tokens), 0),
            COALESCE(SUM(output_tokens), 0),
            COALESCE(SUM(total_cost_cents), 0)
        FROM usage_records
        WHERE model_name = ?1
          AND request_timestamp BETWEEN ?2 AND ?3
        GROUP BY DATE(request_timestamp)
        ORDER BY date
        "#,
    )
    .bind(model_name)
    .bind(start)
    .bind(end)
    .fetch_all(db)
    .await?;

    Ok(rows
        .into_iter()
        .map(|(date, requests, inp, out, cost)| ModelDailyTrendPoint {
            date,
            requests,
            input_tokens: inp,
            output_tokens: out,
            cost_cents: cost,
        })
        .collect())
}

pub async fn query_user_ranking(
    db: &SqlitePool,
    start: &str,
    end: &str,
    sort_by: &str,
    business_unit: Option<&str>,
    department: Option<&str>,
    org_node_id: Option<&str>,
    page: i64,
    page_size: i64,
    display: &str,
    rate: f64,
) -> Result<(Vec<UserRankingRow>, i64), AppError> {
    let offset = (page - 1) * page_size;

    let order_clause = match sort_by {
        "requests" => "total_requests DESC",
        "tokens" => "total_cost_cents DESC",
        _ => "total_cost_cents DESC",
    };

    // Build dynamic WHERE clause for organization filters
    let mut conditions = vec!["ur.request_timestamp BETWEEN ?1 AND ?2".to_string()];
    let mut bind_idx = 3;
    if business_unit.is_some() {
        conditions.push(format!("u.business_unit = ?{}", bind_idx));
        bind_idx += 1;
    }
    if department.is_some() {
        conditions.push(format!("u.department = ?{}", bind_idx));
        bind_idx += 1;
    }
    if org_node_id.is_some() {
        // Match the path prefix to include descendants as in user management.
        conditions.push(format!(
            "u.id IN (SELECT m.user_id FROM org_membership m JOIN org_node n ON n.id = m.org_node_id \
             WHERE n.path LIKE (SELECT path FROM org_node WHERE id = ?{}) || '%')",
            bind_idx
        ));
        bind_idx += 1;
    }

    let where_clause = conditions.join(" AND ");

    // Total distinct users matching the same filters, so the frontend can paginate
    // beyond the first page (bind positions mirror the main query: ?1/?2 = date range,
    // then optional business_unit/department).
    let count_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        "SELECT COUNT(DISTINCT u.id) FROM usage_records ur JOIN users u ON ur.user_id = u.id WHERE ",
    )
    .push(&where_clause)
    .sql();
    let mut cq = sqlx::query_scalar::<_, i64>(count_sql).bind(start).bind(end);
    if let Some(bu) = business_unit {
        cq = cq.bind(bu);
    }
    if let Some(dept) = department {
        cq = cq.bind(dept);
    }
    if let Some(node) = org_node_id {
        cq = cq.bind(node);
    }
    let total = cq.fetch_one(db).await?;

    let query = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT
            u.id as user_id,
            u.employee_id,
            u.name,
            u.email,
            u.business_unit,
            u.department,
            u.team,
            COUNT(*) as total_requests,
            COALESCE(SUM(ur.input_tokens), 0) as total_input_tokens,
            COALESCE(SUM(ur.output_tokens), 0) as total_output_tokens,
            COALESCE(SUM(ur.input_tokens + ur.output_tokens), 0) as total_tokens,
            COALESCE(SUM(ur.cache_hit_tokens), 0) as total_cache_hit_tokens,
            COALESCE(SUM(ur.cache_creation_tokens), 0) as total_cache_creation_tokens,
            COALESCE(SUM("#,
    )
    .push(crate::billing::service::display_cost_sql(
        "ur.total_cost_cents",
        "ur.currency",
        display,
        rate,
    ))
    .push(
        r#"), 0) as total_cost_cents
        FROM usage_records ur
        JOIN users u ON ur.user_id = u.id
        WHERE "#,
    )
    .push(&where_clause)
    .push(
        r#"
        GROUP BY u.id
        ORDER BY "#,
    )
    .push(order_clause)
    .push(
        r#"
        LIMIT ?"#,
    )
    .push(bind_idx)
    .push(r#" OFFSET ?"#)
    .push(bind_idx + 1)
    .push(
        r#"
        "#,
    )
    .sql();

    // Due to dynamic bind positions, we use a manual approach
    let mut q = sqlx::query_as::<
        _,
        (
            String,
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
        ),
    >(query)
    .bind(start)
    .bind(end);

    if let Some(bu) = business_unit {
        q = q.bind(bu);
    }
    if let Some(dept) = department {
        q = q.bind(dept);
    }
    if let Some(node) = org_node_id {
        q = q.bind(node);
    }
    q = q.bind(page_size).bind(offset);

    let rows = q.fetch_all(db).await?;

    // For each user, fetch quota info and top model (could be optimized with subqueries)
    // Load memberships for the page in one batch.
    let mut nodes_by_user =
        crate::org::repository::nodes_for_users(db, &rows.iter().map(|r| r.0.clone()).collect::<Vec<_>>())
            .await?;
    let mut result = Vec::with_capacity(rows.len());
    for (
        user_id,
        employee_id,
        name,
        email,
        bu,
        dept,
        team,
        total_requests,
        total_input_tokens,
        total_output_tokens,
        total_tokens,
        total_cache_hit_tokens,
        total_cache_creation_tokens,
        total_cost,
    ) in rows
    {
        let budget = super::quota_service::summary(db, &user_id).await?;
        let (limit, used) = (Some(budget.amount_microcents), Some(budget.used_microcents));
        let usage_pct = match (limit, used) {
            (Some(l), Some(u)) if l > 0 => Some((u as f64 / l as f64) * 100.0),
            _ => None,
        };

        // Get top model (order by cost converted to a common currency so mixed-currency
        // users are ranked correctly).
        let top_model_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
            r#"
            SELECT model_name
            FROM usage_records
            WHERE user_id = ?1 AND request_timestamp BETWEEN ?2 AND ?3
            GROUP BY model_name
            ORDER BY SUM("#,
        )
        .push(crate::billing::service::display_cost_sql(
            "total_cost_cents",
            "currency",
            display,
            rate,
        ))
        .push(
            r#") DESC
            LIMIT 1
            "#,
        )
        .sql();
        let top_model: Option<(String,)> = sqlx::query_as(top_model_sql)
            .bind(&user_id)
            .bind(start)
            .bind(end)
            .fetch_optional(db)
            .await?;

        // Quota is stored in USD; convert to the display currency for the row
        // (usage_pct already computed from the USD values above — a ratio, unaffected).
        let disp_limit = limit.map(|v| crate::billing::service::convert_currency(v, "USD", display, rate));
        let disp_used = used.map(|v| crate::billing::service::convert_currency(v, "USD", display, rate));

        result.push(UserRankingRow {
            org_nodes: nodes_by_user.remove(&user_id).unwrap_or_default(),
            user_id,
            employee_id,
            name,
            email,
            business_unit: bu,
            department: dept,
            team,
            total_requests,
            total_input_tokens,
            total_output_tokens,
            total_tokens,
            total_cache_hit_tokens,
            total_cache_creation_tokens,
            total_cost_cents: total_cost,
            quota_amount_microcents: disp_limit,
            quota_used_microcents: disp_used,
            quota_usage_percentage: usage_pct,
            top_model: top_model.map(|t| t.0),
        });
    }

    Ok((result, total))
}

pub async fn query_user_detail_summary(
    db: &SqlitePool,
    user_id: &str,
    start: &str,
    end: &str,
    display: &str,
    rate: f64,
) -> Result<UserDetailSummary, AppError> {
    let cost_expr = crate::billing::service::display_cost_sql("total_cost_cents", "currency", display, rate);
    let sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT
            COUNT(*),
            COALESCE(SUM("#,
    )
    .push(&cost_expr)
    .push(
        r#"), 0),
            CAST(COALESCE(AVG(response_latency_ms), 0) AS INTEGER),
            COALESCE(SUM(input_tokens), 0),
            COALESCE(SUM(output_tokens), 0),
            COALESCE(SUM(input_tokens + output_tokens), 0)
        FROM usage_records
        WHERE user_id = ?1
          AND request_timestamp BETWEEN ?2 AND ?3
        "#,
    )
    .sql();
    let row = sqlx::query_as::<_, (i64, i64, i64, i64, i64, i64)>(sql)
        .bind(user_id)
        .bind(start)
        .bind(end)
        .fetch_one(db)
        .await?;

    Ok(UserDetailSummary {
        total_requests: row.0,
        total_cost_cents: row.1,
        avg_latency_ms: row.2,
        total_input_tokens: row.3,
        total_output_tokens: row.4,
        total_tokens: row.5,
    })
}

/// Per-user usage sums including cache token breakdown, for the agent
/// self-service endpoint (GET /v1/me/usage on the proxy port).
/// Cost is returned in both USD and CNY (per-row currency conversion).
pub async fn query_agent_usage_summary(
    db: &SqlitePool,
    user_id: &str,
    start: &str,
    end: &str,
    rate: f64,
) -> Result<AgentUsageSummary, AppError> {
    let cost_usd = crate::billing::service::display_cost_sql("total_cost_cents", "currency", "USD", rate);
    let cost_cny = crate::billing::service::display_cost_sql("total_cost_cents", "currency", "CNY", rate);
    let sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT
            COUNT(*),
            COALESCE(SUM("#,
    )
    .push(cost_usd)
    .push(
        r#"), 0),
            COALESCE(SUM("#,
    )
    .push(cost_cny)
    .push(
        r#"), 0),
            COALESCE(SUM(input_tokens), 0),
            COALESCE(SUM(output_tokens), 0),
            COALESCE(SUM(cache_hit_tokens), 0),
            COALESCE(SUM(cache_creation_tokens + cache_creation_1h_tokens), 0)
        FROM usage_records
        WHERE user_id = ?1
          AND request_timestamp BETWEEN ?2 AND ?3
        "#,
    )
    .sql();
    let row = sqlx::query_as::<_, (i64, i64, i64, i64, i64, i64, i64)>(sql)
        .bind(user_id)
        .bind(start)
        .bind(end)
        .fetch_one(db)
        .await?;

    Ok(AgentUsageSummary {
        total_requests: row.0,
        total_cost_cents_usd: row.1,
        total_cost_cents_cny: row.2,
        total_input_tokens: row.3,
        total_output_tokens: row.4,
        total_cache_read_tokens: row.5,
        total_cache_creation_tokens: row.6,
    })
}

pub async fn query_user_model_breakdown(
    db: &SqlitePool,
    user_id: &str,
    start: &str,
    end: &str,
    display: &str,
    rate: f64,
) -> Result<Vec<UserModelBreakdown>, AppError> {
    let cost_expr = crate::billing::service::display_cost_sql("total_cost_cents", "currency", display, rate);
    let total_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT COALESCE(SUM("#,
    )
    .push(&cost_expr)
    .push(
        r#"), 0)
        FROM usage_records
        WHERE user_id = ?1 AND request_timestamp BETWEEN ?2 AND ?3
        "#,
    )
    .sql();
    let (total_cost,): (i64,) = sqlx::query_as(total_sql)
        .bind(user_id)
        .bind(start)
        .bind(end)
        .fetch_one(db)
        .await?;

    let rows_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT
            model_name,
            COUNT(*) as requests,
            COALESCE(SUM("#,
    )
    .push(&cost_expr)
    .push(
        r#"), 0) as cost_cents
        FROM usage_records
        WHERE user_id = ?1
          AND request_timestamp BETWEEN ?2 AND ?3
        GROUP BY model_name
        ORDER BY cost_cents DESC
        "#,
    )
    .sql();
    let rows = sqlx::query_as::<_, (String, i64, i64)>(rows_sql)
        .bind(user_id)
        .bind(start)
        .bind(end)
        .fetch_all(db)
        .await?;

    Ok(rows
        .into_iter()
        .map(|(model_name, requests, cost_cents)| UserModelBreakdown {
            model_name,
            requests,
            cost_cents,
            percentage: if total_cost > 0 {
                (cost_cents as f64 / total_cost as f64) * 100.0
            } else {
                0.0
            },
        })
        .collect())
}

pub async fn query_user_daily_trend(
    db: &SqlitePool,
    user_id: &str,
    start: &str,
    end: &str,
    display: &str,
    rate: f64,
) -> Result<Vec<DailyTrendPoint>, AppError> {
    let cost_expr = crate::billing::service::display_cost_sql("total_cost_cents", "currency", display, rate);
    let sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT
            DATE(request_timestamp) as date,
            COUNT(*) as requests,
            COALESCE(SUM("#,
    )
    .push(&cost_expr)
    .push(
        r#"), 0) as cost_cents
        FROM usage_records
        WHERE user_id = ?1
          AND request_timestamp BETWEEN ?2 AND ?3
        GROUP BY DATE(request_timestamp)
        ORDER BY date
        "#,
    )
    .sql();
    let rows = sqlx::query_as::<_, (String, i64, i64)>(sql)
        .bind(user_id)
        .bind(start)
        .bind(end)
        .fetch_all(db)
        .await?;

    Ok(rows
        .into_iter()
        .map(|(date, requests, cost_cents)| DailyTrendPoint {
            date,
            requests,
            cost_cents,
        })
        .collect())
}

pub async fn query_trends(
    db: &SqlitePool,
    start: &str,
    end: &str,
    granularity: &str,
    model: Option<&str>,
    user_id: Option<&str>,
    display: &str,
    rate: f64,
) -> Result<Vec<TrendDataPoint>, AppError> {
    let time_expr = match granularity {
        "hour" => "STRFTIME('%Y-%m-%dT%H:00:00', request_timestamp)",
        "week" => "DATE(request_timestamp, 'weekday 0', '-6 days')",
        "month" => "STRFTIME('%Y-%m-01', request_timestamp)",
        _ => "DATE(request_timestamp)", // day
    };

    let mut conditions = vec!["request_timestamp BETWEEN ?1 AND ?2".to_string()];
    let mut bind_idx = 3;

    if model.is_some() {
        conditions.push(format!("model_name = ?{}", bind_idx));
        bind_idx += 1;
    }
    if user_id.is_some() {
        conditions.push(format!("user_id = ?{}", bind_idx));
        // bind_idx += 1;
    }

    let where_clause = conditions.join(" AND ");

    let cost_expr = crate::billing::service::display_cost_sql("total_cost_cents", "currency", display, rate);
    let query = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT
            "#,
    )
    .push(time_expr)
    .push(
        r#" as timestamp,
            COUNT(*) as requests,
            COALESCE(SUM(input_tokens), 0),
            COALESCE(SUM(output_tokens), 0),
            COALESCE(SUM("#,
    )
    .push(&cost_expr)
    .push(
        r#"), 0)
        FROM usage_records
        WHERE "#,
    )
    .push(&where_clause)
    .push(
        r#"
        GROUP BY timestamp
        ORDER BY timestamp
        "#,
    )
    .sql();

    let mut q = sqlx::query_as::<_, (String, i64, i64, i64, i64)>(query)
        .bind(start)
        .bind(end);

    if let Some(m) = model {
        q = q.bind(m);
    }
    if let Some(uid) = user_id {
        q = q.bind(uid);
    }

    let rows = q.fetch_all(db).await?;

    Ok(rows
        .into_iter()
        .map(|(timestamp, requests, inp, out, cost)| TrendDataPoint {
            timestamp,
            requests,
            input_tokens: inp,
            output_tokens: out,
            cost_cents: cost,
        })
        .collect())
}

pub async fn query_department_stats(
    db: &SqlitePool,
    start: &str,
    end: &str,
    group_by: &str,
    display: &str,
    rate: f64,
) -> Result<Vec<DepartmentGroupRow>, AppError> {
    let cost_expr =
        crate::billing::service::display_cost_sql("ur.total_cost_cents", "ur.currency", display, rate);
    // Determine GROUP BY and SELECT columns based on grouping level
    let (group_cols, select_extra) = match group_by {
        "business_unit" => (
            "u.business_unit",
            "u.business_unit, NULL as department, NULL as team",
        ),
        "team" => (
            "u.business_unit, u.department, u.team",
            "u.business_unit, u.department, u.team",
        ),
        _ => (
            // department (default)
            "u.business_unit, u.department",
            "u.business_unit, u.department, NULL as team",
        ),
    };

    // Get total cost for percentage (converted to display currency). JOIN users so the
    // denominator counts exactly the rows the per-group query does — otherwise usage
    // records whose user was hard-deleted would inflate the denominator and make the
    // per-group percentages sum to < 100%.
    let total_cost_expr =
        crate::billing::service::display_cost_sql("ur.total_cost_cents", "ur.currency", display, rate);
    let total_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT COALESCE(SUM(")
        .push(total_cost_expr)
        .push("), 0) FROM usage_records ur JOIN users u ON ur.user_id = u.id WHERE ur.request_timestamp BETWEEN ?1 AND ?2").sql();
    let (total_cost,): (i64,) = sqlx::query_as(total_sql)
        .bind(start)
        .bind(end)
        .fetch_one(db)
        .await?;

    let query = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT
            "#,
    )
    .push(select_extra)
    .push(
        r#",
            COUNT(DISTINCT u.id) as user_count,
            COUNT(DISTINCT ur.user_id) as active_users,
            COUNT(*) as total_requests,
            COALESCE(SUM(ur.input_tokens), 0) as total_input_tokens,
            COALESCE(SUM(ur.output_tokens), 0) as total_output_tokens,
            COALESCE(SUM(ur.input_tokens + ur.output_tokens), 0) as total_tokens,
            COALESCE(SUM(ur.cache_hit_tokens), 0) as total_cache_hit_tokens,
            COALESCE(SUM(ur.cache_creation_tokens), 0) as total_cache_creation_tokens,
            COALESCE(SUM("#,
    )
    .push(&cost_expr)
    .push(
        r#"), 0) as total_cost_cents
        FROM usage_records ur
        JOIN users u ON ur.user_id = u.id
        WHERE ur.request_timestamp BETWEEN ?1 AND ?2
        GROUP BY "#,
    )
    .push(group_cols)
    .push(
        r#"
        ORDER BY total_cost_cents DESC
        "#,
    )
    .sql();

    let rows = sqlx::query_as::<
        _,
        (
            Option<String>,
            Option<String>,
            Option<String>,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
            i64,
        ),
    >(query)
    .bind(start)
    .bind(end)
    .fetch_all(db)
    .await?;

    let mut result = Vec::with_capacity(rows.len());
    for (
        bu,
        dept,
        team,
        user_count,
        active_users,
        total_requests,
        total_input_tokens,
        total_output_tokens,
        total_tokens,
        total_cache_hit_tokens,
        total_cache_creation_tokens,
        cost,
    ) in rows
    {
        // Find top model for this group (simplified: pick top model across the group)
        let top_model_query = match group_by {
            "business_unit" => {
                "SELECT ur.model_name FROM usage_records ur JOIN users u ON ur.user_id = u.id \
                 WHERE u.business_unit = ?1 AND ur.request_timestamp BETWEEN ?2 AND ?3 \
                 GROUP BY ur.model_name ORDER BY SUM(ur.total_cost_cents) DESC LIMIT 1"
            }
            "team" => {
                "SELECT ur.model_name FROM usage_records ur JOIN users u ON ur.user_id = u.id \
                 WHERE u.business_unit = ?1 AND u.department = ?2 AND u.team = ?3 \
                 AND ur.request_timestamp BETWEEN ?4 AND ?5 \
                 GROUP BY ur.model_name ORDER BY SUM(ur.total_cost_cents) DESC LIMIT 1"
            }
            _ => {
                "SELECT ur.model_name FROM usage_records ur JOIN users u ON ur.user_id = u.id \
                 WHERE u.business_unit = ?1 AND u.department = ?2 \
                 AND ur.request_timestamp BETWEEN ?3 AND ?4 \
                 GROUP BY ur.model_name ORDER BY SUM(ur.total_cost_cents) DESC LIMIT 1"
            }
        };

        let top_model: Option<(String,)> = match group_by {
            "business_unit" => {
                sqlx::query_as(top_model_query)
                    .bind(&bu)
                    .bind(start)
                    .bind(end)
                    .fetch_optional(db)
                    .await?
            }
            "team" => {
                sqlx::query_as(top_model_query)
                    .bind(&bu)
                    .bind(&dept)
                    .bind(&team)
                    .bind(start)
                    .bind(end)
                    .fetch_optional(db)
                    .await?
            }
            _ => {
                sqlx::query_as(top_model_query)
                    .bind(&bu)
                    .bind(&dept)
                    .bind(start)
                    .bind(end)
                    .fetch_optional(db)
                    .await?
            }
        };

        let avg_cost = if active_users > 0 { cost / active_users } else { 0 };

        result.push(DepartmentGroupRow {
            business_unit: bu,
            department: dept,
            team,
            org_node_id: None,
            org_node_code: None,
            org_node_name: None,
            user_count,
            active_users,
            total_requests,
            total_input_tokens,
            total_output_tokens,
            total_tokens,
            total_cache_hit_tokens,
            total_cache_creation_tokens,
            total_cost_cents: cost,
            cost_percentage: if total_cost > 0 {
                (cost as f64 / total_cost as f64) * 100.0
            } else {
                0.0
            },
            top_model: top_model.map(|t| t.0),
            avg_cost_per_user_cents: avg_cost,
        });
    }

    Ok(result)
}

/// Group by direct memberships without rolling up descendants.
/// Each membership counts once, so cost percentages may sum to over 100%.
pub async fn query_org_node_stats(
    db: &SqlitePool,
    start: &str,
    end: &str,
    display: &str,
    rate: f64,
) -> Result<Vec<DepartmentGroupRow>, AppError> {
    let cost_expr =
        crate::billing::service::display_cost_sql("ur.total_cost_cents", "ur.currency", display, rate);
    let total_cost_expr =
        crate::billing::service::display_cost_sql("total_cost_cents", "currency", display, rate);
    let total_sql = sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT COALESCE(SUM(")
        .push(total_cost_expr)
        .push("), 0) FROM usage_records WHERE request_timestamp BETWEEN ?1 AND ?2")
        .sql();
    let (total_cost,): (i64,) = sqlx::query_as(total_sql)
        .bind(start)
        .bind(end)
        .fetch_one(db)
        .await?;

    let query = sqlx::QueryBuilder::<sqlx::Sqlite>::new(
        r#"
        SELECT
            n.id, n.code, n.name,
            COUNT(DISTINCT ur.user_id) as active_users,
            COUNT(*) as total_requests,
            COALESCE(SUM(ur.input_tokens), 0) as total_input_tokens,
            COALESCE(SUM(ur.output_tokens), 0) as total_output_tokens,
            COALESCE(SUM(ur.input_tokens + ur.output_tokens), 0) as total_tokens,
            COALESCE(SUM(ur.cache_hit_tokens), 0) as total_cache_hit_tokens,
            COALESCE(SUM(ur.cache_creation_tokens), 0) as total_cache_creation_tokens,
            COALESCE(SUM("#,
    )
    .push(&cost_expr)
    .push(
        r#"), 0) as total_cost_cents
        FROM usage_records ur
        JOIN org_membership m ON m.user_id = ur.user_id
        JOIN org_node n ON n.id = m.org_node_id
        WHERE ur.request_timestamp BETWEEN ?1 AND ?2
        GROUP BY n.id
        ORDER BY total_cost_cents DESC
        "#,
    )
    .sql();
    let rows = sqlx::query_as::<_, (String, String, String, i64, i64, i64, i64, i64, i64, i64, i64)>(query)
        .bind(start)
        .bind(end)
        .fetch_all(db)
        .await?;

    let mut result = Vec::with_capacity(rows.len());
    for (
        node_id,
        code,
        name,
        active_users,
        total_requests,
        total_input_tokens,
        total_output_tokens,
        total_tokens,
        total_cache_hit_tokens,
        total_cache_creation_tokens,
        cost,
    ) in rows
    {
        let top_model: Option<(String,)> = sqlx::query_as(
            "SELECT ur.model_name FROM usage_records ur \
             JOIN org_membership m ON m.user_id = ur.user_id \
             WHERE m.org_node_id = ?1 AND ur.request_timestamp BETWEEN ?2 AND ?3 \
             GROUP BY ur.model_name ORDER BY SUM(ur.total_cost_cents) DESC LIMIT 1",
        )
        .bind(&node_id)
        .bind(start)
        .bind(end)
        .fetch_optional(db)
        .await?;

        result.push(DepartmentGroupRow {
            business_unit: None,
            department: None,
            team: None,
            org_node_id: Some(node_id),
            org_node_code: Some(code),
            org_node_name: Some(name),
            user_count: active_users,
            active_users,
            total_requests,
            total_input_tokens,
            total_output_tokens,
            total_tokens,
            total_cache_hit_tokens,
            total_cache_creation_tokens,
            total_cost_cents: cost,
            cost_percentage: if total_cost > 0 {
                (cost as f64 / total_cost as f64) * 100.0
            } else {
                0.0
            },
            top_model: top_model.map(|t| t.0),
            avg_cost_per_user_cents: if active_users > 0 { cost / active_users } else { 0 },
        });
    }

    Ok(result)
}

pub async fn query_quota_alerts(db: &SqlitePool, threshold_pct: f64) -> Result<Vec<QuotaAlertRow>, AppError> {
    let rows = sqlx::query_as::<_, (String, String, String, Option<String>)>(
        "SELECT id,name,employee_id,department FROM users WHERE is_active=1",
    )
    .fetch_all(db)
    .await?;
    let mut alerts = Vec::new();
    for (user_id, name, employee_id, department) in rows {
        let summary = super::quota_service::summary(db, &user_id).await?;
        let (effective_limit, used) = (summary.amount_microcents, summary.used_microcents);
        if effective_limit <= 0 {
            continue;
        }
        let pct = (used as f64 / effective_limit as f64) * 100.0;
        if pct >= threshold_pct {
            alerts.push(QuotaAlertRow {
                user_id,
                name,
                employee_id,
                department,
                used_microcents: used,
                amount_microcents: effective_limit,
                usage_pct: pct,
            });
        }
    }

    // Sort by usage percentage descending
    alerts.sort_by(|a, b| {
        b.usage_pct
            .partial_cmp(&a.usage_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    Ok(alerts)
}
