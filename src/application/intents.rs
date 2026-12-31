use crate::error::AppError;
use serde::{Deserialize, Serialize};

pub const LEASE_MS: i64 = 120_000;
pub fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

#[derive(Serialize)]
pub struct Dispatch {
    pub request_id: String,
    pub owner_id: String,
    pub user_id: String,
    pub model: String,
    pub upstream_model: String,
    pub operation: String,
    pub streaming: bool,
    pub route: String,
}

#[derive(Deserialize, Default)]
pub struct Filter {
    pub state: Option<String>,
    pub user_id: Option<String>,
    pub model: Option<String>,
    pub request_id: Option<String>,
    pub start: Option<i64>,
    pub end: Option<i64>,
    pub page: Option<i64>,
}

#[derive(Serialize)]
pub struct Receipt {
    pub request_id: String,
    pub user_id: String,
    pub model_name: String,
    pub upstream_model: String,
    pub operation: String,
    pub response_mode: String,
    pub route_ref: String,
    pub provider_request_id: String,
    pub state: String,
    pub reason: String,
    pub gmt_create: i64,
    pub gmt_modified: i64,
}

#[async_trait::async_trait]
pub trait IntentStore: Send + Sync {
    async fn register(&self, batch: &[Dispatch]) -> Result<(), AppError>;
    async fn cancel_unsent(&self, id: &str, owner: &str) -> Result<(), AppError>;
    async fn flag(&self, id: &str, owner: &str, reason: &'static str, provider: &str)
        -> Result<(), AppError>;
    async fn maintain(&self, owner: &str, live: &[String], now: i64) -> Result<u64, AppError>;
    async fn receipts(&self, filter: Filter) -> Result<(Vec<Receipt>, i64), AppError>;
    async fn close_unbilled(&self, id: &str, admin: &str, evidence: &str) -> Result<(), AppError>;
}

use std::collections::VecDeque;
use tokio::sync::oneshot;

use super::gateway::GatewayStore;
use crate::state::GatewayState;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(crate) const WAITERS: usize = 8;
pub(crate) const WAIT_BUDGET: Duration = Duration::from_millis(100);

/// One bounded waiting room for both stages. Jobs doing I/O are not waiters.
pub(crate) struct Waiters {
    limit: usize,
    starts: std::sync::Mutex<Vec<Instant>>,
}
pub(crate) struct Waiting<'a>(&'a Waiters, Instant);
impl Waiters {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            starts: Default::default(),
        }
    }
    pub fn enter(&self, reason: &'static str) -> Result<Waiting<'_>, AppError> {
        let mut starts = self.starts.lock().unwrap();
        if starts.len() >= self.limit {
            return Err(busy(reason));
        }
        let now = Instant::now();
        starts.push(now);
        Ok(Waiting(self, now))
    }
    pub fn snapshot(&self) -> (usize, f64) {
        let starts = self.starts.lock().unwrap();
        (
            starts.len(),
            starts
                .iter()
                .min()
                .map(|t| t.elapsed().as_secs_f64())
                .unwrap_or(0.),
        )
    }
}
impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        let mut starts = self.0.starts.lock().unwrap();
        if let Some(idx) = starts.iter().position(|t| *t == self.1) {
            starts.swap_remove(idx);
        }
        drop(starts);
        metrics::histogram!("tokreef_admission_wait_seconds").record(self.1.elapsed().as_secs_f64());
    }
}

pub(crate) fn busy(reason: &'static str) -> AppError {
    metrics::counter!("tokreef_proxy_busy_total","reason"=>reason).increment(1);
    AppError::GatewayBusy
}

// This guard exists only after a confirmed commit and before the network send.
// If the caller disappears in between, the owner can remove its unsent receipt.
pub(crate) struct Unsent {
    store: Option<Arc<dyn GatewayStore>>,
    id: String,
    owner: String,
}
impl Unsent {
    pub(crate) fn dispatch(mut self) {
        self.store = None;
    }
}
impl Drop for Unsent {
    fn drop(&mut self) {
        if let Some(store) = self.store.take() {
            let id = std::mem::take(&mut self.id);
            let owner = std::mem::take(&mut self.owner);
            metrics::counter!("tokreef_registration_abandoned_total").increment(1);
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    if store.cancel_unsent(&id, &owner).await.is_err() {
                        tracing::warn!(%id,"Unsent receipt retained for review");
                    }
                });
            }
        }
    }
}

