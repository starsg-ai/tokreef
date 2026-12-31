//! Admission permits live as long as the downstream body (including SSE).
use crate::{auth::middleware::ProxyAuth, error::AppError, state::AppState};
use axum::{
    body::Body,
    extract::{FromRequestParts, Request, State},
    http::Method,
    middleware::Next,
    response::Response,
};
use futures_util::StreamExt;
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

struct Window {
    requests: VecDeque<Instant>,
    slots: Arc<Semaphore>,
}
pub struct Limits {
    authentication: Semaphore,
    windows: Mutex<HashMap<String, Window>>,
    total: Arc<Semaphore>,
    pub exports: Semaphore,
    pub passwords: Semaphore,
    pub images: Semaphore,
    rpm: usize,
    concurrency: usize,
}
fn setting(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|value| (1..=100000).contains(value))
        .unwrap_or(default)
}
/// Largest accepted model request. Images and long contexts exceed the 2 MB
/// framework default. The JSON is held in memory while it is forwarded.
pub(super) fn body_limit() -> usize {
    setting("TOKREEF_MAX_BODY_MB", 32).min(1024) * 1024 * 1024
}
impl Default for Limits {
    fn default() -> Self {
        let capacity = setting("TOKREEF_MAX_INFLIGHT", 64);
        Self {
            authentication: Semaphore::new(capacity),
            windows: Mutex::default(),
            total: Arc::new(Semaphore::new(capacity)),
            exports: Semaphore::new(2),
            passwords: Semaphore::new(4),
            images: Semaphore::new(2),
            rpm: setting("TOKREEF_EMPLOYEE_RPM", 60),
            concurrency: setting("TOKREEF_EMPLOYEE_INFLIGHT", 4),
        }
    }
}
type Permits = (OwnedSemaphorePermit, OwnedSemaphorePermit);
impl Limits {
    pub(crate) fn capacity(&self) -> usize {
        self.total.available_permits()
    }

