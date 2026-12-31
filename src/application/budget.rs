use crate::{application::ports::BudgetStore, error::AppError, grant::model::QuotaGrant};
use serde::Deserialize;
/// Allocate a grant. No source means direct admin funding or a root deposit.
#[derive(Deserialize)]
pub struct AllocateReq {
    pub source_org_node_id: Option<String>,
    pub owner_type: String, // 'user' | 'org_node'
    pub owner_id: String,
    pub amount_microcents: i64,
    #[serde(default)]
    pub grant_kind: String,
    pub valid_from: Option<String>,
    pub valid_to: Option<String>,
    #[serde(default = "default_priority")]
    pub priority: i64,
    #[serde(default)]
    pub source_label: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub transition: Transition,
}
fn default_priority() -> i64 {
    100
}
fn default_category() -> String {
    "base".to_string()
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Transition {
    #[default]
    Standard,
    Stack,
    NextPeriod,
    Cancel,
}
pub enum Actor<'a> {
    Admin(&'a str, bool),
    Manager(&'a str),
}

#[derive(Clone, Debug, Deserialize)]
pub struct Opening {
    pub amount_microcents: i64,
    pub models: Vec<String>,
}

pub async fn allocate(
    store: &dyn BudgetStore,
    actor: Actor<'_>,
    req: AllocateReq,
) -> Result<QuotaGrant, AppError> {
    let direct = req.source_org_node_id.is_none();
    if (direct || req.transition != Transition::Standard) && !matches!(actor, Actor::Admin(_, true)) {
        return Err(AppError::Forbidden("Super administrator required".into()));
    }
    if !matches!(req.owner_type.as_str(), "user" | "org_node")
        || req.owner_id.is_empty()
        || req.amount_microcents < 0
    {
        return Err(AppError::BadRequest("Invalid budget owner or amount".into()));
    }
    match req.category.as_str() {
        "base"
            if (req.grant_kind.is_empty() || req.grant_kind == "recurring")
                && req.valid_from.is_none()
                && req.valid_to.is_none() => {}
        "topup"
            if req.owner_type == "user"
                && req.amount_microcents > 0
                && req.transition == Transition::Standard
                && (req.grant_kind.is_empty() || req.grant_kind == "one_time") =>
        {
            let expires = req.valid_to.as_deref().unwrap_or_default();
            for value in [Some(expires), req.valid_from.as_deref()].into_iter().flatten() {
                if value.len() != 19 || jiff::civil::DateTime::strptime("%Y-%m-%dT%H:%M:%S", value).is_err() {
                    return Err(AppError::BadRequest("Invalid validity interval".into()));
                }
            }
            if expires <= crate::tz::now().as_str() || req.valid_from.as_deref().is_some_and(|v| v >= expires)
            {
                return Err(AppError::BadRequest("Invalid expiry".into()));
            }
        }
        _ => {
            return Err(AppError::BadRequest(
                "Invalid budget category, period or expiry".into(),
            ))
        }
    }
    store.issue_budget(actor, req).await
}
