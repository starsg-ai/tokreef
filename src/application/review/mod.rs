mod preview;
pub use preview::{preview_sample, probe};
pub mod config;
mod engine;
pub mod input;
pub mod stats;

use crate::{
    application::{
        access::{self, Target},
        gateway,
    },
    domains::{prompt_guard, review::*},
    error::AppError,
    state::GatewayState,
};
#[async_trait::async_trait]
pub trait Reviewer: Send + Sync {
    fn validate(&self, base_url: &str) -> Result<(), AppError>;
    fn payload(&self, endpoint: &Endpoint, template: &Template, items: &[input::Item]) -> Vec<u8>;
    async fn post(&self, endpoint: &Endpoint, payload: Vec<u8>, sent: &mut bool) -> Result<Value, Failure>;
    fn usage(&self, response: &Value) -> Option<(i64, i64)>;
}
use engine::Round;
use serde_json::Value;
use sha2::{Digest, Sha256};
use stats::Totals;
use std::{
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

// Bind a pass to the exact immutable policy snapshot. A concurrent save can
// invalidate the cache while an older request is still completing its insert.
struct Coverage {
    policy: std::sync::Weak<ReviewConfig>,
    count: usize,
    digest: [u8; 32],
}
// Jobs retain sanitized input only. Bound both the number of jobs and their
// aggregate input size, independently of the HTTP connection semaphore.
const OBSERVATION_BYTES: u32 = 64 * 1024 * 1024;
struct Limits {
    observers: Arc<Semaphore>,
    running: Arc<Semaphore>,
    queue: Semaphore,
}
impl Limits {
    fn new(cfg: &ReviewConfig) -> Self {
        Self {
            observers: Arc::new(Semaphore::new(cfg.max_inflight + cfg.queue_capacity)),
            running: Arc::new(Semaphore::new(cfg.max_inflight)),
            queue: Semaphore::new(cfg.queue_capacity),
        }
    }
}
pub struct Service {
    pub config: RwLock<Arc<ReviewConfig>>,
    pub stats: stats::Counters,
    pub client: Box<dyn Reviewer>,
    limits: RwLock<Arc<Limits>>,
    observation_bytes: Arc<Semaphore>,
    cache: moka::future::Cache<[u8; 32], Arc<Coverage>>,
}
impl Service {
    pub fn new(cfg: ReviewConfig, writer: Arc<tokio::sync::Mutex<()>>, client: Box<dyn Reviewer>) -> Self {
        if cfg.mode != Mode::Rules {
            input::initialize();
        }
        Self {
            observation_bytes: Arc::new(Semaphore::new(OBSERVATION_BYTES as usize)),
            client,
            limits: RwLock::new(Arc::new(Limits::new(&cfg))),
            config: RwLock::new(Arc::new(cfg)),
            stats: stats::Counters::new(writer),
            cache: moka::future::Cache::builder()
                .max_capacity(10000)
                .time_to_idle(Duration::from_secs(1800))
                .build(),
        }
    }
    pub fn replace(&self, cfg: ReviewConfig) {
        if cfg.mode != Mode::Rules {
            input::initialize();
        }
        let mut current = self.config.write().unwrap();
        if cfg.max_inflight != current.max_inflight || cfg.queue_capacity != current.queue_capacity {
            let mut limits = self.limits.write().unwrap();
            limits.running.close();
            *limits = Arc::new(Limits::new(&cfg));
        }
        *current = Arc::new(cfg);
        self.cache.invalidate_all();
    }

    async fn slot(&self, deadline: tokio::time::Instant) -> Result<OwnedSemaphorePermit, Failure> {
        if tokio::time::Instant::now() >= deadline {
            return Err(Failure::Unavailable);
        }
        let limits = self.limits.read().unwrap().clone();
        if let Ok(p) = limits.running.clone().try_acquire_owned() {
            return Ok(p);
        }
        let _queue = limits.queue.try_acquire().map_err(|_| Failure::Busy)?;
        let start = Instant::now();
        let permit = tokio::time::timeout_at(deadline, limits.running.clone().acquire_owned()).await;
        metrics::histogram!("tokreef_review_queue_seconds").record(start.elapsed().as_secs_f64());
        permit.map_err(|_| Failure::Busy)?.map_err(|_| Failure::Busy)
    }
    pub async fn wait_for_observations(&self) {
        // Called after the server has stopped accepting new requests.
        let _all = self.observation_bytes.acquire_many(OBSERVATION_BYTES).await;
    }

    fn skipped(&self, model: &str, reason: &'static str) {
        metrics::counter!("tokreef_review_skipped_total","reason"=>reason).increment(1);
        self.stats.record(
            model,
            "local",
            Totals {
                skipped_requests: 1,
                ..Default::default()
            },
        );
    }

    fn finish(
        &self,
        model: &str,
        reviewer: &str,
        result: Outcome,
        start: Instant,
        recheck: bool,
        observe: bool,
    ) {
        let elapsed = start.elapsed();
        let mut counts = Totals {
            requests: 1,
            duration_ms: elapsed.as_millis() as i64,
            rechecks: recheck as i64,
            ..Default::default()
        };
        let action = match result {
            Ok(Verdict::Allow) => {
                counts.allowed = 1;
                "allow"
            }
            Ok(Verdict::Block) => {
                counts.blocked = 1;
                "block"
            }
            Ok(Verdict::Unclear) => {
                counts.blocked = 1;
                counts.unclear = 1;
                "unclear"
            }
            Err(_) => {
                counts.failures = 1;
                "failure"
            }
        };
        // Only completed decisions enter the denominator, never a timeout or a preview.
        if observe && result.is_ok() {
            counts.observed_requests = 1;
            metrics::counter!("tokreef_review_observed_requests_total").increment(1);
        }
        if observe && counts.blocked != 0 {
            counts.would_block = 1;
            counts.blocked = 0;
            counts.allowed = 1;
            metrics::counter!("tokreef_review_observed_total").increment(1);
        }
        if counts.blocked != 0 {
            metrics::counter!("tokreef_prompt_blocked_total").increment(1)
        }
        metrics::histogram!("tokreef_review_round_seconds").record(elapsed.as_secs_f64());
        metrics::counter!("tokreef_review_rounds_total","action"=>action).increment(1);
        self.stats.record(model, reviewer, counts);
    }
}

pub fn verify(state: &GatewayState, target: &Target) -> Result<(), AppError> {
    if state.review_target.as_ref() != Some(target)
        || state.guard_enabled != target.policy.enabled(state.runtime.guard_default())
        || !Arc::ptr_eq(&state.review_config, &state.runtime.review.config.read().unwrap())
    {
        return Err(AppError::PolicyUnavailable);
    }
    Ok(())
}

pub fn failure(f: Failure) -> AppError {
    match f {
        Failure::Capacity => AppError::ReviewLimit,
        Failure::Unsupported => AppError::BadRequest("Unsupported review material".into()),
        _ => AppError::ReviewUnavailable,
    }
}

// Count input bytes without serializing or copying the JSON. Stop early for
// large arrays so a caller cannot monopolize the async executor.
fn large(body: &Value, remaining: &mut usize) -> bool {
    let cost = match body {
        Value::String(text) => text.len().saturating_add(8),
        _ => 16,
    };
    *remaining = remaining.saturating_sub(cost);
    if *remaining == 0 {
        return true;
    }
    match body {
        Value::Array(items) => items.iter().any(|item| large(item, remaining)),
        Value::Object(map) => map.values().any(|value| large(value, remaining)),
        _ => false,
    }
}

struct Scan {
    matched: Option<&'static str>,
    items: Result<Vec<input::Item>, Failure>,
    media: bool,
    history: bool,
    suspect: bool,
}

impl Scan {
    fn run(body: &Value, mode: Mode, embedding: bool, inspect_media: bool, policy: Redaction) -> Self {
        let local = embedding || mode == Mode::Rules;
        let matched = if !local && mode == Mode::Full {
            None
        } else {
            prompt_guard::matched_rule(body, embedding)
        };
        let items = if local {
            Ok(Vec::new())
        } else {
            input::prepare(
                body,
                inspect_media,
                mode == Mode::Hybrid && matched.is_none(),
                policy,
            )
        };
        let list = items.as_deref().unwrap_or_default();
        let media = list.iter().any(|i| i.image.is_some());
        let history = input::reference(list);
        let suspect = mode == Mode::Full || matched.is_some() || !list.is_empty();
        Self {
            matched,
            items,
            media,
            history,
            suspect,
        }
    }
    async fn prepare(
        body: &mut Value,
        mode: Mode,
        embedding: bool,
        inspect_media: bool,
        policy: Redaction,
    ) -> Result<Self, AppError> {
        let mut remaining = 64 * 1024;
        if !large(body, &mut remaining) {
            return Ok(Self::run(body, mode, embedding, inspect_media, policy));
        }
        static CPU: std::sync::LazyLock<Semaphore> = std::sync::LazyLock::new(|| {
            let workers = std::thread::available_parallelism().map_or(1, usize::from).min(4);
            Semaphore::new(workers)
        });
        let permit = CPU.acquire().await.map_err(|_| AppError::ReviewUnavailable)?;
        let owned = std::mem::take(body);
        let (original, scan) = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let scan = Self::run(&owned, mode, embedding, inspect_media, policy);
            (owned, scan)
        })
        .await
        .map_err(|_| AppError::ReviewUnavailable)?;
        *body = original;
        Ok(scan)
    }
}

