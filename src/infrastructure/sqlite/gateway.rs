use crate::{application::access::AccessReader, error::AppError};
use sqlx::SqlitePool;
#[async_trait::async_trait]
impl AccessReader for SqlitePool {
    async fn decision(
        &self,
        user: &str,
        version: i64,
        model: &str,
    ) -> Result<
        (
            Option<crate::application::access::Target>,
            bool,
            crate::user::model::UserQuotaInfo,
        ),
        AppError,
    > {
        super::quota_service::snapshot(self, user, Some((version, model))).await
    }
}
use crate::state::ModelPricing;

use crate::application::{
    gateway::GatewayStore,
    settlement::{Commit, RequestMeta, UsageEntry},
};
use crate::domains::billing::TokenUsage;
#[async_trait::async_trait]
impl GatewayStore for SqlitePool {
    async fn enabled_models(&self) -> Result<Vec<(String, Option<String>)>, AppError> {
        let models = sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT model_name, display_name FROM model_configs WHERE is_enabled = 1 ORDER BY model_name",
        )
        .fetch_all(self)
        .await?;
        Ok(models)
    }
    async fn model_price(&self, model_name: &str) -> Option<ModelPricing> {
        type Row = (
            i64,
            i64,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<String>,
            Option<String>,
        );
        let row = sqlx::query_as::<_, Row>(
            "SELECT input_price_per_million_tokens_cents, output_price_per_million_tokens_cents, \
                cache_read_price_per_million_cents, \
                cache_creation_5m_price_per_million_cents, \
                cache_creation_1h_price_per_million_cents, \
                currency, NULLIF(TRIM(upstream_model_id), '') \
         FROM model_configs WHERE model_name = ?1",
        )
        .bind(model_name)
        .fetch_optional(self)
        .await
        .ok()
        .flatten();

        if let Some((
            input_price,
            output_price,
            per_model_read,
            per_model_5m,
            per_model_1h,
            currency_opt,
            upstream_model,
        )) = row
        {
            // Fetch global ratios as fallback for models without per-model cache prices
            let ratios = sqlx::query_as::<_, (i64, i64)>(
                "SELECT cache_hit_price_ratio, cache_creation_price_ratio FROM pricing_configs LIMIT 1",
            )
            .fetch_optional(self)
            .await
            .ok()
            .flatten()?;

            let cache_read = per_model_read.unwrap_or_else(|| input_price.saturating_mul(ratios.0) / 100);
            let cache_5m = per_model_5m.unwrap_or_else(|| input_price.saturating_mul(ratios.1) / 100);
            let cache_1h = per_model_1h.unwrap_or(cache_5m);
            let currency = currency_opt
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "USD".to_string());

            let pricing = ModelPricing {
                input: input_price,
                output: output_price,
                cache_read,
                cache_5m,
                cache_1h,
                currency,
                upstream_model,
            };
            Some(pricing)
        } else {
            None
        }
    }
    async fn commit_with_registrations(
        &self,
        item: &UsageEntry<'_>,
        waiting: Option<&crate::application::intents::Registrations>,
    ) -> Result<Commit, AppError> {
        if item.request_id.trim().is_empty()
            || item.due < 0
            || item.cost < 0
            || (item.review.is_some() && item.due != 0)
        {
            return Err(AppError::PolicyInvalid);
        }
        let pool_wait = std::time::Instant::now();
        let mut conn = self.acquire().await?;
        metrics::histogram!("tokreef_settlement_pool_wait_seconds").record(pool_wait.elapsed().as_secs_f64());
        let start = std::time::Instant::now();
        let mut attempts = 0;
        // Only retry lock acquisition, before any mutation. SQLite also has
        // its own busy timeout, so do not restart a full wait after expiry.
        let mut tx = loop {
            match sqlx::Connection::begin_with(&mut *conn, "BEGIN IMMEDIATE").await {
                Ok(tx) => break tx,
                Err(sqlx::Error::Database(e))
                    if attempts < 2
                        && start.elapsed().as_millis() < 100
                        && e.code().as_deref() == Some("5") =>
                {
                    attempts += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(5 * attempts)).await;
                }
                Err(e) => return Err(e.into()),
            }
        };
        metrics::histogram!("tokreef_settlement_begin_seconds").record(start.elapsed().as_secs_f64());
        // Normal case: consume the receipt in a single round trip. If it
        // was already consumed, compare the complete billing identity before
        // treating a replay as a duplicate. No debit precedes this decision.
        let statements = std::time::Instant::now();
        if !super::intents::consume(&mut tx, item).await? {
            let duplicate = already_recorded(&mut tx, item).await?;
            tx.rollback().await?;
            return if duplicate {
                Ok(Commit::Duplicate)
            } else {
                Err(AppError::Conflict("Missing or closed dispatch".into()))
            };
        }
        let now = crate::tz::now();
        let mut review = item.review;
        let mut overage = 0;
        if item.due > 0 {
            let charge = super::grant_service::deduct_in_conn(&mut tx, item.user_id, item.due, &now).await?;
            overage = charge.overage;
            if charge.unallocated != 0 {
                if charge.unallocated != item.due {
                    return Err(AppError::PolicyInvalid);
                }
                review = Some("no_grant");
            }
        }
        let (status, debited) = if review.is_some() {
            ("review", 0)
        } else if item.due == 0 {
            ("no_charge", 0)
        } else {
            ("settled", item.due)
        };
        let UsageEntry {
            user_id,
            model_name,
            request_id,
            usage,
            cost,
            currency,
            latency_ms,
            status_code,
            error_message,
            ..
        } = *item;
        let TokenUsage {
            input_tokens,
            output_tokens,
            cache_hit_tokens,
            cache_creation_tokens,
            cache_creation_1h_tokens,
        } = usage;
        let result = sqlx::query(
            r#"
        INSERT INTO usage_records (
            id, user_id, model_name, request_id,
            input_tokens, output_tokens,
            cache_hit_tokens, cache_creation_tokens, cache_creation_1h_tokens,
            total_cost_cents, currency,
            request_timestamp, response_latency_ms, status_code, error_message,
            created_at, settlement_status, settlement_reason, due_usd_microcents, debited_usd_microcents, overage_usd_microcents
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)
        "#,
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(user_id)
        .bind(model_name)
        .bind(&request_id)
        .bind(input_tokens as i64)
        .bind(output_tokens as i64)
        .bind(cache_hit_tokens as i64)
        .bind(cache_creation_tokens as i64)
        .bind(cache_creation_1h_tokens as i64)
        .bind(cost)
        .bind(&currency)
        .bind(&now)
        .bind(latency_ms as i64)
        .bind(status_code)
        .bind(error_message)
        .bind(&now)
        .bind(status)
        .bind(review.unwrap_or(""))
        .bind(item.due)
        .bind(debited)
        .bind(overage)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(AppError::PolicyInvalid);
        }
        // Never wait for a dispatch while holding a transaction. Savepoint
        // failure aborts dispatch only. A failed outer commit wakes no sender.
        let registration = std::time::Instant::now();
        let (batch, acks) = waiting.map(|q| q.take()).unwrap_or_default();
        let mut registered = false;
        if !batch.is_empty() {
            use sqlx::Acquire;
            let mut savepoint = tx.begin().await?;
            match super::intents::insert(&mut savepoint, &batch).await {
                Ok(()) => {
                    savepoint.commit().await?;
                    registered = true;
                }
                Err(_) => {
                    savepoint.rollback().await?;
                    metrics::counter!("tokreef_registration_rollback_total").increment(1);
                }
            }
        }
        let commit = std::time::Instant::now();
        let committed = tx.commit().await;
        // Stop at the driver's response, before reconciliation or sender wakeups.
        let finished = std::time::Instant::now();
        metrics::histogram!("tokreef_settlement_commit_seconds").record((finished - commit).as_secs_f64());
        metrics::histogram!("tokreef_settlement_statements_seconds")
            .record((registration - statements).as_secs_f64());
        if !batch.is_empty() {
            metrics::histogram!("tokreef_shared_registration_seconds")
                .record((commit - registration).as_secs_f64());
        }
        if let Err(error) = committed {
            metrics::counter!("tokreef_settlement_commit_errors_total").increment(1);
            registered = false;
            // Drop the uncertain connection before re-reading through the pool.
            drop(conn.detach());
            let mut fresh = self.acquire().await?;
            if !already_recorded(&mut fresh, item).await? {
                return Err(error.into());
            }
        }
        for ack in acks {
            ack.send(registered);
        }
        if registered {
            metrics::counter!("tokreef_shared_registrations_total").increment(batch.len() as u64);
        }
        metrics::histogram!("tokreef_settlement_post_commit_seconds").record(finished.elapsed().as_secs_f64());
        Ok(Commit::Applied { overage, review })
    }
    async fn store_request(&self, item: &UsageEntry<'_>, meta: &RequestMeta) -> Result<(), AppError> {
        let UsageEntry {
            user_id,
            model_name,
            request_id,
            latency_ms,
            error_message,
            ..
        } = *item;
        let log_id = uuid::Uuid::new_v4().to_string();
        sqlx::query(
            r#"INSERT INTO request_logs (
                id, usage_record_id, user_id, request_method, request_path,
                request_model, request_stream, request_message_count,
                first_user_message, error_type, error_detail,
                upstream_latency_ms, total_latency_ms, client_ip, user_agent,
                request_body, response_body, first_token_ms,
                created_at
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)"#,
        )
        .bind(&log_id)
        .bind(&request_id)
        .bind(user_id)
        .bind(&meta.method)
        .bind(&meta.path)
        .bind(model_name)
        .bind(meta.is_stream as i32)
        .bind(meta.message_count)
        .bind(meta.first_user_message.as_deref())
        .bind(error_message.as_ref().map(|_| "upstream_error"))
        .bind(error_message.map(|s| crate::application::settlement::truncate(s, 500)))
        .bind(latency_ms as i64)
        .bind(latency_ms as i64)
        .bind(meta.client_ip.as_deref())
        .bind(meta.user_agent.as_deref())
        .bind(meta.request_body.as_deref())
        .bind(meta.response_body.as_deref())
        .bind(meta.first_token_ms.map(|v| v as i64))
        .bind(crate::tz::now())
        .execute(self)
        .await?;
        Ok(())
    }
}

