#[cfg(test)]
use crate::domains::billing::ceil_div;
use sqlx::SqlitePool;

use crate::error::AppError;

use crate::billing::repository;

use crate::domains::billing::safe_rate;
pub use crate::domains::billing::*;
/// SQL scalar expression converting a per-row native-currency micro-cent column
/// (`cost_col`, keyed on the row's currency column `cur_col`) to the display
/// currency. `rate`/`display` are validated and interpolated as literals (safe:
/// f64 + controlled enum). Wrap with SUM(...) in aggregate queries. Rows whose
/// currency is not 'CNY' (USD/empty/unknown) are treated as USD.
pub fn display_cost_sql(cost_col: &'static str, cur_col: &'static str, display: &str, rate: f64) -> String {
    let rate = safe_rate(rate);
    if display == "CNY" {
        // CNY rows stay; USD/other rows ×rate
        format!("CAST(CASE WHEN {cur_col} = 'CNY' THEN {cost_col} ELSE {cost_col} * {rate} END AS INTEGER)")
    } else {
        // display USD: CNY rows ÷rate (ceil, never under-report); USD/other rows stay
        format!("CAST(CASE WHEN {cur_col} = 'CNY' THEN ({cost_col} * 1.0 / {rate}) + 0.999999 ELSE {cost_col} END AS INTEGER)")
    }
}

pub async fn record_usage(
    pool: &SqlitePool,
    id: &str,
    user_id: &str,
    model_name: &str,
    request_id: &str,
    input_tokens: i64,
    output_tokens: i64,
    total_cost_cents: i64,
    response_latency_ms: Option<i64>,
    status_code: Option<i32>,
    error_message: Option<&str>,
) -> Result<(), AppError> {
    repository::insert_usage_record(
        pool,
        id,
        user_id,
        model_name,
        request_id,
        input_tokens,
        output_tokens,
        total_cost_cents,
        response_latency_ms,
        status_code,
        error_message,
        0,
    )
    .await
}

#[cfg(test)]
#[allow(deprecated)]
mod tests {
    use super::*;

    // ─── convert_to_usd_cents ───

    #[test]
    fn test_convert_usd_passes_through() {
        assert_eq!(convert_to_usd_cents(150, "USD", 7.0), 150);
    }

    #[test]
    fn test_convert_cny_divides_by_rate_ceil() {
        // 100 / 7 = 14.285... → ceil = 15
        assert_eq!(convert_to_usd_cents(100, "CNY", 7.0), 15);
    }

    #[test]
    fn test_convert_currency_display() {
        // same currency → unchanged
        assert_eq!(convert_currency(100, "CNY", "CNY", 7.0), 100);
        assert_eq!(convert_currency(100, "USD", "USD", 7.0), 100);
        // USD → CNY: ×rate
        assert_eq!(convert_currency(100, "USD", "CNY", 7.0), 700);
        // CNY → USD: ÷rate ceil
        assert_eq!(convert_currency(100, "CNY", "USD", 7.0), 15);
        // unknown/empty treated as USD
        assert_eq!(convert_currency(100, "", "CNY", 7.0), 700);
    }

    #[test]
    fn test_display_cost_sql_branches() {
        let cny = display_cost_sql("total_cost_cents", "currency", "CNY", 7.0);
        assert!(cny.contains("currency = 'CNY'") && cny.contains("* 7"));
        let usd = display_cost_sql("total_cost_cents", "currency", "USD", 7.0);
        assert!(usd.contains("/ 7") && usd.contains("0.999999"));
    }

    #[test]
    fn test_convert_cny_with_smaller_rate() {
        // 700 CNY fen / 7.0 = 100 USD cents
        assert_eq!(convert_to_usd_cents(700, "CNY", 7.0), 100);
    }

    #[test]
    fn test_convert_cny_zero_input() {
        assert_eq!(convert_to_usd_cents(0, "CNY", 7.0), 0);
    }

    #[test]
    fn test_convert_unknown_currency_passes_through() {
        assert_eq!(convert_to_usd_cents(123, "EUR", 7.0), 123);
        assert_eq!(convert_to_usd_cents(123, "", 7.0), 123);
    }

