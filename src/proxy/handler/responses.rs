use super::*;
/// Extract the first user-role text from an OpenAI Responses API `input`.
///
/// `input` may be:
///   - A plain string (return it truncated)
///   - An array of items: each item is `{"role":"user","content":[{"type":"input_text","text":"..."}]}`
///   - Omitted entirely (returns None — typical when `previous_response_id` is set)

fn extract_first_responses_input(req: &OpenAIResponsesRequest) -> Option<String> {
    let input = req.input.as_ref()?;
    match input {
        serde_json::Value::String(s) => Some(truncate(s, 200).to_string()),
        serde_json::Value::Array(items) => {
            for item in items {
                if item.get("role").and_then(|r| r.as_str()) == Some("user") {
                    if let Some(content) = item.get("content") {
                        let text = match content {
                            serde_json::Value::String(s) => s.clone(),
                            serde_json::Value::Array(blocks) => blocks
                                .iter()
                                .find_map(|b| b.get("text").and_then(|t| t.as_str()))
                                .unwrap_or("")
                                .to_string(),
                            other => other.to_string(),
                        };
                        return Some(truncate(&text, 200).to_string());
                    }
                }
            }
            None
        }
        other => Some(truncate(&other.to_string(), 200).to_string()),
    }
}

// ─────────────────────────────────────────────
// OpenAI Responses API
// ─────────────────────────────────────────────

/// POST /v1/responses (and aliases) — Codex CLI / OpenAI Responses API entry.
pub async fn responses(
    State(state): State<GatewayState>,
    auth: ProxyAuth,
    headers: HeaderMap,
    Json(req): Json<OpenAIResponsesRequest>,
) -> Result<Response, AppError> {
    let start = Instant::now();
    let user_id = auth.user_id;
    let model_name = req.model.clone();
    let is_stream = req.stream.unwrap_or(false);
    // Responses input is not message-shaped; report 0 to keep the schema consistent.
    let message_count: i32 = 0;
    let first_user_message = extract_first_responses_input(&req);

    let mut state = admit(state, &user_id, auth.version, &model_name).await?;

    let mut body = serde_json::to_value(&req)
        .map_err(|e| AppError::BadRequest(format!("Invalid request body: {}", e)))?;
    crate::application::review::check(
        &mut state,
        &user_id,
        auth.version,
        &model_name,
        "responses",
        review_session(&headers),
        &mut body,
    )
    .await?;

    let debug = is_debug_mode(&state);
    let debug_req_body = if debug {
        let s = serde_json::to_string(&body).unwrap_or_default();
        Some(truncate(&s, crate::proxy::DEBUG_BODY_MAX).to_string())
    } else {
        None
    };

    let upstream_req = transport::build_responses_upstream_request(&state, body, &headers).await?;

    let upstream_resp = send_upstream(
        &mut state,
        upstream_req,
        &user_id,
        auth.version,
        &model_name,
        "responses",
        is_stream,
    )
    .await?;
    let upstream_status = upstream_resp.status();

    if !upstream_status.is_success() {
        let error_body = String::from_utf8_lossy(&read_response(&state, upstream_resp).await?).into_owned();
        let latency_ms = start.elapsed().as_millis() as i32;
        let status_code = upstream_status.as_u16() as i32;
        tracing::warn!(model = %model_name, status = %upstream_status, stream = is_stream, "Responses upstream error");
        crate::observability::metrics::record_upstream_error(&model_name, "http_error");
        crate::observability::metrics::record_request(&model_name, upstream_status.as_u16(), start.elapsed());

        let error_msg = truncate(&error_body, 500).to_string();
        let mut meta = extract_request_meta(
            &headers,
            "/v1/responses",
            is_stream,
            message_count,
            first_user_message,
        );
        meta.request_body = debug_req_body;
        meta.response_body = if debug {
            Some(truncate(&error_body, crate::proxy::DEBUG_BODY_MAX).to_string())
        } else {
            None
        };
        let state2 = state.clone();
        let user_id2 = user_id.clone();
        let model2 = model_name.clone();
        let error_msg2 = error_msg.clone();
        tokio::spawn(async move {
            settle(
                &state2,
                &user_id2,
                &model2,
                TokenUsage::default(),
                latency_ms,
                status_code,
                Some(error_msg2),
                Some(meta),
            )
            .await
        })
        .await
        .map_err(|_| AppError::Uncertain(state.request_id.clone()))??;

        return Ok((
            StatusCode::from_u16(upstream_status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY),
            [(axum::http::header::CONTENT_TYPE, "application/json")],
            Bytes::from(error_body),
        )
            .into_response());
    }

    if is_stream {
        let mut meta =
            extract_request_meta(&headers, "/v1/responses", true, message_count, first_user_message);
        meta.request_body = debug_req_body;
        handle_responses_stream_response(
            state,
            user_id,
            model_name,
            upstream_resp,
            start,
            Some(meta),
            debug,
        )
        .await
    } else {
        let mut meta = extract_request_meta(
            &headers,
            "/v1/responses",
            false,
            message_count,
            first_user_message,
        );
        meta.request_body = debug_req_body;
        handle_responses_non_stream_response(
            state,
            user_id,
            model_name,
            upstream_resp,
            upstream_status,
            start,
            Some(meta),
            debug,
        )
        .await
    }
}

