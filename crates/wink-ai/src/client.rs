//! 统一的客户端：按供应商的协议发出请求，读取流式响应。
//!
//! [`Client::chat`] 发一次流式对话请求，把增量交给回调并返回拼好的完整回复；[`Client::models`] 拉取模型列表；取消标志由调用方持有，置位后读取在下一条 SSE 事件处停止。

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use wink_core::ai::Protocol;
use wink_core::chat::{ChatMessage, ChatRequest, ChatResult, ChatRole, StreamEvent, ToolCall, Usage};

use crate::{Error, Result, anthropic, gemini, openai, responses, sse};

/// 一次请求的连接目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// 协议。
    pub protocol: Protocol,
    /// 接口根地址。
    pub base_url: String,
    /// API Key。
    pub api_key: String,
}

impl Endpoint {
    /// 构造一个连接目标。
    pub fn new(protocol: Protocol, base_url: impl Into<String>, api_key: impl Into<String>) -> Endpoint {
        Endpoint {
            protocol,
            base_url: base_url.into(),
            api_key: api_key.into(),
        }
    }

    /// 检查配置是否完整。
    /// # Errors
    /// 地址为空或不是 `http(s)://`，或缺少密钥。
    pub fn validate(&self) -> Result<()> {
        let base = self.base_url.trim();
        if base.is_empty() {
            return Err(Error::Config("接口地址为空".to_owned()));
        }
        if !(base.starts_with("http://") || base.starts_with("https://")) {
            return Err(Error::Config(format!(
                "接口地址必须以 http:// 或 https:// 开头：{base}"
            )));
        }
        if self.api_key.trim().is_empty() {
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
        let (url, body) = match endpoint.protocol {
            Protocol::OpenAi => (openai::chat_url(&endpoint.base_url), openai::body(request, true)),
            Protocol::OpenAiResponses => (responses::chat_url(&endpoint.base_url), responses::body(request, true)),
            Protocol::Anthropic => (anthropic::chat_url(&endpoint.base_url), anthropic::body(request, true)),
            Protocol::Gemini => (
                gemini::chat_url(&endpoint.base_url, &request.model_name),
                gemini::body(request),
            ),
        };
        let mut response = self.send(endpoint, &url, &body, true)?;
        let reader = response.body_mut().with_config().limit(self.body_limit).reader();
        let mut collector = Collector::new(sink);
        match endpoint.protocol {
            Protocol::OpenAi => {
                let mut state = openai::Stream::new();
                sse::events(reader, cancel, |event| {
                    if let Some(value) = sse::json_data(&event.data)? {
                        openai::on_event(&mut state, &value, &mut |item| collector.push(item))?;
                    }
                    Ok(())
                })?;
                openai::finish(&mut state, &mut |item| collector.push(item));
            }
            Protocol::OpenAiResponses => {
                let mut state = responses::Stream::new();
                sse::events(reader, cancel, |event| {
                    if let Some(value) = sse::json_data(&event.data)? {
                        responses::on_event(&mut state, &value, &mut |item| collector.push(item))?;
                    }
                    Ok(())
                })?;
                responses::finish(&mut state, &mut |item| collector.push(item));
            }
            Protocol::Anthropic => {
                let mut state = anthropic::Stream::new();
                sse::events(reader, cancel, |event| {
                    if let Some(value) = sse::json_data(&event.data)? {
                        anthropic::on_event(&mut state, &event.event_name, &value, &mut |item| collector.push(item))?;
                    }
                    Ok(())
                })?;
                anthropic::finish(&mut state, &mut |item| collector.push(item));
            }
            Protocol::Gemini => {
                let mut state = gemini::Stream::new();
                sse::events(reader, cancel, |event| {
                    if let Some(value) = sse::json_data(&event.data)? {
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
        let (url, body, parse): (String, serde_json::Value, Parse) = match endpoint.protocol {
            Protocol::OpenAi => (
                openai::chat_url(&endpoint.base_url),
                openai::body(request, false),
                openai::parse_response,
            ),
            Protocol::OpenAiResponses => (
                responses::chat_url(&endpoint.base_url),
                responses::body(request, false),
                responses::parse_response,
            ),
            Protocol::Anthropic => (
                anthropic::chat_url(&endpoint.base_url),
                anthropic::body(request, false),
                anthropic::parse_response,
            ),
            Protocol::Gemini => (
                gemini::sync_url(&endpoint.base_url, &request.model_name),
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
        let (url, auth) = match endpoint.protocol {
            Protocol::OpenAi => (openai::models_url(&endpoint.base_url), Auth::Bearer),
            Protocol::OpenAiResponses => (responses::models_url(&endpoint.base_url), Auth::Bearer),
            Protocol::Anthropic => (anthropic::models_url(&endpoint.base_url), Auth::Anthropic),
            Protocol::Gemini => (gemini::models_url(&endpoint.base_url), Auth::Gemini),
        };
        let mut builder = self.agent().get(&url).header("Accept", "application/json");
        let key = endpoint.api_key.trim();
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
        Ok(match endpoint.protocol {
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
        let builder = match endpoint.protocol {
            Protocol::OpenAi => openai::headers(builder, &endpoint.api_key),
            Protocol::OpenAiResponses => responses::headers(builder, &endpoint.api_key),
            Protocol::Anthropic => anthropic::headers(builder, &endpoint.api_key),
            Protocol::Gemini => gemini::headers(builder, &endpoint.api_key),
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// 一个只服务一次请求的本地 HTTP 服务：读完整请求后返回 `response`（状态行与正文）。
    /// 请求必须读完再回应：Windows 上带着未读数据关闭连接会发 RST，客户端的读取会被中止。
    fn serve_once(response: String) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let read = stream.read(&mut chunk).unwrap();
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..read]);
                if request_is_complete(&request) {
                    break;
                }
            }
            stream.write_all(response.as_bytes()).unwrap();
            stream.flush().unwrap();
            String::from_utf8_lossy(&request).into_owned()
        });
        (url, handle)
    }

    /// 请求头是否已经收齐（并且按 `Content-Length` 收完了正文）。
    fn request_is_complete(request: &[u8]) -> bool {
        let Some(headers_end) = request.windows(4).position(|window| window == b"\r\n\r\n") else {
            return false;
        };
        let headers = String::from_utf8_lossy(&request[..headers_end]).to_ascii_lowercase();
        let length: usize = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(0);
        request.len() >= headers_end + 4 + length
    }

    fn http(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn request() -> ChatRequest {
        ChatRequest::new("test-model", vec![ChatMessage::user("写一段")])
    }

    #[test]
    fn configuration_is_validated_before_any_request() {
        let client = Client::new();
        let cancel = AtomicBool::new(false);
        let cases = [
            Endpoint::new(Protocol::OpenAi, "", "k"),
            Endpoint::new(Protocol::OpenAi, "api.openai.com/v1", "k"),
            Endpoint::new(Protocol::OpenAi, "https://api.openai.com/v1", "  "),
        ];
        for endpoint in &cases {
            let result = client.chat(endpoint, &request(), &cancel, &mut |_| {});
            assert!(matches!(result, Err(Error::Config(_))), "{endpoint:?}: {result:?}");
            assert!(matches!(client.models(endpoint), Err(Error::Config(_))));
        }
        assert!(
            Endpoint::new(Protocol::OpenAi, "https://api.openai.com/v1", "k")
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn a_streamed_reply_is_collected_and_forwarded() {
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n\
                    data: {\"choices\":[{\"delta\":{\"content\":\"，世界\"},\"finish_reason\":\"stop\"}]}\n\n\
                    data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\n\
                    data: [DONE]\n\n";
        let (url, handle) = serve_once(http("200 OK", body));

        let endpoint = Endpoint::new(Protocol::OpenAi, &url, "sk-test");
        let mut seen = Vec::new();
        let result = Client::new()
            .chat(&endpoint, &request(), &AtomicBool::new(false), &mut |event| {
                seen.push(event)
            })
            .unwrap();
        let sent = handle.join().unwrap().to_ascii_lowercase();
        assert!(sent.starts_with("post /chat/completions http/1.1"), "{sent}");
        assert!(sent.contains("authorization: bearer sk-test"), "{sent}");
        assert!(sent.contains("\"model\": \"test-model\""), "{sent}");
        assert!(sent.contains("\"stream\": true"), "{sent}");

        assert_eq!(result.reply_message.message_content, "你好，世界");
        assert_eq!(result.reply_message.message_role, ChatRole::Assistant);
        assert_eq!(
            result.token_usage.unwrap(),
            Usage {
                input_tokens: 3,
                output_tokens: 2,
                ..Usage::default()
            }
        );
        assert_eq!(
            seen,
            [
                StreamEvent::Text("你好".to_owned()),
                StreamEvent::Text("，世界".to_owned()),
                StreamEvent::Usage(Usage {
                    input_tokens: 3,
                    output_tokens: 2,
                    ..Usage::default()
                }),
            ]
        );
    }

    #[test]
    fn an_anthropic_stream_is_driven_by_event_names() {
        let body = "event: message_start\ndata: {\"message\":{\"usage\":{\"input_tokens\":5}}}\n\n\
                    event: content_block_start\ndata: {\"content_block\":{\"type\":\"text\"}}\n\n\
                    event: content_block_delta\ndata: {\"delta\":{\"type\":\"text_delta\",\"text\":\"正文\"}}\n\n\
                    event: message_delta\ndata: {\"usage\":{\"output_tokens\":9}}\n\n\
                    event: message_stop\ndata: {}\n\n";
        let (url, handle) = serve_once(http("200 OK", body));
        let endpoint = Endpoint::new(Protocol::Anthropic, &url, "sk-ant");
        let result = Client::new()
            .chat(&endpoint, &request(), &AtomicBool::new(false), &mut |_| {})
            .unwrap();
        let sent = handle.join().unwrap().to_ascii_lowercase();
        assert!(sent.starts_with("post /v1/messages http/1.1"), "{sent}");
        assert!(sent.contains("x-api-key: sk-ant"), "{sent}");
        assert!(sent.contains("anthropic-version: 2023-06-01"), "{sent}");
        assert_eq!(result.reply_message.message_content, "正文");
        assert_eq!(
            result.token_usage.unwrap(),
            Usage {
                input_tokens: 5,
                output_tokens: 9,
                ..Usage::default()
            }
        );
    }

    #[test]
    fn an_http_error_carries_the_status_and_the_body() {
        let (url, handle) = serve_once(http(
            "401 Unauthorized",
            "{\"error\":{\"message\":\"invalid api key\"}}",
        ));
        let endpoint = Endpoint::new(Protocol::OpenAi, &url, "bad");
        let result = Client::new().chat(&endpoint, &request(), &AtomicBool::new(false), &mut |_| {});
        handle.join().unwrap();
        match result {
            Err(Error::Status { status, body }) => {
                assert_eq!(status, 401);
                assert!(body.contains("invalid api key"), "{body}");
            }
            other => panic!("应返回状态错误：{other:?}"),
        }
    }

    #[test]
    fn a_stream_error_is_reported_as_such() {
        let (url, handle) = serve_once(http("200 OK", "data: {\"error\":{\"message\":\"rate limited\"}}\n\n"));
        let endpoint = Endpoint::new(Protocol::OpenAi, &url, "sk-test");
        let result = Client::new().chat(&endpoint, &request(), &AtomicBool::new(false), &mut |_| {});
        handle.join().unwrap();
        assert!(
            matches!(&result, Err(Error::Stream(reason)) if reason.contains("rate limited")),
            "{result:?}"
        );
    }

    #[test]
    fn the_model_list_is_fetched() {
        let (url, handle) = serve_once(http("200 OK", "{\"data\":[{\"id\":\"model-a\"},{\"id\":\"model-b\"}]}"));
        let endpoint = Endpoint::new(Protocol::OpenAi, &url, "sk-test");
        let models = Client::new().models(&endpoint).unwrap();
        let sent = handle.join().unwrap().to_ascii_lowercase();
        assert!(sent.starts_with("get /models http/1.1"), "{sent}");
        assert_eq!(models, ["model-a", "model-b"]);
    }

    #[test]
    fn a_non_streaming_reply_is_parsed_whole() {
        let body = "{\"choices\":[{\"message\":{\"content\":\"整段回复\"}}],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":2}}";
        let (url, handle) = serve_once(http("200 OK", body));
        let endpoint = Endpoint::new(Protocol::OpenAi, &url, "sk-test");
        let result = Client::new().complete(&endpoint, &request()).unwrap();
        let sent = handle.join().unwrap();
        assert!(sent.contains("\"stream\": false"), "{sent}");
        assert_eq!(result.reply_message.message_content, "整段回复");
        assert_eq!(result.token_usage.unwrap().output_tokens, 2);
    }

    #[test]
    fn a_non_streaming_gemini_reply_uses_the_generate_endpoint() {
        let body = "{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"整段\"}]}}]}";
        let (url, handle) = serve_once(http("200 OK", body));
        let endpoint = Endpoint::new(Protocol::Gemini, format!("{url}/v1beta"), "key");
        let result = Client::new().complete(&endpoint, &request()).unwrap();
        let sent = handle.join().unwrap().to_ascii_lowercase();
        assert!(
            sent.starts_with("post /v1beta/models/test-model/generatecontent http/1.1"),
            "{sent}"
        );
        assert!(sent.contains("x-goog-api-key: key"), "{sent}");
        assert_eq!(result.reply_message.message_content, "整段");
    }

    #[test]
    fn a_cancelled_request_stops_reading() {
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"世界\"}}]}\n\n";
        let (url, handle) = serve_once(http("200 OK", body));
        let endpoint = Endpoint::new(Protocol::OpenAi, &url, "sk-test");
        let cancel = AtomicBool::new(false);
        let result = Client::new().chat(&endpoint, &request(), &cancel, &mut |_| {
            cancel.store(true, Ordering::Relaxed);
        });
        handle.join().unwrap();
        assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
    }

    #[test]
    fn the_gateway_speaks_through_the_chat_model_trait() {
        use wink_core::chat::ChatModel;
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"经由接口\"}}]}\n\n";
        let (url, handle) = serve_once(http("200 OK", body));
        let gateway = crate::Gateway::new(Endpoint::new(Protocol::OpenAi, &url, "sk-test"));
        let result = gateway
            .stream(&request(), &AtomicBool::new(false), &mut |_| {})
            .unwrap();
        handle.join().unwrap();
        assert_eq!(result.reply_message.message_content, "经由接口");
    }

    #[test]
    fn the_collector_accumulates_every_kind_of_event() {
        let mut seen = Vec::new();
        let mut record = |event| seen.push(event);
        let mut collector = Collector::new(&mut record);
        collector.push(StreamEvent::Text("a".to_owned()));
        collector.push(StreamEvent::Reasoning("r".to_owned()));
        collector.push(StreamEvent::ToolCall(ToolCall {
            tool_call_id: "c".to_owned(),
            tool_name: "t".to_owned(),
            tool_arguments: "{}".to_owned(),
        }));
        collector.push(StreamEvent::Usage(Usage {
            input_tokens: 1,
            ..Usage::default()
        }));
        collector.push(StreamEvent::Usage(Usage {
            output_tokens: 2,
            ..Usage::default()
        }));
        let result = collector.into_result();
        assert_eq!(result.reply_message.message_content, "a");
        assert_eq!(result.reply_message.reasoning_content.as_deref(), Some("r"));
        assert_eq!(result.reply_message.tool_calls.len(), 1);
        assert_eq!(
            result.token_usage.unwrap(),
            Usage {
                input_tokens: 1,
                output_tokens: 2,
                ..Usage::default()
            }
        );
        assert_eq!(seen.len(), 5);
    }
}
