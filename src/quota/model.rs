use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaConfig {
    pub default_monthly_microcents: i64,
    pub reset_day_of_month: i32,
    #[serde(default = "default_usd_to_cny_rate")]
    pub usd_to_cny_rate: f64,
    #[serde(default = "default_display_currency")]
    pub display_currency: String,
}

fn default_usd_to_cny_rate() -> f64 {
    7.0
}
fn default_display_currency() -> String {
    "USD".to_string()
}
