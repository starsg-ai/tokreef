use crate::application::settlement::{RequestMeta, UsageEntry};
use crate::error::AppError;
use crate::state::GatewayState;
use crate::state::ModelPricing;

#[async_trait::async_trait]
pub trait GatewayStore: super::intents::IntentStore {
    async fn enabled_models(&self) -> Result<Vec<(String, Option<String>)>, AppError>;
    async fn model_price(&self, model_name: &str) -> Option<ModelPricing>;
    async fn commit_usage(&self, item: &UsageEntry<'_>) -> Result<super::settlement::Commit, AppError> {
        self.commit_with_registrations(item, None).await
    }
    async fn commit_with_registrations(
        &self,
        item: &UsageEntry<'_>,
        waiting: Option<&super::intents::Registrations>,
    ) -> Result<super::settlement::Commit, AppError>;
    async fn store_request(&self, item: &UsageEntry<'_>, meta: &RequestMeta) -> Result<(), AppError>;
}

pub async fn admit(
    mut state: GatewayState,
    user: &str,
    version: i64,
    model: &str,
) -> Result<GatewayState, AppError> {
    reserve(&mut state).await?;
    let check_start = std::time::Instant::now();
    let check = super::access::authorize(state.stores.access.as_ref(), user, version, model).await;
    metrics::histogram!("tokreef_initial_access_seconds").record(check_start.elapsed().as_secs_f64());
    let target = check?;
    state.guard_enabled = target.policy.enabled(state.runtime.guard_default());
    state.upstream_model = target.upstream.clone();
    state.review_target = Some(target);
    let Some(price) = super::settlement::get_model_pricing(&state, model).await else {
        tracing::warn!("Pricing unavailable before dispatch");
        return Err(AppError::PolicyUnavailable);
    };
    if [
        price.input,
        price.output,
        price.cache_read,
        price.cache_5m,
        price.cache_1h,
    ]
    .iter()
    .any(|x| *x < 0)
        || !matches!(price.currency.as_str(), "USD" | "CNY")
    {
        return Err(AppError::PolicyUnavailable);
    }
    Ok(state)
}

pub(crate) async fn reserve(state: &mut GatewayState) -> Result<(), AppError> {
    // Bound outstanding work even if the caller consumes the response before
    // settlement finishes. Wait before the authoritative permission check.
    let start = std::time::Instant::now();
    let capacity = state.runtime.settlement_capacity.clone();
    let slot = match capacity.clone().try_acquire_owned() {
        Ok(permit) => permit,
        Err(tokio::sync::TryAcquireError::Closed) => return Err(AppError::PolicyUnavailable),
        Err(tokio::sync::TryAcquireError::NoPermits) => {
            let _waiting = state.runtime.queue_slots.enter("capacity_full")?;
            let permit = tokio::time::timeout(state.queue_remaining, capacity.acquire_owned())
                .await
                .map_err(|_| super::intents::busy("capacity_timeout"))?
                .map_err(|_| AppError::PolicyUnavailable)?;
            state.queue_remaining = state
                .queue_remaining
                .checked_sub(start.elapsed())
                .ok_or_else(|| super::intents::busy("capacity_timeout"))?;
            permit
        }
    };
    metrics::histogram!("tokreef_settlement_admission_seconds").record(start.elapsed().as_secs_f64());
    state.settlement_slot = Some(std::sync::Arc::new(slot));
    Ok(())
}