async fn already_recorded(
    conn: &mut sqlx::SqliteConnection,
    item: &UsageEntry<'_>,
) -> Result<bool, AppError> {
    let existing:Option<bool>=sqlx::query_scalar(
        "SELECT user_id=?2 AND model_name=?3 AND input_tokens=?4 AND output_tokens=?5
        AND cache_hit_tokens=?6 AND cache_creation_tokens=?7 AND cache_creation_1h_tokens=?8
        AND total_cost_cents=?9 AND currency=?10 AND due_usd_microcents=?11 AND status_code=?12
        AND settlement_status<>'historical' AND (settlement_reason=?13 OR (settlement_reason='no_grant' AND ?13=''))
        FROM usage_records WHERE request_id=?1")
        .bind(item.request_id).bind(item.user_id).bind(item.model_name)
        .bind(item.usage.input_tokens).bind(item.usage.output_tokens).bind(item.usage.cache_hit_tokens)
        .bind(item.usage.cache_creation_tokens).bind(item.usage.cache_creation_1h_tokens)
        .bind(item.cost).bind(item.currency).bind(item.due).bind(item.status_code).bind(item.review.unwrap_or(""))
        .fetch_optional(conn).await?;
    match existing {
        None => Ok(false),
        Some(true) => Ok(true),
        Some(false) => Err(AppError::Conflict("Settlement identity conflict".into())),
    }
}
