use sqlx::{SqliteExecutor, SqlitePool};
use uuid::Uuid;

use crate::error::AppError;
use crate::tz;

use crate::grant::model::QuotaGrant;

macro_rules! active_filter {
    () => {
        "status = 'active' \
     AND (valid_from IS NULL OR valid_from <= ?1) \
     AND (valid_to IS NULL OR valid_to > ?1)"
    };
}

pub async fn get_grant(exec: impl SqliteExecutor<'_>, id: &str) -> Result<Option<QuotaGrant>, AppError> {
    Ok(
        sqlx::query_as::<_, QuotaGrant>("SELECT * FROM quota_grant WHERE id = ?")
            .bind(id)
            .fetch_optional(exec)
            .await?,
    )
}

/// Spend by earliest expiry (NULL last), lowest priority number, then creation time.
pub async fn active_user_grants_for_deduct(
    exec: impl SqliteExecutor<'_>,
    user_id: &str,
    now: &str,
) -> Result<Vec<QuotaGrant>, AppError> {
    // Match the scalar owner lookup in quota_service::snapshot so clearing
    // bound parameters does not force SQLite to recompile the debit query.
    let sql = concat!(
        "SELECT * FROM quota_grant WHERE owner_type = 'user' AND owner_id = (SELECT ?2) AND ",
        active_filter!(),
        " ORDER BY (valid_to IS NULL), valid_to ASC, priority ASC, created_at ASC, id ASC"
    );
    Ok(sqlx::query_as::<_, QuotaGrant>(sql)
        .bind(now)
        .bind(user_id)
        .fetch_all(exec)
        .await?)
}

/// Charge overages to the most recently updated active or exhausted grant.
pub async fn latest_chargeable_user_grant(
    exec: impl SqliteExecutor<'_>,
    now: &str,
    user_id: &str,
) -> Result<Option<String>, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM quota_grant WHERE owner_type = 'user' AND owner_id = ? \
         AND status IN ('active', 'exhausted') \
         AND (valid_from IS NULL OR valid_from<=?2) AND (valid_to IS NULL OR valid_to>?2) ORDER BY updated_at DESC, created_at DESC, id DESC LIMIT 1",
    )
    .bind(user_id).bind(now)
    .fetch_optional(exec)
    .await?)
}

/// Pool capacity equals the sum of active grants received by this node.
pub async fn node_capacity(exec: impl SqliteExecutor<'_>, node_id: &str, now: &str) -> Result<i64, AppError> {
    let sql = concat!(
        "SELECT COALESCE(SUM(amount_microcents), 0) FROM quota_grant \
         WHERE owner_type = 'org_node' AND owner_id = ?2 AND ",
        active_filter!()
    );
    Ok(sqlx::query_scalar(sql)
        .bind(now)
        .bind(node_id)
        .fetch_one(exec)
        .await?)
}

/// Sum allocations from this node, excluding frozen grants.
pub async fn allocated_from(
    exec: impl SqliteExecutor<'_>,
    source_org_node_id: &str,
) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount_microcents), 0) FROM quota_grant \
         WHERE source_org_node_id = ? AND status != 'frozen'",
    )
    .bind(source_org_node_id)
    .fetch_one(exec)
    .await?)
}

/// Break down allocations excluding frozen grants.
/// Return child allocations, member allocations and member spending.
pub async fn outflow_from(pool: &SqlitePool, source_org_node_id: &str) -> Result<(i64, i64, i64), AppError> {
    let day: i32 = sqlx::query_scalar("SELECT reset_day_of_month FROM quota_configs WHERE id=1")
        .fetch_one(pool)
        .await?;
    Ok(sqlx::query_as(
        "SELECT \
           COALESCE(SUM(CASE WHEN owner_type = 'org_node' THEN amount_microcents END), 0), \
           COALESCE(SUM(CASE WHEN owner_type = 'user' THEN amount_microcents END), 0), \
           COALESCE(SUM(CASE WHEN owner_type = 'user' AND (grant_kind!='recurring' OR current_period_start>=?2) THEN used_microcents END), 0) \
         FROM quota_grant WHERE source_org_node_id = ?1 AND status != 'frozen'",
    )
    .bind(source_org_node_id).bind(super::quota_service::period(day))
    .fetch_one(pool)
    .await?)
}