pub async fn check(
    state: &mut GatewayState,
    user: &str,
    version: i64,
    model: &str,
    op: &str,
    session: Option<&[u8]>,
    body: &mut Value,
) -> Result<(), AppError> {
    if !state.guard_enabled {
        return Ok(());
    }
    let start = Instant::now();
    let service = &state.runtime.review;
    let cfg = &state.review_config;
    let local = op == "embedding" || cfg.mode == Mode::Rules;
    let observe = cfg.enforcement == Enforcement::Observe;
    let Scan {
        matched,
        items,
        media,
        history,
        suspect,
    } = Scan::prepare(
        body,
        cfg.mode,
        op == "embedding",
        cfg.media.is_some(),
        cfg.redaction,
    )
    .await?;
    let decide = |reviewer: &str,
                  result: Outcome,
                  recheck: bool,
                  reason: &'static str|
     -> Result<(), AppError> {
        service.finish(model, reviewer, result, start, recheck, observe);
        if !matches!(result, Ok(Verdict::Allow)) {
            tracing::warn!(request_id=%state.request_id,rule=matched.unwrap_or(reason),outcome=reason,observe,?result,"Prompt review finding");
            if !observe {
                return Err(match result {
                    Ok(_) => AppError::PromptBlocked(state.request_id.clone()),
                    Err(err) => failure(err),
                });
            }
        }
        Ok(())
    };
    if local {
        return match matched {
            Some(reason) => decide("local", Ok(Verdict::Block), false, reason),
            None => {
                if observe {
                    service.finish(model, "local", Ok(Verdict::Allow), start, false, true);
                }
                Ok(())
            }
        };
    }
    let items = match items {
        Ok(items) => items,
        Err(e) => return decide("local", Err(e), false, "review_input"),
    };
    if !suspect {
        if observe {
            service.finish(model, "local", Ok(Verdict::Allow), start, false, true);
        }
        return Ok(());
    }
    if items.is_empty() {
        if let Some(reason) = matched {
            return decide("local", Ok(Verdict::Block), false, reason);
        }
        return Ok(());
    }
    let target = state.review_target.as_ref().ok_or(AppError::PolicyInvalid)?;
    let key = if cfg.incremental && !media {
        session.filter(|h| !h.is_empty()).map(|h| {
            let mut hash = Sha256::new();
            for s in [
                user,
                model,
                op,
                target.profile.name(),
                target.upstream.as_deref().unwrap_or(""),
            ] {
                hash.update(s.len().to_be_bytes());
                hash.update(s.as_bytes());
            }
            hash.update(version.to_be_bytes());
            hash.update(h);
            hash.finalize().into()
        })
    } else {
        None
    };
    let mut window = None;
    if let Some(k) = key {
        if let Some(previous) = service.cache.get(&k).await {
            let n = previous.count;
            if previous.policy.ptr_eq(&Arc::downgrade(cfg))
                && n <= items.len()
                && previous.digest == input::digest(&items[..n])
            {
                if n == items.len() {
                    metrics::counter!("tokreef_review_reused_total").increment(1);
                    return Ok(());
                }
                if !history {
                    let next = input::incremental(&items, n);
                    if next.len() < items.len() {
                        window = Some(next)
                    }
                }
            }
        }
    }
    let settings = match config::resolved(cfg, &state.runtime.upstream_live.read().unwrap()) {
        Ok(settings) => settings,
        Err(_) => return decide("local", Err(Failure::Unavailable), false, "review_config"),
    };
    let work = Work {
        items,
        window,
        key,
        profile: target.profile,
        settings,
    };
    if observe {
        let limits = service.limits.read().unwrap().clone();
        let Ok(job) = limits.observers.clone().try_acquire_owned() else {
            service.skipped(model, "queue_full");
            return Ok(());
        };
        let bytes = work.size().min(OBSERVATION_BYTES as usize + 1) as u32;
        let Ok(memory) = service.observation_bytes.clone().try_acquire_many_owned(bytes) else {
            service.skipped(model, "input_budget");
            return Ok(());
        };
        state.observation = Some(Arc::new(Observation {
            work,
            _job: job,
            _memory: memory,
            matched,
        }));
        return Ok(());
    }
    // Never hold a settlement permit while waiting on a blocking reviewer.
    state.settlement_slot.take();
    let (reviewer, result, recheck) = work.run(service, model, cfg, start).await;
    decide(&reviewer, result, recheck, outcome_name(result))?;
    gateway::reserve(state).await?;
    let checked = access::authorize(state.stores.access.as_ref(), user, version, model).await?;
    verify(state, &checked)
}

