//! 统一的客户端：按供应商的协议发出请求，读取流式响应。
//!
//! [`Client::chat`] 流式请求并返回完整回复；[`Client::models`] 拉取模型列表；取消标志置位即停。

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use wink_core::ai::Protocol;
use wink_core::chat::{ChatMessage, ChatRequest, ChatResult, ChatRole, StreamEvent, ToolCall, Usage};

use crate::{Error, Result, anthropic, gemini, openai, responses, sse};

/// 一次请求的连接目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// 协议。
    pub endpoint_protocol: Protocol,
    /// 接口根地址。
    pub endpoint_base_url: String,
    /// API Key。
    pub endpoint_api_key: String,
}

impl Endpoint {
    /// 构造一个连接目标。
    pub fn new(
        endpoint_protocol: Protocol,
        endpoint_base_url: impl Into<String>,
        endpoint_api_key: impl Into<String>,
    ) -> Endpoint {
        Endpoint {
            endpoint_protocol,
            endpoint_base_url: endpoint_base_url.into(),
            endpoint_api_key: endpoint_api_key.into(),
        }
    }

    /// 检查配置是否完整。
    /// # Errors
    /// 地址为空或不是 `http(s)://`，或缺少密钥。
    pub fn validate(&self) -> Result<()> {
        let base = self.endpoint_base_url.trim();
        if base.is_empty() {
            return Err(Error::Config("接口地址为空".to_owned()));
        }
        if !(base.starts_with("http://") || base.starts_with("https://")) {
            return Err(Error::Config(format!(
                "接口地址必须以 http:// 或 https:// 开头：{base}"
            )));
        }
        if self.endpoint_api_key.trim().is_empty() {
            return Err(Error::Config("缺少 API Key".to_owned()));
        }
        Ok(())
    }
}

/// 模型网关。
#[derive(Debug, Clone)]
pub struct Client {
    /// 读取响应正文的超时：每次读取的间隔上限，不是整段生成的总时长。
    pub read_timeout: Option<Duration>,
    /// 建立连接与等待响应头的超时。
    pub connect_timeout: Duration,
    /// 响应正文的大小上限（字节）。
    pub body_limit: u64,
}

impl Default for Client {
    fn default() -> Client {
        Client {
            read_timeout: Some(Duration::from_secs(300)),
            connect_timeout: Duration::from_secs(30),
            body_limit: 512 * 1024 * 1024,
        }
    }
}

impl Client {
    /// 以默认设置构造客户端。
    pub fn new() -> Client {
        Client::default()
    }