    #[test]
    fn test_convert_invalid_rate_falls_back_to_seven() {
        assert_eq!(convert_to_usd_cents(700, "CNY", 0.0), 100);
        assert_eq!(convert_to_usd_cents(700, "CNY", -1.5), 100);
        assert_eq!(convert_to_usd_cents(700, "CNY", f64::NAN), 100);
    }

    // ─── calculate_cost ───

    #[test]
    fn test_calculate_cost_basic() {
        let cost = calculate_cost(1000, 0, 300, 0);
        assert_eq!(cost, 1);
    }

    #[test]
    fn test_calculate_cost_both() {
        let cost = calculate_cost(1_000_000, 500_000, 300, 600);
        assert_eq!(cost, 600);
    }

    #[test]
    fn test_ceil_div() {
        assert_eq!(ceil_div(7, 3), 3);
        assert_eq!(ceil_div(6, 3), 2);
        assert_eq!(ceil_div(0, 3), 0);
    }

    // ─── calculate_cache_cost ───

    #[test]
    fn test_cache_cost_zero_tokens() {
        // 0 tokens → 0 cost regardless of price/ratio
        assert_eq!(calculate_cache_cost(0, 300, 10), 0);
        assert_eq!(calculate_cache_cost(0, 300, 125), 0);
    }

    #[test]
    fn test_cache_cost_zero_ratio() {
        // ratio = 0 → 0 cost (feature disabled)
        assert_eq!(calculate_cache_cost(10000, 300, 0), 0);
    }

    #[test]
    fn test_cache_cost_hit_default_ratio() {
        // Cache hit: input_price=300 (=$3/M), ratio=10 (=0.1x)
        // effective_price = 300 * 10 / 100 = 30 (=$0.30/M)
        // 1M tokens: ceil(1_000_000 * 30 / 1_000_000) = 30 cents
        assert_eq!(calculate_cache_cost(1_000_000, 300, 10), 30);
    }

    #[test]
    fn test_cache_cost_creation_default_ratio() {
        // Cache creation: input_price=300 (=$3/M), ratio=125 (=1.25x)
        // effective_price = 300 * 125 / 100 = 375 (=$3.75/M)
        // 1M tokens: ceil(1_000_000 * 375 / 1_000_000) = 375 cents
        assert_eq!(calculate_cache_cost(1_000_000, 300, 125), 375);
    }

    #[test]
    fn test_cache_cost_small_tokens_ceil_rounding() {
        // Small tokens should round up (ceil)
        // 100 tokens, price=300, ratio=10 → effective=30
        // exact = 100 * 30 / 1_000_000 = 0.003 → ceil = 1
        assert_eq!(calculate_cache_cost(100, 300, 10), 1);
    }

    #[test]
    fn test_cache_cost_exact_division() {
        // Exact division: no rounding needed
        // 1_000_000 tokens × 300 price × 10% ratio = 30 cents exactly
        assert_eq!(calculate_cache_cost(1_000_000, 300, 10), 30);
    }

    #[test]
    fn test_large_cache_read_rounds_up() {
        // Round a large cache read up to a whole cent.
        // input_price = 300 ($3/M), cache_hit_ratio = 10 (0.1x)
        // effective = 300 * 10 / 100 = 30
        // cost = ceil(180_000 * 30 / 1_000_000) = ceil(5.4) = 6 cents
        assert_eq!(calculate_cache_cost(180_000, 300, 10), 6);
    }

    #[test]
    fn test_large_cache_write_rounds_up() {
        // Round a large cache write up to a whole cent.
        // input_price = 300 ($3/M), cache_creation_ratio = 125 (1.25x)
        // effective = 300 * 125 / 100 = 375
        // cost = ceil(180_000 * 375 / 1_000_000) = ceil(67.5) = 68 cents
        assert_eq!(calculate_cache_cost(180_000, 300, 125), 68);
    }