type Outcome = Result<Unsent, AppError>;
pub(crate) struct Ack {
    result: oneshot::Sender<Outcome>,
    store: Option<Arc<dyn GatewayStore>>,
    id: String,
    owner: String,
}
impl Ack {
    pub(crate) fn send(self, ok: bool) {
        let outcome = if ok {
            Ok(Unsent {
                store: self.store,
                id: self.id,
                owner: self.owner,
            })
        } else {
            Err(AppError::PolicyUnavailable)
        };
        let _ = self.result.send(outcome);
    }
}
struct Pending {
    item: Dispatch,
    deadline: Instant,
    started: oneshot::Sender<()>,
    ack: Ack,
}

#[derive(Default)]
pub struct Registrations(std::sync::Mutex<VecDeque<Pending>>);
impl Registrations {
    fn enqueue(
        &self,
        d: Dispatch,
        store: Option<Arc<dyn GatewayStore>>,
        deadline: Instant,
    ) -> (oneshot::Receiver<()>, oneshot::Receiver<Outcome>) {
        let (started, claim) = oneshot::channel();
        let (result, receive) = oneshot::channel();
        let ack = Ack {
            result,
            store,
            id: d.request_id.clone(),
            owner: d.owner_id.clone(),
        };
        let mut q = self.0.lock().unwrap();
        q.retain(|w| !w.started.is_closed());
        q.push_back(Pending {
            item: d,
            deadline,
            started,
            ack,
        });
        (claim, receive)
    }

    pub(crate) fn take(&self) -> (Vec<Dispatch>, Vec<Ack>) {
        let mut q = self.0.lock().unwrap();
        let mut batch = Vec::new();
        let mut acks = Vec::new();
        while batch.len() < 16 {
            let Some(w) = q.pop_front() else { break };
            // A timeout closes the receiver. Only a successful hand-off
            // transfers responsibility from the waiting caller to the writer.
            if Instant::now() >= w.deadline {
                // Only the receiver counts a rejection. A cancelled waiter may already have timed out.
                let _ = w.ack.result.send(Err(AppError::GatewayBusy));
                continue;
            }
            if w.started.send(()).is_ok() {
                batch.push(w.item);
                acks.push(w.ack);
            }
        }
        (batch, acks)
    }

