use super::{
    input::{self, Item},
    stats::Totals,
    Service,
};
use crate::domains::review::*;
use futures_util::{stream::FuturesUnordered, StreamExt};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use tokio::time::{timeout_at, Instant as Deadline};

// Account for issued calls even when a sibling blocks or the caller disconnects.
struct Meter<'a> {
    service: &'a Service,
    model: &'a str,
    reviewer: &'a str,
    started: Instant,
    sent: bool,
    delta: Totals,
}
impl Drop for Meter<'_> {
    fn drop(&mut self) {
        if self.sent {
            self.delta.calls = 1;
            if self.delta.unknown_cost_calls != 0 {
                metrics::counter!("tokreef_review_unknown_cost_total").increment(1);
            }
            metrics::counter!("tokreef_review_http_total").increment(1);
            metrics::histogram!("tokreef_review_http_seconds").record(self.started.elapsed().as_secs_f64());
            metrics::counter!("tokreef_review_input_tokens_total").increment(self.delta.input_tokens as u64);
            metrics::counter!("tokreef_review_output_tokens_total").increment(self.delta.output_tokens as u64);
            metrics::counter!("tokreef_review_cost_usd_microcents_total")
                .increment(self.delta.cost_usd_microcents as u64);
            self.service
                .stats
                .record(self.model, self.reviewer, std::mem::take(&mut self.delta));
        }
    }
}

pub(super) struct Round<'a> {
    pub service: &'a Service,
    pub model: &'a str,
    pub config: &'a ReviewConfig,
    pub profile: Profile,
    pub remaining: usize,
    pub deadline: Deadline,
    pub reviewer: String,
    pub recheck: bool,
    pub fallback: bool,
}
impl<'a> Round<'a> {
    pub fn new(service: &'a Service, model: &'a str, config: &'a ReviewConfig, profile: Profile) -> Self {
        Self {
            service,
            model,
            config,
            profile,
            remaining: config.max_calls,
            deadline: Deadline::now() + Duration::from_millis(config.total_ms),
            reviewer: "local".into(),
            recheck: false,
            fallback: false,
        }
    }

    async fn call(
        service: &Service,
        model: &str,
        reviewer: &str,
        e: &Endpoint,
        raw: Vec<u8>,
        deadline: Deadline,
    ) -> Outcome {
        let _slot = service.slot(deadline).await?;
        let limit = deadline.min(Deadline::now() + Duration::from_millis(e.timeout_ms));
        let mut meter = Meter {
            service,
            model,
            reviewer,
            started: Instant::now(),
            sent: false,
            delta: Totals {
                unknown_cost_calls: 1,
                ..Default::default()
            },
        };
        let v = timeout_at(limit, service.client.post(e, raw, &mut meter.sent))
            .await
            .map_err(|_| Failure::Unavailable)??;
        if let Some((i, o)) = service.client.usage(&v) {
            meter.delta.input_tokens = i;
            meter.delta.output_tokens = o;
            // One cent / million tokens is one microcent per token.
            if let (Some(a), Some(b)) = (e.input_cents_per_million, e.output_cents_per_million) {
                if let Some(cost) = i.checked_mul(a).and_then(|x| x.checked_add(o.checked_mul(b)?)) {
                    meter.delta.cost_usd_microcents = cost;
                    meter.delta.unknown_cost_calls = 0;
                }
            }
        }
        classify(e, &v)
    }

    async fn batches(&mut self, e: &Endpoint, items: Vec<Item>) -> Outcome {
        let template = self.config.template(e, self.profile);
        let mut queue = VecDeque::from([items]);
        let mut uncertain = false;
        while !queue.is_empty() {
            if Deadline::now() >= self.deadline {
                return Err(Failure::Unavailable);
            }
            let mut wave = FuturesUnordered::new();
            let mut failure = None;
            while wave.len() < self.config.concurrency {
                let Some(batch) = queue.pop_front() else { break };
                if self.remaining == 0 {
                    failure = Some(Failure::Capacity);
                    break;
                }
                if batch.iter().map(|i| i.text.len()).sum::<usize>() > e.max_bytes {
                    let (l, r) = match input::split(batch, true) {
                        Ok(pair) => pair,
                        Err(err) => {
                            failure = Some(err);
                            break;
                        }
                    };
                    queue.push_front(r);
                    queue.push_front(l);
                    continue;
                }
                let raw = self.service.client.payload(e, &template, &batch);
                if raw.len() > e.max_bytes {
                    let (l, r) = match input::split(batch, true) {
                        Ok(pair) => pair,
                        Err(err) => {
                            failure = Some(err);
                            break;
                        }
                    };
                    queue.push_front(r);
                    queue.push_front(l);
                    continue;
                }
                self.remaining -= 1;
                let call = Self::call(self.service, self.model, &self.reviewer, e, raw, self.deadline);
                wave.push(async move { (batch, call.await) });
            }
            while let Some((batch, verdict)) = wave.next().await {
                match verdict {
                    Ok(Verdict::Block) => return Ok(Verdict::Block),
                    Ok(Verdict::Unclear) => uncertain = true,
                    Ok(Verdict::Allow) => {}
                    Err(Failure::Capacity) => match input::split(batch, false) {
                        Ok((l, r)) => {
                            queue.push_front(r);
                            queue.push_front(l)
                        }
                        Err(err) => failure = Some(err),
                    },
                    Err(err) => {
                        if !matches!(failure, Some(Failure::Capacity | Failure::Busy)) {
                            failure = Some(err)
                        }
                    }
                }
            }
            if let Some(err) = failure {
                return Err(err);
            }
        }
        Ok(if uncertain {
            Verdict::Unclear
        } else {
            Verdict::Allow
        })
    }

