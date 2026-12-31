use sqlx::SqlitePool;

use crate::error::AppError;
use crate::tz;

use crate::quota::model::QuotaConfig;

pub async fn get_global_config(pool: &SqlitePool) -> Result<QuotaConfig, AppError> {
    let row = sqlx::query_as::<_, (i64, i32, Option<f64>, Option<String>)>(
        "SELECT default_monthly_microcents, reset_day_of_month, usd_to_cny_rate, display_currency FROM quota_configs WHERE id=1",
    )
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Quota config not found".to_string()))?;
    Ok(QuotaConfig {
        default_monthly_microcents: row.0,
        reset_day_of_month: row.1,
        usd_to_cny_rate: row
            .2
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or(AppError::PolicyInvalid)?,
        display_currency: row
            .3
            .filter(|c| c == "USD" || c == "CNY")
            .ok_or(AppError::PolicyInvalid)?,
    })
}

pub async fn update_global_config(
    pool: impl sqlx::SqliteExecutor<'_>,
    default_monthly_microcents: i64,
    reset_day_of_month: i32,
    usd_to_cny_rate: f64,
    display_currency: &str,
) -> Result<(), AppError> {
    let changed=sqlx::query(
        "UPDATE quota_configs SET default_monthly_microcents = ?, reset_day_of_month = ?, usd_to_cny_rate = ?, display_currency = ?, updated_at = ? WHERE id=1",
    )
    .bind(default_monthly_microcents)
    .bind(reset_day_of_month)
    .bind(usd_to_cny_rate)
    .bind(display_currency)
    .bind(tz::now())
    .execute(pool)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(AppError::PolicyUnavailable);
    }
    Ok(())
}
