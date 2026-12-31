use crate::{
    application::session::{Session, SessionStore},
    error::AppError,
};
use moka::future::Cache;
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

pub struct Sessions {
    admins: Cache<String, Session>,
    employees: Cache<String, Session>,
    tickets: Cache<String, Session>,
    proofs: Cache<String, String>,
    failures: Cache<String, Arc<std::sync::atomic::AtomicUsize>>,
}
impl Default for Sessions {
    fn default() -> Self {
        let base = || {
            Cache::builder()
                .max_capacity(10000)
                .time_to_live(Duration::from_secs(8 * 3600))
        };
        Self {
            proofs: Cache::builder()
                .max_capacity(2048)
                .time_to_live(Duration::from_secs(60))
                .build(),
            admins: base().time_to_idle(Duration::from_secs(1800)).build(),
            employees: base().build(),
            tickets: Cache::builder()
                .max_capacity(2048)
                .time_to_live(Duration::from_secs(60))
                .build(),
            failures: Cache::builder()
                .max_capacity(20000)
                .time_to_live(Duration::from_secs(300))
                .build(),
        }
    }
}

#[async_trait::async_trait]
impl SessionStore for Sessions {
    async fn issue(&self, key: String, s: Session) -> Result<(), AppError> {
        let cache = if s.claims.role == "user" {
            &self.employees
        } else {
            &self.admins
        };
        cache.insert(key, s).await;
        Ok(())
    }
    async fn fetch(&self, key: &str) -> Result<Option<Session>, AppError> {
        Ok(match self.admins.get(key).await {
            Some(s) => Some(s),
            None => self.employees.get(key).await,
        })
    }
    async fn revoke(&self, key: &str) -> Result<(), AppError> {
        self.admins.invalidate(key).await;
        self.employees.invalidate(key).await;
        Ok(())
    }
    async fn handoff(&self, key: String, s: Session) -> Result<(), AppError> {
        self.tickets.insert(key, s).await;
        Ok(())
    }
    async fn consume(&self, key: &str) -> Result<Option<Session>, AppError> {
        Ok(self.tickets.remove(key).await)
    }
    async fn approve(&self, key: String, binding: String) -> Result<(), AppError> {
        self.proofs.insert(key, binding).await;
        Ok(())
    }
    async fn take_proof(&self, key: &str) -> Result<Option<String>, AppError> {
        Ok(self.proofs.remove(key).await)
    }
    async fn blocked(&self, key: &str, limit: usize) -> Result<bool, AppError> {
        Ok(self
            .failures
            .get(key)
            .await
            .is_some_and(|n| n.load(Ordering::Relaxed) >= limit))
    }
    async fn failed(&self, key: String) -> Result<(), AppError> {
        self.failures
            .get_with(key, async { Arc::default() })
            .await
            .fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    async fn clear(&self, key: &str) -> Result<(), AppError> {
        self.failures.invalidate(key).await;
        Ok(())
    }
}
