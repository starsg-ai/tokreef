use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

static WARNED_CURRENCIES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

/// Micro-cents per cent. Cost and quota are stored in **micro-cents** (1e-6 of a
/// cent) for exact, rounding-free accumulation — see `calculate_total_cost_microcents`.
///
/// IMPORTANT — column-naming note: for historical reasons the DB columns and JSON
/// fields are still named `*_cents` (e.g. `total_cost_cents`,
/// `used_microcents`, `default_monthly_microcents`), but they hold
/// micro-cents. Divide by `MICROCENTS_PER_CENT` to get cents, or by
/// `MICROCENTS_PER_CENT * 100` to get a whole currency unit (USD / CNY) for display.
pub const MICROCENTS_PER_CENT: i64 = 1_000_000;

#[deprecated(note = "Use calculate_total_cost for production code; this ceils per-component.")]
pub fn calculate_cost(
    input_tokens: i64,
    output_tokens: i64,
    input_price_per_million: i64,
    output_price_per_million: i64,
) -> i64 {
    let input_cost = ceil_div(input_tokens * input_price_per_million, 1_000_000);
    let output_cost = ceil_div(output_tokens * output_price_per_million, 1_000_000);
    input_cost + output_cost
}

#[deprecated(note = "Use calculate_total_cost for production code; this ceils per-component.")]
pub fn calculate_cache_cost(tokens: i64, input_price_per_million: i64, ratio_pct: i64) -> i64 {
    if tokens == 0 || ratio_pct == 0 {
        return 0;
    }
    let effective_price = input_price_per_million * ratio_pct / 100;
    ceil_div(tokens * effective_price, 1_000_000)
}

#[deprecated(note = "Use calculate_total_cost for production code; this ceils per-component.")]
pub fn calculate_cache_cost_absolute(tokens: i64, price_per_million: i64) -> i64 {
    if tokens == 0 || price_per_million == 0 {
        return 0;
    }
    ceil_div(tokens * price_per_million, 1_000_000)
}

/// Total cost via a single ceil over the summed (tokens × price) numerators.
///
/// Per-component helpers (`calculate_cost`, `calculate_cache_cost_absolute`) ceil
/// each component independently, which over-charges by up to ~1 cent per component
/// on small requests. This helper merges first, ceils once — max bias is ~1 cent
/// total regardless of how many components are present.
///
/// Input contract: callers MUST pass non-negative `tokens` and `price`. Negative
/// values are skipped defensively (debug builds panic) — they would otherwise
/// produce a negative numerator that masks real cost.
///
/// Overflow handling: arithmetic is checked. If `tokens * price` or the running
/// sum overflows i64, we log `tracing::error!` and return 0 (fail-closed: refuse
/// to bill rather than silently saturating to ~$92B). Realistic inputs are
/// nowhere near this regime — overflow signals corrupt config or a caller bug.
pub fn calculate_total_cost(items: &[(i64, i64)]) -> i64 {
    ceil_div(calculate_total_cost_microcents(items), 1_000_000)
}

/// Exact cost in **micro-cents** (1e-6 of a cent): the summed (tokens × price)
/// numerator with NO rounding applied.
///
/// `tokens` and `price` are integers, so this numerator is mathematically exact.
/// Storing and aggregating cost in this unit therefore introduces **zero**
/// cumulative rounding error, no matter how many requests are summed — the only
/// rounding happens once, at the presentation boundary (display / CSV), when the
/// value is divided by 1e6 to show a currency amount.
///
/// This is the precision-preserving replacement for `calculate_total_cost`
/// (which ceils to whole cents per request and so drifts upward as request
/// volume grows). Input contract and overflow handling match
/// `calculate_total_cost`: non-negative inputs required (debug builds panic on
/// negatives), checked arithmetic fails closed to 0 on i64 overflow.
pub fn calculate_total_cost_microcents(items: &[(i64, i64)]) -> i64 {
    let mut numerator: i64 = 0;
    for &(tokens, price) in items {
        debug_assert!(
            tokens >= 0,
            "calculate_total_cost_microcents: negative tokens {}",
            tokens
        );
        debug_assert!(
            price >= 0,
            "calculate_total_cost_microcents: negative price {}",
            price
        );
        if tokens <= 0 || price <= 0 {
            continue;
        }
        let component = match tokens.checked_mul(price) {
            Some(v) => v,
            None => {
                tracing::error!(
                    tokens,
                    price,
                    "calculate_total_cost_microcents: tokens * price overflow, refusing to bill"
                );
                return 0;
            }
        };
        numerator = match numerator.checked_add(component) {
            Some(v) => v,
            None => {
                tracing::error!(
                    numerator,
                    component,
                    "calculate_total_cost_microcents: numerator sum overflow, refusing to bill"
                );
                return 0;
            }
        };
    }
    numerator
}

