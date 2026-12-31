use crate::{auth::service::JwtClaims, error::AppError};
use serde_json::Value;

#[derive(Clone)]
pub struct Session {
    pub claims: JwtClaims,
    pub profile: Value,
    pub key_id: String,
}

/// Backends must atomically consume tickets and proofs. Touching a session may
/// extend its idle deadline, but must never recreate it or extend its lifetime.
#[async_trait::async_trait]
pub trait SessionStore: Send + Sync {
    async fn issue(&self, key: String, session: Session) -> Result<(), AppError>;
    async fn fetch(&self, key: &str) -> Result<Option<Session>, AppError>;
    async fn revoke(&self, key: &str) -> Result<(), AppError>;
    async fn handoff(&self, key: String, session: Session) -> Result<(), AppError>;
    async fn consume(&self, key: &str) -> Result<Option<Session>, AppError>;
    async fn approve(&self, key: String, binding: String) -> Result<(), AppError>;
    async fn take_proof(&self, key: &str) -> Result<Option<String>, AppError>;
    async fn blocked(&self, key: &str, limit: usize) -> Result<bool, AppError>;
    async fn failed(&self, key: String) -> Result<(), AppError>;
    async fn clear(&self, key: &str) -> Result<(), AppError>;
}
