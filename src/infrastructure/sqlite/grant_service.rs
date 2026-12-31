use sqlx::pool::PoolConnection;
use sqlx::{Sqlite, SqliteConnection, SqlitePool};

use crate::error::AppError;
use crate::tz;

use crate::grant::repository as repo;

/// BEGIN IMMEDIATE takes the write lock before reading committed data.
/// Keep capacity checks and debits inside that transaction.
/// Stale absolute writes could lose debits or overallocate the pool.
async fn begin_immediate(pool: &SqlitePool) -> Result<PoolConnection<Sqlite>, AppError> {
    let mut conn = pool.acquire().await?;
    sqlx::query("BEGIN IMMEDIATE").execute(&mut *conn).await?;
    Ok(conn)
}

/// Commit on success and roll back on failure.
/// If finalization fails, detach so SQLite rolls back on close.
/// Never return an open transaction to the pool.
async fn finish_immediate<T>(
    mut conn: PoolConnection<Sqlite>,
    result: Result<T, AppError>,
) -> Result<T, AppError> {
    match result {
        Ok(v) => match sqlx::query("COMMIT").execute(&mut *conn).await {
            Ok(_) => Ok(v),
            Err(e) => {
                let _ = conn.detach();
                Err(e.into())
            }
        },
        Err(e) => {
            if sqlx::query("ROLLBACK").execute(&mut *conn).await.is_err() {
                let _ = conn.detach();
            }
            Err(e)
        }
    }
}

/// Check capacity when source_org_node_id is present.
/// Existing and new allocations must fit the pool. External funding is exempt.
/// Check and insert under one write lock to prevent concurrent overallocation.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
async fn allocate_grant(
    pool: &SqlitePool,
    source_org_node_id: Option<&str>,
    owner_type: &str,
    owner_id: &str,
    amount_microcents: i64,
    grant_kind: &str,
    valid_from: Option<&str>,
    valid_to: Option<&str>,
    priority: i64,
    source_label: &str,
    category: &str,
) -> Result<crate::grant::model::QuotaGrant, AppError> {
    if amount_microcents < 0 {
        return Err(AppError::BadRequest("amount must be >= 0".into()));
    }
    let mut conn = begin_immediate(pool).await?;
    let result = allocate_in_conn(
        &mut conn,
        source_org_node_id,
        owner_type,
        owner_id,
        amount_microcents,
        grant_kind,
        valid_from,
        valid_to,
        priority,
        source_label,
        category,
    )
    .await;
    finish_immediate(conn, result).await
}

#[allow(clippy::too_many_arguments)]
async fn allocate_in_conn(
    conn: &mut SqliteConnection,
    source_org_node_id: Option<&str>,
    owner_type: &str,
    owner_id: &str,
    amount_microcents: i64,
    grant_kind: &str,
    valid_from: Option<&str>,
    valid_to: Option<&str>,
    priority: i64,
    source_label: &str,
    category: &str,
) -> Result<crate::grant::model::QuotaGrant, AppError> {
    if let Some(src) = source_org_node_id {
        let now = tz::now();
        let capacity = repo::node_capacity(&mut *conn, src, &now).await?;
        let allocated = repo::allocated_from(&mut *conn, src).await?;
        if !crate::domains::budget::fits(capacity, allocated, 0, amount_microcents) {
            return Err(AppError::BadRequest(format!(
                "over-allocation: {} + {} > pool capacity {} of node {}",
                allocated, amount_microcents, capacity, src
            )));
        }
    }
    repo::insert_grant(
        &mut *conn,
        owner_type,
        owner_id,
        source_org_node_id,
        amount_microcents,
        grant_kind,
        valid_from,
        valid_to,
        priority,
        source_label,
        category,
    )
    .await
}

/// Update the base grant for this source or create one if missing.
/// Each organization funds an independent grant for the same member.
/// Check the net increase. Base grants recur without expiry.
#[allow(clippy::too_many_arguments)]
pub async fn configure_base_quota(
    pool: &SqlitePool,
    source_org_node_id: Option<&str>,
    owner_type: &str,
    owner_id: &str,
    amount_microcents: i64,
    priority: i64,
    source_label: &str,
) -> Result<crate::grant::model::QuotaGrant, AppError> {
    if amount_microcents < 0 {
        return Err(AppError::BadRequest("amount must be >= 0".into()));
    }
    let mut conn = begin_immediate(pool).await?;
    let result = async {
        let existing =
            repo::existing_base_grant(&mut *conn, owner_type, owner_id, source_org_node_id).await?;
        configure_base_in_conn(
            &mut conn,
            existing,
            source_org_node_id,
            owner_type,
            owner_id,
            amount_microcents,
            priority,
            source_label,
        )
        .await
    }
    .await;
    finish_immediate(conn, result).await
}