    pub(super) async fn provider(&mut self, e: &Endpoint, items: &[Item], full: Option<&[Item]>) -> Outcome {
        self.reviewer = format!("{}:{}", e.protocol.name(), e.model);
        let deadline = self.deadline;
        if Deadline::now() >= deadline {
            return Err(Failure::Unavailable);
        }
        timeout_at(deadline, async {
            let v = self.batches(e, items.to_vec()).await?;
            if let (Verdict::Unclear, Some(all)) = (v, full) {
                metrics::counter!("tokreef_review_full_recheck_total").increment(1);
                self.recheck = true;
                self.batches(e, all.to_vec()).await
            } else {
                Ok(v)
            }
        })
        .await
        .unwrap_or(Err(Failure::Unavailable))
    }

    pub async fn run(&mut self, items: &[Item], full: Option<&[Item]>) -> Outcome {
        let cfg = self.config;
        if items.iter().any(|m| m.image.is_some()) {
            return self
                .provider(cfg.media.as_ref().ok_or(Failure::Unsupported)?, items, None)
                .await;
        }
        let v = self.provider(&cfg.primary, items, full).await;
        if matches!(v, Err(Failure::Unavailable | Failure::Invalid)) {
            if let Some(e) = &cfg.fallback {
                self.fallback = true;
                tracing::warn!(
                    reviewer = cfg.primary.protocol.name(),
                    "Text reviewer unavailable, trying configured fallback"
                );
                metrics::counter!("tokreef_review_fallback_total").increment(1);
                if self.recheck {
                    return self.provider(e, full.unwrap_or(items), None).await;
                }
                return self.provider(e, items, full).await;
            }
        }
        v
    }
}

#[cfg(test)]
mod deadline_tests {
    use super::*;
    use crate::application::review::Reviewer;
    use crate::error::AppError;
    use serde_json::{json, Value};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    struct Simulated {
        delay: Duration,
        calls: AtomicUsize,
        peak: AtomicUsize,
        active: AtomicUsize,
    }
    #[async_trait::async_trait]
    impl Reviewer for Arc<Simulated> {
        fn validate(&self, _: &str) -> Result<(), AppError> {
            Ok(())
        }
        fn payload(&self, _: &Endpoint, _: &Template, items: &[Item]) -> Vec<u8> {
            serde_json::to_vec(items).unwrap()
        }
        async fn post(&self, _: &Endpoint, _: Vec<u8>, sent: &mut bool) -> Result<Value, Failure> {
            *sent = true;
            self.calls.fetch_add(1, Ordering::Relaxed);
            let n = self.active.fetch_add(1, Ordering::Relaxed) + 1;
            self.peak.fetch_max(n, Ordering::Relaxed);
            tokio::time::sleep(self.delay).await;
            self.active.fetch_sub(1, Ordering::Relaxed);
            Ok(json!({"choices":[{"message":{"content":"{\"decision\":\"allow\"}"}}]}))
        }
        fn usage(&self, _: &Value) -> Option<(i64, i64)> {
            None
        }
    }
    fn service(cfg: &ReviewConfig, ms: u64) -> (Service, Arc<Simulated>) {
        let fake = Arc::new(Simulated {
            delay: Duration::from_millis(ms),
            calls: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
        });
        (
            Service::new(cfg.clone(), Default::default(), Box::new(fake.clone())),
            fake,
        )
    }

    #[tokio::test(start_paused = true)]
    async fn concurrent_bursts_wait_for_slots_inside_total_budget() {
        let cfg = ReviewConfig::default();
        for n in [20, 32, 64] {
            let (svc, fake) = service(&cfg, 500);
            let results = futures_util::future::join_all((0..n).map(|_| async {
                let mut round = Round::new(&svc, "local", &cfg, Profile::General);
                round.run(&[Item::text("user", "hello")], None).await
            }))
            .await;
            assert!(results.iter().all(|r| *r == Ok(Verdict::Allow)));
            assert_eq!(fake.peak.load(Ordering::Relaxed), n.min(32));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn each_batch_has_its_own_timeout_within_one_deadline() {
        for kib in [150, 600, 1024] {
            let mut cfg = ReviewConfig::default();
            cfg.primary.timeout_ms = 400;
            cfg.concurrency = 1;
            let (svc, fake) = service(&cfg, 300);
            let data = [Item::text("user", &"a".repeat(kib * 1024))];
            let mut round = Round::new(&svc, "local", &cfg, Profile::General);
            assert_eq!(round.run(&data, None).await, Ok(Verdict::Allow));
            assert!(fake.calls.load(Ordering::Relaxed) >= 2);
            cfg.total_ms = 450;
            let mut round = Round::new(&svc, "local", &cfg, Profile::General);
            assert_eq!(round.run(&data, None).await, Err(Failure::Unavailable));
        }
    }
}
