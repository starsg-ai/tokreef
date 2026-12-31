use std::time::Instant;

use axum::{
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use bytes::Bytes;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::application::{
    gateway::admit,
    settlement::{settle, truncate, RequestMeta},
};
use crate::auth::middleware::ProxyAuth;
use crate::claude::ClaudeMessagesRequest;
use crate::domains::billing::TokenUsage;
use crate::error::AppError;
use crate::openai::{
    ChatCompletionRequest, CompletionRequest, EmbeddingRequest, ModelListResponse, ModelObject,
};
use crate::proxy::{stream, transport};
use crate::responses::OpenAIResponsesRequest;
use crate::state::GatewayState;

mod claude;
mod openai;
mod responses;
pub use self::{claude::*, openai::*, responses::*};
fn review_session(headers: &HeaderMap) -> Option<&[u8]> {
    ["x-session-id", "x-claude-code-session-id", "session-id"]
        .iter()
        .find_map(|key| headers.get(*key))
        .map(|h| h.as_bytes())
}

fn extract_request_meta(
    headers: &HeaderMap,
    path: &str,
    is_stream: bool,
    message_count: i32,
    first_user_message: Option<String>,
) -> RequestMeta {
    let client_ip = headers
        .get("x-forwarded-for")
        .or_else(|| headers.get("x-real-ip"))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(',').next().unwrap_or(s).trim().to_string());
    let user_agent = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .map(|s| truncate(s, 200).to_string());
    RequestMeta {
        method: "POST".to_string(),
        path: path.to_string(),
        is_stream,
        message_count,
        first_user_message,
        client_ip,
        user_agent,
        request_body: None,
        response_body: None,
        first_token_ms: None,
    }
}

/// Check if debug mode is enabled.
fn is_debug_mode(state: &GatewayState) -> bool {
    state.runtime.debug_active()
}
use crate::infrastructure::upstream::transport::send_upstream;

async fn read_response(state: &GatewayState, response: reqwest::Response) -> Result<Bytes, AppError> {
    match response.bytes().await {
        Ok(body) => Ok(body),
        Err(_) => {
            crate::application::settlement::flag(state, "read").await?;
            Err(AppError::Uncertain(state.request_id.clone()))
        }
    }
}
