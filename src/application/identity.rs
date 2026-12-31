use super::credentials::Credentials;
use crate::{auth::service::hash_sk, error::AppError};

/// Use a fresh authoritative read for every request, even on a reused connection.
pub async fn authenticate(store: &dyn Credentials, token: &str) -> Result<(String, i64), AppError> {
    store
        .authenticate(&hash_sk(token))
        .await?
        .ok_or_else(|| AppError::Unauthorized("Invalid secret key".into()))
}
