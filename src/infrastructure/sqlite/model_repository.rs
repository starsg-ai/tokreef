use sqlx::SqlitePool;

use crate::error::AppError;
use crate::tz;

use crate::model::model::{CachePrices, ModelConfig, Policy, PricingConfigRow, Profile, UpdateModelRequest};

// Recheck the same eligibility predicate in the write, even if the form is stale.
const CAN_CHANGE_CURRENCY: &str = "is_enabled = 0
    AND NOT EXISTS (SELECT 1 FROM usage_records WHERE model_name = model_configs.model_name)
    AND model_name NOT IN (
        SELECT model_name FROM settlement_intents WHERE is_deleted = 0 AND state IN ('pending', 'review')
    )";

fn select_models() -> sqlx::QueryBuilder<sqlx::Sqlite> {
    let mut query = sqlx::QueryBuilder::new("SELECT *, (");
    query.push(CAN_CHANGE_CURRENCY).push(") AS can_change_currency FROM model_configs");
    query
}

pub async fn find_model_by_id(pool: &SqlitePool, id: &str) -> Result<Option<ModelConfig>, AppError> {
    let row = select_models()
        .push(" WHERE id = ")
        .push_bind(id)
        .build_query_as::<ModelConfig>()
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn create_model(
    pool: &SqlitePool,
    model_name: &str,
    display_name: Option<&str>,
    upstream_model_id: Option<&str>,
    input_price: i64,
    output_price: i64,
    currency: &str,
    cache: CachePrices,
    policy: Policy,
    profile: Profile,
) -> Result<ModelConfig, AppError> {
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        r#"
        INSERT INTO model_configs (id, model_name, display_name, is_enabled,
            input_price_per_million_tokens_cents, output_price_per_million_tokens_cents,
            currency, upstream_model_id, cache_read_price_per_million_cents,
            cache_creation_5m_price_per_million_cents, cache_creation_1h_price_per_million_cents,
            prompt_guard_policy, prompt_guard_profile, created_at, updated_at)
        VALUES (?, ?, ?, 0, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(&id)
    .bind(model_name)
    .bind(display_name)
    .bind(input_price)
    .bind(output_price)
    .bind(currency)
    .bind(upstream_model_id)
    .bind(cache.cache_read_price_per_million_cents)
    .bind(cache.cache_creation_5m_price_per_million_cents)
    .bind(cache.cache_creation_1h_price_per_million_cents)
    .bind(policy.as_str())
    .bind(profile.name())
    .bind(tz::now())
    .bind(tz::now())
    .execute(pool)
    .await?;
    find_model_by_id(pool, &id)
        .await?
        .ok_or_else(|| AppError::Internal("Failed to read created model".to_string()))
}

pub async fn find_model_by_name(
    pool: &SqlitePool,
    model_name: &str,
) -> Result<Option<ModelConfig>, AppError> {
    let row = select_models()
        .push(" WHERE model_name = ")
        .push_bind(model_name)
        .build_query_as::<ModelConfig>()
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn list_models(pool: &SqlitePool) -> Result<Vec<ModelConfig>, AppError> {
    let rows = select_models()
        .push(" ORDER BY model_name ASC")
        .build_query_as::<ModelConfig>()
        .fetch_all(pool)
        .await?;
    Ok(rows)
}

pub async fn update_model(pool: &SqlitePool, id: &str, patch: &UpdateModelRequest) -> Result<(), AppError> {
    let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new("UPDATE model_configs SET updated_at = ");
    query.push_bind(tz::now());
    if let Some(display) = &patch.display_name {
        query.push(", display_name = ").push_bind(display);
    }
    if let Some(upstream) = &patch.upstream_model_id {
        query.push(", upstream_model_id = ").push_bind(upstream);
    }
    if let Some(enabled) = patch.is_enabled {
        query.push(", is_enabled = ").push_bind(enabled);
    }
    if let Some(policy) = patch.prompt_guard_policy {
        query.push(", prompt_guard_policy = ").push_bind(policy.as_str());
    }
    if let Some(profile) = patch.prompt_guard_profile {
        query.push(", prompt_guard_profile = ").push_bind(profile.name());
    }
    if let Some(price) = patch.input_price_per_million_tokens_cents {
        query.push(", input_price_per_million_tokens_cents = ").push_bind(price);
    }
    if let Some(price) = patch.output_price_per_million_tokens_cents {
        query.push(", output_price_per_million_tokens_cents = ").push_bind(price);
    }
    if let Some(currency) = &patch.currency {
        query.push(", currency = ").push_bind(currency);
    }
    if patch.currency.is_some() || patch.cache_prices.is_some() {
        let prices = patch.cache_prices.unwrap_or_default();
        let fields = [
            (", cache_read_price_per_million_cents = ", prices.cache_read_price_per_million_cents),
            (", cache_creation_5m_price_per_million_cents = ", prices.cache_creation_5m_price_per_million_cents),
            (", cache_creation_1h_price_per_million_cents = ", prices.cache_creation_1h_price_per_million_cents),
        ];
        // Unspecified cache prices must not cross currency boundaries.
        let replace_all = patch.currency.is_some() || fields.iter().all(|(_, value)| value.is_none());
        for (column, value) in fields {
            if replace_all || value.is_some() {
                query.push(column).push_bind(value.flatten());
            }
        }
    }
    query.push(" WHERE id = ").push_bind(id);
    if let Some(expected) = &patch.expected_currency {
        query.push(" AND COALESCE(NULLIF(currency, ''), 'USD') = ").push_bind(expected);
    }
    if patch.currency.is_some() {
        query.push(" AND ").push(CAN_CHANGE_CURRENCY);
    }
    if query.build().execute(pool).await?.rows_affected() == 1 {
        return Ok(());
    }
    if (patch.expected_currency.is_some() || patch.currency.is_some()) && find_model_by_id(pool, id).await?.is_some() {
        return Err(AppError::Conflict("Currency or model usage changed. Reload the model before saving.".into()));
    }
    Err(AppError::NotFound(format!("Model with id {} not found", id)))
}

pub async fn enable_model(pool: &SqlitePool, id: &str) -> Result<(), AppError> {
    let result = sqlx::query("UPDATE model_configs SET is_enabled = 1, updated_at = ? WHERE id = ?")
        .bind(tz::now())
        .bind(id)
        .execute(pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Model with id {} not found", id)));
    }
    Ok(())
}

pub async fn disable_model(pool: &SqlitePool, id: &str) -> Result<(), AppError> {
    let result = sqlx::query("UPDATE model_configs SET is_enabled = 0, updated_at = ? WHERE id = ?")
        .bind(tz::now())
        .bind(id)
        .execute(pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound(format!("Model with id {} not found", id)));
    }
    Ok(())
}

pub async fn get_pricing_config(pool: &SqlitePool) -> Result<PricingConfigRow, AppError> {
    let row = sqlx::query_as::<_, PricingConfigRow>(
        "SELECT base_input_price_per_million_cents, base_output_price_per_million_cents, cache_hit_price_ratio, cache_creation_price_ratio FROM pricing_configs LIMIT 1",
    )
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| AppError::NotFound("Pricing config not found".to_string()))?;
    Ok(row)
}

pub async fn update_pricing_config(
    pool: &SqlitePool,
    base_input: i64,
    base_output: i64,
    cache_hit_ratio: i64,
    cache_creation_ratio: i64,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE pricing_configs SET base_input_price_per_million_cents = ?, base_output_price_per_million_cents = ?, cache_hit_price_ratio = ?, cache_creation_price_ratio = ?",
    )
    .bind(base_input)
    .bind(base_output)
    .bind(cache_hit_ratio)
    .bind(cache_creation_ratio)
    .execute(pool)
    .await?;
    Ok(())
}
