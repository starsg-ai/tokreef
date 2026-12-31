use serde::{Deserialize, Serialize};

// ─────────────────────────────────────────────
// Claude Messages Request (minimal parse for proxy)
// ─────────────────────────────────────────────

/// Minimal parse of Claude Messages API request.
/// Only fields needed for routing and billing are deserialized;
/// the full body is forwarded to upstream as-is via `serde(flatten)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaudeMessagesRequest {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<bool>,
    #[serde(default)]
    pub messages: Vec<ClaudeMessage>,
    /// Pass-through all additional fields to upstream unchanged.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaudeMessage {
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<serde_json::Value>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

// ─────────────────────────────────────────────
// Claude Usage (for billing extraction)
// ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ClaudeUsage {
    #[serde(default)]
    pub input_tokens: i32,
    #[serde(default)]
    pub output_tokens: i32,
    /// 5-minute TTL cache creation tokens. On the wire this is the total, see
    /// `merge_cache_creation`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_creation_input_tokens: Option<i32>,
    /// 1-hour TTL cache creation tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_creation_input_tokens_1h: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_input_tokens: Option<i32>,
}

impl ClaudeUsage {
    /// Total input tokens including cache reads and creations (for backward compat / metrics).
    pub fn get_input_tokens(&self) -> i32 {
        self.input_tokens
            + self.cache_read_input_tokens.unwrap_or(0)
            + self.cache_creation_input_tokens.unwrap_or(0)
            + self.cache_creation_input_tokens_1h.unwrap_or(0)
    }
    /// Base input tokens only (excludes cache hit and cache creation).
    pub fn get_base_input_tokens(&self) -> i32 {
        self.input_tokens
    }
    /// Cache hit (read) tokens.
    pub fn get_cache_hit_tokens(&self) -> i32 {
        self.cache_read_input_tokens.unwrap_or(0)
    }
    /// 5-minute TTL cache creation tokens.
    pub fn get_cache_creation_tokens(&self) -> i32 {
        self.cache_creation_input_tokens.unwrap_or(0)
    }
    /// 1-hour TTL cache creation tokens.
    pub fn get_cache_creation_1h_tokens(&self) -> i32 {
        self.cache_creation_input_tokens_1h.unwrap_or(0)
    }
    pub fn get_output_tokens(&self) -> i32 {
        self.output_tokens
    }
    /// Merge cache writes from an Anthropic `usage` object.
    ///
    /// `cache_creation_input_tokens` is the total of both lifetimes, and only
    /// the nested `cache_creation` object says how much of it was 1h. Streams
    /// send the split in message_start and may repeat just the total later, so
    /// a bare total never replaces a known 1h amount. All-zero reports carry
    /// no information and are ignored.
    pub fn merge_cache_creation(&mut self, usage: &serde_json::Value) {
        let count = |v: &serde_json::Value| v.as_i64().unwrap_or(0).clamp(0, i32::MAX as i64) as i32;
        let total = count(&usage["cache_creation_input_tokens"]);
        let short = count(&usage["cache_creation"]["ephemeral_5m_input_tokens"]);
        let long = count(&usage["cache_creation"]["ephemeral_1h_input_tokens"]);
        if total == 0 && short == 0 && long == 0 {
            return;
        }
        if short > 0 || long > 0 {
            self.cache_creation_input_tokens_1h = Some(long).filter(|v| *v > 0);
        }
        let rest = total - self.get_cache_creation_1h_tokens();
        self.cache_creation_input_tokens = Some(short.max(rest)).filter(|v| *v > 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ─── ClaudeMessagesRequest Deserialization ───

    #[test]
    fn test_deserialize_minimal_request() {
        let json = r#"{
            "model": "claude-sonnet-4-6",
            "messages": [{"role": "user", "content": "Hello"}]
        }"#;
        let req: ClaudeMessagesRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.model, "claude-sonnet-4-6");
        assert_eq!(req.stream, None);
        assert_eq!(req.messages.len(), 1);
        assert_eq!(req.messages[0].role, "user");
    }