    pub(crate) async fn submit(&self, state: &GatewayState, d: Dispatch) -> Outcome {
        let runtime = &state.runtime;
        let store = state.stores.gateway.clone();
        let start = Instant::now();
        let deadline = start + state.queue_remaining;
        // Pace every route before entering the bounded SQLite writer queue.
        // The proxy's existing inflight cap bounds callers here. Time spent
        // waiting is charged to the original deadline, even on cancellation.
        let _slot = match runtime.registration_slots.try_acquire() {
            Ok(slot) => slot,
            Err(_) => {
                let acquired =
                    tokio::time::timeout_at(deadline.into(), runtime.registration_slots.acquire()).await;
                metrics::histogram!("tokreef_registration_slot_wait_seconds")
                    .record(start.elapsed().as_secs_f64());
                acquired
                    .map_err(|_| busy("registration_slot_timeout"))?
                    .map_err(|_| AppError::PolicyUnavailable)?
            }
        };
        if Instant::now() >= deadline {
            return Err(busy("registration_slot_timeout"));
        }
        let writer = runtime.settlement_writer.clone();
        let immediate = writer.clone().try_lock_owned().ok();
        let waiting = if immediate.is_none() {
            Some(runtime.queue_slots.enter("registration_full")?)
        } else {
            None
        };
        let (mut claim, receive) = self.enqueue(d, Some(store.clone()), deadline);
        let lock = match immediate {
            Some(lock) => Some(lock),
            None => tokio::select! {
                biased;
                _=&mut claim=>None,
                _=tokio::time::sleep_until(deadline.into())=>{
                    if matches!(claim.try_recv(),Err(oneshot::error::TryRecvError::Empty)){
                        return Err(busy("registration_timeout"));
                    }
                    None
                }
                lock=writer.lock_owned()=>Some(lock),
            },
        };
        if let Some(lock) = lock {
            let (batch, senders) = self.take();
            if !batch.is_empty() {
                // Keep an in-progress write alive if the initiating HTTP request is cancelled.
                tokio::spawn(async move {
                    let _writer = lock;
                    metrics::histogram!("tokreef_registration_batch").record(batch.len() as f64);
                    let start = Instant::now();
                    let ok = store.register(&batch).await.is_ok();
                    metrics::histogram!("tokreef_registration_write_seconds")
                        .record(start.elapsed().as_secs_f64());
                    for tx in senders {
                        tx.send(ok);
                    }
                });
            }
        }
        drop(waiting);
        metrics::histogram!("tokreef_dispatch_queue_seconds").record(start.elapsed().as_secs_f64());
        // The short waiting budget ends at claim. Do not cancel a live transaction.
        match tokio::time::timeout(Duration::from_secs(5), receive).await {
            Ok(Ok(Err(AppError::GatewayBusy))) => Err(busy("registration_timeout")),
            Ok(Ok(result)) => result,
            _ => {
                metrics::counter!("tokreef_dispatch_register_failed_total").increment(1);
                Err(AppError::PolicyUnavailable)
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn test_enqueue(&self, d: Dispatch) -> impl std::future::Future<Output = bool> {
        let (claim, done) = self.enqueue(d, None, Instant::now() + Duration::from_secs(10));
        async move {
            let _ = claim.await;
            matches!(done.await, Ok(Ok(_)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dispatch(id: &str) -> Dispatch {
        Dispatch {
            request_id: id.into(),
            owner_id: "owner".into(),
            user_id: "user".into(),
            model: "model".into(),
            upstream_model: "model".into(),
            operation: "chat".into(),
            streaming: false,
            route: "local".into(),
        }
    }

    #[tokio::test]
    async fn expired_and_cancelled_waiters_cannot_be_taken() {
        let q = Registrations::default();
        let (expired, result) = q.enqueue(dispatch("expired"), None, Instant::now());
        let (cancel, unused) = q.enqueue(dispatch("cancel"), None, Instant::now() + WAIT_BUDGET);
        drop(cancel);
        let (active, done) = q.enqueue(dispatch("active"), None, Instant::now() + WAIT_BUDGET);
        let (batch, mut acks) = q.take();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].request_id, "active");
        assert!(expired.await.is_err());
        assert!(matches!(result.await.unwrap(), Err(AppError::GatewayBusy)));
        assert!(unused.await.is_err());
        active.await.unwrap();
        acks.pop().unwrap().send(true);
        done.await.unwrap().unwrap().dispatch();
        assert!(q.take().0.is_empty());
    }

    #[tokio::test]
    async fn cancellation_after_claim_removes_only_committed_unsent_receipt() {
        use sqlx::sqlite::SqlitePoolOptions;
        let db = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        crate::infrastructure::sqlite::startup::initialize_schema(
            &db,
            &crate::config::AppConfig::default().quota,
        )
        .await
        .unwrap();
        let q = Registrations::default();
        let (claim, reply) = q.enqueue(
            dispatch("late"),
            Some(Arc::new(db.clone())),
            Instant::now() + WAIT_BUDGET,
        );
        let (batch, mut acks) = q.take();
        claim.await.unwrap();
        drop(reply);
        db.register(&batch).await.unwrap();
        acks.pop().unwrap().send(true);
        tokio::time::timeout(Duration::from_secs(2), async {
            while sqlx::query_scalar::<_, i64>("SELECT count(*) FROM settlement_intents")
                .fetch_one(&db)
                .await
                .unwrap()
                != 0
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    #[test]
    fn shared_wait_budget_releases_on_drop() {
        let q = Waiters::new(1);
        let first = q.enter("capacity_full").unwrap();
        assert!(matches!(q.enter("registration_full"), Err(AppError::GatewayBusy)));
        assert_eq!(q.snapshot().0, 1);
        drop(first);
        assert_eq!(q.snapshot(), (0, 0.));
        assert!(q.enter("registration_full").is_ok());
    }

    #[tokio::test]
    async fn busy_response_is_explicit_and_safe_to_distinguish() {
        use axum::response::IntoResponse;
        let response = AppError::GatewayBusy.into_response();
        assert_eq!(response.status(), 503);
        assert_eq!(response.headers()["retry-after"], "1");
        let data = axum::body::to_bytes(response.into_body(), 2048).await.unwrap();
        let json: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(json["error"]["code"], "gateway_busy");
        assert_eq!(json["error"]["forwarded"], false);
    }
}
