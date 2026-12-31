use crate::{domains::access::allows, error::AppError, user::model::UserQuotaInfo};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub policy: crate::domains::prompt_guard::Policy,
    pub profile: crate::domains::review::Profile,
    pub upstream: Option<String>,
}

#[async_trait::async_trait]
pub trait AccessReader: Send + Sync {
    /// Recheck the authenticated employee and read the model switches and active balance together.
    async fn decision(
        &self,
        user: &str,
        version: i64,
        model: &str,
    ) -> Result<(Option<crate::application::access::Target>, bool, UserQuotaInfo), AppError>;
}
pub async fn authorize(
    store: &dyn AccessReader,
    user: &str,
    version: i64,
    model: &str,
) -> Result<Target, AppError> {
    let (policy, listed, summary) = store.decision(user, version, model).await.map_err(|e| match e {
        AppError::Internal(_) => AppError::PolicyUnavailable,
        other => other,
    })?;
    if !allows(policy.is_some(), listed) {
        return Err(AppError::NotFound("Model unavailable".into()));
    }
    if summary.remaining_microcents <= 0 {
        crate::observability::metrics::record_quota_exceeded();
        return Err(AppError::QuotaExceeded {
            used: summary.used_microcents / 1_000_000,
            limit: summary.amount_microcents / 1_000_000,
        });
    }
    policy.ok_or(AppError::PolicyInvalid)
}
