use std::time::Instant;

use bytes::Bytes;
use futures_util::StreamExt;
use tokio::sync::mpsc;

use crate::claude::ClaudeUsage;
use crate::openai::Usage;
use crate::responses::OpenAIResponsesUsage;

// Preserve wire bytes, including split UTF-8 and CRLF. Only the terminal frame
// belongs to the caller until it has durably resolved the settlement.
type Sender = mpsc::Sender<Result<Bytes, std::io::Error>>;
const EVENT_LIMIT: usize = 4 * 1024 * 1024;
pub struct Tail {
    pub terminal: Option<Bytes>,
    pub complete: bool,
    pub debug: Option<String>,
    pub first: Option<i32>,
}
impl Tail {
    pub async fn release(self, tx: Sender, committed: bool) {
        let msg = match (committed, self.terminal) {
            (true, Some(bytes)) => Ok(bytes),
            (true, None) if self.complete => return,
            _ => Err(std::io::Error::other(
                "Incomplete stream; check settlement before retrying",
            )),
        };
        let _ = tokio::time::timeout(std::time::Duration::from_secs(60), tx.send(msg)).await;
    }
}
fn event(frame: &[u8]) -> (&str, String) {
    let mut name = "";
    let mut data = String::new();
    if let Ok(text) = std::str::from_utf8(frame) {
        for line in text.trim_start_matches('\u{feff}').lines() {
            if let Some(v) = line.strip_prefix("event:") {
                name = v.trim();
            }
            if let Some(v) = line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(v.trim());
            }
        }
    }
    (name, data)
}
async fn relay(
    resp: reqwest::Response,
    tx: &Sender,
    debug: bool,
    start: Instant,
    mut inspect: impl FnMut(&str, &str) -> bool,
) -> Tail {
    let mut stream = resp.bytes_stream();
    let mut frame = Vec::new();
    let mut tail = Tail {
        terminal: None,
        complete: false,
        debug: debug.then(String::new),
        first: None,
    };
    let idle = std::time::Duration::from_secs(60);
    'chunks: loop {
        let next = tokio::select! {
            _=tx.closed()=>break,
            part=tokio::time::timeout(idle,stream.next())=>part,
        };
        let chunk = match next {
            Ok(Some(Ok(bytes))) => bytes,
            Ok(None) => {
                tail.complete = true;
                if frame.is_empty() {
                    break;
                }
                Bytes::new()
            }
            _ => break,
        };
        tail.first
            .get_or_insert_with(|| start.elapsed().as_millis() as i32);
        for part in chunk
            .split_inclusive(|b| *b == b'\n')
            .chain(tail.complete.then_some(&[][..]))
        {
            if frame.len() + part.len() > EVENT_LIMIT {
                break 'chunks;
            }
            frame.extend_from_slice(part);
            if !tail.complete && !frame.ends_with(b"\n\n") && !frame.ends_with(b"\n\r\n") {
                continue;
            }
            let bytes = Bytes::from(std::mem::take(&mut frame));
            if let Some(buf) = tail.debug.as_mut() {
                if buf.len() < crate::proxy::DEBUG_BODY_MAX {
                    buf.push_str(&String::from_utf8_lossy(&bytes));
                    buf.truncate(buf.floor_char_boundary(crate::proxy::DEBUG_BODY_MAX.min(buf.len())));
                }
            }
            let (name, data) = event(&bytes);
            if inspect(name, &data) {
                tail.terminal = Some(bytes);
                tail.complete = true;
                break 'chunks;
            }
            if !matches!(tokio::time::timeout(idle, tx.send(Ok(bytes))).await, Ok(Ok(()))) {
                tail.complete = false;
                break 'chunks;
            }
        }
        if tail.complete {
            break;
        }
    }
    tail
}
pub async fn relay_sse_stream(
    resp: reqwest::Response,
    tx: &Sender,
    debug: bool,
    start: Instant,
) -> (Option<Usage>, Tail) {
    let mut usage = None;
    let tail = relay(resp, tx, debug, start, |_, data| {
        if data == "[DONE]" {
            return true;
        }
        if data.contains("\"usage\"") {
            if let Ok(json) = serde_json::from_str(data) {
                if let Some(u) = extract_usage_from_response(&json) {
                    usage = Some(u);
                }
            }
        }
        false
    })
    .await;
    (usage.filter(|_| tail.complete), tail)
}
pub async fn relay_claude_sse_stream(
    resp: reqwest::Response,
    tx: &Sender,
    debug: bool,
    start: Instant,
) -> (Option<ClaudeUsage>, Tail) {
    let mut usage = ClaudeUsage::default();
    let mut input_count = false;
    let mut final_count = false;
    let tail = relay(resp, tx, debug, start, |name, data| {
        if data == "[DONE]" {
            return true;
        }
        let Ok(json) = serde_json::from_str::<serde_json::Value>(data) else {
            return name == "message_stop";
        };
        let kind = if name.is_empty() {
            json["type"].as_str().unwrap_or("")
        } else {
            name
        };
        parse_claude_sse_usage(&json, kind, &mut usage);
        input_count |= (kind == "message_start" && json["message"]["usage"]["input_tokens"].is_number())
            || (kind == "message_delta" && json["usage"]["input_tokens"].is_number())
            || (kind == "message_stop"
                && json["amazon-bedrock-invocationMetrics"]["inputTokenCount"].is_number());
        final_count |= (kind == "message_delta" && json["usage"]["output_tokens"].is_number())
            || (kind == "message_stop"
                && json["amazon-bedrock-invocationMetrics"]["outputTokenCount"].is_number());
        kind == "message_stop"
    })
    .await;
    (
        (input_count && final_count && tail.complete).then_some(usage),
        tail,
    )
}
/// Every event that ends a Responses stream. A response cut short by a token
/// limit or a filter ends with `incomplete`, and its tokens are still charged.
const RESPONSES_TERMINAL: [&str; 3] = ["response.completed", "response.incomplete", "response.failed"];

