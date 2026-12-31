//! Keep scalar exposition in the existing exporter. Never pass it raw durations.
use super::window::{Summary, QUANTILES};
use metrics::{Counter, Gauge, Histogram, Key, KeyName, Label, Metadata, Recorder, SharedString, Unit};
use metrics_exporter_prometheus::{formatting, PrometheusBuilder, PrometheusRecorder};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, RwLock};

const MODELS: usize = 256;
const OTHER: &str = "__other__";
const FIXED_DURATIONS: usize = 63;
const MODEL_COUNTERS: usize = 4096;
const FIXED_SCALARS: usize = 256;
const MAX_BODY: usize = 4 * 1024 * 1024;

// The limits apply to distinct label combinations. Never cache rejected keys.
struct Series<T>(RwLock<HashMap<Key, T>>);

impl<T: Clone> Series<T> {
    fn new() -> Self {
        Self(RwLock::new(HashMap::new()))
    }

    fn get(&self, key: &Key, limit: usize, create: impl FnOnce() -> T) -> Option<T> {
        if let Some(v) = self.0.read().unwrap_or_else(|e| e.into_inner()).get(key) {
            return Some(v.clone());
        }
        let mut map = self.0.write().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = map.get(key) {
            return Some(v.clone());
        }
        if map.len() >= limit {
            return None;
        }
        let value = create();
        map.insert(key.clone(), value.clone());
        Some(value)
    }
}

const MODEL_SECONDS: &str = "tokreef_proxy_request_duration_seconds";
const FAMILIES: [(&str, Option<&str>); 5] = [
    ("tokreef_proxy_requests_total", Some("status_code")),
    ("tokreef_proxy_input_tokens_total", None),
    ("tokreef_proxy_output_tokens_total", None),
    ("tokreef_proxy_cost_cents_total", None),
    ("tokreef_upstream_errors_total", Some("error_type")),
];

pub(super) struct Registry {
    exporter: PrometheusRecorder,
    models: RwLock<HashSet<String>>,
    durations: Series<Arc<Summary>>,
    per_model: Series<Arc<Summary>>,
    fixed: Series<Counter>,
    dynamic: Series<Counter>,
    gauges: Series<Gauge>,
    overflow: HashMap<&'static str, Counter>,
    merged: AtomicU64,
    dropped: AtomicU64,
}

pub(super) struct Adapter(pub(super) Arc<Registry>);

impl Registry {
    pub(super) fn new() -> Self {
        let exporter = PrometheusBuilder::new().build_recorder();
        let metadata = Metadata::new("gateway", metrics::Level::INFO, None);
        let overflow = FAMILIES
            .into_iter()
            .map(|(name, second)| {
                let mut labels = vec![Label::new("model", OTHER)];
                if let Some(extra) = second {
                    labels.push(Label::new(extra, OTHER));
                }
                (
                    name,
                    exporter.register_counter(&Key::from_parts(name, labels), &metadata),
                )
            })
            .collect();
        Self {
            exporter,
            overflow,
            models: RwLock::default(),
            durations: Series::new(),
            per_model: Series::new(),
            fixed: Series::new(),
            dynamic: Series::new(),
            gauges: Series::new(),
            merged: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
        }
    }

    fn keep_model(&self, model: &str) -> bool {
        if model.is_empty() || model.len() > 128 || model == OTHER {
            return false;
        }
        {
            let models = self.models.read().unwrap_or_else(|e| e.into_inner());
            if models.contains(model) {
                return true;
            }
            if models.len() == MODELS {
                return false;
            }
        }
        let mut models = self.models.write().unwrap_or_else(|e| e.into_inner());
        models.contains(model) || (models.len() < MODELS && models.insert(model.to_owned()))
    }

