use super::*;
// ─────────────────────────────────────────────
// POST /v1/chat/completions
// ─────────────────────────────────────────────

pub async fn chat_completions(
    State(state): State<GatewayState>,
    auth: ProxyAuth,
    headers: HeaderMap,
    Json(req): Json<ChatCompletionRequest>,
) -> Result<Response, AppError> {
    let start = Instant::now();
    let user_id = auth.user_id;
    let model_name = req.model.clone();
    let is_stream = req.stream.unwrap_or(false);
    let message_count = req.messages.len() as i32;
    let first_user_message = extract_first_user_message(&req);

    // [3b] Check model is enabled
    let mut state = admit(state, &user_id, auth.version, &model_name).await?;

    // [3d] Build upstream request
    let mut body = serde_json::to_value(&req)
        .map_err(|e| AppError::BadRequest(format!("Invalid request body: {}", e)))?;
    crate::application::review::check(
        &mut state,
        &user_id,
        auth.version,
        &model_name,
        "chat",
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

    let upstream_req =
        transport::build_upstream_request(&state, "/v1/chat/completions", body, is_stream, &headers).await?;

    // [3e] Send to upstream
    let upstream_resp = send_upstream(
        &mut state,
        upstream_req,
        &user_id,
        auth.version,
        &model_name,
        "chat",
        is_stream,
    )
    .await?;
    let upstream_status = upstream_resp.status();
    if !upstream_status.is_success() {
        let error_body = String::from_utf8_lossy(&read_response(&state, upstream_resp).await?).into_owned();
        let latency_ms = start.elapsed().as_millis() as i32;
        let status_code = upstream_status.as_u16() as i32;
        tracing::warn!(model = %model_name, status = %upstream_status, stream = is_stream, "Upstream error");
        crate::observability::metrics::record_upstream_error(&model_name, "http_error");
        crate::observability::metrics::record_request(&model_name, upstream_status.as_u16(), start.elapsed());

        // Record failed request for observability
        let error_msg = truncate(&error_body, 500).to_string();
        let mut meta = extract_request_meta(
            &headers,
            "/v1/chat/completions",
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
        let mut meta = extract_request_meta(
            &headers,
            "/v1/chat/completions",
            true,
            message_count,
            first_user_message,
        );
        meta.request_body = debug_req_body;
        handle_stream_response(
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
            "/v1/chat/completions",
            false,
            message_count,
            first_user_message,
        );
        meta.request_body = debug_req_body;
        handle_non_stream_response(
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

// ─────────────────────────────────────────────
// POST /v1/completions
// ─────────────────────────────────────────────

pub async fn completions(
    State(state): State<GatewayState>,
    auth: ProxyAuth,
    headers: HeaderMap,
    Json(req): Json<CompletionRequest>,
) -> Result<Response, AppError> {
    let start = Instant::now();
    let user_id = auth.user_id;
    let model_name = req.model.clone();
    let is_stream = req.stream.unwrap_or(false);

    let mut state = admit(state, &user_id, auth.version, &model_name).await?;

    let mut body = serde_json::to_value(&req)
        .map_err(|e| AppError::BadRequest(format!("Invalid request body: {}", e)))?;
    crate::application::review::check(
        &mut state,
        &user_id,
        auth.version,
        &model_name,
        "completion",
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

    let upstream_req =
        transport::build_upstream_request(&state, "/v1/completions", body, is_stream, &headers).await?;

    let upstream_resp = send_upstream(
        &mut state,
        upstream_req,
        &user_id,
        auth.version,
        &model_name,
        "completion",
        is_stream,
    )
    .await?;
    let upstream_status = upstream_resp.status();

    if !upstream_status.is_success() {
        let error_body = String::from_utf8_lossy(&read_response(&state, upstream_resp).await?).into_owned();
        let latency_ms = start.elapsed().as_millis() as i32;
        let status_code = upstream_status.as_u16() as i32;
        crate::observability::metrics::record_upstream_error(&model_name, "http_error");
        crate::observability::metrics::record_request(&model_name, upstream_status.as_u16(), start.elapsed());

        let error_msg = truncate(&error_body, 500).to_string();
        let mut meta = extract_request_meta(&headers, "/v1/completions", is_stream, 0, None);
        meta.request_body = debug_req_body;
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

    let mut meta = extract_request_meta(&headers, "/v1/completions", is_stream, 0, None);
    meta.request_body = debug_req_body;
    if is_stream {
        handle_stream_response(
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
        handle_non_stream_response(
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

// ─────────────────────────────────────────────
// POST /v1/embeddings
// ─────────────────────────────────────────────

pub async fn embeddings(
    State(state): State<GatewayState>,
    auth: ProxyAuth,
    headers: HeaderMap,
    Json(req): Json<EmbeddingRequest>,
) -> Result<Response, AppError> {
    let start = Instant::now();
    let user_id = auth.user_id;
    let model_name = req.model.clone();

    let mut state = admit(state, &user_id, auth.version, &model_name).await?;

    let mut body = serde_json::to_value(&req)
        .map_err(|e| AppError::BadRequest(format!("Invalid request body: {}", e)))?;
    crate::application::review::check(
        &mut state,
        &user_id,
        auth.version,
        &model_name,
        "embedding",
        review_session(&headers),
        &mut body,
    )
    .await?;

    let upstream_req =
        transport::build_upstream_request(&state, "/v1/embeddings", body, false, &headers).await?;

    let upstream_resp = send_upstream(
        &mut state,
        upstream_req,
        &user_id,
        auth.version,
        &model_name,
        "embedding",
        false,
    )
    .await?;
    let upstream_status = upstream_resp.status();

    if !upstream_status.is_success() {
        let error_body = String::from_utf8_lossy(&read_response(&state, upstream_resp).await?).into_owned();
        let latency_ms = start.elapsed().as_millis() as i32;
        let status_code = upstream_status.as_u16() as i32;
        crate::observability::metrics::record_upstream_error(&model_name, "http_error");
        crate::observability::metrics::record_request(&model_name, upstream_status.as_u16(), start.elapsed());

        let error_msg = truncate(&error_body, 500).to_string();
        let meta = extract_request_meta(&headers, "/v1/embeddings", false, 0, None);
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

    let resp_bytes = read_response(&state, upstream_resp).await?;

    let resp_body: serde_json::Value = match serde_json::from_slice(&resp_bytes) {
        Ok(value) => value,
        Err(_) => {
            crate::application::settlement::flag(&state, "read").await?;
            return Err(AppError::Uncertain(state.request_id.clone()));
        }
    };

    let latency_ms = start.elapsed().as_millis() as i32;
    let status_code = upstream_status.as_u16() as i32;

    // Extract usage (embeddings: prompt_tokens only)
    let input_tokens = resp_body
        .get("usage")
        .and_then(|u| u.get("prompt_tokens"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0) as i32;

    // Await the independent settlement task
    let state2 = state.clone();
    let user_id2 = user_id.clone();
    let model2 = model_name.clone();
    let meta = extract_request_meta(&headers, "/v1/embeddings", false, 0, None);
    tokio::spawn(async move {
        settle(
            &state2,
            &user_id2,
            &model2,
            TokenUsage {
                input_tokens,
                output_tokens: 0,
                cache_hit_tokens: 0,
                cache_creation_tokens: 0,
                cache_creation_1h_tokens: 0,
            },
            latency_ms,
            status_code,
            None,
            Some(meta),
        )
        .await
    })
    .await
    .map_err(|_| AppError::Uncertain(state.request_id.clone()))??;

    crate::observability::metrics::record_request(&model_name, status_code as u16, start.elapsed());

    Ok((
        StatusCode::from_u16(upstream_status.as_u16()).unwrap_or(StatusCode::OK),
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        resp_bytes,
    )
        .into_response())
}

// ─────────────────────────────────────────────
// GET /v1/models
// ─────────────────────────────────────────────

pub async fn list_models(State(state): State<GatewayState>) -> Result<Json<ModelListResponse>, AppError> {
    let models = state.stores.gateway.enabled_models().await?;

    let data = models
        .into_iter()
        .map(|(name, _display)| ModelObject {
            id: name.clone(),
            object: "model".to_string(),
            created: None,
            owned_by: "tokreef".to_string(),
        })
        .collect();

    Ok(Json(ModelListResponse {
        object: "list".to_string(),
        data,
    }))
}
/// Handle a non-streaming upstream response.
async fn handle_non_stream_response(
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

    let usage = stream::extract_usage_from_response(&resp_body);
    let latency_ms = start.elapsed().as_millis() as i32;
    let status_code = upstream_status.as_u16() as i32;

    // OpenAI-format prompt_tokens INCLUDES cache; bill only the non-cached portion
    // (cache read/creation are billed separately below). See Usage::get_non_cached_input_tokens.
    let input_tokens = usage
        .as_ref()
        .map(|u| u.get_non_cached_input_tokens())
        .unwrap_or(0);
    let output_tokens = usage.as_ref().map(|u| u.get_output_tokens()).unwrap_or(0);
    let cache_hit_tokens = usage.as_ref().map(|u| u.get_cache_hit_tokens()).unwrap_or(0);
    let cache_creation_tokens = usage
        .as_ref()
        .map(|u| u.get_cache_creation_5m_tokens())
        .unwrap_or(0);
    let cache_creation_1h_tokens = usage
        .as_ref()
        .map(|u| u.get_cache_creation_1h_tokens())
        .unwrap_or(0);

    let error_msg = if !upstream_status.is_success() {
        Some(truncate(&String::from_utf8_lossy(&resp_bytes), 500).to_string())
    } else {
        None
    };

    // Capture response body for debug mode
    if debug {
        if let Some(ref mut meta) = req_meta {
            let resp_str = String::from_utf8_lossy(&resp_bytes);
            meta.response_body = Some(truncate(&resp_str, crate::proxy::DEBUG_BODY_MAX).to_string());
        }
    }

    // Await the independent settlement task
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

/// Handle a streaming upstream response: relay SSE chunks, capture final usage.
async fn handle_stream_response(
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

    // Spawn relay task
    tokio::spawn(async move {
        let (usage, mut tail) = stream::relay_sse_stream(upstream_resp, &tx, debug, start).await;
        let first_token_ms = tail.first;
        let debug_body = tail.debug.take();
        if !tail.complete && usage.is_none() {
            let _ = crate::application::settlement::flag(&state2, "incomplete").await;
            tail.release(tx, false).await;
            return;
        }
        let latency_ms = start.elapsed().as_millis() as i32;

        // OpenAI-format prompt_tokens INCLUDES cache; bill only the non-cached portion.
        let input_tokens = usage
            .as_ref()
            .map(|u| u.get_non_cached_input_tokens())
            .unwrap_or(0);
        let output_tokens = usage.as_ref().map(|u| u.get_output_tokens()).unwrap_or(0);
        let cache_hit_tokens = usage.as_ref().map(|u| u.get_cache_hit_tokens()).unwrap_or(0);
        let cache_creation_tokens = usage
            .as_ref()
            .map(|u| u.get_cache_creation_5m_tokens())
            .unwrap_or(0);
        let cache_creation_1h_tokens = usage
            .as_ref()
            .map(|u| u.get_cache_creation_1h_tokens())
            .unwrap_or(0);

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

    // Build SSE response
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

/// Extract the first user-role message from a chat completion request (truncated).
fn extract_first_user_message(req: &ChatCompletionRequest) -> Option<String> {
    for msg in &req.messages {
        if msg.role == "user" {
            if let Some(content) = &msg.content {
                let text = match content {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                return Some(truncate(&text, 200).to_string());
            }
        }
    }
    None
}
