use crate::application::cache::{Cache, Caches, Unavailable};
use moka::future::Cache as Local;
use std::time::Duration;

#[async_trait::async_trait]
impl<V: Clone + Send + Sync + 'static> Cache<V> for Local<String, V> {
    async fn lookup(&self, key: &str) -> Result<Option<V>, Unavailable> {
        Ok(Local::get(self, key).await)
    }
    async fn insert(&self, key: String, value: V) {
        Local::insert(self, key, value).await
    }
    async fn invalidate(&self, key: &str) {
        Local::invalidate(self, key).await
    }
    async fn invalidate_all(&self) {
        Local::invalidate_all(self)
    }
}
fn local<V: Clone + Send + Sync + 'static>(seconds: u64, capacity: u64) -> Box<dyn Cache<V>> {
    Box::new(
        Local::builder()
            .time_to_live(Duration::from_secs(seconds))
            .max_capacity(capacity)
            .build(),
    )
}
pub fn local_caches() -> Caches {
    Caches {
        model: local(600, 1000),
        pricing: local(600, 1000),
    }
}