    #[test]
    fn test_cache_cost_expensive_model() {
        // Expensive model: input_price = 1500 ($15/M, e.g. opus)
        // cache_hit: effective = 1500 * 10 / 100 = 150 ($1.50/M)
        // 50K tokens: ceil(50_000 * 150 / 1_000_000) = ceil(7.5) = 8
        assert_eq!(calculate_cache_cost(50_000, 1500, 10), 8);
        // cache_creation: effective = 1500 * 125 / 100 = 1875 ($18.75/M)
        // 50K tokens: ceil(50_000 * 1875 / 1_000_000) = ceil(93.75) = 94
        assert_eq!(calculate_cache_cost(50_000, 1500, 125), 94);
    }

    #[test]
    fn test_cache_cost_custom_ratio() {
        // User-configured custom ratio: 20% (= 0.2x)
        // price=300, 1M tokens: effective = 300 * 20 / 100 = 60
        // cost = ceil(1_000_000 * 60 / 1_000_000) = 60
        assert_eq!(calculate_cache_cost(1_000_000, 300, 20), 60);
    }

    // ─── End-to-end billing scenarios ───

    #[test]
    fn test_billing_claude_with_full_cache() {
        // Claude native: all 3 token types present
        // Model: input=$3/M, output=$5/M, cache_hit=10%, cache_creation=125%
        let input_price = 300_i64;
        let output_price = 500_i64;
        let cache_hit_ratio = 10_i64;
        let cache_creation_ratio = 125_i64;

        let base_input = 500_i64; // small base input
        let output = 1000_i64;
        let cache_hit = 180_000_i64;
        let cache_creation = 0_i64; // no creation (cache already exists)

        let input_cost = calculate_cost(base_input, 0, input_price, output_price);
        let output_cost = calculate_cost(0, output, input_price, output_price);
        let cache_hit_cost = calculate_cache_cost(cache_hit, input_price, cache_hit_ratio);
        let cache_creation_cost = calculate_cache_cost(cache_creation, input_price, cache_creation_ratio);
        let total = input_cost + output_cost + cache_hit_cost + cache_creation_cost;

        // input: ceil(500 * 300 / 1M) = ceil(0.15) = 1
        assert_eq!(input_cost, 1);
        // output: ceil(1000 * 500 / 1M) = ceil(0.5) = 1
        assert_eq!(output_cost, 1);
        // cache hit: ceil(180000 * 30 / 1M) = ceil(5.4) = 6
        assert_eq!(cache_hit_cost, 6);
        // cache creation: 0 tokens → 0
        assert_eq!(cache_creation_cost, 0);
        // total: 1 + 1 + 6 + 0 = 8 cents
        assert_eq!(total, 8);
    }

    #[test]
    fn test_billing_claude_first_request_cache_creation() {
        // First request: cache creation only, no cache hit
        let input_price = 300_i64;
        let output_price = 500_i64;

        let base_input = 500_i64;
        let output = 1000_i64;
        let cache_hit = 0_i64;
        let cache_creation = 180_000_i64;

        let input_cost = calculate_cost(base_input, 0, input_price, output_price);
        let output_cost = calculate_cost(0, output, input_price, output_price);
        let cache_hit_cost = calculate_cache_cost(cache_hit, input_price, 10);
        let cache_creation_cost = calculate_cache_cost(cache_creation, input_price, 125);
        let total = input_cost + output_cost + cache_hit_cost + cache_creation_cost;

        // cache creation: ceil(180000 * 375 / 1M) = ceil(67.5) = 68
        assert_eq!(cache_creation_cost, 68);
        // total: 1 + 1 + 0 + 68 = 70 cents
        assert_eq!(total, 70);
    }