pub(crate) fn ceil_div(a: i64, b: i64) -> i64 {
    if b == 0 {
        return 0;
    }
    (a + b - 1) / b
}

/// Convert a cost expressed in a model's native currency to USD, in the same
/// minor unit as the input (now: micro-cents). CNY is divided by the rate
/// (ceiling) so the system never under-charges quota. At micro-cent resolution
/// the ceil residual is < 1e-6 cent — negligible — but kept for consistency with
/// the aggregation SQL in statistics. Unknown currencies pass through (treated
/// as USD) and emit a warning so unrecognized codes don't silently misbill.
pub fn convert_to_usd_cents(cost_min_unit: i64, currency: &str, rate_usd_to_cny: f64) -> i64 {
    if currency == "USD" || currency.is_empty() {
        return cost_min_unit;
    }
    if currency != "CNY" {
        let set = WARNED_CURRENCIES.get_or_init(|| Mutex::new(HashSet::new()));
        if set.lock().unwrap().insert(currency.to_string()) {
            tracing::warn!(currency = %currency, cost = cost_min_unit, "unknown currency, treating as USD (further occurrences suppressed)");
        }
        return cost_min_unit;
    }
    let rate = if rate_usd_to_cny.is_finite() && rate_usd_to_cny > 0.0 {
        rate_usd_to_cny
    } else {
        7.0
    };
    debug_assert!(
        cost_min_unit < (1_i64 << 53),
        "cost_min_unit {} exceeds f64 integer-precision boundary 2^53",
        cost_min_unit
    );
    ((cost_min_unit as f64) / rate).ceil() as i64
}

/// Normalize a possibly-bad rate to a safe positive value (fallback 7.0).
pub(crate) fn safe_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        7.0
    }
}

/// Convert a micro-cent amount from `native` currency to the display currency.
/// USD/empty/unknown are treated as USD. Display-only; never used for billing
/// deduction (that stays `convert_to_usd_cents`). Used for quota amounts stored
/// in USD (native = "USD") when rendering the stats/quota pages.
pub fn convert_currency(amount: i64, native: &str, display: &str, rate: f64) -> i64 {
    let rate = safe_rate(rate);
    match (native == "CNY", display == "CNY") {
        (true, true) | (false, false) => amount,
        (false, true) => ((amount as f64) * rate).round() as i64, // USD → CNY
        (true, false) => ((amount as f64) / rate).ceil() as i64,  // CNY → USD
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TokenUsage {
    pub input_tokens: i32,
    pub output_tokens: i32,
    pub cache_hit_tokens: i32,
    pub cache_creation_tokens: i32,
    pub cache_creation_1h_tokens: i32,
}

impl TokenUsage {
    pub fn cost_microcents(self, pricing: &ModelPricing) -> i64 {
        let Self {
            input_tokens,
            output_tokens,
            cache_hit_tokens,
            cache_creation_tokens,
            cache_creation_1h_tokens,
        } = self;
        calculate_total_cost_microcents(&[
            (input_tokens as i64, pricing.input),
            (output_tokens as i64, pricing.output),
            (cache_hit_tokens as i64, pricing.cache_read),
            (cache_creation_tokens as i64, pricing.cache_5m),
            (cache_creation_1h_tokens as i64, pricing.cache_1h),
        ])
    }
}
/// Per-model pricing as cached for billing.
/// All price fields are absolute prices in the model's native currency
/// Minor units per million tokens (USD cents or CNY fen).
#[derive(Clone, Debug)]
pub struct ModelPricing {
    pub input: i64,
    pub output: i64,
    pub cache_read: i64,
    pub cache_5m: i64,
    pub cache_1h: i64,
    pub currency: String,
    /// Name to send upstream when it differs from the gateway's model name.
    pub upstream_model: Option<String>,
}
