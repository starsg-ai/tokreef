use crate::{
    application::review::stats::{Rows, Store, Totals},
    error::AppError,
};
use sqlx::{Row, SqlitePool};
#[async_trait::async_trait]
impl Store for SqlitePool {
    async fn persist(&self, rows: &Rows) -> Result<(), AppError> {
        let now = crate::application::intents::now();
        // One SQLite statement per batch, including the upsert. Never wait for
        // a network round-trip or an individual row while holding a DB writer.
        let data = serde_json::to_string(&rows.iter().collect::<Vec<_>>())
            .map_err(|_| AppError::Internal("Cannot encode counters".into()))?;
        sqlx::query("INSERT INTO prompt_review_daily_stats
        (day,model_name,reviewer, requests, allowed, observed_requests,would_block,skipped_requests, blocked, unclear, failures, rechecks, calls,
         input_tokens, output_tokens, cost_usd_microcents, unknown_cost_calls, duration_ms,gmt_create,gmt_modified)
        SELECT value->>'$[0][0]', value->>'$[0][1]', value->>'$[0][2]',
               value->>'$[1].requests',value->>'$[1].allowed',
               value->>'$[1].observed_requests',value->>'$[1].would_block',value->>'$[1].skipped_requests',
               value->>'$[1].blocked',
               value->>'$[1].unclear',value->>'$[1].failures',value->>'$[1].rechecks',
               value->>'$[1].calls',value->>'$[1].input_tokens',value->>'$[1].output_tokens',
               value->>'$[1].cost_usd_microcents',value->>'$[1].unknown_cost_calls',
               value->>'$[1].duration_ms',?2,?2 FROM json_each(?1) WHERE true
        ON CONFLICT(day,model_name,reviewer) DO UPDATE SET
        requests=requests+excluded.requests,
        allowed=allowed+excluded.allowed,
        observed_requests=observed_requests+excluded.observed_requests,
        would_block=would_block+excluded.would_block,
        skipped_requests=skipped_requests+excluded.skipped_requests,
        blocked=blocked+excluded.blocked,
        unclear=unclear+excluded.unclear,
        failures=failures+excluded.failures,
        rechecks=rechecks+excluded.rechecks,
        calls=calls+excluded.calls,
        input_tokens=input_tokens+excluded.input_tokens,
        output_tokens=output_tokens+excluded.output_tokens,
        cost_usd_microcents=cost_usd_microcents+excluded.cost_usd_microcents,
        unknown_cost_calls=unknown_cost_calls+excluded.unknown_cost_calls,
        duration_ms=duration_ms+excluded.duration_ms,gmt_modified=excluded.gmt_modified")
        .bind(data).bind(now).execute(self).await?;
        Ok(())
    }
    async fn read_days(&self, start: &str, end: &str) -> Result<Rows, AppError> {
        let mut out = Rows::new();
        let rows = sqlx::query(
            "SELECT * FROM prompt_review_daily_stats WHERE day BETWEEN ? AND ? ORDER BY day DESC LIMIT 10001",
        )
        .bind(start)
        .bind(end)
        .fetch_all(self)
        .await?;
        if rows.len() > 10000 {
            return Err(AppError::BadRequest("Select a shorter date range".into()));
        }
        for r in rows {
            out.insert(
                (
                    r.try_get("day")?,
                    r.try_get("model_name")?,
                    r.try_get("reviewer")?,
                ),
                Totals {
                    requests: r.try_get("requests")?,
                    allowed: r.try_get("allowed")?,
                    observed_requests: r.try_get("observed_requests")?,
                    would_block: r.try_get("would_block")?,
                    skipped_requests: r.try_get("skipped_requests")?,
                    blocked: r.try_get("blocked")?,
                    unclear: r.try_get("unclear")?,
                    failures: r.try_get("failures")?,
                    rechecks: r.try_get("rechecks")?,
                    calls: r.try_get("calls")?,
                    input_tokens: r.try_get("input_tokens")?,
                    output_tokens: r.try_get("output_tokens")?,
                    cost_usd_microcents: r.try_get("cost_usd_microcents")?,
                    unknown_cost_calls: r.try_get("unknown_cost_calls")?,
                    duration_ms: r.try_get("duration_ms")?,
                },
            );
        }
        Ok(out)
    }
}