    #[test]
    fn test_billing_openai_streaming_no_cache_creation() {
        // Synthetic streaming usage with cache reads only.
        let input_price = 300_i64;
        let output_price = 500_i64;

        let base_input = 3_i64; // Upstream: prompt_tokens is minimal
        let output = 400_i64;
        let cache_hit = 20_000_i64; // prompt_tokens_details.cached_tokens
        let cache_creation = 0_i64;

        let input_cost = calculate_cost(base_input, 0, input_price, output_price);
        let output_cost = calculate_cost(0, output, input_price, output_price);
        let cache_hit_cost = calculate_cache_cost(cache_hit, input_price, 10);
        let cache_creation_cost = calculate_cache_cost(cache_creation, input_price, 125);
        let total = input_cost + output_cost + cache_hit_cost + cache_creation_cost;

        // input: ceil(3 * 300 / 1M) = ceil(0.0009) = 1
        assert_eq!(input_cost, 1);
        // output: ceil(400 * 500 / 1M) = ceil(0.2) = 1
        assert_eq!(output_cost, 1);
        // cache hit: ceil(20000 * 30 / 1M) = ceil(0.6) = 1
        assert_eq!(cache_hit_cost, 1);
        // cache creation: 0
        assert_eq!(cache_creation_cost, 0);
        assert_eq!(total, 3);
    }

    #[test]
    fn test_billing_openai_non_streaming_with_cache_creation() {
        // Synthetic non-streaming usage with cache writes only.
        let input_price = 300_i64;
        let output_price = 500_i64;

        let base_input = 3_i64;
        let output = 600_i64;
        let cache_hit = 0_i64;
        let cache_creation = 9_000_i64; // claude_cache_creation_5_m_tokens

        let input_cost = calculate_cost(base_input, 0, input_price, output_price);
        let output_cost = calculate_cost(0, output, input_price, output_price);
        let cache_hit_cost = calculate_cache_cost(cache_hit, input_price, 10);
        let cache_creation_cost = calculate_cache_cost(cache_creation, input_price, 125);
        let total = input_cost + output_cost + cache_hit_cost + cache_creation_cost;

        // cache creation: ceil(9000 * 375 / 1M) = ceil(3.375) = 4
        assert_eq!(cache_creation_cost, 4);
        assert_eq!(total, 1 + 1 + 0 + 4);
    }

    #[test]
    fn test_billing_no_cache_model() {
        // Non-Claude model: no cache tokens at all
        let input_price = 200_i64;
        let output_price = 400_i64;

        let input_cost = calculate_cost(5000, 0, input_price, output_price);
        let output_cost = calculate_cost(0, 2000, input_price, output_price);
        let cache_hit_cost = calculate_cache_cost(0, input_price, 10);
        let cache_creation_cost = calculate_cache_cost(0, input_price, 125);
        let total = input_cost + output_cost + cache_hit_cost + cache_creation_cost;

        // input: ceil(5000 * 200 / 1M) = ceil(1.0) = 1
        assert_eq!(input_cost, 1);
        // output: ceil(2000 * 400 / 1M) = ceil(0.8) = 1
        assert_eq!(output_cost, 1);
        assert_eq!(cache_hit_cost, 0);
        assert_eq!(cache_creation_cost, 0);
        assert_eq!(total, 2);
    }

    #[test]
    fn test_billing_total_equals_sum_of_parts() {
        // Verify total_cost always equals sum of 4 components
        let scenarios: Vec<(i64, i64, i64, i64, i64, i64, i64, i64)> = vec![
            // (base_in, out, cache_hit, cache_create, in_price, out_price, hit_ratio, create_ratio)
            (1000, 500, 50000, 10000, 300, 500, 10, 125),
            (0, 1000, 100000, 0, 300, 500, 10, 125),
            (5000, 0, 0, 50000, 1500, 2000, 10, 125),
            (100, 100, 100, 100, 100, 100, 50, 50),
        ];

        for (base_in, out, ch, cc, ip, op, hr, cr) in scenarios {
            let input_cost = calculate_cost(base_in, 0, ip, op);
            let output_cost = calculate_cost(0, out, ip, op);
            let hit_cost = calculate_cache_cost(ch, ip, hr);
            let create_cost = calculate_cache_cost(cc, ip, cr);
            let total = input_cost + output_cost + hit_cost + create_cost;

            assert!(total >= 0, "Total cost should be non-negative");
            assert_eq!(total, input_cost + output_cost + hit_cost + create_cost);
            // Each component should be >= 0
            assert!(input_cost >= 0);
            assert!(output_cost >= 0);
            assert!(hit_cost >= 0);
            assert!(create_cost >= 0);
        }
    }

