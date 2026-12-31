use serde::{Deserialize, Serialize};

// ─────────────────────────────────────────────
// OpenAI Responses Request (minimal parse for proxy)
// ─────────────────────────────────────────────

/// Minimal parse of OpenAI Responses API request.
/// Only fields needed for routing and billing are deserialized;
/// everything else flows through `extra` via `serde(flatten)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenAIResponsesRequest {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<serde_json::Value>,
    /// Pass-through for every other field (`instructions`, `tools`, `reasoning`,
    /// `previous_response_id`, `store`, `metadata`, etc.).
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

// ─────────────────────────────────────────────
// OpenAI Responses Usage (for billing extraction)
// ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OpenAIResponsesUsage {
    #[serde(default)]
    pub input_tokens: i32,
    #[serde(default)]
    pub output_tokens: i32,
    #[serde(default)]
    pub total_tokens: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens_details: Option<InputTokensDetails>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens_details: Option<OutputTokensDetails>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InputTokensDetails {
    #[serde(default)]
    pub cached_tokens: i32,
    /// Some upstreams report cache writes without a TTL breakdown.
    /// Bill these writes at the 5-minute rate.
    #[serde(default)]
    pub cache_write_tokens: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OutputTokensDetails {
    #[serde(default)]
    pub reasoning_tokens: i32,
}

impl OpenAIResponsesUsage {
    /// Total cached (cache-hit) input tokens.
    pub fn get_cache_hit_tokens(&self) -> i32 {
        self.input_tokens_details
            .as_ref()
            .map(|d| d.cached_tokens)
            .unwrap_or(0)
    }

    /// Cache-creation (write) tokens. No 5m/1h split in this format → treated as 5m.
    pub fn get_cache_creation_tokens(&self) -> i32 {
        self.input_tokens_details
            .as_ref()
            .map(|d| d.cache_write_tokens)
            .unwrap_or(0)
    }

    /// Base input tokens excluding cached and cache-write portions.
    /// OpenAI's `input_tokens` includes both; billing them again as input
    /// would double-charge. Clamped at 0 for anomalous upstreams.
    pub fn get_base_input_tokens(&self) -> i32 {
        (self.input_tokens - self.get_cache_hit_tokens() - self.get_cache_creation_tokens()).max(0)
    }

    /// Output tokens (reasoning tokens are counted in this; we bill the full count).
    pub fn get_output_tokens(&self) -> i32 {
        self.output_tokens
    }

    /// Reasoning tokens (informational only, already counted in output_tokens).
    pub fn get_reasoning_tokens(&self) -> i32 {
        self.output_tokens_details
            .as_ref()
            .map(|d| d.reasoning_tokens)
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ─── OpenAIResponsesRequest Deserialization ───

    #[test]
    fn test_deserialize_minimal_request() {
        let json = r#"{"model":"gpt-5","input":"Hello"}"#;
        let req: OpenAIResponsesRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.model, "gpt-5");
        assert_eq!(req.stream, None);
        assert_eq!(req.input.as_ref().unwrap().as_str(), Some("Hello"));
    }

    #[test]
    fn test_deserialize_streaming_with_flattened_extras() {
        let json = r#"{
            "model":"gpt-5",
            "stream":true,
            "input":[{"role":"user","content":[{"type":"input_text","text":"Hi"}]}],
            "instructions":"You are a coding assistant.",
            "reasoning":{"effort":"high"},
            "max_output_tokens":4096,
            "tools":[{"type":"function","function":{"name":"shell","description":"run cmd"}}]
        }"#;
        let req: OpenAIResponsesRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.model, "gpt-5");
        assert_eq!(req.stream, Some(true));
        assert!(req.input.as_ref().unwrap().is_array());
        // The unmodeled fields must round-trip via `extra`
        assert!(req.extra.contains_key("instructions"));
        assert!(req.extra.contains_key("reasoning"));
        assert!(req.extra.contains_key("max_output_tokens"));
        assert!(req.extra.contains_key("tools"));
    }

    #[test]
    fn test_serialize_roundtrip_preserves_unknown_fields() {
        let json = r#"{"model":"gpt-5","input":"Hi","previous_response_id":"resp_xyz","store":false,"metadata":{"k":"v"}}"#;
        let req: OpenAIResponsesRequest = serde_json::from_str(json).unwrap();
        let v = serde_json::to_value(&req).unwrap();
        assert_eq!(v.get("model").and_then(|x| x.as_str()), Some("gpt-5"));
        assert_eq!(
            v.get("previous_response_id").and_then(|x| x.as_str()),
            Some("resp_xyz")
        );
        assert_eq!(v.get("store").and_then(|x| x.as_bool()), Some(false));
        assert_eq!(
            v.get("metadata")
                .and_then(|x| x.get("k"))
                .and_then(|x| x.as_str()),
            Some("v")
        );
    }

    // ─── OpenAIResponsesUsage ───

    #[test]
    fn test_usage_basic() {
        let json = r#"{"input_tokens":100,"output_tokens":50,"total_tokens":150}"#;
        let u: OpenAIResponsesUsage = serde_json::from_str(json).unwrap();
        assert_eq!(u.get_base_input_tokens(), 100);
        assert_eq!(u.get_cache_hit_tokens(), 0);
        assert_eq!(u.get_output_tokens(), 50);
        assert_eq!(u.get_reasoning_tokens(), 0);
    }

    #[test]
    fn test_usage_with_cached_tokens_split_correctly() {
        let json = r#"{
            "input_tokens":130,
            "output_tokens":50,
            "total_tokens":180,
            "input_tokens_details":{"cached_tokens":30},
            "output_tokens_details":{"reasoning_tokens":10}
        }"#;
        let u: OpenAIResponsesUsage = serde_json::from_str(json).unwrap();
        // OpenAI input_tokens=130 includes the 30 cached, so base = 100
        assert_eq!(u.get_base_input_tokens(), 100);
        assert_eq!(u.get_cache_hit_tokens(), 30);
        assert_eq!(u.get_output_tokens(), 50);
        assert_eq!(u.get_reasoning_tokens(), 10);
    }

    #[test]
    fn test_usage_cached_equals_total_input() {
        // Edge case: every input token came from cache
        let json = r#"{
            "input_tokens":50,
            "output_tokens":10,
            "total_tokens":60,
            "input_tokens_details":{"cached_tokens":50}
        }"#;
        let u: OpenAIResponsesUsage = serde_json::from_str(json).unwrap();
        assert_eq!(u.get_base_input_tokens(), 0);
        assert_eq!(u.get_cache_hit_tokens(), 50);
    }

    #[test]
    fn test_usage_subtracts_cache_reads_and_writes_once() {
        // Synthetic input: 50 fresh tokens, 100 cache reads and 250 writes.
        let json = r#"{
            "input_tokens": 400,
            "input_tokens_details": {"cached_tokens": 100, "cache_write_tokens": 250},
            "output_tokens": 60,
            "output_tokens_details": {"reasoning_tokens": 0},
            "total_tokens": 460
        }"#;
        let u: OpenAIResponsesUsage = serde_json::from_str(json).unwrap();
        assert_eq!(u.get_cache_hit_tokens(), 100);
        assert_eq!(u.get_cache_creation_tokens(), 250);
        assert_eq!(u.get_base_input_tokens(), 50);
        assert_eq!(u.get_output_tokens(), 60);
    }

    #[test]
    fn test_usage_cache_write_clamps_base_input() {
        // Anomalous upstream where cached + write exceeds input_tokens → clamp 0.
        let json = r#"{
            "input_tokens": 100,
            "input_tokens_details": {"cached_tokens": 80, "cache_write_tokens": 50},
            "output_tokens": 1,
            "total_tokens": 101
        }"#;
        let u: OpenAIResponsesUsage = serde_json::from_str(json).unwrap();
        assert_eq!(u.get_base_input_tokens(), 0);
    }

    #[test]
    fn test_usage_defaults_when_missing() {
        let u: OpenAIResponsesUsage = serde_json::from_str("{}").unwrap();
        assert_eq!(u.get_base_input_tokens(), 0);
        assert_eq!(u.get_output_tokens(), 0);
        assert_eq!(u.get_cache_hit_tokens(), 0);
    }
}