    /// 发一次对话请求。`sink` 收到流式增量；返回拼好的完整回复。
    /// # Errors
    /// 配置有误、网络失败、供应商返回错误、响应无法解析，或请求被取消。
    pub fn chat(
        &self,
        endpoint: &Endpoint,
        request: &ChatRequest,
        cancel: &AtomicBool,
        sink: &mut dyn FnMut(StreamEvent),
    ) -> Result<ChatResult> {
        endpoint.validate()?;
        let (url, body) = match endpoint.endpoint_protocol {
            Protocol::OpenAi => (
                openai::chat_url(&endpoint.endpoint_base_url),
                openai::body(request, true),
            ),
            Protocol::OpenAiResponses => (
                responses::chat_url(&endpoint.endpoint_base_url),
                responses::body(request, true),
            ),
            Protocol::Anthropic => (
                anthropic::chat_url(&endpoint.endpoint_base_url),
                anthropic::body(request, true),
            ),
            Protocol::Gemini => (
                gemini::chat_url(&endpoint.endpoint_base_url, &request.model_name),
                gemini::body(request),
            ),
        };
        let mut response = self.send(endpoint, &url, &body, true)?;
        let reader = response.body_mut().with_config().limit(self.body_limit).reader();
        let mut collector = Collector::new(sink);
        match endpoint.endpoint_protocol {
            Protocol::OpenAi => {
                let mut state = openai::Stream::new();
                sse::events(reader, cancel, |event| {
                    if let Some(value) = sse::json_data(&event.event_data)? {
                        openai::on_event(&mut state, &value, &mut |item| collector.push(item))?;
                    }
                    Ok(())
                })?;
                openai::finish(&mut state, &mut |item| collector.push(item));
            }
            Protocol::OpenAiResponses => {
                let mut state = responses::Stream::new();
                sse::events(reader, cancel, |event| {
                    if let Some(value) = sse::json_data(&event.event_data)? {
                        responses::on_event(&mut state, &value, &mut |item| collector.push(item))?;
                    }
                    Ok(())
                })?;
                responses::finish(&mut state, &mut |item| collector.push(item));
            }
            Protocol::Anthropic => {
                let mut state = anthropic::Stream::new();
                sse::events(reader, cancel, |event| {
                    if let Some(value) = sse::json_data(&event.event_data)? {
                        anthropic::on_event(&mut state, &event.event_name, &value, &mut |item| collector.push(item))?;
                    }
                    Ok(())
                })?;
                anthropic::finish(&mut state, &mut |item| collector.push(item));
            }
            Protocol::Gemini => {
                let mut state = gemini::Stream::new();
                sse::events(reader, cancel, |event| {
                    if let Some(value) = sse::json_data(&event.event_data)? {
                        gemini::on_event(&mut state, &value, &mut |item| collector.push(item))?;
                    }
                    Ok(())
                })?;
                gemini::finish(&mut state, &mut |item| collector.push(item));
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        Ok(collector.into_result())
    }

    /// 发一次非流式的对话请求，等整段回复返回。供应商不支持流式时用它。
    /// # Errors
    /// 配置有误、网络失败、供应商返回错误，或响应无法解析。
    pub fn complete(&self, endpoint: &Endpoint, request: &ChatRequest) -> Result<ChatResult> {
        endpoint.validate()?;
        type Parse = fn(&serde_json::Value) -> Result<ChatResult>;
        let (url, body, parse): (String, serde_json::Value, Parse) = match endpoint.endpoint_protocol {
            Protocol::OpenAi => (
                openai::chat_url(&endpoint.endpoint_base_url),
                openai::body(request, false),
                openai::parse_response,
            ),
            Protocol::OpenAiResponses => (
                responses::chat_url(&endpoint.endpoint_base_url),
                responses::body(request, false),
                responses::parse_response,
            ),
            Protocol::Anthropic => (
                anthropic::chat_url(&endpoint.endpoint_base_url),
                anthropic::body(request, false),
                anthropic::parse_response,
            ),
            Protocol::Gemini => (
                gemini::sync_url(&endpoint.endpoint_base_url, &request.model_name),
                gemini::body(request),
                gemini::parse_response,
            ),
        };
        let mut response = self.send(endpoint, &url, &body, false)?;
        let text = response
            .body_mut()
            .with_config()
            .limit(self.body_limit)
            .lossy_utf8(true)
            .read_to_string()
            .map_err(|error| Error::Http(error.to_string()))?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| Error::Parse(format!("{error}：{}", sse::truncate(&text, 200))))?;
        parse(&value)
    }

    /// 拉取供应商账号下的模型列表。
    /// # Errors
    /// 配置有误、网络失败、供应商返回错误，或响应无法解析。
    pub fn models(&self, endpoint: &Endpoint) -> Result<Vec<String>> {
        endpoint.validate()?;
        let (url, auth) = match endpoint.endpoint_protocol {
            Protocol::OpenAi => (openai::models_url(&endpoint.endpoint_base_url), Auth::Bearer),
            Protocol::OpenAiResponses => (responses::models_url(&endpoint.endpoint_base_url), Auth::Bearer),
            Protocol::Anthropic => (anthropic::models_url(&endpoint.endpoint_base_url), Auth::Anthropic),
            Protocol::Gemini => (gemini::models_url(&endpoint.endpoint_base_url), Auth::Gemini),
        };
        let mut builder = self.agent().get(&url).header("Accept", "application/json");
        let key = endpoint.endpoint_api_key.trim();
        builder = match auth {
            Auth::Bearer => builder.header("Authorization", format!("Bearer {key}")),
            Auth::Anthropic => builder
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01"),
            Auth::Gemini => builder.header("x-goog-api-key", key),
        };
        let mut response = builder.call().map_err(|error| map_error(&url, error))?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .with_config()
            .limit(16 * 1024 * 1024)
            .lossy_utf8(true)
            .read_to_string()
            .map_err(|error| Error::Http(error.to_string()))?;
        if !(200..300).contains(&status) {
            return Err(Error::Status {
                status,
                body: sse::truncate(&text, 2000),
            });
        }
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| Error::Parse(format!("{error}：{}", sse::truncate(&text, 200))))?;
        Ok(match endpoint.endpoint_protocol {
            Protocol::OpenAi => openai::parse_models(&value),
            Protocol::OpenAiResponses => responses::parse_models(&value),
            Protocol::Anthropic => anthropic::parse_models(&value),
            Protocol::Gemini => gemini::parse_models(&value),
        })
    }

