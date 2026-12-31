use crate::state::ModelPricing;
use async_trait::async_trait;

#[derive(Debug)]
pub struct Unavailable;

/// Failure is observable and equivalent to a miss for consumers.
/// Implementations must never cache an authorization decision on failure.
#[async_trait]
pub trait Cache<V>: Send + Sync {
    async fn lookup(&self, key: &str) -> Result<Option<V>, Unavailable>;
    async fn insert(&self, key: String, value: V);
    async fn invalidate(&self, key: &str);
    async fn invalidate_all(&self);
}

impl<V> dyn Cache<V> + '_ {
    pub async fn get(&self, key: &str) -> Option<V> {
        self.lookup(key).await.unwrap_or_else(|_| {
            tracing::warn!("Cache unavailable, using authoritative store");
            None
        })
    }
}

pub struct Caches {
    pub model: Box<dyn Cache<bool>>,
    pub pricing: Box<dyn Cache<ModelPricing>>,
}