    #[test]
    fn test_deserialize_streaming_request() {
        let json = r#"{
            "model": "claude-opus-4-6",
            "stream": true,
            "max_tokens": 1024,
            "messages": [
                {"role": "user", "content": "Hi"},
                {"role": "assistant", "content": "Hello!"},
                {"role": "user", "content": "How are you?"}
            ]
        }"#;
        let req: ClaudeMessagesRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.model, "claude-opus-4-6");
        assert_eq!(req.stream, Some(true));
        assert_eq!(req.messages.len(), 3);
        // max_tokens should be captured in extra (pass-through)
        assert_eq!(req.extra.get("max_tokens").and_then(|v| v.as_i64()), Some(1024));
    }

    #[test]
    fn test_deserialize_request_with_system_and_tools() {
        let json = r#"{
            "model": "claude-sonnet-4-6",
            "system": "You are a helpful assistant.",
            "messages": [{"role": "user", "content": "Hello"}],
            "max_tokens": 256,
            "temperature": 0.7,
            "tools": [{"name": "get_weather", "description": "Get weather"}],
            "thinking": {"type": "enabled", "budget_tokens": 5000}
        }"#;
        let req: ClaudeMessagesRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.model, "claude-sonnet-4-6");
        // system, max_tokens, temperature, tools, thinking are all in extra
        assert!(req.extra.contains_key("system"));
        assert!(req.extra.contains_key("temperature"));
        assert!(req.extra.contains_key("tools"));
        assert!(req.extra.contains_key("thinking"));
    }

    #[test]
    fn test_deserialize_content_block_array() {
        let json = r#"{
            "model": "claude-sonnet-4-6",
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "text", "text": "What is this?"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "abc"}}
                ]
            }]
        }"#;
        let req: ClaudeMessagesRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.messages.len(), 1);
        let content = req.messages[0].content.as_ref().unwrap();
        assert!(content.is_array());
        assert_eq!(content.as_array().unwrap().len(), 2);
    }

    #[test]
    fn test_serialize_roundtrip_preserves_extra() {
        let json = r#"{"model":"claude-sonnet-4-6","messages":[{"role":"user","content":"Hi"}],"max_tokens":100,"temperature":0.5}"#;
        let req: ClaudeMessagesRequest = serde_json::from_str(json).unwrap();
        let serialized = serde_json::to_value(&req).unwrap();
        // Extra fields should be preserved after roundtrip
        assert_eq!(serialized.get("max_tokens").and_then(|v| v.as_i64()), Some(100));
        assert_eq!(serialized.get("temperature").and_then(|v| v.as_f64()), Some(0.5));
        assert_eq!(serialized.get("model").and_then(|v| v.as_str()), Some("claude-sonnet-4-6"));
    }

    // ─── ClaudeUsage ───

    #[test]
    fn test_deserialize_usage_basic() {
        let json = r#"{"input_tokens": 100, "output_tokens": 50}"#;
        let usage: ClaudeUsage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_input_tokens(), 100);
        assert_eq!(usage.get_output_tokens(), 50);
        assert_eq!(usage.cache_creation_input_tokens, None);
        assert_eq!(usage.cache_read_input_tokens, None);
    }

    #[test]
    fn test_deserialize_usage_with_cache() {
        let json = r#"{
            "input_tokens": 200,
            "output_tokens": 80,
            "cache_creation_input_tokens": 150,
            "cache_read_input_tokens": 50
        }"#;
        let usage: ClaudeUsage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.input_tokens, 200);
        assert_eq!(usage.output_tokens, 80);
        assert_eq!(usage.cache_creation_input_tokens, Some(150));
        assert_eq!(usage.cache_read_input_tokens, Some(50));
        // get_input_tokens includes cache tokens
        assert_eq!(usage.get_input_tokens(), 400); // 200 + 150 + 50
    }

    #[test]
    fn test_usage_with_cache_read_only() {
        // Cached reads are additional to the fresh input count.
        let json = r#"{
            "input_tokens": 8,
            "output_tokens": 32,
            "cache_creation_input_tokens": 0,
            "cache_read_input_tokens": 12000
        }"#;
        let usage: ClaudeUsage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_input_tokens(), 12008);
        assert_eq!(usage.get_output_tokens(), 32);
    }

    #[test]
    fn test_deserialize_usage_defaults() {
        let json = r#"{}"#;
        let usage: ClaudeUsage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.input_tokens, 0);
        assert_eq!(usage.output_tokens, 0);
    }

    #[test]
    fn test_usage_default_trait() {
        let usage = ClaudeUsage::default();
        assert_eq!(usage.input_tokens, 0);
        assert_eq!(usage.output_tokens, 0);
        assert_eq!(usage.cache_creation_input_tokens, None);
        assert_eq!(usage.cache_read_input_tokens, None);
    }

    // ─── Cache token separation tests ───

    #[test]
    fn test_base_input_excludes_cache() {
        // get_base_input_tokens should NOT include cache tokens
        let json = r#"{
            "input_tokens": 200,
            "output_tokens": 80,
            "cache_creation_input_tokens": 150,
            "cache_read_input_tokens": 50
        }"#;
        let usage: ClaudeUsage = serde_json::from_str(json).unwrap();
        // base input is ONLY input_tokens, not including cache
        assert_eq!(usage.get_base_input_tokens(), 200);
        assert_eq!(usage.get_cache_hit_tokens(), 50);
        assert_eq!(usage.get_cache_creation_tokens(), 150);
        // get_input_tokens = total of all 3
        assert_eq!(usage.get_input_tokens(), 200 + 50 + 150);
    }

    #[test]
    fn test_cache_hit_only_scenario() {
        // A large cached prefix with a short uncached suffix.
        let json = r#"{
            "input_tokens": 3,
            "output_tokens": 500,
            "cache_creation_input_tokens": 0,
            "cache_read_input_tokens": 180000
        }"#;
        let usage: ClaudeUsage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 3);
        assert_eq!(usage.get_cache_hit_tokens(), 180000);
        assert_eq!(usage.get_cache_creation_tokens(), 0);
        assert_eq!(usage.get_input_tokens(), 180003);
    }

    #[test]
    fn test_cache_creation_only_scenario() {
        // First request: cache creation, no cache read yet
        let json = r#"{
            "input_tokens": 3,
            "output_tokens": 200,
            "cache_creation_input_tokens": 180000,
            "cache_read_input_tokens": 0
        }"#;
        let usage: ClaudeUsage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 3);
        assert_eq!(usage.get_cache_hit_tokens(), 0);
        assert_eq!(usage.get_cache_creation_tokens(), 180000);
        assert_eq!(usage.get_input_tokens(), 180003);
    }

    #[test]
    fn test_both_cache_creation_and_hit() {
        // Partial cache: some cached, some new
        let json = r#"{
            "input_tokens": 10,
            "output_tokens": 300,
            "cache_creation_input_tokens": 5000,
            "cache_read_input_tokens": 80000
        }"#;
        let usage: ClaudeUsage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 10);
        assert_eq!(usage.get_cache_hit_tokens(), 80000);
        assert_eq!(usage.get_cache_creation_tokens(), 5000);
        assert_eq!(usage.get_input_tokens(), 85010);
    }

    #[test]
    fn test_no_cache_fields_returns_zero() {
        // Standard response without cache fields
        let json = r#"{
            "input_tokens": 500,
            "output_tokens": 200
        }"#;
        let usage: ClaudeUsage = serde_json::from_str(json).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 500);
        assert_eq!(usage.get_cache_hit_tokens(), 0);
        assert_eq!(usage.get_cache_creation_tokens(), 0);
        assert_eq!(usage.get_input_tokens(), 500);
    }

    #[test]
    fn test_three_token_types_sum_correctly() {
        // Verify: get_input_tokens == base + hit + creation always
        let json = r#"{
            "input_tokens": 42,
            "output_tokens": 100,
            "cache_creation_input_tokens": 8000,
            "cache_read_input_tokens": 12000
        }"#;
        let usage: ClaudeUsage = serde_json::from_str(json).unwrap();
        let sum = usage.get_base_input_tokens()
            + usage.get_cache_hit_tokens()
            + usage.get_cache_creation_tokens();
        assert_eq!(usage.get_input_tokens(), sum);
    }
}