#[allow(clippy::too_many_arguments)]
async fn configure_base_in_conn(
    conn: &mut SqliteConnection,
    existing: Option<crate::grant::model::QuotaGrant>,
    source_org_node_id: Option<&str>,
    owner_type: &str,
    owner_id: &str,
    amount_microcents: i64,
    priority: i64,
    source_label: &str,
) -> Result<crate::grant::model::QuotaGrant, AppError> {
    if let Some(src) = source_org_node_id {
        let now = tz::now();
        let capacity = repo::node_capacity(&mut *conn, src, &now).await?;
        let allocated = repo::allocated_from(&mut *conn, src).await?;
        // Subtract the old allocation only for a matching source.
        let old_same_source = existing
            .as_ref()
            .filter(|g| g.source_org_node_id.as_deref() == Some(src))
            .map(|g| g.amount_microcents)
            .unwrap_or(0);
        if !crate::domains::budget::fits(capacity, allocated, old_same_source, amount_microcents) {
            return Err(AppError::BadRequest(format!(
                "over-allocation: {} + {} > pool capacity {} of node {}",
                allocated - old_same_source,
                amount_microcents,
                capacity,
                src
            )));
        }
    }

    match existing {
        Some(g) => {
            repo::update_base_amount(
                &mut *conn,
                &g.id,
                amount_microcents,
                source_org_node_id,
                priority,
                source_label,
            )
            .await?;
            repo::get_grant(&mut *conn, &g.id)
                .await?
                .ok_or_else(|| AppError::Internal("base grant missing after update".into()))
        }
        None => {
            repo::insert_grant(
                &mut *conn,
                owner_type,
                owner_id,
                source_org_node_id,
                amount_microcents,
                "recurring",
                None,
                None,
                priority,
                source_label,
                "base",
            )
            .await
        }
    }
}

/// Create a one-time user top-up with an expiry. allocate_grant checks capacity.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
async fn add_topup(
    pool: &SqlitePool,
    source_org_node_id: Option<&str>,
    owner_type: &str,
    owner_id: &str,
    amount_microcents: i64,
    valid_from: Option<&str>,
    valid_to: Option<&str>,
    priority: i64,
    source_label: &str,
) -> Result<crate::grant::model::QuotaGrant, AppError> {
    if owner_type != "user" {
        return Err(AppError::BadRequest("加油包仅用户可有".into()));
    }
    if valid_to.is_none() {
        return Err(AppError::BadRequest("加油包必须填到期时间".into()));
    }
    allocate_grant(
        pool,
        source_org_node_id,
        "user",
        owner_id,
        amount_microcents,
        "one_time",
        valid_from,
        valid_to,
        priority,
        source_label,
        "topup",
    )
    .await
}

/// Freeze only top-up grants.
pub async fn void_topup(pool: &SqlitePool, admin: &str, grant_id: &str) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    super::audit::record(
        &mut tx,
        Some(admin),
        "void_topup",
        "quota_grant",
        grant_id,
        serde_json::json!({}),
    )
    .await?;
    let g = repo::get_grant(&mut *tx, grant_id)
        .await?
        .ok_or_else(|| AppError::NotFound("grant 不存在".into()))?;
    if g.category != "topup" {
        return Err(AppError::BadRequest("只能作废加油包".into()));
    }
    repo::set_status(&mut *tx, grant_id, "frozen").await?;
    tx.commit().await?;
    Ok(())
}

/// Total available user balance.
pub async fn user_remaining(pool: &SqlitePool, user_id: &str) -> Result<i64, AppError> {
    Ok(super::quota_service::summary(pool, user_id)
        .await?
        .remaining_microcents)
}

/// Remaining pool capacity is capacity minus allocations, floored at zero.
/// This limits child allocations.
pub async fn allocatable_from(pool: &SqlitePool, node_id: &str) -> Result<i64, AppError> {
    let now = tz::now();
    let capacity = repo::node_capacity(pool, node_id, &now).await?;
    let allocated = repo::allocated_from(pool, node_id).await?;
    Ok((capacity - allocated).max(0))
}

/// Debit microcents across the user's grants.
/// Order by expiry, priority number and creation time.
/// Read and update balances in one immediate transaction to avoid lost debits.
/// Record overages against the last grant used.
/// Usage can exceed the exhausted grant until replenishment offsets the debt.
/// Return the shortfall for alerts. Only missing grants prevent recording.
pub async fn deduct_from_user(
    pool: &SqlitePool,
    user_id: &str,
    cost_microcents: i64,
) -> Result<i64, AppError> {
    if cost_microcents <= 0 {
        return Ok(0);
    }
    let mut conn = begin_immediate(pool).await?;
    let result = deduct_in_conn(&mut conn, user_id, cost_microcents, &tz::now())
        .await
        .map(|d| d.overage + d.unallocated);
    finish_immediate(conn, result).await
}

