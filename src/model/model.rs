pub use crate::domains::{prompt_guard::Policy, review::Profile};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelConfig {
    pub can_change_currency: bool,
    pub id: String,
    pub model_name: String,
    pub display_name: Option<String>,
    pub is_enabled: bool,
    pub input_price_per_million_tokens_cents: i64,
    pub output_price_per_million_tokens_cents: i64,
    pub upstream_model_id: Option<String>,
    pub prompt_guard_policy: String,
    pub prompt_guard_profile: String,
    pub provisioned_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Absolute cache read price in cents per million tokens. NULL = use global ratio.
    pub cache_read_price_per_million_cents: Option<i64>,
    /// Absolute 1h-TTL cache creation price in cents per million tokens. NULL = fall back.
    pub cache_creation_1h_price_per_million_cents: Option<i64>,
    /// Absolute 5m-TTL cache creation price in cents per million tokens. NULL = use global ratio.
    pub cache_creation_5m_price_per_million_cents: Option<i64>,
    pub currency: Option<String>,
}

/// Cache prices in cents per million tokens. An unset price is derived: reads
/// and 5m writes from the global ratios, 1h writes from the 5m price.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CachePrices {
    pub cache_read_price_per_million_cents: Option<i64>,
    pub cache_creation_5m_price_per_million_cents: Option<i64>,
    pub cache_creation_1h_price_per_million_cents: Option<i64>,
}

impl CachePrices {
    pub fn is_valid(&self) -> bool {
        [
            self.cache_read_price_per_million_cents,
            self.cache_creation_5m_price_per_million_cents,
            self.cache_creation_1h_price_per_million_cents,
        ]
        .iter()
        .flatten()
        .all(|price| *price >= 0)
    }
}

// Distinguish an omitted price from an explicit null (restore derived pricing).
fn supplied_price<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<i64>>, D::Error> {
    Option::<i64>::deserialize(d).map(Some)
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CachePricePatch {
    #[serde(deserialize_with = "supplied_price")]
    pub cache_read_price_per_million_cents: Option<Option<i64>>,
    #[serde(deserialize_with = "supplied_price")]
    pub cache_creation_5m_price_per_million_cents: Option<Option<i64>>,
    #[serde(deserialize_with = "supplied_price")]
    pub cache_creation_1h_price_per_million_cents: Option<Option<i64>>,
}

impl CachePricePatch {
    pub fn is_valid(&self) -> bool {
        CachePrices {
            cache_read_price_per_million_cents: self.cache_read_price_per_million_cents.flatten(),
            cache_creation_5m_price_per_million_cents: self
                .cache_creation_5m_price_per_million_cents
                .flatten(),
            cache_creation_1h_price_per_million_cents: self
                .cache_creation_1h_price_per_million_cents
                .flatten(),
        }
        .is_valid()
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateModelRequest {
    pub expected_currency: Option<String>,
    pub currency: Option<String>,
    pub input_price_per_million_tokens_cents: Option<i64>,
    pub output_price_per_million_tokens_cents: Option<i64>,
    pub prompt_guard_profile: Option<Profile>,
    pub prompt_guard_policy: Option<Policy>,
    pub display_name: Option<String>,
    pub upstream_model_id: Option<String>,
    pub is_enabled: Option<bool>,
    /// Only submitted fields change. An empty object retains the original clear-all behavior.
    pub cache_prices: Option<CachePricePatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PricingConfigRow {
    pub base_input_price_per_million_cents: i64,
    pub base_output_price_per_million_cents: i64,
    #[serde(default = "default_cache_hit_ratio")]
    pub cache_hit_price_ratio: i64,
    #[serde(default = "default_cache_creation_ratio")]
    pub cache_creation_price_ratio: i64,
}

fn default_cache_hit_ratio() -> i64 {
    10
}
fn default_cache_creation_ratio() -> i64 {
    125
}

#[derive(Debug, Serialize)]
pub struct PricingConfigResponse {
    pub base_input_price_per_million_cents: i64,
    pub base_output_price_per_million_cents: i64,
    pub cache_hit_price_ratio: i64,
    pub cache_creation_price_ratio: i64,
}

#[derive(Debug, Deserialize)]
pub struct UpdatePricingRequest {
    pub base_input_price_per_million_cents: i64,
    pub base_output_price_per_million_cents: i64,
    #[serde(default = "default_cache_hit_ratio")]
    pub cache_hit_price_ratio: i64,
    #[serde(default = "default_cache_creation_ratio")]
    pub cache_creation_price_ratio: i64,
}

#[derive(Debug, Serialize)]
pub struct PublicModelInfo {
    pub currency: String,
    pub model_name: String,
    pub display_name: Option<String>,
    pub input_price_per_million_tokens_cents: i64,
    pub output_price_per_million_tokens_cents: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateModelRequest {
    pub currency: Option<String>,
    #[serde(default)]
    pub prompt_guard_profile: Profile,
    #[serde(default)]
    pub prompt_guard_policy: Policy,
    pub model_name: String,
    pub display_name: Option<String>,
    pub upstream_model_id: Option<String>,
    pub input_price_per_million_tokens_cents: Option<i64>,
    pub output_price_per_million_tokens_cents: Option<i64>,
    #[serde(default)]
    pub cache_prices: CachePrices,
}