async fn handle_responses_non_stream_response(
    state: GatewayState,
    user_id: String,
    model_name: String,
    upstream_resp: reqwest::Response,
    upstream_status: reqwest::StatusCode,
    start: Instant,
    mut req_meta: Option<RequestMeta>,
    debug: bool,
) -> Result<Response, AppError> {
    let resp_bytes = read_response(&state, upstream_resp).await?;

    let resp_body: serde_json::Value = serde_json::from_slice(&resp_bytes).unwrap_or(serde_json::Value::Null);

    let usage = stream::extract_responses_usage_from_response(&resp_body);
    let latency_ms = start.elapsed().as_millis() as i32;
    let status_code = upstream_status.as_u16() as i32;

    let input_tokens = usage.as_ref().map(|u| u.get_base_input_tokens()).unwrap_or(0);
    let output_tokens = usage.as_ref().map(|u| u.get_output_tokens()).unwrap_or(0);
    let cache_hit_tokens = usage.as_ref().map(|u| u.get_cache_hit_tokens()).unwrap_or(0);
    // Gateway extension: input_tokens_details.cache_write_tokens. The Responses
    // format carries no 5m/1h split, so the whole value is billed as 5m.
    let cache_creation_tokens = usage.as_ref().map(|u| u.get_cache_creation_tokens()).unwrap_or(0);
    let cache_creation_1h_tokens = 0;

    let error_msg = if !upstream_status.is_success() {
        Some(truncate(&String::from_utf8_lossy(&resp_bytes), 500).to_string())
    } else {
        None
    };

    if debug {
        if let Some(ref mut meta) = req_meta {
            let resp_str = String::from_utf8_lossy(&resp_bytes);
            meta.response_body = Some(truncate(&resp_str, crate::proxy::DEBUG_BODY_MAX).to_string());
        }
    }

    let state2 = state.clone();
    let user_id2 = user_id.clone();
    let model2 = model_name.clone();
    tokio::spawn(async move {
        settle(
            &state2,
            &user_id2,
            &model2,
            TokenUsage {
                input_tokens,
                output_tokens,
                cache_hit_tokens,
                cache_creation_tokens,
                cache_creation_1h_tokens,
            },
            latency_ms,
            status_code,
            error_msg,
            req_meta,
        )
        .await
    })
    .await
    .map_err(|_| AppError::Uncertain(state.request_id.clone()))??;

    crate::observability::metrics::record_request(&model_name, upstream_status.as_u16(), start.elapsed());
    crate::observability::metrics::record_tokens(&model_name, input_tokens, output_tokens);

    Ok((
        StatusCode::from_u16(upstream_status.as_u16()).unwrap_or(StatusCode::OK),
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        resp_bytes,
    )
        .into_response())
}