pub(super) struct Charge {
    pub overage: i64,
    pub unallocated: i64,
}
pub(super) async fn deduct_in_conn(
    conn: &mut SqliteConnection,
    user_id: &str,
    cost_microcents: i64,
    now: &str,
) -> Result<Charge, AppError> {
    let day: i32 = sqlx::query_scalar("SELECT reset_day_of_month FROM quota_configs WHERE id=1")
        .fetch_one(&mut *conn)
        .await?;
    let today = now[..10].parse().map_err(|_| AppError::PolicyInvalid)?;
    reset_due(conn, user_id, &compute_start(today, day), now).await?;
    let grants = repo::active_user_grants_for_deduct(&mut *conn, user_id, &now).await?;

    let mut remaining = cost_microcents;
    // Retain the last grant and updated usage for overages.
    let mut last_touched: Option<(String, i64)> = None;
    for g in &grants {
        if remaining == 0 {
            break;
        }
        let Some(debit) = crate::domains::budget::debit(g.amount_microcents, g.used_microcents, remaining)
        else {
            continue;
        };
        let take = debit.taken;
        let new_used = debit.used;
        let new_status = if debit.exhausted { "exhausted" } else { "active" };
        let result = sqlx::query(
            "UPDATE quota_grant SET used_microcents = ?, status = ?, updated_at = ? WHERE id = ?",
        )
        .bind(new_used)
        .bind(new_status)
        .bind(&now)
        .bind(&g.id)
        .execute(&mut *conn)
        .await?;
        check_update(result)?;
        remaining -= take;
        last_touched = Some((g.id.clone(), new_used));
    }

    // Concurrent requests may already have drained all balances.
    // Use the latest non-frozen grant if one exists.
    if remaining > 0 {
        let target = match last_touched {
            Some((id, new_used)) => Some((
                id,
                new_used.checked_add(remaining).ok_or(AppError::PolicyInvalid)?,
            )),
            None => repo::latest_chargeable_user_grant(&mut *conn, now, user_id)
                .await?
                .map(|id| (id, -1)),
        };
        if let Some((id, absolute_used)) = target {
            if absolute_used >= 0 {
                let result=sqlx::query("UPDATE quota_grant SET used_microcents = ?, status = 'exhausted', updated_at = ? WHERE id = ?")
                    .bind(absolute_used)
                    .bind(&now)
                    .bind(&id)
                    .execute(&mut *conn).await?;
                check_update(result)?;
            } else {
                // Increment relatively because this transaction did not read that usage.
                let result=sqlx::query("UPDATE quota_grant SET used_microcents = used_microcents + ?, status = 'exhausted', updated_at = ? WHERE id = ? AND used_microcents<=?")
                    .bind(remaining)
                    .bind(&now)
                    .bind(&id).bind(i64::MAX-remaining)
                    .execute(&mut *conn).await?;
                check_update(result)?;
            }
        } else {
            return Ok(Charge {
                overage: 0,
                unallocated: remaining,
            });
        }
    }
    Ok(Charge {
        overage: remaining,
        unallocated: 0,
    })
}
fn check_update(result: sqlx::sqlite::SqliteQueryResult) -> Result<(), AppError> {
    if result.rows_affected() != 1 {
        return Err(AppError::PolicyInvalid);
    }
    Ok(())
}

/// Clear usage and advance overdue recurring cycles.
/// Inject today and reset_day for tests. Callers supply local date and global reset day.
#[cfg(test)]
async fn ensure_grants_current(
    pool: &SqlitePool,
    user_id: &str,
    reset_day: i32,
    today: jiff::civil::Date,
) -> Result<(), AppError> {
    let mut conn = pool.acquire().await?;
    reset_due(&mut conn, user_id, &compute_start(today, reset_day), &tz::now()).await
}
fn compute_start(today: jiff::civil::Date, day: i32) -> String {
    crate::domains::budget::compute_period_start(today, day)
        .strftime("%Y-%m-%dT00:00:00")
        .to_string()
}
async fn reset_due(conn: &mut SqliteConnection, user: &str, start: &str, now: &str) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE quota_grant SET used_microcents=0,status='active',current_period_start=?1,updated_at=?2
 WHERE owner_type='user' AND owner_id=?3 AND grant_kind='recurring' AND status IN ('active','exhausted')
 AND (current_period_start IS NULL OR current_period_start<?1) AND (valid_to IS NULL OR valid_to>?2)",
    )
    .bind(start)
    .bind(now)
    .bind(user)
    .execute(conn)
    .await?;
    Ok(())
}
/// Freeze old grants, returning unused funds and preserving usage.
/// Replace membership if requested. The new manager allocates separately.
pub async fn transfer_user_org(
    pool: &SqlitePool,
    admin: &str,
    user_id: &str,
    from_org_node_id: &str,
    to_org_node_id: Option<&str>,
) -> Result<u64, AppError> {
    if to_org_node_id == Some(from_org_node_id) {
        return Err(AppError::BadRequest("Same organization".into()));
    }
    let mut tx = pool.begin().await?;
    super::audit::record(
        &mut tx,
        Some(admin),
        "transfer_employee",
        "user",
        user_id,
        serde_json::json!({"from":from_org_node_id,"to":to_org_node_id}),
    )
    .await?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM org_membership WHERE user_id=? AND org_node_id=?)")
            .bind(user_id)
            .bind(from_org_node_id)
            .fetch_one(&mut *tx)
            .await?;
    if !exists {
        return Err(AppError::Conflict("Membership changed".into()));
    }
    let pending:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quota_grant WHERE owner_type='user' AND owner_id=? AND source_org_node_id=? AND category='base' AND status!='frozen' AND valid_from>?)").bind(user_id).bind(from_org_node_id).bind(tz::now()).fetch_one(&mut *tx).await?;
    if pending {
        return Err(AppError::Conflict("Cancel scheduled handover first".into()));
    }
    let frozen = repo::freeze_user_grants_from_source(&mut *tx, user_id, from_org_node_id).await?;
    crate::org::repository::remove_membership(&mut *tx, user_id, from_org_node_id).await?;
    if let Some(to) = to_org_node_id {
        crate::org::repository::add_membership(&mut *tx, user_id, to).await?;
    }
    tx.commit().await?;
    Ok(frozen)
}

use crate::application::budget::{Actor, AllocateReq, Transition};

