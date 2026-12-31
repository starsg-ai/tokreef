use serde::{Deserialize, Serialize};

/// One budget grant in microcents.
/// A user owns personal grants. An org_node holds funds from its parent.
/// source_org_node_id identifies the funding pool. NULL means external root funding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaGrant {
    pub id: String,
    pub owner_type: String, // 'user' | 'org_node'
    pub owner_id: String,
    pub source_org_node_id: Option<String>,
    pub amount_microcents: i64,
    pub used_microcents: i64,
    pub grant_kind: String, // 'recurring' | 'one_time'
    pub valid_from: Option<String>,
    pub valid_to: Option<String>,
    pub priority: i64,
    pub current_period_start: Option<String>,
    pub source_label: String,
    pub status: String,   // 'active' | 'frozen' | 'exhausted'
    pub category: String, // Each source has one base grant. Users can have multiple top-ups.
    pub created_at: String,
    pub updated_at: String,
}

impl QuotaGrant {
    pub fn effective(&self, now: &str) -> bool {
        self.status != "frozen"
            && self.valid_from.as_deref().is_none_or(|s| s <= now)
            && self.valid_to.as_deref().is_none_or(|s| s > now)
    }

    pub fn remaining(&self) -> i64 {
        (self.amount_microcents - self.used_microcents).max(0)
    }
}