/// List all grants for an owner.
pub async fn list_owner_grants(
    pool: &SqlitePool,
    owner_type: &str,
    owner_id: &str,
) -> Result<Vec<QuotaGrant>, AppError> {
    let mut grants = sqlx::query_as::<_, QuotaGrant>(
        "SELECT * FROM quota_grant WHERE owner_type = ? AND owner_id = ? ORDER BY created_at DESC",
    )
    .bind(owner_type)
    .bind(owner_id)
    .fetch_all(pool)
    .await?;
    if owner_type == "user" {
        let day: i32 = sqlx::query_scalar("SELECT reset_day_of_month FROM quota_configs WHERE id=1")
            .fetch_one(pool)
            .await?;
        let period = super::quota_service::period(day);
        for g in &mut grants {
            if g.grant_kind == "recurring"
                && g.status != "frozen"
                && g.current_period_start.as_deref() < Some(period.as_str())
                && g.valid_to.as_deref().is_none_or(|end| end > period.as_str())
            {
                g.current_period_start = Some(period.clone());
                g.status = "active".into();
                g.used_microcents = 0;
            }
        }
    }
    Ok(grants)
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_grant(
    exec: impl SqliteExecutor<'_>,
    owner_type: &str,
    owner_id: &str,
    source_org_node_id: Option<&str>,
    amount_microcents: i64,
    grant_kind: &str,
    valid_from: Option<&str>,
    valid_to: Option<&str>,
    priority: i64,
    source_label: &str,
    category: &str,
) -> Result<QuotaGrant, AppError> {
    let id = Uuid::new_v4().to_string();
    let now = tz::now();
    let period_start = if grant_kind == "recurring" {
        Some(now.clone())
    } else {
        None
    };
    sqlx::query(
        "INSERT INTO quota_grant (id, owner_type, owner_id, source_org_node_id, amount_microcents, \
         used_microcents, grant_kind, valid_from, valid_to, priority, current_period_start, \
         source_label, status, category, created_at, updated_at) \
         VALUES (?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?, ?, 'active', ?, ?, ?)",
    )
    .bind(&id)
    .bind(owner_type)
    .bind(owner_id)
    .bind(source_org_node_id)
    .bind(amount_microcents)
    .bind(grant_kind)
    .bind(valid_from)
    .bind(valid_to)
    .bind(priority)
    .bind(&period_start)
    .bind(source_label)
    .bind(category)
    .bind(&now)
    .bind(&now)
    .execute(exec)
    .await?;
    // Build the result from known fields as the executor may be single-use.
    Ok(QuotaGrant {
        id,
        owner_type: owner_type.to_string(),
        owner_id: owner_id.to_string(),
        source_org_node_id: source_org_node_id.map(|s| s.to_string()),
        amount_microcents,
        used_microcents: 0,
        grant_kind: grant_kind.to_string(),
        valid_from: valid_from.map(|s| s.to_string()),
        valid_to: valid_to.map(|s| s.to_string()),
        priority,
        current_period_start: period_start,
        source_label: source_label.to_string(),
        status: "active".to_string(),
        category: category.to_string(),
        created_at: now.clone(),
        updated_at: now,
    })
}

/// Freeze active grants from the former organization during transfer.
/// Exclude frozen grants from allocated_from to release unused funds.
/// Retain used_microcents for accounting and return the count frozen.
pub async fn freeze_user_grants_from_source(
    pool: impl sqlx::SqliteExecutor<'_>,
    user_id: &str,
    source_org_node_id: &str,
) -> Result<u64, AppError> {
    let r = sqlx::query(
        "UPDATE quota_grant SET status = 'frozen', updated_at = ? \
         WHERE owner_type = 'user' AND owner_id = ? AND source_org_node_id = ? AND status != 'frozen'",
    )
    .bind(tz::now())
    .bind(user_id)
    .bind(source_org_node_id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected())
}

pub async fn set_status(pool: impl sqlx::SqliteExecutor<'_>, id: &str, status: &str) -> Result<(), AppError> {
    sqlx::query("UPDATE quota_grant SET status = ?, updated_at = ? WHERE id = ?")
        .bind(status)
        .bind(tz::now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Find the active base grant for this owner and source.
/// SQLite IS handles NULL safely, keeping root funding separate.
/// Find a replaceable base grant for configure_base_quota by owner and source.
/// Match both active and exhausted grants.
/// Updating exhausted grants prevents duplicates for the same source.
/// Ignore frozen grants. Prefer active grants, then the newest.
pub async fn existing_base_grant(
    exec: impl SqliteExecutor<'_>,
    owner_type: &str,
    owner_id: &str,
    source_org_node_id: Option<&str>,
) -> Result<Option<QuotaGrant>, AppError> {
    Ok(sqlx::query_as::<_, QuotaGrant>(
        "SELECT * FROM quota_grant WHERE owner_type = ? AND owner_id = ? \
         AND source_org_node_id IS ? AND category = 'base' \
         AND status IN ('active', 'exhausted') \
         ORDER BY (status = 'active') DESC, created_at DESC LIMIT 1",
    )
    .bind(owner_type)
    .bind(owner_id)
    .bind(source_org_node_id)
    .fetch_optional(exec)
    .await?)
}

/// Update amount, source, priority and label while retaining usage and cycle.
pub async fn update_base_amount(
    exec: impl SqliteExecutor<'_>,
    id: &str,
    amount_microcents: i64,
    source_org_node_id: Option<&str>,
    priority: i64,
    source_label: &str,
) -> Result<(), AppError> {
    // Reactivate only when the new amount exceeds usage.
    // Debits skip exhausted grants, so replenishment must restore active status.
    sqlx::query(
        "UPDATE quota_grant SET amount_microcents = ?, source_org_node_id = ?, priority = ?, \
         source_label = ?, status = CASE WHEN used_microcents < ? THEN 'active' ELSE 'exhausted' END, \
         updated_at = ? WHERE id = ?",
    )
    .bind(amount_microcents)
    .bind(source_org_node_id)
    .bind(priority)
    .bind(source_label)
    .bind(amount_microcents)
    .bind(tz::now())
    .bind(id)
    .execute(exec)
    .await?;
    Ok(())
}

#[cfg(test)]
mod repo_tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn setup() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query(
            "CREATE TABLE quota_grant (id TEXT PRIMARY KEY, owner_type TEXT NOT NULL, owner_id TEXT NOT NULL, \
             source_org_node_id TEXT, amount_microcents INTEGER NOT NULL DEFAULT 0, used_microcents INTEGER NOT NULL DEFAULT 0, \
             grant_kind TEXT NOT NULL DEFAULT 'recurring', valid_from TEXT, valid_to TEXT, priority INTEGER NOT NULL DEFAULT 100, \
             current_period_start TEXT, source_label TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'active', \
             category TEXT NOT NULL DEFAULT 'base', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
        ).execute(&pool).await.unwrap();
        pool
    }

    #[tokio::test]
    async fn existing_base_grant_matches_active_or_exhausted_not_frozen() {
        let pool = setup().await;
        // Match the active base but exclude top-ups.
        insert_grant(
            &pool,
            "user",
            "u",
            None,
            500,
            "recurring",
            None,
            None,
            100,
            "base",
            "base",
        )
        .await
        .unwrap();
        insert_grant(
            &pool,
            "user",
            "u",
            None,
            300,
            "one_time",
            None,
            Some("2099-01-01T00:00:00"),
            100,
            "t",
            "topup",
        )
        .await
        .unwrap();
        assert_eq!(
            existing_base_grant(&pool, "user", "u", None)
                .await
                .unwrap()
                .unwrap()
                .amount_microcents,
            500
        );

        // Match the exhausted base to prevent duplicates on replenishment.
        let g = insert_grant(
            &pool,
            "user",
            "v",
            None,
            100,
            "recurring",
            None,
            None,
            100,
            "base",
            "base",
        )
        .await
        .unwrap();
        sqlx::query("UPDATE quota_grant SET status='exhausted', used_microcents=100 WHERE id=?")
            .bind(&g.id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(existing_base_grant(&pool, "user", "v", None)
            .await
            .unwrap()
            .is_some());
        // Skip grants frozen by cancellation or transfer.
        sqlx::query("UPDATE quota_grant SET status='frozen' WHERE id=?")
            .bind(&g.id)
            .execute(&pool)
            .await
            .unwrap();
        assert!(existing_base_grant(&pool, "user", "v", None)
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn update_base_amount_keeps_used_and_reactivates() {
        let pool = setup().await;
        let g = insert_grant(
            &pool,
            "user",
            "u",
            None,
            500,
            "recurring",
            None,
            None,
            100,
            "base",
            "base",
        )
        .await
        .unwrap();
        // Exhaust the balance.
        sqlx::query("UPDATE quota_grant SET used_microcents = 500, status='exhausted' WHERE id = ?")
            .bind(&g.id)
            .execute(&pool)
            .await
            .unwrap();
        // Raise the amount to 800 and retain 500 spent.
        update_base_amount(&pool, &g.id, 800, None, 100, "base")
            .await
            .unwrap();
        let g2 = get_grant(&pool, &g.id).await.unwrap().unwrap();
        assert_eq!(g2.amount_microcents, 800);
        assert_eq!(g2.used_microcents, 500); // Preserve usage.
        assert_eq!(g2.status, "active"); // Allow debits again.
    }
}
