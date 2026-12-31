pub use crate::domains::budget::compute_period_start;
use crate::{error::AppError, tz, user::model::UserQuotaInfo};
use sqlx::{Row, SqlitePool};

pub fn period(day: i32) -> String {
    compute_period_start(tz::today(), day)
        .strftime("%Y-%m-%dT00:00:00")
        .to_string()
}

pub async fn summary(pool: &SqlitePool, user: &str) -> Result<UserQuotaInfo, AppError> {
    let (_, _, budget) = snapshot(pool, user, None).await?;
    Ok(budget)
}

// One SQLite statement gives admission a consistent view. Report queries use
// the same balance calculation, without the request-specific permission checks.
// Keep the owner lookup as an uncorrelated scalar subquery. With a direct
// owner_id = ?2, SQLite 3.54.1 reparses this statement after SQLx clears
// bindings. The scalar form retains the (owner_type, owner_id) index lookup.
macro_rules! balance { () => { "
 WITH period AS (
    SELECT strftime('%Y-%m-',?1,'start of month',
            CASE WHEN CAST(strftime('%d',?1) AS INTEGER)<reset_day_of_month THEN '-1 month' ELSE '+0 months' END)
            || printf('%02dT00:00:00',reset_day_of_month) AS start
    FROM quota_configs WHERE id=1 AND reset_day_of_month BETWEEN 1 AND 28
 ), grants AS (
    SELECT amount_microcents AS amount, category, source_org_node_id,
        CASE WHEN grant_kind='recurring' AND current_period_start < start THEN 0 ELSE used_microcents END AS used,
        CASE WHEN grant_kind='recurring' AND current_period_start < start THEN 'active' ELSE status END AS state
    FROM quota_grant CROSS JOIN period WHERE owner_type='user' AND owner_id=(SELECT ?2) AND status IN ('active','exhausted')
        AND (valid_from IS NULL OR valid_from<=?1) AND (valid_to IS NULL OR valid_to>?1)
 )
 SELECT (SELECT start FROM period) AS start, COALESCE(SUM(amount),0) AS amount, COALESCE(SUM(used),0) AS used,
    COALESCE(SUM(CASE WHEN state='active' THEN MAX(0,amount-used) ELSE 0 END),0) AS remaining,
    MAX(CASE WHEN source_org_node_id IS NULL AND category='base' THEN amount END) AS direct,
    COUNT(*) AS sources" }; }

pub(super) async fn snapshot(
    pool: &SqlitePool,
    user: &str,
    access: Option<(i64, &str)>,
) -> Result<(Option<crate::application::access::Target>, bool, UserQuotaInfo), AppError> {
    let now = tz::now();
    let (row, policy, listed) = if let Some((version, model)) = access {
        let sql = concat!(
            "SELECT q.*,
            EXISTS(SELECT 1 FROM users WHERE id=?2 AND is_active=1 AND auth_version=?3) AS authenticated,
            m.prompt_guard_policy AS policy, m.prompt_guard_profile AS profile,
            NULLIF(TRIM(m.upstream_model_id),'') AS upstream,
            EXISTS(SELECT 1 FROM user_model_access WHERE user_id=?2 AND model=?4) AS listed FROM (",
            balance!(),
            " FROM grants) q LEFT JOIN model_configs m ON m.model_name=(SELECT ?4) AND m.is_enabled=1"
        );
        let row = sqlx::query(sql)
            .bind(now)
            .bind(user)
            .bind(version)
            .bind(model)
            .fetch_one(pool)
            .await?;
        if !row.try_get::<bool, _>("authenticated")? {
            return Err(AppError::Unauthorized("Account changed".into()));
        }
        let policy = row.try_get::<Option<&str>, _>("policy")?
            .map(|value| -> Result<_, AppError> {
                use crate::domains::review::Profile;
                Ok(crate::application::access::Target {
                    policy: crate::domains::prompt_guard::Policy::parse(value)
                        .ok_or(AppError::PolicyInvalid)?,
                    profile: match row.try_get::<&str, _>("profile")? {
                        "general" => Profile::General,
                        "gemini" => Profile::Gemini,
                        _ => return Err(AppError::PolicyInvalid),
                    },
                    upstream: row.try_get("upstream")?,
                })
            })
            .transpose()?;
        let listed = row.try_get("listed")?;
        (row, policy, listed)
    } else {
        let sql = concat!(balance!(), " FROM grants");
        (
            sqlx::query(sql).bind(now).bind(user).fetch_one(pool).await?,
            None,
            false,
        )
    };
    let summary = UserQuotaInfo {
        period_start: row
            .try_get::<Option<String>, _>("start")?
            .ok_or(AppError::PolicyUnavailable)?,
        amount_microcents: row.try_get("amount")?,
        used_microcents: row.try_get("used")?,
        remaining_microcents: row.try_get("remaining")?,
        direct_microcents: row.try_get("direct")?,
        sources: row.try_get("sources")?,
    };
    Ok((policy, listed, summary))
}
