use serde::{Deserialize, Serialize};

// ─────────────────────────────────────────────
// Chat Completion Request
// ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<Message>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_options: Option<StreamOptions>,
    /// Pass-through all additional fields to upstream unchanged.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<serde_json::Value>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamOptions {
    #[serde(default)]
    pub include_usage: bool,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

// ─────────────────────────────────────────────
// Chat Completion Response
// ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatCompletionResponse {
    pub id: String,
    pub object: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<i64>,
    pub model: String,
    #[serde(default)]
    pub choices: Vec<Choice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Choice {
    pub index: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<Message>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<Message>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Usage {
    #[serde(default)]
    pub prompt_tokens: i32,
    #[serde(default)]
    pub completion_tokens: i32,
    #[serde(default)]
    pub total_tokens: i32,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Usage {
    /// Total input tokens including cache tokens from upstream (for backward compat / metrics).
    pub fn get_input_tokens(&self) -> i32 {
        self.get_base_input_tokens() + self.get_cache_hit_tokens() + self.get_cache_creation_tokens()
    }
    /// Base input tokens only (prompt_tokens, excludes cache).
    pub fn get_base_input_tokens(&self) -> i32 {
        self.prompt_tokens
    }
    /// Non-cached input tokens for billing/storage.
    ///
    /// Cache reads and writes are included in `prompt_tokens`. Subtract them
    /// before billing the remaining input, clamping inconsistent counts to zero.
    /// See also `OpenAIResponsesUsage::get_base_input_tokens`.
    pub fn get_non_cached_input_tokens(&self) -> i32 {
        let cache = self.get_cache_hit_tokens()
            + self.get_cache_creation_5m_tokens()
            + self.get_cache_creation_1h_tokens();
        (self.prompt_tokens - cache).max(0)
    }
    /// Cache hit (read) tokens from upstream.
    ///
    /// NOTE: the gateway also mirrors `cache_read_input_tokens` /
    /// `cache_creation_input_tokens` at the usage ROOT (they land in `extra`).
    /// Those are aliases of the prompt_tokens_details values and are
    /// intentionally ignored — adding a root-level fallback would double-count.
    pub fn get_cache_hit_tokens(&self) -> i32 {
        self.extra
            .get("prompt_tokens_details")
            .and_then(|v| v.get("cached_tokens"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32
    }
    /// Cache creation (write) tokens from upstream.
    pub fn get_cache_creation_tokens(&self) -> i32 {
        self.get_cache_creation_5m_tokens() + self.get_cache_creation_1h_tokens()
    }
    /// 5-minute TTL cache creation tokens.
    ///
    /// Prefer the explicit 5-minute count, then the nested TTL breakdown.
    /// Treat an unsplit cache write total as 5-minute usage.
    pub fn get_cache_creation_5m_tokens(&self) -> i32 {
        // First non-zero wins: gateways may emit the claude_* field as 0
        // alongside a positive value in prompt_tokens_details.
        let claude = self
            .extra
            .get("claude_cache_creation_5_m_tokens")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
        if claude > 0 {
            return claude;
        }
        let details = self.extra.get("prompt_tokens_details");
        // The flat cache_creation_input_tokens is the TOTAL (5m + 1h); when
        // the nested split object is present it is authoritative (even if its
        // 5m value is 0) — falling through to the flat total would double-count
        // against the 1h getter.
        if let Some(cc) = details.and_then(|d| d.get("cache_creation")) {
            return cc
                .get("ephemeral_5m_input_tokens")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32;
        }
        details
            .and_then(|d| d.get("cache_creation_input_tokens"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32
    }
    /// 1-hour TTL cache creation tokens.
    pub fn get_cache_creation_1h_tokens(&self) -> i32 {
        let claude = self
            .extra
            .get("claude_cache_creation_1_h_tokens")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
        if claude > 0 {
            return claude;
        }
        self.extra
            .get("prompt_tokens_details")
            .and_then(|d| d.get("cache_creation"))
            .and_then(|c| c.get("ephemeral_1h_input_tokens"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32
    }
    pub fn get_output_tokens(&self) -> i32 {
        self.completion_tokens
    }
}

// ─────────────────────────────────────────────
// Embeddings
// ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingRequest {
    pub model: String,
    pub input: serde_json::Value,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingResponse {
    pub object: String,
    pub data: Vec<serde_json::Value>,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<EmbeddingUsage>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EmbeddingUsage {
    #[serde(default)]
    pub prompt_tokens: i32,
    #[serde(default)]
    pub total_tokens: i32,
}

// ─────────────────────────────────────────────
// Completions (previous)
// ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletionRequest {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream_options: Option<StreamOptions>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

// ─────────────────────────────────────────────
// Model List
// ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelListResponse {
    pub object: String,
    pub data: Vec<ModelObject>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelObject {
    pub id: String,
    pub object: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<i64>,
    pub owned_by: String,
}

// ─────────────────────────────────────────────
// SSE stream chunk (partial response)
// ─────────────────────────────────────────────

/// Represents a single SSE `data:` payload during streaming.
/// Re-uses ChatCompletionResponse structure; during streaming,
/// `choices[].delta` is populated instead of `choices[].message`.
pub type StreamChunk = ChatCompletionResponse;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_usage_basic() {
        let json = r#"{"prompt_tokens": 100, "completion_tokens": 50, "total_tokens": 150}"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_input_tokens(), 100);
        assert_eq!(usage.get_output_tokens(), 50);
    }

    #[test]
    fn test_usage_with_claude_cache_tokens() {
        // The upstream gateway adds claude_cache_creation_*_tokens in OpenAI format
        let json = r#"{
            "prompt_tokens": 3,
            "completion_tokens": 600,
            "total_tokens": 603,
            "claude_cache_creation_5_m_tokens": 9000,
            "claude_cache_creation_1_h_tokens": 0
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.prompt_tokens, 3);
        // get_input_tokens includes cache creation tokens
        assert_eq!(usage.get_input_tokens(), 3 + 9000); // 9003
        assert_eq!(usage.get_output_tokens(), 600);
    }

    #[test]
    fn test_usage_with_both_cache_tiers() {
        let json = r#"{
            "prompt_tokens": 5,
            "completion_tokens": 100,
            "total_tokens": 105,
            "claude_cache_creation_5_m_tokens": 2000,
            "claude_cache_creation_1_h_tokens": 3000
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_input_tokens(), 5 + 2000 + 3000); // 5005
    }

    #[test]
    fn test_usage_no_cache_tokens() {
        // Standard OpenAI response without cache fields
        let json = r#"{"prompt_tokens": 50, "completion_tokens": 20, "total_tokens": 70}"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_input_tokens(), 50);
    }

    #[test]
    fn test_usage_zero_cache_tokens() {
        // Cache fields present but zero
        let json = r#"{
            "prompt_tokens": 1,
            "completion_tokens": 525,
            "total_tokens": 526,
            "claude_cache_creation_5_m_tokens": 0,
            "claude_cache_creation_1_h_tokens": 0
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_input_tokens(), 1);
    }

    #[test]
    fn test_non_cached_input_nearly_all_cached() {
        // Synthetic prompt with 20 fresh tokens and 980 cache hits.
        let json = r#"{
            "prompt_tokens": 1000,
            "completion_tokens": 50,
            "total_tokens": 1050,
            "prompt_tokens_details": {"cached_tokens": 980}
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_cache_hit_tokens(), 980);
        assert_eq!(usage.get_non_cached_input_tokens(), 20);
    }

    #[test]
    fn test_non_cached_input_partial_cache_hit() {
        // A partial hit leaves one quarter of the input at the base rate.
        let json = r#"{
            "prompt_tokens": 800,
            "completion_tokens": 40,
            "total_tokens": 840,
            "prompt_tokens_details": {"cached_tokens": 600}
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_non_cached_input_tokens(), 200);
    }

    #[test]
    fn test_non_cached_input_subtracts_cache_creation() {
        let json = r#"{
            "prompt_tokens": 1000,
            "completion_tokens": 10,
            "total_tokens": 1010,
            "prompt_tokens_details": {"cached_tokens": 200},
            "claude_cache_creation_5_m_tokens": 50,
            "claude_cache_creation_1_h_tokens": 30
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_non_cached_input_tokens(), 720); // 1000 - 200 - 50 - 30
    }

    #[test]
    fn test_cache_creation_fallback_nested_ephemeral() {
        // Upstreams that report the cache-write split only under
        // prompt_tokens_details.cache_creation.ephemeral_* (no claude_* fields).
        let json = r#"{
            "prompt_tokens": 1000,
            "completion_tokens": 10,
            "total_tokens": 1010,
            "prompt_tokens_details": {
                "cached_tokens": 200,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 120,
                    "ephemeral_1h_input_tokens": 80
                }
            }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_cache_creation_5m_tokens(), 120);
        assert_eq!(usage.get_cache_creation_1h_tokens(), 80);
        assert_eq!(usage.get_non_cached_input_tokens(), 600); // 1000 - 200 - 120 - 80
    }

    #[test]
    fn test_cache_creation_fallback_flat_details_field() {
        // Flat prompt_tokens_details.cache_creation_input_tokens with no
        // 5m/1h split: treated as 5m cache creation.
        let json = r#"{
            "prompt_tokens": 1000,
            "completion_tokens": 10,
            "total_tokens": 1010,
            "prompt_tokens_details": {
                "cached_tokens": 100,
                "cache_creation_input_tokens": 300
            }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_cache_creation_5m_tokens(), 300);
        assert_eq!(usage.get_cache_creation_1h_tokens(), 0);
    }

    #[test]
    fn test_cache_creation_claude_fields_take_precedence() {
        let json = r#"{
            "prompt_tokens": 1000,
            "completion_tokens": 10,
            "total_tokens": 1010,
            "claude_cache_creation_5_m_tokens": 50,
            "claude_cache_creation_1_h_tokens": 30,
            "prompt_tokens_details": {
                "cache_creation_input_tokens": 300,
                "cache_creation": {"ephemeral_5m_input_tokens": 120}
            }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_cache_creation_5m_tokens(), 50);
        assert_eq!(usage.get_cache_creation_1h_tokens(), 30);
    }

    #[test]
    fn test_cache_creation_flat_total_with_1h_only_split_no_double_count() {
        // Flat cache_creation_input_tokens is the TOTAL (5m + 1h). When the
        // nested split is present and all-1h, the flat total must not also be
        // returned as 5m (would double-bill and over-subtract from input).
        let json = r#"{
            "prompt_tokens": 1000,
            "completion_tokens": 10,
            "total_tokens": 1010,
            "prompt_tokens_details": {
                "cached_tokens": 200,
                "cache_creation_input_tokens": 100,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 0,
                    "ephemeral_1h_input_tokens": 100
                }
            }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_cache_creation_5m_tokens(), 0);
        assert_eq!(usage.get_cache_creation_1h_tokens(), 100);
        assert_eq!(usage.get_non_cached_input_tokens(), 700); // 1000 - 200 - 0 - 100
    }

    #[test]
    fn test_cache_creation_zero_claude_field_does_not_mask_details() {
        // A gateway may emit claude_* = 0 alongside a positive count in
        // prompt_tokens_details — zero must fall through, not mask.
        let json = r#"{
            "prompt_tokens": 1000,
            "completion_tokens": 10,
            "total_tokens": 1010,
            "claude_cache_creation_5_m_tokens": 0,
            "claude_cache_creation_1_h_tokens": 0,
            "prompt_tokens_details": {
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 120,
                    "ephemeral_1h_input_tokens": 80
                }
            }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_cache_creation_5m_tokens(), 120);
        assert_eq!(usage.get_cache_creation_1h_tokens(), 80);
    }

    #[test]
    fn test_chat_nested_write_and_root_total_count_once() {
        // The root total duplicates the nested write count.
        let json = r#"{
            "prompt_tokens": 250,
            "completion_tokens": 500,
            "total_tokens": 750,
            "prompt_tokens_details": {
                "cache_write_tokens": 200,
                "cache_creation": {"ephemeral_5m_input_tokens": 200, "ephemeral_1h_input_tokens": 0}
            },
            "cache_creation_input_tokens": 200
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_cache_hit_tokens(), 0);
        assert_eq!(usage.get_cache_creation_5m_tokens(), 200);
        assert_eq!(usage.get_cache_creation_1h_tokens(), 0);
        assert_eq!(usage.get_non_cached_input_tokens(), 50); // 250 - 200
    }

    #[test]
    fn test_chat_cache_read_only_with_root_total() {
        let json = r#"{
            "prompt_tokens": 128,
            "completion_tokens": 32,
            "total_tokens": 160,
            "prompt_tokens_details": {"cached_tokens": 120},
            "cache_read_input_tokens": 120
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_cache_hit_tokens(), 120);
        assert_eq!(usage.get_cache_creation_tokens(), 0);
        assert_eq!(usage.get_non_cached_input_tokens(), 8); // 128 - 120
    }

    #[test]
    fn test_chat_short_prompt_without_cache_fields() {
        let json = r#"{"prompt_tokens": 4, "completion_tokens": 64, "total_tokens": 68}"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_cache_hit_tokens(), 0);
        assert_eq!(usage.get_cache_creation_tokens(), 0);
        assert_eq!(usage.get_non_cached_input_tokens(), 4);
    }

    #[test]
    fn test_non_cached_input_no_cache_is_prompt_tokens() {
        let json = r#"{"prompt_tokens": 50, "completion_tokens": 20, "total_tokens": 70}"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_non_cached_input_tokens(), 50);
    }

    #[test]
    fn test_non_cached_input_clamps_when_cache_exceeds_prompt() {
        // Anomalous upstream where prompt_tokens < cached → clamp to 0 (never negative).
        let json = r#"{
            "prompt_tokens": 20,
            "completion_tokens": 10,
            "total_tokens": 30,
            "prompt_tokens_details": {"cached_tokens": 980}
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_non_cached_input_tokens(), 0);
    }

    #[test]
    fn test_usage_with_prompt_tokens_details_cached() {
        // Streaming: cache tokens in prompt_tokens_details.cached_tokens
        let json = r#"{
            "prompt_tokens": 1,
            "completion_tokens": 400,
            "total_tokens": 401,
            "claude_cache_creation_5_m_tokens": 0,
            "claude_cache_creation_1_h_tokens": 0,
            "prompt_tokens_details": {
                "cached_tokens": 20000,
                "text_tokens": 0,
                "audio_tokens": 0,
                "image_tokens": 0
            }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        // 1 (prompt) + 20000 (cached) = 20001
        assert_eq!(usage.get_input_tokens(), 20001);
        assert_eq!(usage.get_output_tokens(), 400);
    }

    #[test]
    fn test_usage_with_both_cache_sources() {
        // Both cache creation and cached_tokens present
        let json = r#"{
            "prompt_tokens": 3,
            "completion_tokens": 100,
            "total_tokens": 103,
            "claude_cache_creation_5_m_tokens": 5000,
            "claude_cache_creation_1_h_tokens": 0,
            "prompt_tokens_details": {
                "cached_tokens": 8000
            }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_input_tokens(), 3 + 5000 + 8000); // 13003
    }

    // ─── Cache token separation tests (OpenAI protocol) ───

    #[test]
    fn test_openai_base_input_is_prompt_tokens() {
        // get_base_input_tokens returns prompt_tokens (Upstream: excludes cache)
        let json = r#"{
            "prompt_tokens": 3,
            "completion_tokens": 500,
            "total_tokens": 503,
            "prompt_tokens_details": { "cached_tokens": 22000 }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 3);
        assert_eq!(usage.get_cache_hit_tokens(), 22000);
        assert_eq!(usage.get_cache_creation_tokens(), 0);
    }

    #[test]
    fn test_openai_streaming_cache_hit_only() {
        // Cache reads are present even when both write counts are zero.
        let json = r#"{
            "prompt_tokens": 1,
            "completion_tokens": 400,
            "total_tokens": 401,
            "claude_cache_creation_5_m_tokens": 0,
            "claude_cache_creation_1_h_tokens": 0,
            "prompt_tokens_details": {
                "cached_tokens": 20000,
                "text_tokens": 0,
                "audio_tokens": 0,
                "image_tokens": 0
            }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 1);
        assert_eq!(usage.get_cache_hit_tokens(), 20000);
        assert_eq!(usage.get_cache_creation_tokens(), 0);
        assert_eq!(usage.get_output_tokens(), 400);
        // Total input = 1 + 20000 + 0
        assert_eq!(usage.get_input_tokens(), 20001);
    }

    #[test]
    fn test_openai_non_streaming_cache_creation() {
        // Non-streaming: cache_creation available
        let json = r#"{
            "prompt_tokens": 3,
            "completion_tokens": 600,
            "total_tokens": 603,
            "claude_cache_creation_5_m_tokens": 9000,
            "claude_cache_creation_1_h_tokens": 0
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 3);
        assert_eq!(usage.get_cache_hit_tokens(), 0);
        assert_eq!(usage.get_cache_creation_tokens(), 9000);
        assert_eq!(usage.get_input_tokens(), 9003);
    }

    #[test]
    fn test_openai_non_streaming_both_cache_tiers() {
        // Non-streaming: both 5m and 1h cache creation tiers
        let json = r#"{
            "prompt_tokens": 5,
            "completion_tokens": 100,
            "total_tokens": 105,
            "claude_cache_creation_5_m_tokens": 2000,
            "claude_cache_creation_1_h_tokens": 3000
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_cache_creation_tokens(), 5000); // 2000 + 3000
    }

    #[test]
    fn test_openai_non_streaming_with_both_cache_hit_and_creation() {
        // Non-streaming: both cache hit and creation present
        let json = r#"{
            "prompt_tokens": 3,
            "completion_tokens": 100,
            "total_tokens": 103,
            "claude_cache_creation_5_m_tokens": 5000,
            "claude_cache_creation_1_h_tokens": 0,
            "prompt_tokens_details": {
                "cached_tokens": 8000
            }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 3);
        assert_eq!(usage.get_cache_hit_tokens(), 8000);
        assert_eq!(usage.get_cache_creation_tokens(), 5000);
        assert_eq!(usage.get_input_tokens(), 13003);
    }

    #[test]
    fn test_openai_no_cache_fields_at_all() {
        // Standard OpenAI response (non-Claude model), no cache fields
        let json = r#"{"prompt_tokens": 500, "completion_tokens": 200, "total_tokens": 700}"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 500);
        assert_eq!(usage.get_cache_hit_tokens(), 0);
        assert_eq!(usage.get_cache_creation_tokens(), 0);
        assert_eq!(usage.get_input_tokens(), 500);
    }

    #[test]
    fn test_openai_cache_fields_all_zero() {
        // All cache fields present but zero
        let json = r#"{
            "prompt_tokens": 100,
            "completion_tokens": 50,
            "total_tokens": 150,
            "claude_cache_creation_5_m_tokens": 0,
            "claude_cache_creation_1_h_tokens": 0,
            "prompt_tokens_details": { "cached_tokens": 0 }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 100);
        assert_eq!(usage.get_cache_hit_tokens(), 0);
        assert_eq!(usage.get_cache_creation_tokens(), 0);
        assert_eq!(usage.get_input_tokens(), 100);
    }

    #[test]
    fn test_openai_three_token_types_sum_correctly() {
        // Verify: get_input_tokens == base + hit + creation
        let json = r#"{
            "prompt_tokens": 10,
            "completion_tokens": 200,
            "total_tokens": 210,
            "claude_cache_creation_5_m_tokens": 4000,
            "claude_cache_creation_1_h_tokens": 1000,
            "prompt_tokens_details": { "cached_tokens": 30000 }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        let sum =
            usage.get_base_input_tokens() + usage.get_cache_hit_tokens() + usage.get_cache_creation_tokens();
        assert_eq!(usage.get_input_tokens(), sum);
        assert_eq!(sum, 10 + 30000 + 5000); // 35010
    }

    #[test]
    fn test_openai_prompt_tokens_details_missing_cached_tokens() {
        // prompt_tokens_details exists but cached_tokens is missing
        let json = r#"{
            "prompt_tokens": 100,
            "completion_tokens": 50,
            "total_tokens": 150,
            "prompt_tokens_details": {
                "text_tokens": 100,
                "audio_tokens": 0,
                "image_tokens": 0
            }
        }"#;
        let usage: Usage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_cache_hit_tokens(), 0);
    }
}