    // Validate the label shape before retaining a key. Only model names are open-ended.
    fn normalize<'a>(&self, key: &'a Key) -> Option<(Cow<'a, Key>, bool)> {
        let name = key.name();
        if !name.starts_with("tokreef_")
            || name.len() > 96
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return None;
        }
        let labels = key.labels().as_slice();
        let model = match labels {
            [] => return Some((Cow::Borrowed(key), false)),
            [l] if matches!(l.key(), "outcome" | "action" | "reason") && l.value().len() <= 64 => {
                return Some((Cow::Borrowed(key), false))
            }
            [l] if l.key() == "model" => l.value(),
            [l, e]
                if l.key() == "model"
                    && matches!(e.key(), "status_code" | "error_type")
                    && e.value().len() <= 64 =>
            {
                l.value()
            }
            _ => return None,
        };
        let replacement = if !self.keep_model(model) {
            self.merged.fetch_add(1, Relaxed);
            Label::new("model", OTHER)
        } else if model.contains('\\') {
            // This exporter expects backslashes to be pre-escaped in label values.
            Label::new("model", model.replace('\\', "\\\\"))
        } else {
            return Some((Cow::Borrowed(key), true));
        };
        let mut normalized = labels.to_vec();
        normalized[0] = replacement;
        Some((Cow::Owned(Key::from_parts(name.to_owned(), normalized)), true))
    }

    pub(super) fn render(&self) -> Option<String> {
        let mut output = self.exporter.handle().render();
        for (name, value) in [
            ("tokreef_metrics_merged_total", self.merged.load(Relaxed)),
            ("tokreef_metrics_dropped_total", self.dropped.load(Relaxed)),
        ] {
            formatting::write_type_line(&mut output, name, "counter");
            formatting::write_metric_line::<&str, _>(&mut output, name, None, &[], None, value);
        }
        let mut entries = Vec::new();
        for table in [&self.durations, &self.per_model] {
            let map = table.0.read().unwrap_or_else(|e| e.into_inner());
            entries.extend(map.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut last = String::new();
        for (key, series) in entries {
            let (name, labels) = formatting::key_to_parts(&key, None);
            if name != last {
                formatting::write_type_line(&mut output, &name, "summary");
                last.clone_from(&name);
            }
            let snap = series.snapshot();
            for (q, value) in QUANTILES.into_iter().zip(snap.values()) {
                formatting::write_metric_line(
                    &mut output,
                    &name,
                    None,
                    &labels,
                    Some(("quantile", q)),
                    value,
                );
            }
            formatting::write_metric_line::<&str, _>(
                &mut output,
                &name,
                Some("sum"),
                &labels,
                None,
                snap.sum,
            );
            formatting::write_metric_line::<&str, _>(
                &mut output,
                &name,
                Some("count"),
                &labels,
                None,
                snap.count,
            );
            if output.len() > MAX_BODY {
                return None;
            }
        }
        (output.len() <= MAX_BODY).then_some(output)
    }
}

impl Recorder for Adapter {
    // This gateway emits no dynamic HELP strings.
    fn describe_counter(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
    fn describe_gauge(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}
    fn describe_histogram(&self, _: KeyName, _: Option<Unit>, _: SharedString) {}

    fn register_counter(&self, key: &Key, m: &Metadata<'_>) -> Counter {
        let r = &self.0;
        if let Some((k, model)) = r.normalize(key) {
            let (table, limit) = if model {
                (&r.dynamic, MODEL_COUNTERS)
            } else {
                (&r.fixed, FIXED_SCALARS)
            };
            if let Some(c) = table.get(&k, limit, || r.exporter.register_counter(&k, m)) {
                return c;
            }
            if model {
                if let Some(fallback) = r.overflow.get(k.name()) {
                    // A registration exceeding both budgets counts as one merge.
                    if k.labels().next().is_some_and(|l| l.value() != OTHER) {
                        r.merged.fetch_add(1, Relaxed);
                    }
                    return fallback.clone();
                }
            }
        }
        r.dropped.fetch_add(1, Relaxed);
        Counter::noop()
    }

    fn register_gauge(&self, key: &Key, m: &Metadata<'_>) -> Gauge {
        if key.labels().len() == 0 && self.0.normalize(key).is_some() {
            if let Some(g) = self
                .0
                .gauges
                .get(key, FIXED_SCALARS, || self.0.exporter.register_gauge(key, m))
            {
                return g;
            }
        }
        self.0.dropped.fetch_add(1, Relaxed);
        Gauge::noop()
    }

    fn register_histogram(&self, key: &Key, _: &Metadata<'_>) -> Histogram {
        let r = &self.0;
        if let Some((k, model)) = r.normalize(key) {
            let (table, limit) = if model {
                (&r.per_model, MODELS + 1)
            } else {
                (&r.durations, FIXED_DURATIONS)
            };
            if !model || (k.name() == MODEL_SECONDS && k.labels().len() == 1) {
                if let Some(s) = table.get(&k, limit, || Arc::new(Summary::new())) {
                    return Histogram::from_arc(s);
                }
            }
        }
        r.dropped.fetch_add(1, Relaxed);
        Histogram::noop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metrics::{counter, gauge, histogram, with_local_recorder};
    use std::thread;

    #[test]
    fn repeated_scrapes_preserve_summary_and_scalar_contracts() {
        let r = Arc::new(Registry::new());
        let recorder = Adapter(r.clone());
        with_local_recorder(&recorder, || {
            counter!("tokreef_calls_total").increment(2);
            gauge!("tokreef_pending").set(3.);
            histogram!("tokreef_review_round_seconds").record(0.25);
            histogram!("tokreef_review_round_seconds").record(0.25);
            histogram!("tokreef_proxy_headers_seconds","outcome"=>"success").record(1.);
        });
        for _ in 0..2 {
            let text = r.render().unwrap();
            assert!(text.contains("# TYPE tokreef_review_round_seconds summary\n"));
            assert!(text.contains("tokreef_review_round_seconds_count 2\n"));
            assert!(text.contains("tokreef_review_round_seconds_sum 0.5\n"));
            for quantile in QUANTILES {
                assert!(text.contains(&format!(
                    "tokreef_review_round_seconds{{quantile=\"{quantile}\"}} 0.25\n"
                )));
            }
            assert!(text.contains("tokreef_proxy_headers_seconds{outcome=\"success\",quantile=\"0.99\"} 1\n"));
            assert!(text.contains("tokreef_calls_total 2\n"));
            assert!(text.contains("tokreef_pending 3\n"));
            assert!(!text.contains("_bucket{"));
        }
    }

    #[test]
    fn overflow_is_bounded_and_does_not_lose_counter_totals() {
        let r = Arc::new(Registry::new());
        let recorder = Adapter(r.clone());
        with_local_recorder(&recorder, || {
            for i in 0..10000 {
                let model = format!("{:03}{}", i % 256, "\"".repeat(125));
                counter!("tokreef_proxy_requests_total","model"=>model.clone(),"status_code"=>(200+i/256).to_string()).increment(1);
                histogram!("tokreef_proxy_request_duration_seconds","model"=>model).record(0.25);
            }
            for i in 0..2000 {
                histogram!("tokreef_proxy_request_duration_seconds","model"=>format!("extra-{i}")).record(0.5);
            }
            counter!("tokreef_proxy_requests_total","model"=>"unseen-after-limit","status_code"=>"503")
                .increment(1);
            for i in 0..FIXED_DURATIONS + 2 {
                histogram!(format!("tokreef_test_{i}")).record(1.);
            }
        });
        assert_eq!(r.models.read().unwrap().len(), MODELS);
        assert_eq!(r.dynamic.0.read().unwrap().len(), MODEL_COUNTERS);
        assert_eq!(r.durations.0.read().unwrap().len(), FIXED_DURATIONS);
        assert_eq!(r.per_model.0.read().unwrap().len(), MODELS + 1);
        assert_eq!(r.dropped.load(Relaxed), 2);
        let text = r.render().unwrap();
        assert!(text.len() < MAX_BODY);
        assert!(!text.contains("extra-"));
        assert!(text.contains("tokreef_proxy_request_duration_seconds_count{model=\"__other__\"} 2000\n"));
        let all = text
            .lines()
            .filter(|l| l.starts_with("tokreef_proxy_requests_total{"))
            .map(|l| l.rsplit_once(' ').unwrap().1.parse::<u64>().unwrap())
            .sum::<u64>();
        assert_eq!(all, 10001);
        assert_eq!(r.merged.load(Relaxed), 10000 - MODEL_COUNTERS as u64 + 2001);
        let mut seen = HashSet::new();
        for l in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            assert!(seen.insert(l.rsplit_once(' ').unwrap().0));
        }
    }

    #[test]
    fn oversize_reserved_and_escaped_model_labels_are_safe() {
        let r = Arc::new(Registry::new());
        with_local_recorder(&Adapter(r.clone()), || {
            for model in [
                "".to_string(),
                OTHER.to_string(),
                "x".repeat(129),
                "a\"b\nc\\d\\\\e".to_string(),
            ] {
                histogram!("tokreef_proxy_request_duration_seconds","model"=>model.clone()).record(1.);
                counter!("tokreef_proxy_cost_cents_total","model"=>model).increment(1);
            }
        });
        let text = r.render().unwrap();
        assert_eq!(r.models.read().unwrap().len(), 1);
        assert!(text.contains("tokreef_proxy_request_duration_seconds_count{model=\"__other__\"} 3\n"));
        assert!(text.contains("tokreef_proxy_cost_cents_total{model=\"__other__\"} 3\n"));
        assert!(
            text.contains("tokreef_proxy_request_duration_seconds_count{model=\"a\\\"b\\nc\\\\d\\\\\\\\e\"} 1\n")
        );
        assert_eq!(r.merged.load(Relaxed), 6);
    }

    #[test]
    fn concurrent_model_registration_respects_limit() {
        let r = Arc::new(Registry::new());
        let workers: Vec<_> = (0..8)
            .map(|w| {
                let adapter = Adapter(r.clone());
                thread::spawn(move || {
                    with_local_recorder(&adapter, || {
                        for i in 0..500 {
                            histogram!("tokreef_proxy_request_duration_seconds","model"=>format!("m-{w}-{i}"))
                                .record(1.);
                        }
                    })
                })
            })
            .collect();
        for w in workers {
            w.join().unwrap();
        }
        assert_eq!(r.models.read().unwrap().len(), MODELS);
        let s = r.per_model.0.read().unwrap();
        assert_eq!(s.len(), MODELS + 1);
        assert_eq!(
            s.values().map(|series| series.snapshot().count).sum::<u64>(),
            4000
        );
    }
}