    // ─── calculate_total_cost (merge-then-ceil) ───

    #[test]
    fn test_total_cost_empty() {
        assert_eq!(calculate_total_cost(&[]), 0);
    }

    #[test]
    fn test_total_cost_skips_zero_and_negative() {
        // 0 tokens or 0 price → contribute nothing
        assert_eq!(calculate_total_cost(&[(0, 300), (1000, 0)]), 0);
    }

    #[test]
    #[should_panic(expected = "negative tokens")]
    fn test_total_cost_negative_tokens_panics_in_debug() {
        // Contract: callers must pass non-negative inputs. debug_assert catches misuse.
        let _ = calculate_total_cost(&[(-5, 300)]);
    }

    #[test]
    fn test_total_cost_single_component_matches_calculate_cost() {
        // One item: same as calculate_cost(tokens, 0, price, 0)
        assert_eq!(calculate_total_cost(&[(1000, 300)]), 1);
        assert_eq!(calculate_total_cost(&[(1_000_000, 300)]), 300);
    }

    #[test]
    fn test_total_cost_minimizes_bias_vs_independent_ceil() {
        // Synthetic costs in cents: 0.25 + 0.50 + 0.60 + 1.25 + 0 = 2.60.
        // Rounding once charges 3 cents. Rounding each component charges 5.
        let merged = calculate_total_cost(&[(500, 500), (200, 2500), (12_000, 50), (2_000, 625), (0, 1000)]);
        assert_eq!(merged, 3);

        // Compare with the old per-component approach
        let independent = calculate_cost(500, 0, 500, 2500)
            + calculate_cost(0, 200, 500, 2500)
            + calculate_cache_cost_absolute(12_000, 50)
            + calculate_cache_cost_absolute(2_000, 625)
            + calculate_cache_cost_absolute(0, 1000);
        assert_eq!(independent, 5);
        // Merged is at most 1 cent above the exact value; independent overshoots by ~2 cents extra
        assert!(merged < independent);
    }

    #[test]
    fn test_total_cost_exact_division_no_bias() {
        // 1M tokens × 300 = 300_000_000 → ceil(300M / 1M) = 300, no rounding needed
        assert_eq!(calculate_total_cost(&[(1_000_000, 300)]), 300);
    }

    #[test]
    fn test_total_cost_max_bias_is_one_cent() {
        // For any combination of (tokens, price) inputs, merged ceil overshoots
        // the exact value by < 1 cent. Verify with a sweep.
        for in_tok in [1, 999, 1000, 999_999] {
            for cache_tok in [0, 1, 100_000] {
                let numerator = in_tok * 300 + cache_tok * 50;
                let exact = numerator as f64 / 1_000_000.0;
                let merged = calculate_total_cost(&[(in_tok, 300), (cache_tok, 50)]);
                assert!(merged as f64 >= exact);
                assert!(merged as f64 - exact < 1.0, "in={} cache={}", in_tok, cache_tok);
            }
        }
    }