pub async fn relay_responses_sse_stream(
    resp: reqwest::Response,
    tx: &Sender,
    debug: bool,
    start: Instant,
) -> (Option<OpenAIResponsesUsage>, Tail) {
    let mut usage = None;
    let tail = relay(resp, tx, debug, start, |name, data| {
        if data == "[DONE]" {
            return true;
        }
        // Parse only candidate events. Deltas are frequent and carry no usage.
        let candidate = if name.is_empty() {
            RESPONSES_TERMINAL.iter().any(|kind| data.contains(kind))
        } else {
            RESPONSES_TERMINAL.contains(&name)
        };
        if !candidate {
            return false;
        }
        let Ok(json) = serde_json::from_str::<serde_json::Value>(data) else {
            return !name.is_empty();
        };
        parse_responses_sse_usage(&json, name, &mut usage);
        !name.is_empty() || json["type"].as_str().is_some_and(|t| RESPONSES_TERMINAL.contains(&t))
    })
    .await;
    (usage, tail)
}
pub fn extract_usage_from_response(body: &serde_json::Value) -> Option<Usage> {
    body.get("usage")
        .filter(|u| !u.is_null())
        .and_then(|u| serde_json::from_value::<Usage>(u.clone()).ok())
}

/// Extract finish_reason from a non-streaming response.
pub fn extract_finish_reason(body: &serde_json::Value) -> Option<String> {
    body.get("choices")
        .and_then(|c| c.as_array())
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("finish_reason"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

// ─────────────────────────────────────────────
// Claude/Anthropic SSE Stream Support
// ─────────────────────────────────────────────

/// Parse usage data from a Claude SSE event based on event type.
///
/// Uses the SSE `event:` header when available, otherwise falls back
/// to the `type` field inside the JSON data. This is needed because
/// some upstream gateways (e.g. Bedrock-style) omit `event:` lines
/// and only send `data:` lines.
fn parse_claude_sse_usage(parsed: &serde_json::Value, event_type: &str, usage: &mut ClaudeUsage) {
    // Fall back to the "type" field in JSON when SSE event header is absent
    let effective_type = if event_type.is_empty() {
        parsed.get("type").and_then(|t| t.as_str()).unwrap_or("")
    } else {
        event_type
    };

    match effective_type {
        "message_start" => {
            // input_tokens in message.usage
            if let Some(msg_usage) = parsed.get("message").and_then(|m| m.get("usage")) {
                if let Some(input) = msg_usage.get("input_tokens").and_then(|v| v.as_i64()) {
                    usage.input_tokens = input as i32;
                }
                // Some streams start with zero usage and report cache counts
                // only in message_delta. Leave zero counts unset here.
                usage.merge_cache_creation(msg_usage);
                if let Some(v) = msg_usage.get("cache_read_input_tokens").and_then(|v| v.as_i64()) {
                    if v > 0 {
                        usage.cache_read_input_tokens = Some(v as i32);
                    }
                }
            }
        }
        "message_delta" => {
            // output_tokens (and sometimes input_tokens) in usage
            // Bedrock-style upstreams include final input_tokens here too
            if let Some(delta_usage) = parsed.get("usage") {
                if let Some(input) = delta_usage.get("input_tokens").and_then(|v| v.as_i64()) {
                    if input > 0 {
                        usage.input_tokens = input as i32;
                    }
                }
                if let Some(output) = delta_usage.get("output_tokens").and_then(|v| v.as_i64()) {
                    usage.output_tokens = output as i32;
                }
                // Accept late cache counts, preserving positive values from
                // message_start when the delta contains only zeros.
                if let Some(v) = delta_usage
                    .get("cache_read_input_tokens")
                    .and_then(|v| v.as_i64())
                {
                    if v > 0 {
                        usage.cache_read_input_tokens = Some(v as i32);
                    }
                }
                usage.merge_cache_creation(delta_usage);
            }
        }
        "message_stop" => {
            // Bedrock-style: amazon-bedrock-invocationMetrics has accurate totals
            if let Some(metrics) = parsed.get("amazon-bedrock-invocationMetrics") {
                if let Some(input) = metrics.get("inputTokenCount").and_then(|v| v.as_i64()) {
                    if input as i32 > usage.input_tokens {
                        usage.input_tokens = input as i32;
                    }
                }
                if let Some(output) = metrics.get("outputTokenCount").and_then(|v| v.as_i64()) {
                    if output as i32 > usage.output_tokens {
                        usage.output_tokens = output as i32;
                    }
                }
            }
        }
        _ => {}
    }
}

/// Extract usage from a non-streaming Claude Messages API response.
/// Checks both `usage` and `amazon-bedrock-invocationMetrics` (Bedrock-style),
/// preferring whichever reports higher input_tokens (more accurate).
pub fn extract_claude_usage_from_response(body: &serde_json::Value) -> Option<ClaudeUsage> {
    let mut usage = body
        .get("usage")
        .filter(|u| !u.is_null())
        .and_then(|u| serde_json::from_value::<ClaudeUsage>(u.clone()).ok());
    if let Some(u) = usage.as_mut().filter(|_| body["usage"]["cache_creation"].is_object()) {
        u.merge_cache_creation(&body["usage"]);
    }

    // Bedrock-style: amazon-bedrock-invocationMetrics has accurate totals
    if let Some(metrics) = body.get("amazon-bedrock-invocationMetrics") {
        let bdrk_input = metrics
            .get("inputTokenCount")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
        let bdrk_output = metrics
            .get("outputTokenCount")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
        if let Some(ref mut u) = usage {
            if bdrk_input > u.input_tokens {
                u.input_tokens = bdrk_input;
            }
            if bdrk_output > u.output_tokens {
                u.output_tokens = bdrk_output;
            }
        } else if bdrk_input > 0 || bdrk_output > 0 {
            usage = Some(ClaudeUsage {
                input_tokens: bdrk_input,
                output_tokens: bdrk_output,
                ..ClaudeUsage::default()
            });
        }
    }

    usage
}

// ─────────────────────────────────────────────
// OpenAI Responses API SSE Stream Support
// ─────────────────────────────────────────────

/// Extract usage from a non-streaming OpenAI Responses API response.
/// Returns None if `usage` is missing or null.
pub fn extract_responses_usage_from_response(body: &serde_json::Value) -> Option<OpenAIResponsesUsage> {
    body.get("usage")
        .filter(|u| !u.is_null())
        .and_then(|u| serde_json::from_value::<OpenAIResponsesUsage>(u.clone()).ok())
}

/// Parse usage data from an OpenAI Responses API SSE event.
///
/// Usage only appears in the final event (see `RESPONSES_TERMINAL`), inside
/// `response.usage`. All other event types (`response.created`,
/// `response.output_text.delta`, etc.) carry no usage and are ignored.
///
/// Falls back to the JSON `type` field when the SSE `event:` header is absent.
fn parse_responses_sse_usage(
    parsed: &serde_json::Value,
    event_type: &str,
    usage: &mut Option<OpenAIResponsesUsage>,
) {
    let effective_type = if event_type.is_empty() {
        parsed.get("type").and_then(|t| t.as_str()).unwrap_or("")
    } else {
        event_type
    };

    if !RESPONSES_TERMINAL.contains(&effective_type) {
        return;
    }

    if let Some(usage_val) = parsed.get("response").and_then(|r| r.get("usage")) {
        if !usage_val.is_null() {
            if let Ok(parsed_usage) = serde_json::from_value::<OpenAIResponsesUsage>(usage_val.clone()) {
                *usage = Some(parsed_usage);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ─── OpenAI Usage Extraction ───

    #[test]
    fn test_extract_openai_usage_from_response() {
        let body = serde_json::json!({
            "id": "chatcmpl-123",
            "choices": [{"message": {"role": "assistant", "content": "Hi"}}],
            "usage": {
                "prompt_tokens": 10,
                "completion_tokens": 20,
                "total_tokens": 30
            }
        });
        let usage = extract_usage_from_response(&body).unwrap();
        assert_eq!(usage.prompt_tokens, 10);
        assert_eq!(usage.completion_tokens, 20);
        assert_eq!(usage.total_tokens, 30);
    }

    #[test]
    fn test_extract_openai_usage_null() {
        let body = serde_json::json!({"usage": null});
        assert!(extract_usage_from_response(&body).is_none());
    }

    #[test]
    fn test_extract_openai_usage_missing() {
        let body = serde_json::json!({"id": "chatcmpl-123"});
        assert!(extract_usage_from_response(&body).is_none());
    }

    #[test]
    fn test_extract_finish_reason() {
        let body = serde_json::json!({
            "choices": [{"finish_reason": "stop", "message": {}}]
        });
        assert_eq!(extract_finish_reason(&body), Some("stop".to_string()));
    }

    // ─── Claude SSE Usage Parsing ───

    #[test]
    fn test_parse_claude_message_start_usage() {
        let data = serde_json::json!({
            "type": "message_start",
            "message": {
                "id": "msg_123",
                "type": "message",
                "role": "assistant",
                "model": "claude-sonnet-4-6",
                "usage": {
                    "input_tokens": 42,
                    "output_tokens": 0
                }
            }
        });
        let mut usage = ClaudeUsage::default();
        parse_claude_sse_usage(&data, "message_start", &mut usage);
        assert_eq!(usage.input_tokens, 42);
        assert_eq!(usage.output_tokens, 0);
    }

    #[test]
    fn test_parse_claude_message_start_with_cache() {
        let data = serde_json::json!({
            "type": "message_start",
            "message": {
                "id": "msg_123",
                "usage": {
                    "input_tokens": 100,
                    "output_tokens": 0,
                    "cache_creation_input_tokens": 50,
                    "cache_read_input_tokens": 30
                }
            }
        });
        let mut usage = ClaudeUsage::default();
        parse_claude_sse_usage(&data, "message_start", &mut usage);
        assert_eq!(usage.input_tokens, 100);
        assert_eq!(usage.cache_creation_input_tokens, Some(50));
        assert_eq!(usage.cache_read_input_tokens, Some(30));
    }

    #[test]
    fn test_parse_claude_message_delta_usage() {
        let data = serde_json::json!({
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn"},
            "usage": {"output_tokens": 85}
        });
        let mut usage = ClaudeUsage::default();
        parse_claude_sse_usage(&data, "message_delta", &mut usage);
        assert_eq!(usage.output_tokens, 85);
    }

    #[test]
    fn test_parse_claude_cache_usage_arrives_in_delta() {
        // The initial usage is empty. Only the final delta contains counts.
        let msg_start = serde_json::json!({
            "type": "message_start",
            "message": {
                "id": "msg_test",
                "model": "example-model",
                "usage": {"input_tokens": 0, "output_tokens": 0}
            }
        });
        let mut usage = ClaudeUsage::default();
        parse_claude_sse_usage(&msg_start, "message_start", &mut usage);

        let msg_delta = serde_json::json!({
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn"},
            "usage": {
                "input_tokens": 20,
                "output_tokens": 10,
                "cache_read_input_tokens": 400,
                "cache_creation_input_tokens": 80
            }
        });
        parse_claude_sse_usage(&msg_delta, "message_delta", &mut usage);
        assert_eq!(usage.input_tokens, 20);
        assert_eq!(usage.output_tokens, 10);
        assert_eq!(usage.cache_read_input_tokens, Some(400));
        assert_eq!(usage.cache_creation_input_tokens, Some(80));
    }

    #[test]
    fn test_parse_claude_delta_zero_cache_does_not_clobber_start() {
        // Native Anthropic: message_start carries the initial cache counts;
        // a message_delta with absent or zero cache fields must not wipe them.
        let msg_start = serde_json::json!({
            "type": "message_start",
            "message": {
                "id": "msg_native",
                "usage": {
                    "input_tokens": 100,
                    "output_tokens": 0,
                    "cache_creation_input_tokens": 50,
                    "cache_read_input_tokens": 30
                }
            }
        });
        let mut usage = ClaudeUsage::default();
        parse_claude_sse_usage(&msg_start, "message_start", &mut usage);

        let msg_delta = serde_json::json!({
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn"},
            "usage": {
                "output_tokens": 42,
                "cache_read_input_tokens": 0,
                "cache_creation_input_tokens": 0
            }
        });
        parse_claude_sse_usage(&msg_delta, "message_delta", &mut usage);
        assert_eq!(usage.input_tokens, 100);
        assert_eq!(usage.output_tokens, 42);
        assert_eq!(usage.cache_creation_input_tokens, Some(50));
        assert_eq!(usage.cache_read_input_tokens, Some(30));
    }

    #[test]
    fn test_parse_claude_delta_nested_cache_creation_ephemeral() {
        // Some upstreams report the 5m/1h split only via the nested
        // cache_creation object in message_delta.
        let msg_delta = serde_json::json!({
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn"},
            "usage": {
                "output_tokens": 5,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 120,
                    "ephemeral_1h_input_tokens": 80
                }
            }
        });
        let mut usage = ClaudeUsage::default();
        parse_claude_sse_usage(&msg_delta, "message_delta", &mut usage);
        assert_eq!(usage.cache_creation_input_tokens, Some(120));
        assert_eq!(usage.cache_creation_input_tokens_1h, Some(80));
    }

    #[test]
    fn test_parse_claude_delta_flat_total_with_1h_only_split_no_double_count() {
        // Anthropic's flat cache_creation_input_tokens is the TOTAL (5m + 1h);
        // when the nested split says it is all 1h, the flat total must not
        // also land in the 5m slot (would double-bill).
        let msg_delta = serde_json::json!({
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn"},
            "usage": {
                "output_tokens": 5,
                "cache_creation_input_tokens": 100,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 0,
                    "ephemeral_1h_input_tokens": 100
                }
            }
        });
        let mut usage = ClaudeUsage::default();
        parse_claude_sse_usage(&msg_delta, "message_delta", &mut usage);
        assert_eq!(usage.cache_creation_input_tokens, None);
        assert_eq!(usage.cache_creation_input_tokens_1h, Some(100));
        assert_eq!(
            usage.get_cache_creation_tokens() + usage.get_cache_creation_1h_tokens(),
            100
        );
    }

    #[test]
    fn test_parse_claude_content_block_delta_ignored() {
        let data = serde_json::json!({
            "type": "content_block_delta",
            "index": 0,
            "delta": {"type": "text_delta", "text": "Hello"}
        });
        let mut usage = ClaudeUsage::default();
        parse_claude_sse_usage(&data, "content_block_delta", &mut usage);
        // content_block_delta should not affect usage
        assert_eq!(usage.input_tokens, 0);
        assert_eq!(usage.output_tokens, 0);
    }

    #[test]
    fn test_parse_claude_usage_no_event_header_fallback() {
        // When event_type is empty, should fall back to "type" field in JSON
        let msg_start = serde_json::json!({
            "type": "message_start",
            "message": {
                "id": "msg_123",
                "usage": {"input_tokens": 99, "output_tokens": 0}
            }
        });
        let mut usage = ClaudeUsage::default();
        parse_claude_sse_usage(&msg_start, "", &mut usage);
        assert_eq!(usage.input_tokens, 99);

        let msg_delta = serde_json::json!({
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn"},
            "usage": {"output_tokens": 42}
        });
        parse_claude_sse_usage(&msg_delta, "", &mut usage);
        assert_eq!(usage.output_tokens, 42);
    }

    #[test]
    fn test_parse_claude_combined_usage_flow() {
        // Simulate the full SSE event sequence
        let mut usage = ClaudeUsage::default();

        // 1. message_start with input tokens
        let msg_start = serde_json::json!({
            "type": "message_start",
            "message": {
                "id": "msg_abc",
                "model": "claude-sonnet-4-6",
                "usage": {"input_tokens": 150, "output_tokens": 0}
            }
        });
        parse_claude_sse_usage(&msg_start, "message_start", &mut usage);
        assert_eq!(usage.input_tokens, 150);
        assert_eq!(usage.output_tokens, 0);

        // 2. content_block_start (no usage change)
        let block_start = serde_json::json!({
            "type": "content_block_start",
            "index": 0,
            "content_block": {"type": "text", "text": ""}
        });
        parse_claude_sse_usage(&block_start, "content_block_start", &mut usage);
        assert_eq!(usage.input_tokens, 150);
        assert_eq!(usage.output_tokens, 0);

        // 3. content_block_delta (no usage change)
        let block_delta = serde_json::json!({
            "type": "content_block_delta",
            "index": 0,
            "delta": {"type": "text_delta", "text": "Hello, world!"}
        });
        parse_claude_sse_usage(&block_delta, "content_block_delta", &mut usage);
        assert_eq!(usage.output_tokens, 0);

        // 4. message_delta with output tokens
        let msg_delta = serde_json::json!({
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn"},
            "usage": {"output_tokens": 42}
        });
        parse_claude_sse_usage(&msg_delta, "message_delta", &mut usage);
        assert_eq!(usage.input_tokens, 150);
        assert_eq!(usage.output_tokens, 42);
    }

    #[test]
    fn test_parse_claude_bedrock_input_tokens_in_delta() {
        // Bedrock-style: message_start has initial small input_tokens,
        // message_delta has the final accurate input_tokens
        let mut usage = ClaudeUsage::default();

        // 1. message_start with initial small value
        let msg_start = serde_json::json!({
            "type": "message_start",
            "message": {
                "id": "msg_bdrk",
                "model": "claude-opus-4-6",
                "usage": {"input_tokens": 3, "output_tokens": 1}
            }
        });
        parse_claude_sse_usage(&msg_start, "message_start", &mut usage);
        assert_eq!(usage.input_tokens, 3);

        // 2. message_delta with final accurate counts
        let msg_delta = serde_json::json!({
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn"},
            "usage": {"input_tokens": 1250, "output_tokens": 85}
        });
        parse_claude_sse_usage(&msg_delta, "message_delta", &mut usage);
        // Should use the final value from message_delta
        assert_eq!(usage.input_tokens, 1250);
        assert_eq!(usage.output_tokens, 85);
    }

    #[test]
    fn test_parse_claude_bedrock_invocation_metrics() {
        // Bedrock message_stop event carries accurate metrics
        let mut usage = ClaudeUsage::default();

        // message_start with inaccurate small value
        let msg_start = serde_json::json!({
            "type": "message_start",
            "message": {
                "id": "msg_bdrk",
                "usage": {"input_tokens": 3, "output_tokens": 1}
            }
        });
        parse_claude_sse_usage(&msg_start, "message_start", &mut usage);
        assert_eq!(usage.input_tokens, 3);

        // message_delta with output
        let msg_delta = serde_json::json!({
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn"},
            "usage": {"output_tokens": 20}
        });
        parse_claude_sse_usage(&msg_delta, "message_delta", &mut usage);

        // message_stop with accurate Bedrock invocation metrics
        let msg_stop = serde_json::json!({
            "type": "message_stop",
            "amazon-bedrock-invocationMetrics": {
                "inputTokenCount": 8500,
                "outputTokenCount": 20
            }
        });
        parse_claude_sse_usage(&msg_stop, "message_stop", &mut usage);
        assert_eq!(usage.input_tokens, 8500);
        assert_eq!(usage.output_tokens, 20);
    }

    #[test]
    fn test_extract_claude_usage_bedrock_metrics_fallback() {
        // Non-streaming: usage has small value, invocationMetrics has accurate value
        let body = serde_json::json!({
            "id": "msg_bdrk",
            "type": "message",
            "usage": {"input_tokens": 3, "output_tokens": 20},
            "amazon-bedrock-invocationMetrics": {
                "inputTokenCount": 8500,
                "outputTokenCount": 20
            }
        });
        let usage = extract_claude_usage_from_response(&body).unwrap();
        assert_eq!(usage.input_tokens, 8500);
        assert_eq!(usage.output_tokens, 20);
    }

    // ─── Claude Non-Streaming Usage Extraction ───

    #[test]
    fn test_extract_claude_usage_from_response_basic() {
        let body = serde_json::json!({
            "id": "msg_123",
            "type": "message",
            "role": "assistant",
            "content": [{"type": "text", "text": "Hello!"}],
            "model": "claude-sonnet-4-6",
            "stop_reason": "end_turn",
            "usage": {
                "input_tokens": 25,
                "output_tokens": 10
            }
        });
        let usage = extract_claude_usage_from_response(&body).unwrap();
        assert_eq!(usage.input_tokens, 25);
        assert_eq!(usage.output_tokens, 10);
    }

    #[test]
    fn test_extract_claude_usage_with_cache_tokens() {
        let body = serde_json::json!({
            "id": "msg_456",
            "type": "message",
            "usage": {
                "input_tokens": 200,
                "output_tokens": 50,
                "cache_creation_input_tokens": 100,
                "cache_read_input_tokens": 80
            }
        });
        let usage = extract_claude_usage_from_response(&body).unwrap();
        assert_eq!(usage.input_tokens, 200);
        assert_eq!(usage.output_tokens, 50);
        assert_eq!(usage.cache_creation_input_tokens, Some(100));
        assert_eq!(usage.cache_read_input_tokens, Some(80));
    }

    #[test]
    fn test_extract_claude_usage_null() {
        let body = serde_json::json!({"usage": null});
        assert!(extract_claude_usage_from_response(&body).is_none());
    }

    #[test]
    fn test_extract_claude_usage_missing() {
        let body = serde_json::json!({"id": "msg_123", "type": "message"});
        assert!(extract_claude_usage_from_response(&body).is_none());
    }

    // ─── Claude SSE Stream Relay (async) ───

    /// Helper: build a mock reqwest::Response from SSE data using a byte stream.
    fn mock_sse_response(chunks: Vec<&'static str>) -> reqwest::Response {
        let stream = futures_util::stream::iter(
            chunks
                .into_iter()
                .map(|c| Ok::<_, reqwest::Error>(bytes::Bytes::from(c))),
        );
        let raw = axum::http::Response::builder()
            .status(200)
            .header("content-type", "text/event-stream")
            .body(reqwest::Body::wrap_stream(stream))
            .unwrap();
        reqwest::Response::from(raw)
    }

    /// Helper: build a mock reqwest::Response from owned SSE chunks (for
    /// dynamically-sized payloads that don't fit `&'static str`).
    fn mock_sse_response_owned(chunks: Vec<String>) -> reqwest::Response {
        let stream = futures_util::stream::iter(
            chunks
                .into_iter()
                .map(|c| Ok::<_, reqwest::Error>(bytes::Bytes::from(c))),
        );
        let raw = axum::http::Response::builder()
            .status(200)
            .header("content-type", "text/event-stream")
            .body(reqwest::Body::wrap_stream(stream))
            .unwrap();
        reqwest::Response::from(raw)
    }

    #[tokio::test]
    async fn test_relay_claude_sse_stream_full() {
        let sse_data = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_test\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-sonnet-4-6\",\"usage\":{\"input_tokens\":25,\"output_tokens\":0}}}\n\n",
            "event: content_block_start\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello!\"}}\n\n",
            "event: content_block_stop\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );

        let resp = mock_sse_response(vec![sse_data]);
        let (tx, mut rx) = mpsc::channel::<Result<bytes::Bytes, std::io::Error>>(64);

        let (usage, _debug_body, _ttft) = {
            let (usage, mut tail) = relay_claude_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };

        // Verify usage was extracted correctly
        let usage = usage.expect("Expected usage from stream");
        assert_eq!(usage.input_tokens, 25);
        assert_eq!(usage.output_tokens, 3);

        // Verify data was forwarded to client
        let mut received = Vec::new();
        while let Ok(chunk) = rx.try_recv() {
            if let Ok(bytes) = chunk {
                received.push(bytes);
            }
        }
        assert!(!received.is_empty(), "Expected forwarded chunks");
        let full_output = received
            .iter()
            .map(|b| String::from_utf8_lossy(b).to_string())
            .collect::<String>();
        assert!(full_output.contains("message_start"));
        assert!(full_output.contains("Hello!"));
        assert!(full_output.contains("message_stop"));
    }

    #[tokio::test]
    async fn test_relay_claude_sse_stream_with_cache_tokens() {
        let sse_data = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_cache\",\"usage\":{\"input_tokens\":200,\"output_tokens\":0,\"cache_creation_input_tokens\":50,\"cache_read_input_tokens\":30}}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":15}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );

        let resp = mock_sse_response(vec![sse_data]);
        let (tx, _rx) = mpsc::channel(64);
        let (usage, _, _) = {
            let (usage, mut tail) = relay_claude_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        let usage = usage.unwrap();

        assert_eq!(usage.input_tokens, 200);
        assert_eq!(usage.output_tokens, 15);
        assert_eq!(usage.cache_creation_input_tokens, Some(50));
        assert_eq!(usage.cache_read_input_tokens, Some(30));
    }

    #[tokio::test]
    async fn test_relay_claude_sse_stream_empty() {
        let stream = futures_util::stream::empty::<Result<bytes::Bytes, reqwest::Error>>();
        let raw = axum::http::Response::builder()
            .status(200)
            .body(reqwest::Body::wrap_stream(stream))
            .unwrap();
        let resp = reqwest::Response::from(raw);

        let (tx, _rx) = mpsc::channel(64);
        let (usage, _, _) = {
            let (usage, mut tail) = relay_claude_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        assert!(usage.is_none());
    }

    #[tokio::test]
    async fn test_relay_claude_sse_stream_chunked() {
        // Test data arriving in multiple chunks (split across SSE boundary)
        let chunk1 = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"usage\":{\"input_tokens\":10,\"output_tokens\":0}}}\n\nevent: content_block_";
        let chunk2 = "delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi\"}}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":5}}\n\n";

        let resp = mock_sse_response(vec![chunk1, chunk2]);
        let (tx, _rx) = mpsc::channel(64);
        let (usage, _, _) = {
            let (usage, mut tail) = relay_claude_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        let usage = usage.unwrap();

        assert_eq!(usage.input_tokens, 10);
        assert_eq!(usage.output_tokens, 5);
    }

    // ─── Claude SSE without event: headers (Bedrock-style upstream) ───

    #[tokio::test]
    async fn test_relay_claude_sse_stream_no_event_headers() {
        // Mimics actual upstream format from a Bedrock-compatible adapter:
        // No `event:` lines, only `data:` lines with "type" field in JSON
        let sse_data = concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-opus-4-6\",\"id\":\"msg_bdrk_01\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[],\"usage\":{\"input_tokens\":150,\"cache_creation_input_tokens\":0,\"cache_read_input_tokens\":0,\"output_tokens\":1}}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello!\"}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"input_tokens\":150,\"output_tokens\":42}}\n\n",
            "data: {\"type\":\"message_stop\",\"amazon-bedrock-invocationMetrics\":{\"inputTokenCount\":150,\"outputTokenCount\":42}}\n\n",
            "data: [DONE]\n\n",
        );

        let resp = mock_sse_response(vec![sse_data]);
        let (tx, mut rx) = mpsc::channel::<Result<bytes::Bytes, std::io::Error>>(64);

        let (usage, _debug_body, _ttft) = {
            let (usage, mut tail) = relay_claude_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };

        let usage = usage.expect("Expected usage from stream without event headers");
        assert_eq!(usage.input_tokens, 150);
        assert_eq!(usage.output_tokens, 42);

        // Verify data was forwarded
        let mut received = Vec::new();
        while let Ok(chunk) = rx.try_recv() {
            if let Ok(bytes) = chunk {
                received.push(bytes);
            }
        }
        assert!(!received.is_empty());
    }

    // ─── OpenAI SSE Stream Relay (async) ───

    #[tokio::test]
    async fn test_relay_openai_sse_stream() {
        let sse_data = concat!(
            "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"delta\":{\"content\":\"Hello\"},\"index\":0}]}\n\n",
            "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\",\"index\":0}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":1,\"total_tokens\":6}}\n\n",
            "data: [DONE]\n\n",
        );

        let resp = mock_sse_response(vec![sse_data]);
        let (tx, _rx) = mpsc::channel(64);
        let (usage, _, _) = {
            let (usage, mut tail) = relay_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        let usage = usage.unwrap();
        assert_eq!(usage.prompt_tokens, 5);
        assert_eq!(usage.completion_tokens, 1);
        assert_eq!(usage.total_tokens, 6);
    }

    // ─── OpenAI Responses Non-Streaming Usage Extraction ───

    #[test]
    fn test_extract_responses_usage_basic() {
        let body = serde_json::json!({
            "id": "resp_abc",
            "object": "response",
            "model": "gpt-5",
            "usage": {
                "input_tokens": 100,
                "output_tokens": 50,
                "total_tokens": 150
            }
        });
        let usage = extract_responses_usage_from_response(&body).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 100);
        assert_eq!(usage.get_output_tokens(), 50);
        assert_eq!(usage.get_cache_hit_tokens(), 0);
    }

    #[test]
    fn test_extract_responses_usage_with_cache() {
        let body = serde_json::json!({
            "id": "resp_abc",
            "usage": {
                "input_tokens": 130,
                "output_tokens": 50,
                "total_tokens": 180,
                "input_tokens_details": {"cached_tokens": 30},
                "output_tokens_details": {"reasoning_tokens": 10}
            }
        });
        let usage = extract_responses_usage_from_response(&body).unwrap();
        assert_eq!(usage.get_base_input_tokens(), 100);
        assert_eq!(usage.get_cache_hit_tokens(), 30);
        assert_eq!(usage.get_output_tokens(), 50);
        assert_eq!(usage.get_reasoning_tokens(), 10);
    }

    #[test]
    fn test_extract_responses_usage_missing() {
        let body = serde_json::json!({"id": "resp_abc"});
        assert!(extract_responses_usage_from_response(&body).is_none());
    }

    #[test]
    fn test_extract_responses_usage_null() {
        let body = serde_json::json!({"usage": null});
        assert!(extract_responses_usage_from_response(&body).is_none());
    }

    // ─── OpenAI Responses SSE Event Parsing ───

    #[test]
    fn test_parse_responses_sse_completed_event() {
        let data = serde_json::json!({
            "type": "response.completed",
            "response": {
                "id": "resp_xyz",
                "object": "response",
                "usage": {
                    "input_tokens": 130,
                    "output_tokens": 50,
                    "total_tokens": 180,
                    "input_tokens_details": {"cached_tokens": 30},
                    "output_tokens_details": {"reasoning_tokens": 10}
                }
            }
        });
        let mut usage: Option<OpenAIResponsesUsage> = None;
        parse_responses_sse_usage(&data, "response.completed", &mut usage);
        let u = usage.unwrap();
        assert_eq!(u.input_tokens, 130);
        assert_eq!(u.output_tokens, 50);
        assert_eq!(u.get_cache_hit_tokens(), 30);
    }

    #[test]
    fn test_parse_responses_sse_delta_event_ignored() {
        // delta events should not affect usage
        let data = serde_json::json!({
            "type": "response.output_text.delta",
            "delta": "Hello"
        });
        let mut usage: Option<OpenAIResponsesUsage> = None;
        parse_responses_sse_usage(&data, "response.output_text.delta", &mut usage);
        assert!(usage.is_none());
    }

    #[test]
    fn test_parse_responses_sse_falls_back_to_type_field_when_event_empty() {
        let data = serde_json::json!({
            "type": "response.completed",
            "response": {
                "id": "resp_x",
                "usage": {"input_tokens": 5, "output_tokens": 2, "total_tokens": 7}
            }
        });
        let mut usage: Option<OpenAIResponsesUsage> = None;
        parse_responses_sse_usage(&data, "", &mut usage);
        let u = usage.unwrap();
        assert_eq!(u.input_tokens, 5);
        assert_eq!(u.output_tokens, 2);
    }

    #[test]
    fn test_parse_responses_sse_completed_without_usage_keeps_none() {
        // response.completed with no usage block (shouldn't happen, but be defensive)
        let data = serde_json::json!({
            "type": "response.completed",
            "response": {"id": "resp_x"}
        });
        let mut usage: Option<OpenAIResponsesUsage> = None;
        parse_responses_sse_usage(&data, "response.completed", &mut usage);
        assert!(usage.is_none());
    }

    // ─── OpenAI Responses SSE Stream Relay (async) ───

    #[tokio::test]
    async fn test_relay_responses_sse_stream_full() {
        let sse_data = concat!(
            "event: response.created\n",
            "data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_t1\",\"object\":\"response\"}}\n\n",
            "event: response.output_item.added\n",
            "data: {\"type\":\"response.output_item.added\",\"item\":{\"type\":\"message\",\"role\":\"assistant\"}}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello\"}\n\n",
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\" world\"}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_t1\",\"usage\":{\"input_tokens\":10,\"output_tokens\":2,\"total_tokens\":12,\"input_tokens_details\":{\"cached_tokens\":0}}}}\n\n",
        );

        let resp = mock_sse_response(vec![sse_data]);
        let (tx, mut rx) = mpsc::channel::<Result<bytes::Bytes, std::io::Error>>(64);

        let (usage, _debug, _ttft) = {
            let (usage, mut tail) = relay_responses_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };

        let usage = usage.expect("Expected usage from response.completed");
        assert_eq!(usage.input_tokens, 10);
        assert_eq!(usage.output_tokens, 2);

        // Verify chunks were forwarded verbatim
        let mut received = Vec::new();
        while let Ok(chunk) = rx.try_recv() {
            if let Ok(bytes) = chunk {
                received.push(bytes);
            }
        }
        assert!(!received.is_empty());
        let full = received
            .iter()
            .map(|b| String::from_utf8_lossy(b).to_string())
            .collect::<String>();
        assert!(full.contains("response.created"));
        assert!(full.contains("Hello"));
        assert!(full.contains("response.completed"));
    }

    #[tokio::test]
    async fn test_relay_responses_sse_stream_with_cached_tokens() {
        let sse_data = concat!(
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_c\",\"usage\":{\"input_tokens\":200,\"output_tokens\":50,\"total_tokens\":250,\"input_tokens_details\":{\"cached_tokens\":150},\"output_tokens_details\":{\"reasoning_tokens\":20}}}}\n\n",
        );
        let resp = mock_sse_response(vec![sse_data]);
        let (tx, _rx) = mpsc::channel(64);
        let (usage, _, _) = {
            let (usage, mut tail) = relay_responses_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        let u = usage.unwrap();
        assert_eq!(u.input_tokens, 200);
        assert_eq!(u.get_cache_hit_tokens(), 150);
        assert_eq!(u.get_base_input_tokens(), 50);
        assert_eq!(u.get_output_tokens(), 50);
        assert_eq!(u.get_reasoning_tokens(), 20);
    }

    #[tokio::test]
    async fn test_relay_responses_sse_stream_chunked_across_event_boundary() {
        // Stream split mid-event to confirm tail buffer reassembles correctly
        let chunk1 = "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_split\"}}\n\nevent: response.completed\ndata: {\"type\":\"response.com";
        let chunk2 = "pleted\",\"response\":{\"id\":\"resp_split\",\"usage\":{\"input_tokens\":42,\"output_tokens\":7,\"total_tokens\":49}}}\n\n";
        let resp = mock_sse_response(vec![chunk1, chunk2]);
        let (tx, _rx) = mpsc::channel(64);
        let (usage, _, _) = {
            let (usage, mut tail) = relay_responses_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        let u = usage.unwrap();
        assert_eq!(u.input_tokens, 42);
        assert_eq!(u.output_tokens, 7);
    }

    #[tokio::test]
    async fn test_relay_responses_sse_stream_empty_returns_none() {
        let stream = futures_util::stream::empty::<Result<bytes::Bytes, reqwest::Error>>();
        let raw = axum::http::Response::builder()
            .status(200)
            .body(reqwest::Body::wrap_stream(stream))
            .unwrap();
        let resp = reqwest::Response::from(raw);
        let (tx, _rx) = mpsc::channel(64);
        let (usage, _, _) = {
            let (usage, mut tail) = relay_responses_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        assert!(usage.is_none());
    }

    #[tokio::test]
    async fn test_relay_responses_sse_stream_records_first_token_ms() {
        let sse_data = "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"r\"}}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1,\"total_tokens\":2}}}\n\n";
        let resp = mock_sse_response(vec![sse_data]);
        let (tx, _rx) = mpsc::channel(64);
        let (_, _, ttft) = {
            let (usage, mut tail) = relay_responses_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        assert!(ttft.is_some());
    }

    /// An oversized completion event can echo instructions and tool schemas.
    /// Parse the trailing usage even when the event exceeds the tail buffer.
    #[tokio::test]
    async fn test_relay_responses_sse_stream_large_completed_event() {
        // ~100 KB of filler simulating echoed instructions + tools schema.
        let big_filler = "x".repeat(100_000);
        let event = format!(
            "event: response.completed\ndata: {{\"type\":\"response.completed\",\"response\":{{\"id\":\"resp_big\",\"instructions\":\"{}\",\"usage\":{{\"input_tokens\":16000,\"output_tokens\":40,\"total_tokens\":16040,\"input_tokens_details\":{{\"cached_tokens\":12000}}}}}}}}\n\n",
            big_filler
        );
        let resp = mock_sse_response_owned(vec![event]);
        let (tx, _rx) = mpsc::channel(64);
        let (usage, _, _) = {
            let (usage, mut tail) = relay_responses_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        let u = usage.expect("usage must be extracted from large response.completed");
        assert_eq!(u.input_tokens, 16000);
        assert_eq!(u.output_tokens, 40);
        assert_eq!(u.get_cache_hit_tokens(), 12000);
        assert_eq!(u.get_base_input_tokens(), 16000 - 12000);
    }

    /// Regression: every event in the stream (response.created,
    /// response.in_progress, response.completed) echoes the full
    /// request, so all three events are individually huge. The
    /// rolling buffer must drop earlier events without losing
    /// `response.completed`.
    #[tokio::test]
    async fn test_relay_responses_sse_stream_all_events_large() {
        let big = "y".repeat(40_000);
        let created = format!(
            "event: response.created\ndata: {{\"type\":\"response.created\",\"response\":{{\"id\":\"r\",\"instructions\":\"{}\"}}}}\n\n",
            big
        );
        let in_progress = format!(
            "event: response.in_progress\ndata: {{\"type\":\"response.in_progress\",\"response\":{{\"id\":\"r\",\"instructions\":\"{}\"}}}}\n\n",
            big
        );
        let completed = format!(
            "event: response.completed\ndata: {{\"type\":\"response.completed\",\"response\":{{\"id\":\"r\",\"instructions\":\"{}\",\"usage\":{{\"input_tokens\":500,\"output_tokens\":50,\"total_tokens\":550}}}}}}\n\n",
            big
        );
        let resp = mock_sse_response_owned(vec![created, in_progress, completed]);
        let (tx, _rx) = mpsc::channel(64);
        let (usage, _, _) = {
            let (usage, mut tail) = relay_responses_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        let u = usage.expect("usage must be extracted across multiple large events");
        assert_eq!(u.input_tokens, 500);
        assert_eq!(u.output_tokens, 50);
    }

    /// Regression: a large `response.completed` event split across many
    /// small chunks must reassemble before the event terminator (`\n\n`).
    #[tokio::test]
    async fn test_relay_responses_sse_stream_large_event_split_chunks() {
        let big = "z".repeat(60_000);
        let event = format!(
            "event: response.completed\ndata: {{\"type\":\"response.completed\",\"response\":{{\"id\":\"r\",\"instructions\":\"{}\",\"usage\":{{\"input_tokens\":42,\"output_tokens\":7,\"total_tokens\":49}}}}}}\n\n",
            big
        );
        // Break into 4 KB chunks to simulate slow upstream delivery.
        let chunks: Vec<String> = event
            .as_bytes()
            .chunks(4096)
            .map(|c| String::from_utf8_lossy(c).to_string())
            .collect();
        let resp = mock_sse_response_owned(chunks);
        let (tx, _rx) = mpsc::channel(64);
        let (usage, _, _) = {
            let (usage, mut tail) = relay_responses_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        let u = usage.expect("usage must survive multi-chunk reassembly");
        assert_eq!(u.input_tokens, 42);
        assert_eq!(u.output_tokens, 7);
    }

    /// Regression: chunk boundary lands exactly between the two `\n` that
    /// terminate the `response.completed` event. The first chunk ends with
    /// `\n` and the second chunk starts with `\n` — the relay must still
    /// detect `\n\n` after reassembly and parse usage correctly.
    #[tokio::test]
    async fn test_relay_responses_sse_stream_terminator_split_across_chunks() {
        let chunks = vec![
            // First event closes cleanly so we focus on the terminator split.
            "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"r\"}}\n\n".to_string(),
            // The completed event up to (and including) the FIRST \n of \n\n.
            "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"r\",\"usage\":{\"input_tokens\":7,\"output_tokens\":3,\"total_tokens\":10}}}\n".to_string(),
            // Second \n arrives in a separate chunk — terminator straddles boundary.
            "\n".to_string(),
        ];
        let resp = mock_sse_response_owned(chunks);
        let (tx, _rx) = mpsc::channel(64);
        let (usage, _, _) = {
            let (usage, mut tail) = relay_responses_sse_stream(resp, &tx, false, Instant::now()).await;
            let result = (usage, tail.debug.take(), tail.first);
            tail.release(tx, true).await;
            result
        };
        let u = usage.expect("usage must be extracted when terminator splits across chunks");
        assert_eq!(u.input_tokens, 7);
        assert_eq!(u.output_tokens, 3);
    }
    #[tokio::test]
    async fn downstream_completion_is_held_until_commit() {
        let wire = "data: {\"text\":\"你\"}\r\n\r\ndata: [DONE]";
        let parts = wire
            .as_bytes()
            .chunks(1)
            .map(|s| Ok::<_, reqwest::Error>(Bytes::copy_from_slice(s)));
        let raw = axum::http::Response::builder()
            .status(200)
            .body(reqwest::Body::wrap_stream(futures_util::stream::iter(parts)))
            .unwrap();
        let (tx, mut rx) = mpsc::channel(8);
        let (_, tail) = relay_sse_stream(raw.into(), &tx, false, Instant::now()).await;
        assert_eq!(
            rx.try_recv().unwrap().unwrap(),
            "data: {\"text\":\"你\"}\r\n\r\n".as_bytes()
        );
        assert!(rx.try_recv().is_err());
        tail.release(tx, true).await;
        assert_eq!(rx.try_recv().unwrap().unwrap(), "data: [DONE]");
    }

    #[tokio::test]
    async fn no_terminal_frame_on_failed_settlement() {
        let resp = mock_sse_response(vec![
            "event: response.completed\ndata: {\"type\":\"response.completed\"}\n\n",
        ]);
        let (tx, mut rx) = mpsc::channel(8);
        let (_, tail) = relay_responses_sse_stream(resp, &tx, false, Instant::now()).await;
        assert!(rx.try_recv().is_err());
        tail.release(tx, false).await;
        assert!(rx.try_recv().unwrap().is_err());
    }

    #[tokio::test]
    async fn partial_input_is_not_a_final_claude_bill() {
        let resp = mock_sse_response(vec![
            "event: message_start\ndata: {\"message\":{\"usage\":{\"input_tokens\":77}}}\n\n",
        ]);
        let (tx, _rx) = mpsc::channel(8);
        let (usage, _) = relay_claude_sse_stream(resp, &tx, false, Instant::now()).await;
        assert!(usage.is_none());
    }
}