    fn enter(&self, user: &str, now: Instant) -> Result<Permits, u64> {
        let global = self.total.clone().try_acquire_owned().map_err(|_| {
            metrics::counter!("tokreef_proxy_limited_total","reason"=>"global").increment(1);
            1u64
        })?;
        let mut windows = self.windows.lock().map_err(|_| 1u64)?;
        if windows.len() >= 20000 && !windows.contains_key(user) {
            windows.retain(|_, w| {
                w.slots.available_permits() != self.concurrency
                    || w.requests
                        .back()
                        .is_some_and(|last| now.duration_since(*last) < Duration::from_secs(60))
            });
            if windows.len() >= 20000 {
                return Err(60);
            }
        }
        let w = windows.entry(user.to_owned()).or_insert_with(|| Window {
            requests: VecDeque::new(),
            slots: Arc::new(Semaphore::new(self.concurrency)),
        });
        while w
            .requests
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60))
        {
            w.requests.pop_front();
        }
        if w.requests.len() >= self.rpm {
            metrics::counter!("tokreef_proxy_limited_total","reason"=>"rpm").increment(1);
            return Err(60 - now.duration_since(w.requests[0]).as_secs());
        }
        let slot = w.slots.clone().try_acquire_owned().map_err(|_| {
            metrics::counter!("tokreef_proxy_limited_total","reason"=>"employee").increment(1);
            1u64
        })?;
        w.requests.push_back(now);
        Ok((global, slot))
    }
}
pub async fn proxy(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Result<Response, AppError> {
    if req.method() != Method::POST {
        return Ok(next.run(req).await);
    }
    let started = Instant::now();
    let result = admit_post(state, req, next).await;
    let outcome = match &result {
        Err(AppError::GatewayBusy) => "busy",
        Err(_) => "error",
        Ok(response) if response.status().is_success() => "success",
        Ok(response) if response.status().as_u16() == 429 => "limited",
        Ok(response) if response.status().as_u16() == 503 => "unavailable",
        _ => "error",
    };
    metrics::histogram!("tokreef_proxy_headers_seconds","outcome"=>outcome)
        .record(started.elapsed().as_secs_f64());
    result
}

struct ResponseLifetime(Instant);
impl Drop for ResponseLifetime {
    fn drop(&mut self) {
        metrics::histogram!("tokreef_proxy_body_lifetime_seconds").record(self.0.elapsed().as_secs_f64());
    }
}

async fn admit_post(state: Arc<AppState>, req: Request, next: Next) -> Result<Response, AppError> {
    if req.headers().contains_key("x-tokreef-internal-review") {
        return Err(AppError::BadRequest("Recursive reviewer route".into()));
    }
    let (mut parts, body) = req.into_parts();
    let auth = {
        let _guard = state
            .runtime
            .limits
            .authentication
            .try_acquire()
            .map_err(|_| crate::application::intents::busy("authentication"))?;
        let start = Instant::now();
        let result = ProxyAuth::from_request_parts(&mut parts, &state).await;
        metrics::histogram!("tokreef_proxy_auth_seconds").record(start.elapsed().as_secs_f64());
        result?
    };
    let permits = match state.runtime.limits.enter(&auth.user_id, Instant::now()) {
        Ok(p) => p,
        Err(seconds) => return Ok(super::browser::throttled(seconds)),
    };
    parts.extensions.insert(auth);
    let response = next.run(Request::from_parts(parts, body)).await;
    let (parts, body) = response.into_parts();
    let lifetime = ResponseLifetime(Instant::now());
    let stream = body.into_data_stream().map(move |chunk| {
        let _hold = (&permits, &lifetime);
        chunk
    });
    Ok(Response::from_parts(parts, Body::from_stream(stream)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_is_per_employee_and_releases_on_drop() {
        let limits = Limits {
            rpm: 2,
            concurrency: 1,
            ..Limits::default()
        };
        let now = Instant::now();
        let first = limits.enter("a", now).unwrap();
        assert!(limits.enter("a", now).is_err());
        assert!(limits.enter("b", now).is_ok());
        drop(first);
        assert!(limits.enter("a", now).is_ok());
        assert_eq!(limits.enter("a", now).unwrap_err(), 60);
        assert!(limits.enter("a", now + Duration::from_secs(60)).is_ok());
    }

    #[tokio::test]
    async fn settlement_capacity_survives_response_and_waiting_requests_recheck_access() {
        use crate::{
            application::{budget::Opening, gateway::admit, settlement::settle},
            config::AppConfig,
            domains::billing::TokenUsage,
            infrastructure::{keyfile::FileKeys, moka::local_caches, settings::TomlFile, sqlite},
            state::GatewayState,
            user::model::CreateUserRequest,
        };
        use axum::extract::FromRef;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keys");
        FileKeys::generate(&path, 1).unwrap();
        let keys = Arc::new(FileKeys::load(&path, 1).unwrap());
        let mut cfg = AppConfig::default();
        cfg.database.path = dir.path().join("test.db").to_string_lossy().into_owned();
        let (pool, rate, currency) = sqlite::startup::initialize(&cfg, keys.as_ref(), false)
            .await
            .unwrap();
        let stores = sqlite::stores(pool.clone(), keys);
        let model = stores
            .models
            .create_model(
                "local",
                None,
                None,
                100,
                300,
                "USD",
                Default::default(),
                Default::default(),
                Default::default(),
            )
            .await
            .unwrap();
        stores.models.enable_model(&model.id).await.unwrap();
        let admin = stores.identity.list_admins().await.unwrap().remove(0);
        let user = stores
            .employees
            .create_user(
                CreateUserRequest {
                    employee_id: "sample".into(),
                    name: "Test".into(),
                    email: "sample@example.com".into(),
                    department: None,
                    team: None,
                    business_unit: None,
                },
                &admin.id,
                Some(&Opening {
                    models: vec!["local".into()],
                    amount_microcents: 1_000_000_000,
                }),
            )
            .await
            .unwrap();
        let mut app = AppState::new(Box::new(TomlFile), cfg, stores, local_caches(), rate, currency);
        Arc::get_mut(&mut app.runtime).unwrap().settlement_capacity = Arc::new(Semaphore::new(2));
        let app = Arc::new(app);
        let request = || admit(GatewayState::from_ref(&app), &user.id, 1, "local");

        // The registration wait shares the remaining time from capacity
        // admission. An active SQLite write is deliberately outside it.
        {
            let mut profile = request().await.unwrap();
            let sample = || crate::application::intents::Dispatch {
                request_id: profile.request_id.clone(),
                owner_id: profile.runtime.owner_id.clone(),
                user_id: user.id.clone(),
                model: "local".into(),
                upstream_model: "local".into(),
                operation: "chat".into(),
                streaming: false,
                route: "test".into(),
            };
            let registrations = &profile.runtime.registrations;
            profile.queue_remaining = Duration::from_millis(5);
            let gate = &profile.runtime.registration_slots;
            let count = gate.available_permits();
            let occupied = gate.acquire_many(count as u32).await.unwrap();
            let err = registrations.submit(&profile, sample()).await;
            assert!(matches!(err, Err(AppError::GatewayBusy)));
            assert!(registrations.take().0.is_empty());
            drop(occupied);
            assert_eq!(gate.available_permits(), count);
            let writer = profile.runtime.settlement_writer.lock().await;
            let err = registrations.submit(&profile, sample()).await;
            assert!(matches!(err, Err(AppError::GatewayBusy)));
            assert_eq!(profile.runtime.queue_slots.snapshot().0, 0);
            assert!(registrations.take().0.is_empty());
            drop(writer);
            let tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
            let claimed = registrations.submit(&profile, sample());
            tokio::pin!(claimed);
            assert!(futures_util::poll!(&mut claimed).is_pending());
            tokio::time::sleep(Duration::from_millis(25)).await;
            tx.rollback().await.unwrap();
            let guard = claimed.await.unwrap();
            guard.dispatch();
            profile
                .stores
                .gateway
                .cancel_unsent(&profile.request_id, &profile.runtime.owner_id)
                .await
                .unwrap();
        }

        let first = request().await.unwrap();
        let task_state = first.clone();
        drop(first);
        let second = request().await.unwrap();
        let waiting = request();
        tokio::pin!(waiting);
        assert!(futures_util::poll!(&mut waiting).is_pending());
        app.stores.models.disable_model(&model.id).await.unwrap();
        drop(task_state);
        assert!(matches!(waiting.await, Err(AppError::NotFound(_))));
        drop(second);
        assert_eq!(app.runtime.settlement_capacity.available_permits(), 2);

        app.stores.models.enable_model(&model.id).await.unwrap();
        let mut jobs = tokio::task::JoinSet::new();
        for _ in 0..32 {
            let profile = request().await.unwrap();
            let id = user.id.clone();
            profile
                .stores
                .gateway
                .register(&[crate::application::intents::Dispatch {
                    request_id: profile.request_id.clone(),
                    owner_id: profile.runtime.owner_id.clone(),
                    user_id: id.clone(),
                    model: "local".into(),
                    upstream_model: "local".into(),
                    operation: "chat".into(),
                    streaming: false,
                    route: "test".into(),
                }])
                .await
                .unwrap();
            jobs.spawn(async move {
                let tokens = TokenUsage {
                    input_tokens: 100,
                    output_tokens: 20,
                    ..Default::default()
                };
                settle(&profile, &id, "local", tokens, 1, 200, None, None)
                    .await
                    .unwrap();
            });
        }
        while let Some(result) = jobs.join_next().await {
            result.unwrap();
        }
        let totals: (i64, i64, i64) = sqlx::query_as(
            "SELECT COUNT(*), COUNT(DISTINCT request_id), SUM(total_cost_cents) FROM usage_records",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(totals, (32, 32, 32 * 16_000));
        assert_eq!(
            app.stores.budget.summary(&user.id).await.unwrap().used_microcents,
            totals.2
        );
        assert_eq!(app.runtime.settlement_capacity.available_permits(), 2);
    }
}