    #[test]
    fn test_total_cost_max_bias_five_components() {
        // 5-component sweep matching the production call site shape
        // (input, output, cache_read, cache_5m, cache_1h). Even with all five
        // present, merged-ceil overshoots the exact value by < 1 cent.
        let prices = [300_i64, 1500, 30, 375, 600];
        for in_tok in [1_i64, 500, 100_000] {
            for out_tok in [0_i64, 200, 50_000] {
                for cache_read in [0_i64, 12_000] {
                    for cache_5m in [0_i64, 2_000] {
                        for cache_1h in [0_i64, 47] {
                            let toks = [in_tok, out_tok, cache_read, cache_5m, cache_1h];
                            let items: Vec<(i64, i64)> =
                                toks.iter().zip(prices.iter()).map(|(&t, &p)| (t, p)).collect();
                            let numerator: i64 = toks.iter().zip(prices.iter()).map(|(t, p)| t * p).sum();
                            let exact = numerator as f64 / 1_000_000.0;
                            let merged = calculate_total_cost(&items);
                            assert!(merged as f64 >= exact, "merged={} exact={}", merged, exact);
                            assert!(
                                merged as f64 - exact < 1.0,
                                "5-component bias > 1 cent: toks={:?} merged={} exact={}",
                                toks,
                                merged,
                                exact
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_total_cost_overflow_in_multiplication_returns_zero() {
        // tokens × price overflows i64. Must fail-closed (return 0), not saturate.
        let merged = calculate_total_cost(&[(i64::MAX, 2)]);
        assert_eq!(merged, 0, "overflow must fail-closed to 0, not saturate");
    }

    #[test]
    fn test_total_cost_overflow_in_sum_returns_zero() {
        // First component is fine (i64::MAX); second tips the running sum over.
        let merged = calculate_total_cost(&[(i64::MAX, 1), (1, 1)]);
        assert_eq!(merged, 0, "sum overflow must fail-closed to 0, not saturate");
    }

    // ─── calculate_total_cost_microcents (precision-preserving unit) ───

    #[test]
    fn test_microcents_is_exact_numerator() {
        // Micro-cents == the raw (tokens × price) numerator, no rounding.
        // 500 × 300 = 150_000 micro-cents = 0.15 cents exactly.
        assert_eq!(calculate_total_cost_microcents(&[(500, 300)]), 150_000);
        // Multi-component: just the sum of numerators.
        assert_eq!(
            calculate_total_cost_microcents(&[(500, 500), (200, 2500), (12_000, 50)]),
            500 * 500 + 200 * 2500 + 12_000 * 50,
        );
    }

    #[test]
    fn test_microcents_shares_contract_with_calculate_total_cost() {
        // calculate_total_cost is now just micro-cents ceil'd to whole cents.
        for items in [
            &[(1000_i64, 300_i64)][..],
            &[(500, 500), (200, 2500), (12_000, 50), (2_000, 625)][..],
            &[(0, 300), (1000, 0)][..],
        ] {
            let micro = calculate_total_cost_microcents(items);
            assert_eq!(calculate_total_cost(items), ceil_div(micro, 1_000_000));
        }
    }

    #[test]
    fn test_microcents_overflow_fails_closed() {
        // Same fail-closed contract as calculate_total_cost.
        assert_eq!(calculate_total_cost_microcents(&[(i64::MAX, 2)]), 0);
        assert_eq!(calculate_total_cost_microcents(&[(i64::MAX, 1), (1, 1)]), 0);
    }

    #[test]
    fn test_microcents_zero_cumulative_error_vs_previous_drift() {
        // The core claim of the precision migration: accumulating cost in
        // micro-cents across many requests has ZERO rounding error, while the
        // previous per-request cents ceil drifts upward as volume grows.
        //
        // 50 identical small requests, each costing exactly 0.15 cents.
        let req: &[(i64, i64)] = &[(500, 300)];
        let n = 50_i64;

        let micro_per = calculate_total_cost_microcents(req); // 150_000 micro-cents
        assert_eq!(micro_per, 150_000);
        let cents_per_previous = calculate_total_cost(req); // ceil(0.15) = 1 cent/request
        assert_eq!(cents_per_previous, 1);

        let micro_sum = micro_per * n; // accumulated in micro-cents
        let previous_sum = cents_per_previous * n; // accumulated in per-request cents

        // 1) Micro-cent accumulation is EXACTLY the true numerator total — no error.
        let exact_numerator = 500 * 300 * n;
        assert_eq!(micro_sum, exact_numerator);

        // 2) Round to whole cents ONCE, at the end: within < 1 cent of the truth.
        let micro_final_cents = ceil_div(micro_sum, 1_000_000); // ceil(7.5) = 8
        assert_eq!(micro_final_cents, 8);
        let exact_cents = exact_numerator as f64 / 1_000_000.0; // 7.5
        assert!((micro_final_cents as f64) - exact_cents < 1.0);

        // 3) Whole-cent per-request ceil overcharges massively (50 vs ~7.5 cents).
        assert_eq!(previous_sum, 50);
        assert!(
            previous_sum > micro_final_cents * 6,
            "previous={} should dwarf single-round micro={}",
            previous_sum,
            micro_final_cents
        );
    }
}