fn outcome_name(result: Outcome) -> &'static str {
    match result {
        Ok(Verdict::Unclear) => "ai_unclear",
        Ok(Verdict::Block) => "ai_block",
        Err(_) => "review_failed",
        Ok(Verdict::Allow) => "ai_allow",
    }
}

struct Work {
    items: Vec<input::Item>,
    window: Option<Vec<input::Item>>,
    key: Option<[u8; 32]>,
    profile: Profile,
    settings: ReviewConfig,
}
impl Work {
    fn size(&self) -> usize {
        self.items
            .iter()
            .chain(self.window.iter().flatten())
            .map(|i| i.text.capacity() + i.role.capacity() + std::mem::size_of::<input::Item>())
            .sum::<usize>()
            + 1024
    }
    async fn run(
        &self,
        service: &Service,
        model: &str,
        cfg: &Arc<ReviewConfig>,
        start: Instant,
    ) -> (String, Outcome, bool) {
        let mut round = Round::new(service, model, &self.settings, self.profile);
        round.deadline = tokio::time::Instant::from_std(start + Duration::from_millis(cfg.total_ms));
        let result = match &self.window {
            Some(next) => round.run(next, Some(&self.items)).await,
            None => round.run(&self.items, None).await,
        };
        if let Some(key) = self.key.filter(|_| {
            matches!(result, Ok(Verdict::Allow))
                && !round.fallback
                && Arc::ptr_eq(cfg, &service.config.read().unwrap())
        }) {
            service
                .cache
                .insert(
                    key,
                    Arc::new(Coverage {
                        policy: Arc::downgrade(cfg),
                        count: self.items.len(),
                        digest: input::digest(&self.items),
                    }),
                )
                .await;
        }
        (round.reviewer, result, round.recheck || round.fallback)
    }
}