async fn handle_responses_stream_response(
    state: GatewayState,
    user_id: String,
    model_name: String,
    upstream_resp: reqwest::Response,
    start: Instant,
    req_meta: Option<RequestMeta>,
    debug: bool,
) -> Result<Response, AppError> {
    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(64);

    let state2 = state.clone();
    let model2 = model_name.clone();

    tokio::spawn(async move {
        let (usage, mut tail) = stream::relay_responses_sse_stream(upstream_resp, &tx, debug, start).await;
        let first_token_ms = tail.first;
        let debug_body = tail.debug.take();
        if !tail.complete && usage.is_none() {
            let _ = crate::application::settlement::flag(&state2, "incomplete").await;
            tail.release(tx, false).await;
            return;
        }
        let latency_ms = start.elapsed().as_millis() as i32;

        let input_tokens = usage.as_ref().map(|u| u.get_base_input_tokens()).unwrap_or(0);
        let output_tokens = usage.as_ref().map(|u| u.get_output_tokens()).unwrap_or(0);
        let cache_hit_tokens = usage.as_ref().map(|u| u.get_cache_hit_tokens()).unwrap_or(0);
        // Gateway extension field; no 5m/1h split in Responses format → billed as 5m.
        let cache_creation_tokens = usage.as_ref().map(|u| u.get_cache_creation_tokens()).unwrap_or(0);
        let cache_creation_1h_tokens = 0;

        crate::observability::metrics::record_request(&model2, 200, start.elapsed());
        crate::observability::metrics::record_tokens(&model2, input_tokens, output_tokens);

        let mut req_meta = req_meta;
        if let Some(ref mut meta) = req_meta {
            meta.response_body = debug_body;
            meta.first_token_ms = first_token_ms;
        }

        let result = settle(
            &state2,
            &user_id,
            &model2,
            TokenUsage {
                input_tokens,
                output_tokens,
                cache_hit_tokens,
                cache_creation_tokens,
                cache_creation_1h_tokens,
            },
            latency_ms,
            200,
            None,
            req_meta,
        )
        .await;
        tail.release(tx, result.is_ok()).await;
    });

    let body_stream = ReceiverStream::new(rx);
    let body = Body::from_stream(body_stream);

    let response = Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/event-stream")
        .header("cache-control", "no-cache")
        .header("connection", "keep-alive")
        .body(body)
        .map_err(|e| AppError::Internal(format!("Failed to build SSE response: {}", e)))?;

    Ok(response)
}

#[cfg(test)]
mod responses_handler_tests {
    use super::*;
    use crate::responses::OpenAIResponsesRequest;

    fn req_from(input: serde_json::Value) -> OpenAIResponsesRequest {
        OpenAIResponsesRequest {
            model: "gpt-5".to_string(),
            stream: None,
            input: Some(input),
            extra: Default::default(),
        }
    }

    #[test]
    fn test_extract_first_input_from_string() {
        let r = req_from(serde_json::json!("Hello, world"));
        assert_eq!(extract_first_responses_input(&r).as_deref(), Some("Hello, world"));
    }

    #[test]
    fn test_extract_first_input_from_array_with_blocks() {
        let r = req_from(serde_json::json!([
            {"role": "system", "content": [{"type": "input_text", "text": "ignore me"}]},
            {"role": "user", "content": [{"type": "input_text", "text": "the user line"}]}
        ]));
        assert_eq!(
            extract_first_responses_input(&r).as_deref(),
            Some("the user line")
        );
    }

    #[test]
    fn test_extract_first_input_returns_none_when_no_user_role() {
        let r = req_from(serde_json::json!([
            {"role": "system", "content": [{"type": "input_text", "text": "sys"}]}
        ]));
        assert!(extract_first_responses_input(&r).is_none());
    }

    #[test]
    fn test_extract_first_input_returns_none_when_input_omitted() {
        let r = OpenAIResponsesRequest {
            model: "gpt-5".to_string(),
            stream: None,
            input: None,
            extra: Default::default(),
        };
        assert!(extract_first_responses_input(&r).is_none());
    }

    #[test]
    fn test_extract_first_input_truncates_at_200_chars() {
        let long = "x".repeat(500);
        let r = req_from(serde_json::json!(long));
        let extracted = extract_first_responses_input(&r).unwrap();
        assert!(extracted.len() <= 200);
    }
}
