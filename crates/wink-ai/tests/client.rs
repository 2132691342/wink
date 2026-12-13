//! 统一的客户端：按协议发请求、读流、报错误。
//!
//! 这里用一个只服务一次请求的本地 HTTP 服务，把「发出去的请求」与
//! 「读回来的响应」两边都验一遍——这是网关层最要紧的一条链路。

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};

use wink_ai::{Client, Collector, Endpoint, Error};
use wink_core::ai::Protocol;
use wink_core::chat::{ChatMessage, ChatRequest, ChatResult, StreamEvent, ToolCall, Usage};

/// 一个只服务一次请求的本地 HTTP 服务：读完整请求后返回 `response`。
///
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

/// 造一个 HTTP 响应。
fn http(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// 一个最简单的请求。
fn request() -> ChatRequest {
    ChatRequest::new("test-model", vec![ChatMessage::user("写一段")])
}

/// 配置不完整时，一个请求都不该发出去。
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

/// 流式回复：一边收一边转发，最后返回拼好的完整回复。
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

/// Anthropic 的流由事件名驱动。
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

/// HTTP 错误带上状态码与正文。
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

/// 流里的错误按流错误报，不当成普通失败。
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

/// 模型列表。
#[test]
fn the_model_list_is_fetched() {
    let (url, handle) = serve_once(http("200 OK", "{\"data\":[{\"id\":\"model-a\"},{\"id\":\"model-b\"}]}"));
    let endpoint = Endpoint::new(Protocol::OpenAi, &url, "sk-test");
    let models = Client::new().models(&endpoint).unwrap();
    let sent = handle.join().unwrap().to_ascii_lowercase();
    assert!(sent.starts_with("get /models http/1.1"), "{sent}");
    assert_eq!(models, ["model-a", "model-b"]);
}

/// 非流式回复：一次读完整段。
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

/// Gemini 的非流式端点不一样。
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

/// 取消后停止读流。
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

/// 网关实现了统一的模型接口。
#[test]
fn the_gateway_speaks_through_the_chat_model_trait() {
    use wink_core::chat::ChatModel;
    let body = "data: {\"choices\":[{\"delta\":{\"content\":\"经由接口\"}}]}\n\n";
    let (url, handle) = serve_once(http("200 OK", body));
    let gateway = wink_ai::Gateway::new(Endpoint::new(Protocol::OpenAi, &url, "sk-test"));
    let result = gateway
        .stream(&request(), &AtomicBool::new(false), &mut |_| {})
        .unwrap();
    handle.join().unwrap();
    assert_eq!(result.reply_message.message_content, "经由接口");
}

/// 收集器把各类事件攒成一条完整回复。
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

/// 基址里的端点会被剥掉，用户填什么都能用。
#[test]
fn base_urls_with_endpoints_are_handled() {
    use wink_ai::{has_endpoint, strip_endpoint};
    assert!(has_endpoint("https://api.openai.com/v1/chat/completions"));
    assert!(!has_endpoint("https://api.openai.com/v1"));
    assert_eq!(
        strip_endpoint("https://api.openai.com/v1/chat/completions"),
        "https://api.openai.com/v1"
    );
    assert_eq!(strip_endpoint("https://api.openai.com/v1"), "https://api.openai.com/v1");
}

/// 错误读起来是一句人话。
#[test]
fn errors_read_as_sentences() {
    assert_eq!(Error::Cancelled.to_string(), "已取消");
    assert!(Error::Config("地址为空".to_owned()).to_string().contains("地址为空"));
    assert!(
        Error::Status {
            status: 500,
            body: "boom".to_owned()
        }
        .to_string()
        .contains("500")
    );
}

/// 一次成功的调用产出的结果形状。
#[test]
fn a_successful_call_produces_a_well_formed_result() {
    let body = "data: {\"choices\":[{\"delta\":{\"content\":\"正文\"}}]}\n\n";
    let (url, handle) = serve_once(http("200 OK", body));
    let endpoint = Endpoint::new(Protocol::OpenAi, &url, "sk-test");
    let result: ChatResult = Client::new()
        .chat(&endpoint, &request(), &AtomicBool::new(false), &mut |_| {})
        .unwrap();
    handle.join().unwrap();
    assert_eq!(result.reply_message.message_role, wink_core::chat::ChatRole::Assistant);
    assert!(result.reply_message.tool_calls.is_empty());
}