    fn agent(&self) -> ureq::Agent {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(self.connect_timeout))
            .timeout_recv_response(Some(self.connect_timeout))
            .timeout_recv_body(self.read_timeout)
            // 供应商的错误信息在正文里，自己读出来。
            .http_status_as_error(false)
            .user_agent(concat!("wink/", env!("CARGO_PKG_VERSION")))
            .build();
        ureq::Agent::new_with_config(config)
    }

    fn send(
        &self,
        endpoint: &Endpoint,
        url: &str,
        body: &serde_json::Value,
        stream: bool,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        let accept = if stream {
            "text/event-stream"
        } else {
            "application/json"
        };
        let builder = self
            .agent()
            .post(url)
            .header("Content-Type", "application/json")
            .header("Accept", accept);
        let builder = match endpoint.endpoint_protocol {
            Protocol::OpenAi => openai::headers(builder, &endpoint.endpoint_api_key),
            Protocol::OpenAiResponses => responses::headers(builder, &endpoint.endpoint_api_key),
            Protocol::Anthropic => anthropic::headers(builder, &endpoint.endpoint_api_key),
            Protocol::Gemini => gemini::headers(builder, &endpoint.endpoint_api_key),
        };
        let response = builder.send_json(body).map_err(|error| map_error(url, error))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            let mut response = response;
            let text = response
                .body_mut()
                .with_config()
                .limit(1024 * 1024)
                .lossy_utf8(true)
                .read_to_string()
                .unwrap_or_default();
            return Err(Error::Status {
                status,
                body: sse::truncate(&text, 2000),
            });
        }
        Ok(response)
    }
}

/// 列表请求的鉴权方式。
enum Auth {
    Bearer,
    Anthropic,
    Gemini,
}

fn map_error(url: &str, error: ureq::Error) -> Error {
    match error {
        ureq::Error::StatusCode(status) => Error::Status {
            status,
            body: String::new(),
        },
        ureq::Error::Io(error) => Error::Http(format!("{url}：{error}")),
        ureq::Error::Timeout(timeout) => Error::Http(format!("{url}：超时（{timeout:?}）")),
        other => Error::Http(format!("{url}：{other}")),
    }
}

/// 把流式回调包一层，顺带累积结果：正文、思考内容、工具调用、用量。
pub struct Collector<'a> {
    sink: &'a mut dyn FnMut(StreamEvent),
    text: String,
    reasoning: String,
    calls: Vec<ToolCall>,
    usage: Option<Usage>,
}

impl<'a> Collector<'a> {
    /// 以 `sink` 构造；`sink` 收到每个流式事件。
    pub fn new(sink: &'a mut dyn FnMut(StreamEvent)) -> Collector<'a> {
        Collector {
            sink,
            text: String::new(),
            reasoning: String::new(),
            calls: Vec::new(),
            usage: None,
        }
    }

    /// 处理一个事件：累积它，并转交给 `sink`。
    pub fn push(&mut self, event: StreamEvent) {
        match &event {
            StreamEvent::Text(chunk) => self.text.push_str(chunk),
            StreamEvent::Reasoning(chunk) => self.reasoning.push_str(chunk),
            StreamEvent::ToolCall(call) => self.calls.push(call.clone()),
            StreamEvent::Usage(reported) => {
                let mut total = self.usage.unwrap_or_default();
                total.add(reported);
                self.usage = Some(total);
            }
        }
        (self.sink)(event);
    }

    /// 拼出完整的回复。
    pub fn into_result(self) -> ChatResult {
        ChatResult {
            reply_message: ChatMessage {
                message_role: ChatRole::Assistant,
                message_content: self.text,
                reasoning_content: (!self.reasoning.is_empty()).then_some(self.reasoning),
                tool_calls: self.calls,
                tool_call_id: None,
                tool_name: None,
            },
            token_usage: self.usage,
        }
    }
}
