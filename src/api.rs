use anyhow::Context;
use async_stream::stream;
use futures_util::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::config::Config;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
}

impl Message {
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".to_string(),
            content: Some(content.into()),
            reasoning_content: None,
            reasoning: None,
            name: None,
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn assistant(content: impl Into<String>, reasoning: Option<String>) -> Self {
        Self {
            role: "assistant".to_string(),
            content: Some(content.into()),
            reasoning_content: reasoning.clone(),
            reasoning,
            name: None,
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".to_string(),
            content: Some(content.into()),
            reasoning_content: None,
            reasoning: None,
            name: None,
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: "tool".to_string(),
            content: Some(content.into()),
            reasoning_content: None,
            reasoning: None,
            name: None,
            tool_calls: None,
            tool_call_id: Some(tool_call_id.into()),
        }
    }

    pub fn content_text(&self) -> &str {
        self.content.as_deref().unwrap_or("")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ToolCall {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default = "default_function_type")]
    pub type_: String,
    #[serde(default)]
    pub function: FunctionCall,
}

fn default_function_type() -> String {
    "function".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FunctionCall {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub arguments: String,
}

/// Tool specification sent to the API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSpec {
    #[serde(rename = "type")]
    pub type_: String,
    pub function: ToolFunctionSpec,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolFunctionSpec {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub object: String,
    pub created: i64,
    pub owned_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelsResponse {
    pub data: Vec<ModelInfo>,
    pub object: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<Message>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ToolSpec>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatCompletionResponse {
    pub id: String,
    pub object: String,
    pub created: i64,
    pub model: String,
    pub choices: Vec<Choice>,
    pub usage: Option<Usage>,
    pub timings: Option<HashMap<String, serde_json::Value>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Choice {
    pub index: usize,
    pub message: Message,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Usage {
    pub prompt_tokens: usize,
    pub completion_tokens: usize,
    pub total_tokens: usize,
}

/// One chunk from a streaming chat completion (SSE).
#[derive(Debug, Clone, Deserialize)]
pub struct StreamChunk {
    #[serde(default)]
    pub choices: Vec<StreamChoice>,
    pub usage: Option<Usage>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StreamChoice {
    pub delta: StreamDelta,
    #[allow(dead_code)]
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct StreamDelta {
    #[allow(dead_code)]
    pub role: Option<String>,
    pub content: Option<String>,
    pub reasoning_content: Option<String>,
    pub reasoning: Option<String>,
    pub tool_calls: Option<Vec<StreamToolCallDelta>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StreamToolCallDelta {
    pub index: usize,
    pub id: Option<String>,
    #[serde(rename = "type")]
    #[allow(dead_code)]
    pub type_: Option<String>,
    pub function: Option<StreamFunctionDelta>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StreamFunctionDelta {
    pub name: Option<String>,
    pub arguments: Option<String>,
}

/// Events emitted by the streaming API call.
#[derive(Debug)]
pub enum StreamEvent {
    /// Text/reasoning delta arrived.
    Delta {
        content: Option<String>,
        reasoning: Option<String>,
    },
    /// Tool call delta(s) arrived.
    ToolCallDelta(Vec<StreamToolCallDelta>),
    /// Finish reason received (stop / tool_calls / ...).
    Finish {
        #[allow(dead_code)]
        reason: String,
    },
    /// Stream finished; usage may be attached.
    Done { usage: Option<Usage> },
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("API error: {message} (type: {error_type})")]
    ErrorResponse { message: String, error_type: String },
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("Request failed: {0}")]
    Other(#[from] anyhow::Error),
}

#[derive(Debug, Deserialize)]
struct ErrorResponse {
    error: ErrorDetail,
}

#[derive(Debug, Deserialize)]
struct ErrorDetail {
    message: String,
    #[serde(rename = "type")]
    error_type: String,
}

#[derive(Clone)]
pub struct ApiClient {
    client: reqwest::Client,
    config: Config,
}

impl ApiClient {
    pub fn new(config: Config) -> Self {
        Self {
            client: reqwest::Client::new(),
            config,
        }
    }

    fn auth_header(&self) -> String {
        format!("Bearer {}", self.config.api_key)
    }

    pub async fn list_models(&self) -> Result<Vec<ModelInfo>, ApiError> {
        let url = format!("{}/v1/models", self.config.endpoint);
        let response = self
            .client
            .get(&url)
            .header("Authorization", self.auth_header())
            .send()
            .await?;

        let status = response.status();
        let body = response.text().await?;

        if !status.is_success() {
            return Err(parse_error_resp(&body, status.as_u16()));
        }

        let models: ModelsResponse =
            serde_json::from_str(&body).context("Failed to parse models response")?;
        Ok(models.data)
    }

    pub async fn chat_completion(
        &self,
        request: &ChatCompletionRequest,
    ) -> Result<ChatCompletionResponse, ApiError> {
        let url = format!("{}/v1/chat/completions", self.config.endpoint);
        let response = self
            .client
            .post(&url)
            .header("Authorization", self.auth_header())
            .header("Content-Type", "application/json")
            .json(request)
            .send()
            .await?;

        let status = response.status();
        let body = response.text().await?;

        if !status.is_success() {
            return Err(parse_error_resp(&body, status.as_u16()));
        }

        let completion: ChatCompletionResponse =
            serde_json::from_str(&body).context("Failed to parse chat completion response")?;
        Ok(completion)
    }

    /// Streaming chat completion. Parses SSE into a stream of events.
    pub fn chat_completion_stream(
        &self,
        mut request: ChatCompletionRequest,
    ) -> impl Stream<Item = Result<StreamEvent, ApiError>> + Send {
        request.stream = Some(true);
        let client = self.client.clone();
        let url = format!("{}/v1/chat/completions", self.config.endpoint);
        let auth = self.auth_header();

        stream! {
            let response = match client
                .post(&url)
                .header("Authorization", auth)
                .header("Content-Type", "application/json")
                .header("Accept", "text/event-stream")
                .json(&request)
                .send()
                .await
            {
                Ok(r) => r,
                Err(e) => {
                    yield Err(ApiError::Http(e));
                    return;
                }
            };

            let status = response.status();
            if !status.is_success() {
                let body = response.text().await.unwrap_or_default();
                yield Err(parse_error_resp(&body, status.as_u16()));
                return;
            }

            let mut byte_stream = response.bytes_stream();
            // Buffer raw bytes and only decode complete SSE events, so a
            // multi-byte UTF-8 character split across network reads is
            // never corrupted or dropped.
            let mut buffer: Vec<u8> = Vec::new();

            while let Some(chunk) = byte_stream.next().await {
                let bytes = match chunk {
                    Ok(b) => b,
                    Err(e) => {
                        yield Err(ApiError::Http(e));
                        return;
                    }
                };
                buffer.extend_from_slice(&bytes);

                // Parse complete SSE events (separated by a blank line).
                while let Some(pos) = find_event_boundary(&buffer) {
                    let event_bytes: Vec<u8> = buffer[..pos].to_vec();
                    buffer = buffer[pos + 2..].to_vec();
                    let event_text = String::from_utf8_lossy(&event_bytes);

                    match parse_sse_event(&event_text) {
                        SseParse::Events(events) => {
                            for event in events {
                                yield Ok(event);
                            }
                        }
                        SseParse::Done => return,
                        SseParse::Skip => {}
                    }
                }
            }

            // Flush any remaining buffered event.
            if !buffer.is_empty() {
                let event_text = String::from_utf8_lossy(&buffer);
                if let SseParse::Events(events) = parse_sse_event(&event_text) {
                    for event in events {
                        yield Ok(event);
                    }
                }
            }
        }
    }
}

fn parse_error_resp(body: &str, status: u16) -> ApiError {
    if let Ok(err_resp) = serde_json::from_str::<ErrorResponse>(body) {
        ApiError::ErrorResponse {
            message: err_resp.error.message,
            error_type: err_resp.error.error_type,
        }
    } else {
        ApiError::ErrorResponse {
            message: format!("HTTP {}: {}", status, body),
            error_type: "http_error".to_string(),
        }
    }
}

/// Find the blank line separating two SSE events  (the byte index of the
/// first  of the two newlines).
fn find_event_boundary(buffer: &[u8]) -> Option<usize> {
    buffer.windows(2).position(|w| w == b"\n\n")
}

enum SseParse {
    Events(Vec<StreamEvent>),
    Done,
    Skip,
}

fn parse_sse_event(text: &str) -> SseParse {
    for line in text.lines() {
        let line = line.trim();
        if let Some(data) = line.strip_prefix("data:") {
            let data = data.trim();
            if data == "[DONE]" {
                return SseParse::Done;
            }
            let chunk: StreamChunk = match serde_json::from_str(data) {
                Ok(c) => c,
                Err(_) => continue,
            };

            if chunk.choices.is_empty() {
                // Usage-only final chunk.
                if chunk.usage.is_some() {
                    return SseParse::Events(vec![StreamEvent::Done { usage: chunk.usage }]);
                }
                return SseParse::Skip;
            }

            let choice = &chunk.choices[0];
            let mut events: Vec<StreamEvent> = Vec::new();

            let reasoning = choice
                .delta
                .reasoning_content
                .clone()
                .or_else(|| choice.delta.reasoning.clone());

            // Text first, so a chunk carrying both text and tool calls
            // never loses its content.
            if choice.delta.content.is_some() || reasoning.is_some() {
                events.push(StreamEvent::Delta {
                    content: choice.delta.content.clone(),
                    reasoning,
                });
            }

            if let Some(tool_calls) = &choice.delta.tool_calls {
                if !tool_calls.is_empty() {
                    events.push(StreamEvent::ToolCallDelta(tool_calls.clone()));
                }
            }

            if let Some(reason) = &choice.finish_reason {
                events.push(StreamEvent::Finish {
                    reason: reason.clone(),
                });
            }

            if events.is_empty() {
                return SseParse::Skip;
            }
            return SseParse::Events(events);
        }
    }
    SseParse::Skip
}