pub async fn issue_budget(
    pool: &SqlitePool,
    actor: Actor<'_>,
    req: AllocateReq,
) -> Result<crate::grant::model::QuotaGrant, AppError> {
    let mut tx = pool.begin().await?;
    let (admin, manager) = match actor {
        Actor::Admin(id, _) => (Some(id), None),
        Actor::Manager(id) => (None, Some(id)),
    };
    let source = req.source_org_node_id.as_deref();
    let user = req.owner_type == "user";
    let target = &req.owner_id;
    let invalid = |reason: &str| AppError::BadRequest(reason.to_owned());
    let conflict = |reason: &str| AppError::Conflict(reason.to_owned());
    // Take the write lock before reading membership, capacity or the current allocation.
    let audit_id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO admin_audit_log(id,admin_user_id,action,target_type,target_id,created_at) VALUES(?,?,'budget_change',?,?,?)")
        .bind(&audit_id).bind(admin).bind(&req.owner_type).bind(target).bind(tz::now()).execute(&mut *tx).await?;
    if let Some(manager) = manager {
        let permitted:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM org_node_manager m JOIN org_node root ON m.org_node_id=root.id JOIN org_node node ON node.id=? WHERE m.user_id=? AND node.path LIKE root.path || '%')")
            .bind(source).bind(manager).fetch_one(&mut *tx).await?;
        if !permitted {
            return Err(AppError::Forbidden("Outside managed organization".into()));
        }
    }
    if user {
        let ok: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id=? AND is_active=1)")
            .bind(target)
            .fetch_one(&mut *tx)
            .await?;
        if !ok {
            return Err(invalid("Employee is missing or disabled"));
        }
        if let Some(org) = source {
            let member: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM org_membership WHERE user_id=? AND org_node_id=?)",
            )
            .bind(target)
            .bind(org)
            .fetch_one(&mut *tx)
            .await?;
            if !member {
                return Err(AppError::Forbidden(
                    "Employee is outside the funding organization".into(),
                ));
            }
        }
    } else {
        let ok: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM org_node WHERE id=? AND parent_id IS ?)")
                .bind(target)
                .bind(source)
                .fetch_one(&mut *tx)
                .await?;
        if !ok || source == Some(target.as_str()) || req.transition != Transition::Standard {
            return Err(AppError::Forbidden(
                "Only the parent may fund an organization".into(),
            ));
        }
        if req.amount_microcents < repo::allocated_from(&mut *tx, target).await? {
            return Err(conflict("Budget below committed allocations"));
        }
    }
    let now = tz::now();
    let day: i32 = sqlx::query_scalar("SELECT reset_day_of_month FROM quota_configs WHERE id=1")
        .fetch_one(&mut *tx)
        .await?;
    let period = super::quota_service::period(day);
    if user {
        reset_due(&mut tx, target, &period, &tz::now()).await?;
        sqlx::query("UPDATE quota_grant SET status='frozen',updated_at=?1 WHERE owner_type='user' AND owner_id=?2 AND category='base' AND valid_to<=?1 AND status!='frozen'")
            .bind(&now).bind(target).execute(&mut *tx).await?;
    }
    let existing = repo::existing_base_grant(&mut *tx, &req.owner_type, target, source).await?;
    let before = if req.category == "base" {
        existing.as_ref().map(|g| g.amount_microcents)
    } else {
        None
    };
    let result = if req.category == "topup" {
        allocate_in_conn(
            &mut tx,
            source,
            "user",
            target,
            req.amount_microcents,
            "one_time",
            req.valid_from.as_deref(),
            req.valid_to.as_deref(),
            req.priority,
            &req.source_label,
            "topup",
        )
        .await?
    } else {
        let direct = if source.is_none() && user {
            existing.clone()
        } else if user {
            repo::existing_base_grant(&mut *tx, "user", target, None).await?
        } else {
            None
        };
        let other:bool=user && source.is_none() && existing.is_none() && sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM quota_grant WHERE owner_type='user' AND owner_id=? AND source_org_node_id IS NOT NULL AND status!='frozen' AND category='base')").bind(target).fetch_one(&mut *tx).await?;
        let pending = direct.as_ref().and_then(|g| g.valid_to.as_ref()).is_some();
        match req.transition {
            Transition::Cancel => {
                let org = existing.as_ref().ok_or_else(|| conflict("No pending handover"))?;
                if source.is_none()
                    || !pending
                    || org.valid_from.as_deref() <= Some(now.as_str())
                    || org.valid_from != direct.as_ref().unwrap().valid_to
                {
                    return Err(conflict("No matching pending handover"));
                }
                sqlx::query("UPDATE quota_grant SET status='frozen',updated_at=? WHERE id=?")
                    .bind(&now)
                    .bind(&org.id)
                    .execute(&mut *tx)
                    .await?;
                let id = &direct.as_ref().unwrap().id;
                sqlx::query("UPDATE quota_grant SET valid_to=NULL,updated_at=? WHERE id=?")
                    .bind(&now)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                repo::get_grant(&mut *tx, id)
                    .await?
                    .ok_or_else(|| conflict("Missing direct budget"))?
            }
            Transition::NextPeriod => {
                let old = direct
                    .as_ref()
                    .ok_or_else(|| conflict("No direct budget to hand over"))?;
                if pending || existing.is_some() || source.is_none() || req.amount_microcents == 0 {
                    return Err(conflict("Handover unavailable"));
                }
                let boundary = crate::domains::budget::compute_period_start(tz::today(), day)
                    .checked_add(jiff::Span::new().months(1))
                    .map_err(|_| AppError::PolicyInvalid)?
                    .strftime("%Y-%m-%dT00:00:00")
                    .to_string();
                sqlx::query("UPDATE quota_grant SET valid_to=?,updated_at=? WHERE id=?")
                    .bind(&boundary)
                    .bind(&now)
                    .bind(&old.id)
                    .execute(&mut *tx)
                    .await?;
                allocate_in_conn(
                    &mut tx,
                    source,
                    "user",
                    target,
                    req.amount_microcents,
                    "recurring",
                    Some(&boundary),
                    None,
                    req.priority,
                    &req.source_label,
                    "base",
                )
                .await?
            }
            Transition::Standard | Transition::Stack => {
                if user
                    && pending
                    && (source.is_none()
                        || existing.is_none()
                        || existing
                            .as_ref()
                            .is_some_and(|g| g.valid_from.as_deref() > Some(now.as_str())))
                {
                    return Err(conflict("Cancel the scheduled handover first"));
                }
                if user
                    && existing.is_none()
                    && ((source.is_some() && direct.is_some()) || (source.is_none() && other))
                    && req.transition != Transition::Stack
                {
                    return Err(conflict(
                        "Explicit confirmation required to combine direct and organization budgets",
                    ));
                }
                configure_base_in_conn(
                    &mut tx,
                    existing,
                    source,
                    &req.owner_type,
                    target,
                    req.amount_microcents,
                    req.priority,
                    &req.source_label,
                )
                .await?
            }
        }
    };
    let details = serde_json::json!({"manager":manager,"source":source,"category":req.category,"transition":format!("{:?}",req.transition),"before":before,"after":result.amount_microcents,"grant_id":result.id});
    sqlx::query("UPDATE admin_audit_log SET details=? WHERE id=?")
        .bind(details.to_string())
        .bind(audit_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn setup() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query("CREATE TABLE admin_audit_log(id TEXT,admin_user_id TEXT,action TEXT,target_type TEXT,target_id TEXT,details TEXT,created_at TEXT); CREATE TABLE quota_configs(id INTEGER PRIMARY KEY, reset_day_of_month INTEGER); INSERT INTO quota_configs VALUES (1,1)").execute(&pool).await.unwrap();
        sqlx::query(
            "CREATE TABLE quota_grant (id TEXT PRIMARY KEY, owner_type TEXT NOT NULL, owner_id TEXT NOT NULL, \
             source_org_node_id TEXT, amount_microcents INTEGER NOT NULL DEFAULT 0, used_microcents INTEGER NOT NULL DEFAULT 0, \
             grant_kind TEXT NOT NULL DEFAULT 'recurring', valid_from TEXT, valid_to TEXT, priority INTEGER NOT NULL DEFAULT 100, \
             current_period_start TEXT, source_label TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'active', \
             category TEXT NOT NULL DEFAULT 'base', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool
    }

    // Seed a pool as if funded by its parent or an external source.
    async fn seed_node_pool(pool: &SqlitePool, node_id: &str, amount: i64) {
        allocate_grant(
            pool,
            None,
            "org_node",
            node_id,
            amount,
            "recurring",
            None,
            None,
            100,
            "root",
            "base",
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn conservation_rejects_overallocation() {
        let pool = setup().await;
        seed_node_pool(&pool, "N", 1000).await;

        // Allocate 600 to a child.
        allocate_grant(
            &pool,
            Some("N"),
            "user",
            "u1",
            600,
            "recurring",
            None,
            None,
            100,
            "org_base",
            "base",
        )
        .await
        .unwrap();
        // Reject another 500 because 1100 exceeds 1000.
        let over = allocate_grant(
            &pool,
            Some("N"),
            "user",
            "u2",
            500,
            "recurring",
            None,
            None,
            100,
            "org_base",
            "base",
        )
        .await;
        assert!(over.is_err());
        // Accept another 400 to reach 1000.
        allocate_grant(
            &pool,
            Some("N"),
            "user",
            "u2",
            400,
            "recurring",
            None,
            None,
            100,
            "org_base",
            "base",
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn remaining_sum_counts_only_active() {
        let pool = setup().await;
        // Two active grants.
        allocate_grant(
            &pool, None, "user", "u", 500, "one_time", None, None, 100, "a", "topup",
        )
        .await
        .unwrap();
        let g2 = allocate_grant(
            &pool, None, "user", "u", 300, "one_time", None, None, 100, "b", "topup",
        )
        .await
        .unwrap();
        // Spend 300 from g2, leaving zero.
        sqlx::query("UPDATE quota_grant SET used_microcents = 300 WHERE id = ?")
            .bind(&g2.id)
            .execute(&pool)
            .await
            .unwrap();
        // Ignore the expired grant.
        allocate_grant(
            &pool,
            None,
            "user",
            "u",
            999,
            "one_time",
            None,
            Some("2000-01-01T00:00:00"),
            100,
            "expired",
            "topup",
        )
        .await
        .unwrap();

        assert_eq!(user_remaining(&pool, "u").await.unwrap(), 500);
    }

    #[tokio::test]
    async fn deduct_orders_by_expiry_then_partial() {
        let pool = setup().await;
        // Spend g1 first because only g1 expires.
        allocate_grant(
            &pool,
            None,
            "user",
            "u",
            100,
            "one_time",
            None,
            Some("2099-01-01T00:00:00"),
            100,
            "g1",
            "topup",
        )
        .await
        .unwrap();
        allocate_grant(
            &pool, None, "user", "u", 100, "one_time", None, None, 100, "g2", "topup",
        )
        .await
        .unwrap();

        let shortfall = deduct_from_user(&pool, "u", 150).await.unwrap();
        assert_eq!(shortfall, 0);

        let g1 = sqlx::query_as::<_, crate::grant::model::QuotaGrant>(
            "SELECT * FROM quota_grant WHERE source_label='g1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let g2 = sqlx::query_as::<_, crate::grant::model::QuotaGrant>(
            "SELECT * FROM quota_grant WHERE source_label='g2'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(g1.used_microcents, 100); // Exhaust the first grant.
        assert_eq!(g1.status, "exhausted");
        assert_eq!(g2.used_microcents, 50); // Charge the remainder.
        assert_eq!(g2.status, "active");
    }

    #[tokio::test]
    async fn deduct_shortfall_persists_overspend() {
        let pool = setup().await;
        allocate_grant(
            &pool, None, "user", "u", 100, "one_time", None, None, 100, "g", "topup",
        )
        .await
        .unwrap();
        // Charge 150 against 100 and record the excess 50.
        let shortfall = deduct_from_user(&pool, "u", 150).await.unwrap();
        assert_eq!(shortfall, 50);
        assert_eq!(user_remaining(&pool, "u").await.unwrap(), 0);
        let g = sqlx::query_as::<_, crate::grant::model::QuotaGrant>(
            "SELECT * FROM quota_grant WHERE source_label='g'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(g.used_microcents, 150); // Account for the entire overage.
        assert_eq!(g.status, "exhausted");
    }

    #[tokio::test]
    async fn overspend_nets_out_on_reconfigure() {
        let pool = setup().await;
        // Spend 130 against a base of 100 and record the 30 overage.
        configure_base_quota(&pool, None, "user", "u", 100, 100, "base")
            .await
            .unwrap();
        let shortfall = deduct_from_user(&pool, "u", 130).await.unwrap();
        assert_eq!(shortfall, 30);
        assert_eq!(user_remaining(&pool, "u").await.unwrap(), 0);
        // Raising the base to 500 retains usage of 130 and leaves 370.
        configure_base_quota(&pool, None, "user", "u", 500, 100, "base")
            .await
            .unwrap();
        assert_eq!(user_remaining(&pool, "u").await.unwrap(), 370);
    }

    #[tokio::test]
    async fn transfer_freezes_and_frees_old_pool() {
        let pool = setup().await;
        // Transfers require org_membership.
        sqlx::query(
            "CREATE TABLE org_membership (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, org_node_id TEXT NOT NULL, \
             created_at TEXT NOT NULL, UNIQUE(user_id, org_node_id))",
        )
        .execute(&pool)
        .await
        .unwrap();

        seed_node_pool(&pool, "N", 1000).await;
        let g = allocate_grant(
            &pool,
            Some("N"),
            "user",
            "u",
            600,
            "recurring",
            None,
            None,
            100,
            "org_base",
            "base",
        )
        .await
        .unwrap();
        // Spend 200.
        sqlx::query("UPDATE quota_grant SET used_microcents = 200 WHERE id = ?")
            .bind(&g.id)
            .execute(&pool)
            .await
            .unwrap();
        crate::org::repository::add_membership(&pool, "u", "N")
            .await
            .unwrap();
        assert_eq!(repo::allocated_from(&pool, "N").await.unwrap(), 600);

        // Transfer to M.
        let frozen = transfer_user_org(&pool, "admin", "u", "N", Some("M"))
            .await
            .unwrap();
        assert_eq!(frozen, 1);
        // Release the former allocation.
        assert_eq!(repo::allocated_from(&pool, "N").await.unwrap(), 0);
        // The frozen grant retains usage of 200.
        let g2 = sqlx::query_as::<_, crate::grant::model::QuotaGrant>("SELECT * FROM quota_grant WHERE id=?")
            .bind(&g.id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(g2.status, "frozen");
        assert_eq!(g2.used_microcents, 200);
        // Replace the old membership.
        let in_n: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM org_membership WHERE user_id='u' AND org_node_id='N'")
                .fetch_one(&pool)
                .await
                .unwrap();
        let in_m: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM org_membership WHERE user_id='u' AND org_node_id='M'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(in_n, 0);
        assert_eq!(in_m, 1);
    }

    #[tokio::test]
    async fn recurring_resets_on_new_period_one_time_does_not() {
        let pool = setup().await;
        let rec = allocate_grant(
            &pool,
            None,
            "user",
            "u",
            1000,
            "recurring",
            None,
            None,
            100,
            "rec",
            "base",
        )
        .await
        .unwrap();
        let onetime = allocate_grant(
            &pool, None, "user", "u", 1000, "one_time", None, None, 100, "one", "topup",
        )
        .await
        .unwrap();
        // Spend 800 from each and backdate the recurring cycle.
        sqlx::query("UPDATE quota_grant SET used_microcents = 800 WHERE id IN (?, ?)")
            .bind(&rec.id)
            .bind(&onetime.id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE quota_grant SET current_period_start = '2000-01-01T00:00:00' WHERE id = ?")
            .bind(&rec.id)
            .execute(&pool)
            .await
            .unwrap();

        // On July 17, 2026 with reset day 1, cycles before July 1 must reset.
        let today = jiff::civil::Date::new(2026, 7, 17).unwrap();
        ensure_grants_current(&pool, "u", 1, today).await.unwrap();

        let rec2 =
            sqlx::query_as::<_, crate::grant::model::QuotaGrant>("SELECT * FROM quota_grant WHERE id=?")
                .bind(&rec.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        let one2 =
            sqlx::query_as::<_, crate::grant::model::QuotaGrant>("SELECT * FROM quota_grant WHERE id=?")
                .bind(&onetime.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(rec2.used_microcents, 0); // Reset recurring grants.
        assert_eq!(one2.used_microcents, 800); // Leave one-time grants unchanged.
    }

    #[tokio::test]
    async fn exhausted_recurring_base_resets_and_reactivates_next_period() {
        let pool = setup().await;
        // Simulate an exhausted base from the previous month.
        let g = allocate_grant(
            &pool,
            None,
            "user",
            "u",
            1000,
            "recurring",
            None,
            None,
            100,
            "base",
            "base",
        )
        .await
        .unwrap();
        sqlx::query("UPDATE quota_grant SET used_microcents=1000, status='exhausted', current_period_start='2000-01-01T00:00:00' WHERE id=?")
            .bind(&g.id).execute(&pool).await.unwrap();
        // The July 1 reset is due by July 17, 2026.
        let today = jiff::civil::Date::new(2026, 7, 17).unwrap();
        ensure_grants_current(&pool, "u", 1, today).await.unwrap();

        let g2 = sqlx::query_as::<_, crate::grant::model::QuotaGrant>("SELECT * FROM quota_grant WHERE id=?")
            .bind(&g.id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(g2.used_microcents, 0); // Clear usage.
        assert_eq!(g2.status, "active"); // Reactivate to allow debits in the new cycle.
        assert_eq!(user_remaining(&pool, "u").await.unwrap(), 1000); // Restore the full balance.
    }

    #[tokio::test]
    async fn allocatable_is_capacity_minus_allocated() {
        let pool = setup().await;
        seed_node_pool(&pool, "N", 100).await;
        assert_eq!(allocatable_from(&pool, "N").await.unwrap(), 100);
        // Allocating 30 from N leaves 70 available.
        allocate_grant(
            &pool,
            Some("N"),
            "user",
            "u1",
            30,
            "recurring",
            None,
            None,
            100,
            "x",
            "base",
        )
        .await
        .unwrap();
        assert_eq!(allocatable_from(&pool, "N").await.unwrap(), 70);
        // Reject amounts over the displayed limit.
        assert!(allocate_grant(
            &pool,
            Some("N"),
            "user",
            "u2",
            71,
            "recurring",
            None,
            None,
            100,
            "x",
            "base"
        )
        .await
        .is_err());
    }

    #[tokio::test]
    async fn base_quota_upsert_covers_and_keeps_used() {
        let pool = setup().await;
        seed_node_pool(&pool, "N", 1000).await;
        // Allocate 600 initially.
        let g1 = configure_base_quota(&pool, Some("N"), "user", "u", 600, 100, "org_base")
            .await
            .unwrap();
        sqlx::query("UPDATE quota_grant SET used_microcents = 200 WHERE id = ?")
            .bind(&g1.id)
            .execute(&pool)
            .await
            .unwrap();
        // Raise the same grant to 800 and retain usage of 200.
        let g2 = configure_base_quota(&pool, Some("N"), "user", "u", 800, 100, "org_base")
            .await
            .unwrap();
        assert_eq!(g1.id, g2.id);
        assert_eq!(g2.amount_microcents, 800);
        assert_eq!(g2.used_microcents, 200);
        // The user has one base grant.
        let cnt: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM quota_grant WHERE owner_id='u' AND category='base'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(cnt, 1);
    }

    #[tokio::test]
    async fn base_quota_reuses_exhausted_base_no_duplicate() {
        let pool = setup().await;
        seed_node_pool(&pool, "N", 1000).await;
        // Exhaust the initial base of 100.
        let g = configure_base_quota(&pool, Some("N"), "user", "u", 100, 100, "b")
            .await
            .unwrap();
        sqlx::query("UPDATE quota_grant SET used_microcents=100, status='exhausted' WHERE id=?")
            .bind(&g.id)
            .execute(&pool)
            .await
            .unwrap();
        // Replenish the same grant without duplicating it.
        let g2 = configure_base_quota(&pool, Some("N"), "user", "u", 300, 100, "b")
            .await
            .unwrap();
        assert_eq!(g.id, g2.id);
        assert_eq!(g2.amount_microcents, 300);
        assert_eq!(g2.used_microcents, 100); // Preserve usage.
        assert_eq!(g2.status, "active"); // Allow debits again.
        let cnt: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM quota_grant WHERE owner_id='u' AND category='base'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(cnt, 1); // No duplicate grants.
    }

    #[tokio::test]
    async fn base_quota_per_source_does_not_overwrite() {
        let pool = setup().await;
        seed_node_pool(&pool, "A", 1000).await;
        seed_node_pool(&pool, "B", 10000).await;
        // A funds 100 and B funds 5000 independently for the same user.
        let ga = configure_base_quota(&pool, Some("A"), "user", "u", 100, 100, "org_base")
            .await
            .unwrap();
        let gb = configure_base_quota(&pool, Some("B"), "user", "u", 5000, 100, "org_base")
            .await
            .unwrap();
        assert_ne!(ga.id, gb.id);
        let cnt: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM quota_grant WHERE owner_id='u' AND category='base'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(cnt, 2);
        // Both contribute to the balance.
        assert_eq!(user_remaining(&pool, "u").await.unwrap(), 5100);
        // Account for each pool separately.
        assert_eq!(repo::allocated_from(&pool, "A").await.unwrap(), 100);
        assert_eq!(repo::allocated_from(&pool, "B").await.unwrap(), 5000);
        // Raising A to 300 preserves the grant count.
        let ga2 = configure_base_quota(&pool, Some("A"), "user", "u", 300, 100, "org_base")
            .await
            .unwrap();
        assert_eq!(ga.id, ga2.id);
        let cnt2: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM quota_grant WHERE owner_id='u' AND category='base'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(cnt2, 2);
    }

    #[tokio::test]
    async fn base_quota_conservation_uses_increment() {
        let pool = setup().await;
        seed_node_pool(&pool, "N", 1000).await;
        configure_base_quota(&pool, Some("N"), "user", "u", 600, 100, "b")
            .await
            .unwrap();
        // Raising 600 to 1000 uses just 400 more and fills the pool.
        configure_base_quota(&pool, Some("N"), "user", "u", 1000, 100, "b")
            .await
            .unwrap();
        // Reject 1001 beyond parent capacity.
        assert!(
            configure_base_quota(&pool, Some("N"), "user", "u", 1001, 100, "b")
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn topup_requires_user_and_valid_to() {
        let pool = setup().await;
        // Organization nodes cannot receive top-ups.
        assert!(add_topup(
            &pool,
            None,
            "org_node",
            "N",
            100,
            None,
            Some("2099-01-01T00:00:00"),
            100,
            "t"
        )
        .await
        .is_err());
        // Require valid_to.
        assert!(add_topup(&pool, None, "user", "u", 100, None, None, 100, "t")
            .await
            .is_err());
        // Accept a user top-up with an expiry.
        let g = add_topup(
            &pool,
            None,
            "user",
            "u",
            100,
            None,
            Some("2099-01-01T00:00:00"),
            100,
            "t",
        )
        .await
        .unwrap();
        assert_eq!(g.category, "topup");
        assert_eq!(g.grant_kind, "one_time");
    }

    #[tokio::test]
    async fn void_topup_freezes_and_frees_pool() {
        let pool = setup().await;
        seed_node_pool(&pool, "N", 1000).await;
        let g = add_topup(
            &pool,
            Some("N"),
            "user",
            "u",
            400,
            None,
            Some("2099-01-01T00:00:00"),
            100,
            "t",
        )
        .await
        .unwrap();
        assert_eq!(repo::allocated_from(&pool, "N").await.unwrap(), 400);
        void_topup(&pool, "admin", &g.id).await.unwrap();
        let g2 = repo::get_grant(&pool, &g.id).await.unwrap().unwrap();
        assert_eq!(g2.status, "frozen");
        // Free the source allocation on freeze.
        assert_eq!(repo::allocated_from(&pool, "N").await.unwrap(), 0);
    }

    #[tokio::test]
    async fn void_rejects_base() {
        let pool = setup().await;
        let g = configure_base_quota(&pool, None, "user", "u", 500, 100, "b")
            .await
            .unwrap();
        assert!(void_topup(&pool, "admin", &g.id).await.is_err());
    }

    // Use file-backed WAL with multiple connections to expose races.
    async fn setup_concurrent() -> (SqlitePool, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let opts = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(dir.path().join("test.db"))
            .create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal);
        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(opts)
            .await
            .unwrap();
        sqlx::query("CREATE TABLE admin_audit_log(id TEXT,admin_user_id TEXT,action TEXT,target_type TEXT,target_id TEXT,details TEXT,created_at TEXT); CREATE TABLE quota_configs(id INTEGER PRIMARY KEY, reset_day_of_month INTEGER); INSERT INTO quota_configs VALUES (1,1)").execute(&pool).await.unwrap();
        sqlx::query(
            "CREATE TABLE quota_grant (id TEXT PRIMARY KEY, owner_type TEXT NOT NULL, owner_id TEXT NOT NULL, \
             source_org_node_id TEXT, amount_microcents INTEGER NOT NULL DEFAULT 0, used_microcents INTEGER NOT NULL DEFAULT 0, \
             grant_kind TEXT NOT NULL DEFAULT 'recurring', valid_from TEXT, valid_to TEXT, priority INTEGER NOT NULL DEFAULT 100, \
             current_period_start TEXT, source_label TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'active', \
             category TEXT NOT NULL DEFAULT 'base', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();
        (pool, dir)
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_deducts_do_not_lose_updates() {
        let (pool, _dir) = setup_concurrent().await;
        allocate_grant(
            &pool,
            None,
            "user",
            "u",
            10_000,
            "recurring",
            None,
            None,
            100,
            "base",
            "base",
        )
        .await
        .unwrap();

        // Twenty concurrent debits of 100 must total 2000.
        let tasks: Vec<_> = (0..20)
            .map(|_| {
                let p = pool.clone();
                tokio::spawn(async move { deduct_from_user(&p, "u", 100).await.unwrap() })
            })
            .collect();
        for t in tasks {
            assert_eq!(t.await.unwrap(), 0); // Sufficient funds should leave no shortfall.
        }

        let used: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(used_microcents), 0) FROM quota_grant WHERE owner_id = 'u'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(used, 2000);
        assert_eq!(user_remaining(&pool, "u").await.unwrap(), 8000);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_allocations_respect_pool_capacity() {
        let (pool, _dir) = setup_concurrent().await;
        seed_node_pool(&pool, "N", 1000).await;

        // At most five of ten simultaneous allocations of 200 fit.
        let tasks: Vec<_> = (0..10)
            .map(|i| {
                let p = pool.clone();
                tokio::spawn(async move {
                    allocate_grant(
                        &p,
                        Some("N"),
                        "user",
                        &format!("u{}", i),
                        200,
                        "recurring",
                        None,
                        None,
                        100,
                        "org_base",
                        "base",
                    )
                    .await
                    .is_ok()
                })
            })
            .collect();
        let mut ok = 0;
        for t in tasks {
            if t.await.unwrap() {
                ok += 1;
            }
        }

        let allocated = repo::allocated_from(&pool, "N").await.unwrap();
        assert_eq!(allocated, ok * 200); // Check actual allocations against the success count.
        assert!(allocated <= 1000, "池子被超发: {} > 1000", allocated);
        assert_eq!(ok, 5); // The pool is exactly full.
    }
}
