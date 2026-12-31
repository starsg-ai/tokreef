use crate::error::AppError;
use serde::Serialize;
use std::{collections::BTreeMap, sync::Mutex};
#[derive(Clone, Default, Serialize, Debug, PartialEq)]
pub struct Totals {
    pub requests: i64,
    pub allowed: i64,
    pub observed_requests: i64,
    pub would_block: i64,
    pub skipped_requests: i64,
    pub blocked: i64,
    pub unclear: i64,
    pub failures: i64,
    pub rechecks: i64,
    pub calls: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_usd_microcents: i64,
    pub unknown_cost_calls: i64,
    pub duration_ms: i64,
}
impl Totals {
    pub fn add(&mut self, other: &Self) {
        self.requests = self.requests.saturating_add(other.requests);
        self.allowed = self.allowed.saturating_add(other.allowed);
        self.observed_requests = self.observed_requests.saturating_add(other.observed_requests);
        self.would_block = self.would_block.saturating_add(other.would_block);
        self.skipped_requests = self.skipped_requests.saturating_add(other.skipped_requests);
        self.blocked = self.blocked.saturating_add(other.blocked);
        self.unclear = self.unclear.saturating_add(other.unclear);
        self.failures = self.failures.saturating_add(other.failures);
        self.rechecks = self.rechecks.saturating_add(other.rechecks);
        self.calls = self.calls.saturating_add(other.calls);
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cost_usd_microcents = self.cost_usd_microcents.saturating_add(other.cost_usd_microcents);
        self.unknown_cost_calls = self.unknown_cost_calls.saturating_add(other.unknown_cost_calls);
        self.duration_ms = self.duration_ms.saturating_add(other.duration_ms);
    }
}
pub type Key = (String, String, String);
pub type Rows = BTreeMap<Key, Totals>;
#[async_trait::async_trait]
pub trait Store: Send + Sync {
    async fn persist(&self, rows: &Rows) -> Result<(), AppError>;
    async fn read_days(&self, start: &str, end: &str) -> Result<Rows, AppError>;
}

#[derive(Default)]
pub struct Counters {
    pub(super) writer: std::sync::Arc<tokio::sync::Mutex<()>>,
    pending: Mutex<Rows>,
    gate: tokio::sync::Mutex<()>,
}
impl Counters {
    pub(super) fn new(writer: std::sync::Arc<tokio::sync::Mutex<()>>) -> Self {
        Self {
            writer,
            ..Default::default()
        }
    }
    pub fn record(&self, model: &str, reviewer: &str, delta: Totals) {
        let key = (crate::tz::now_date(), model.to_string(), reviewer.to_string());
        let mut rows = self.pending.lock().unwrap();
        if rows.len() >= 16384 && !rows.contains_key(&key) {
            metrics::counter!("tokreef_review_stats_overflow_total").increment(1);
            return;
        }
        rows.entry(key).or_default().add(&delta);
    }
    pub async fn flush(&self, store: &dyn Store) -> Result<(), AppError> {
        let _guard = self.gate.lock().await;
        // Small independent transactions bound the SQLite writer hold time.
        let mut pending = std::mem::take(&mut *self.pending.lock().unwrap()).into_iter();
        loop {
            let batch: Rows = pending.by_ref().take(64).collect();
            if batch.is_empty() {
                break;
            }
            let start = std::time::Instant::now();
            let writer = self.writer.lock().await;
            metrics::histogram!("tokreef_review_writer_wait_seconds").record(start.elapsed().as_secs_f64());
            let result = store.persist(&batch).await;
            drop(writer);
            metrics::histogram!("tokreef_review_flush_seconds").record(start.elapsed().as_secs_f64());
            if let Err(e) = result {
                let mut rows = self.pending.lock().unwrap();
                for (key, v) in batch.into_iter().chain(pending) {
                    rows.entry(key).or_default().add(&v);
                }
                metrics::counter!("tokreef_review_flush_failed_total").increment(1);
                return Err(e);
            }
            tokio::task::yield_now().await;
        }
        Ok(())
    }
    pub async fn list(&self, store: &dyn Store, start: &str, end: &str) -> Result<Rows, AppError> {
        let _guard = self.gate.lock().await;
        let mut rows = store.read_days(start, end).await?;
        for (k, v) in self.pending.lock().unwrap().iter() {
            if k.0.as_str() >= start && k.0.as_str() <= end {
                rows.entry(k.clone()).or_default().add(v);
            }
        }
        Ok(rows)
    }
}