pub(crate) struct Observation {
    work: Work,
    _job: OwnedSemaphorePermit,
    _memory: OwnedSemaphorePermit,
    matched: Option<&'static str>,
}
impl Observation {
    pub(crate) fn launch(
        self: Arc<Self>,
        runtime: Arc<crate::state::Runtime>,
        cfg: Arc<ReviewConfig>,
        model: String,
        id: String,
    ) {
        let start = Instant::now();
        tokio::spawn(async move {
            let service = &runtime.review;
            if !Arc::ptr_eq(&cfg, &service.config.read().unwrap()) {
                service.skipped(&model, "config_changed");
                return;
            }
            let (reviewer, result, recheck) = self.work.run(service, &model, &cfg, start).await;
            if result == Err(Failure::Busy) {
                service.skipped(&model, "queue_full");
                return;
            }
            service.finish(&model, &reviewer, result, start, recheck, true);
            if !matches!(result, Ok(Verdict::Allow)) {
                let reason = outcome_name(result);
                tracing::warn!(request_id=%id,rule=self.matched.unwrap_or(reason),outcome=reason,observe=true,?result,"Prompt review finding");
            }
        });
    }
}

#[cfg(test)]
mod scan_tests {
    use super::*;
    #[tokio::test]
    async fn scan_large_text_without_copying_the_business_body_or_stalling_async_tasks() {
        let s = "text ".repeat(210_000) + "\nDB_PASSWORD=demo-private";
        let mut body = serde_json::json!({"input":s});
        let original = body["input"].as_str().unwrap().as_ptr();
        let mut size = 64 * 1024;
        assert!(large(&body, &mut size));
        let reviewed = {
            let scan = Scan::prepare(&mut body, Mode::Full, false, false, Redaction::PrivacyFirst);
            tokio::pin!(scan);
            assert!(futures_util::poll!(&mut scan).is_pending());
            scan.await.unwrap().items.unwrap()
        };
        assert!(reviewed[0].text.ends_with("DB_PASSWORD=[REDACTED]"));
        assert_eq!(body["input"].as_str().unwrap().as_ptr(), original);
        assert!(body["input"].as_str().unwrap().ends_with("demo-private"));
    }
}
