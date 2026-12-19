//! 模型网关长链路：四种协议的请求/响应往返、HTTP 客户端、SSE 读取与错误处理。

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::json;

use wink_ai::sse::{SseEvent, events, json_data, truncate};
use wink_ai::{Client, Collector, Endpoint, Error, Gateway, anthropic, gemini, openai, responses};
use wink_core::ai::Protocol;
use wink_core::chat::{ChatMessage, ChatModel, ChatRequest, ChatRole, StreamEvent, ToolCall, ToolSpec, Usage};

/// 服务一次本地 HTTP 请求：读完整请求后返回固定响应，并把请求原文回传。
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
    let mut request = ChatRequest::new("test-model", vec![ChatMessage::user("写一段")]);
    request.system_prompt = Some("你是主笔".to_owned());
    request.tool_specs = vec![ToolSpec::object(
        "chapter_get",
        "读取章节",
        &["chapter_id"],
        json!({ "chapter_id": { "type": "integer" } }),
    )];
    request
}

fn history() -> Vec<ChatMessage> {
    vec![
        ChatMessage::assistant("我来查一下。"),
        ChatMessage {
            message_role: ChatRole::Assistant,
            message_content: String::new(),
            reasoning_content: None,
            tool_calls: vec![ToolCall {
                tool_call_id: "c1".to_owned(),
                tool_name: "chapter_get".to_owned(),
                tool_arguments: "{\"chapter_id\":7}".to_owned(),
            }],
            tool_call_id: None,
            tool_name: None,
        },
        ChatMessage::tool("c1", "chapter_get", "开端"),
    ]
}

fn openai_round_trip() {
    assert_eq!(
        openai::chat_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/chat/completions"
    );
    assert_eq!(
        openai::models_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/models"
    );

    let body = openai::body(&request(), true);
    assert_eq!(
        (body["model"].as_str(), body["stream"].as_bool()),
        (Some("test-model"), Some(true))
    );
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][0]["content"], "你是主笔");
    assert_eq!(body["tools"][0]["function"]["name"], "chapter_get");
    assert_eq!(
        body["tools"][0]["function"]["parameters"]["additionalProperties"],
        false
    );
    let bare = openai::body(&ChatRequest::new("m", vec![ChatMessage::user("x")]), false);
    assert_eq!(bare["stream"], false);
    assert!(bare.get("temperature").is_none() && bare.get("tools").is_none());

    let with_history = openai::body(
        &ChatRequest {
            chat_messages: history(),
            ..request()
        },
        true,
    );
    let messages = with_history["messages"].as_array().unwrap();
    let assistant = messages
        .iter()
        .find(|message| message["role"] == "assistant" && message["tool_calls"].is_array())
        .unwrap();
    assert_eq!(
        (
            assistant["tool_calls"][0]["id"].as_str(),
            assistant["tool_calls"][0]["function"]["name"].as_str(),
            assistant["tool_calls"][0]["function"]["arguments"].as_str()
        ),
        (Some("c1"), Some("chapter_get"), Some("{\"chapter_id\":7}"))
    );
    let tool = messages.iter().find(|message| message["role"] == "tool").unwrap();
    assert_eq!(
        (tool["tool_call_id"].as_str(), tool["content"].as_str()),
        (Some("c1"), Some("开端"))
    );

    let mut state = openai::Stream::new();
    let mut seen = Vec::new();
    for payload in [
        json!({ "choices": [{ "delta": { "reasoning_content": "先想" } }] }),
        json!({ "choices": [{ "delta": { "content": "正文" } }] }),
        json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "c1", "function": { "name": "chapter_get", "arguments": "{\"chapter_" } }] } }] }),
        json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "function": { "arguments": "id\":7}" } }] } }] }),
    ] {
        openai::on_event(&mut state, &payload, &mut |event| seen.push(event)).unwrap();
    }
    assert_eq!(
        seen,
        [
            StreamEvent::Reasoning("先想".to_owned()),
            StreamEvent::Text("正文".to_owned())
        ]
    );
    openai::finish(&mut state, &mut |event| seen.push(event));
    assert_eq!(
        seen.last(),
        Some(&StreamEvent::ToolCall(ToolCall {
            tool_call_id: "c1".to_owned(),
            tool_name: "chapter_get".to_owned(),
            tool_arguments: "{\"chapter_id\":7}".to_owned(),
        }))
    );
    let mut state = openai::Stream::new();
    let mut seen = Vec::new();
    openai::on_event(
        &mut state,
        &json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "c1", "function": { "name": "chapter_get", "arguments": "{}" } }] } }] }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    openai::finish(&mut state, &mut |event| seen.push(event));
    assert_eq!(seen.len(), 1, "流结束只发一次工具调用");

    let result = openai::parse_response(&json!({
        "choices": [{ "message": { "content": "整段回复", "reasoning_content": "先想" } }],
        "usage": { "prompt_tokens": 3, "completion_tokens": 2 }
    }))
    .unwrap();
    assert_eq!(
        (
            result.reply_message.message_content.as_str(),
            result.reply_message.reasoning_content.as_deref()
        ),
        ("整段回复", Some("先想"))
    );
    assert_eq!(
        (
            result.token_usage.unwrap().input_tokens,
            result.token_usage.unwrap().output_tokens
        ),
        (3, 2)
    );
    assert!(openai::parse_response(&json!({ "error": "坏了" })).is_err());
    assert_eq!(
        openai::parse_models(&json!({ "data": [{ "id": "a" }, { "id": "b" }] })),
        ["a", "b"]
    );
}

fn anthropic_round_trip() {
    assert_eq!(
        anthropic::chat_url("https://api.anthropic.com"),
        "https://api.anthropic.com/v1/messages"
    );
    assert_eq!(
        anthropic::models_url("https://api.anthropic.com/v1"),
        "https://api.anthropic.com/v1/models"
    );
    let body = anthropic::body(&request(), true);
    assert_eq!(
        (body["system"].as_str(), body["messages"][0]["role"].as_str()),
        (Some("你是主笔"), Some("user"))
    );
    assert_eq!(
        (
            body["tools"][0]["name"].as_str(),
            body["tools"][0]["input_schema"]["type"].as_str()
        ),
        (Some("chapter_get"), Some("object"))
    );

    let with_history = anthropic::body(
        &ChatRequest {
            chat_messages: history(),
            ..request()
        },
        true,
    );
    let messages = with_history["messages"].as_array().unwrap();
    let assistant = messages
        .iter()
        .find(|message| {
            message["content"]
                .as_array()
                .is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_use"))
        })
        .unwrap();
    let block = assistant["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["type"] == "tool_use")
        .unwrap();
    assert_eq!(
        (
            block["id"].as_str(),
            block["name"].as_str(),
            block["input"]["chapter_id"].as_i64()
        ),
        (Some("c1"), Some("chapter_get"), Some(7))
    );
    let user = messages
        .iter()
        .find(|message| {
            message["role"] == "user"
                && message["content"]
                    .as_array()
                    .is_some_and(|blocks| blocks.iter().any(|b| b["type"] == "tool_result"))
        })
        .unwrap();
    let result = user["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["type"] == "tool_result")
        .unwrap();
    assert_eq!(
        (result["tool_use_id"].as_str(), result["content"].as_str()),
        (Some("c1"), Some("开端"))
    );
    let empty = anthropic::body(
        &ChatRequest {
            chat_messages: vec![ChatMessage::assistant("")],
            ..request()
        },
        true,
    );
    assert!(!empty["messages"][0]["content"].as_array().unwrap().is_empty());

    let mut state = anthropic::Stream::new();
    let mut seen = Vec::new();
    for (name, payload) in [
        (
            "message_start",
            json!({ "message": { "usage": { "input_tokens": 5 } } }),
        ),
        (
            "content_block_start",
            json!({ "content_block": { "type": "thinking" } }),
        ),
        (
            "content_block_delta",
            json!({ "delta": { "type": "thinking_delta", "thinking": "先想" } }),
        ),
        ("content_block_start", json!({ "content_block": { "type": "text" } })),
        (
            "content_block_delta",
            json!({ "delta": { "type": "text_delta", "text": "正文" } }),
        ),
        (
            "content_block_start",
            json!({ "content_block": { "type": "tool_use", "id": "c1", "name": "chapter_get" } }),
        ),
        (
            "content_block_delta",
            json!({ "delta": { "type": "input_json_delta", "partial_json": "{\"chapter_id\":7}" } }),
        ),
        (
            "content_block_stop",
            json!({ "content_block": { "type": "tool_use" }, "delta": {} }),
        ),
        ("message_delta", json!({ "usage": { "output_tokens": 9 } })),
    ] {
        anthropic::on_event(&mut state, name, &payload, &mut |event| seen.push(event)).unwrap();
    }
    anthropic::finish(&mut state, &mut |event| seen.push(event));
    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Reasoning(_))));
    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Text(_))));
    let call = seen.iter().find_map(|event| match event {
        StreamEvent::ToolCall(call) => Some(call.clone()),
        _ => None,
    });
    assert_eq!(
        call.map(|call| (call.tool_name, call.tool_arguments)),
        Some(("chapter_get".to_owned(), "{\"chapter_id\":7}".to_owned()))
    );
    let usage = seen.iter().find_map(|event| match event {
        StreamEvent::Usage(usage) => Some(*usage),
        _ => None,
    });
    assert_eq!(
        usage.map(|usage| (usage.input_tokens, usage.output_tokens)),
        Some((5, 9))
    );

    let result = anthropic::parse_response(&json!({
        "content": [{ "type": "text", "text": "整段回复" }],
        "usage": { "input_tokens": 1, "output_tokens": 2 }
    }))
    .unwrap();
    assert_eq!(
        (
            result.reply_message.message_content.as_str(),
            result.token_usage.unwrap().output_tokens
        ),
        ("整段回复", 2)
    );
    assert!(anthropic::parse_response(&json!({ "error": "坏了" })).is_err());
    assert!(anthropic::parse_response(&json!({ "usage": {} })).is_err());
    assert_eq!(anthropic::parse_models(&json!({ "data": [{ "id": "b" }] })), ["b"]);
}

fn gemini_round_trip() {
    assert_eq!(
        gemini::chat_url("https://generativelanguage.googleapis.com/v1beta", "test-model"),
        "https://generativelanguage.googleapis.com/v1beta/models/test-model/streamGenerateContent?alt=sse"
    );
    assert_eq!(
        gemini::sync_url("https://generativelanguage.googleapis.com/v1beta", "test-model"),
        "https://generativelanguage.googleapis.com/v1beta/models/test-model/generateContent"
    );
    let body = gemini::body(&request());
    assert_eq!(
        (
            body["contents"][0]["role"].as_str(),
            body["contents"][0]["parts"][0]["text"].as_str()
        ),
        (Some("user"), Some("写一段"))
    );
    assert_eq!(body["systemInstruction"]["parts"][0]["text"], "你是主笔");
    assert!(
        body["tools"][0]["functionDeclarations"][0]["parameters"]
            .get("additionalProperties")
            .is_none()
    );

    let with_history = gemini::body(&ChatRequest {
        chat_messages: history(),
        ..request()
    });
    let contents = with_history["contents"].as_array().unwrap();
    let model = contents
        .iter()
        .find(|content| {
            content["role"] == "model"
                && content["parts"]
                    .as_array()
                    .is_some_and(|p| p.iter().any(|part| part.get("functionCall").is_some()))
        })
        .unwrap();
    let call = model["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part.get("functionCall").is_some())
        .unwrap();
    assert_eq!(
        (
            call["functionCall"]["name"].as_str(),
            call["functionCall"]["args"]["chapter_id"].as_i64()
        ),
        (Some("chapter_get"), Some(7))
    );
    let user = contents
        .iter()
        .find(|content| {
            content["role"] == "user"
                && content["parts"]
                    .as_array()
                    .is_some_and(|p| p.iter().any(|part| part.get("functionResponse").is_some()))
        })
        .unwrap();
    assert_eq!(
        (
            user["parts"][0]["functionResponse"]["name"].as_str(),
            user["parts"][0]["functionResponse"]["response"]["result"].as_str()
        ),
        (Some("chapter_get"), Some("开端"))
    );

    let mut state = gemini::Stream::new();
    let mut seen = Vec::new();
    for payload in [
        json!({ "candidates": [{ "content": { "parts": [{ "text": "先想", "thought": true }] } }] }),
        json!({ "candidates": [{ "content": { "parts": [{ "text": "正文" }] } }] }),
        json!({ "candidates": [{ "content": { "parts": [{ "functionCall": { "name": "chapter_get", "args": { "chapter_id": 7 } } }] } }] }),
    ] {
        gemini::on_event(&mut state, &payload, &mut |event| seen.push(event)).unwrap();
    }
    gemini::finish(&mut state, &mut |event| seen.push(event));
    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Reasoning(_))));
    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Text(_))));
    assert!(
        seen.iter()
            .any(|event| matches!(event, StreamEvent::ToolCall(call) if call.tool_name == "chapter_get"))
    );
    let result =
        gemini::parse_response(&json!({ "candidates": [{ "content": { "parts": [{ "text": "整段" }] } }] })).unwrap();
    assert_eq!(result.reply_message.message_content, "整段");
    assert_eq!(
        gemini::parse_models(&json!({ "models": [{ "name": "models/a" }, { "name": "models/b" }] })),
        ["a", "b"]
    );
}

fn responses_round_trip() {
    assert_eq!(
        responses::chat_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/responses"
    );
    assert_eq!(
        responses::models_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/models"
    );
    let body = responses::body(&request(), true);
    assert_eq!(
        (
            body["model"].as_str(),
            body["stream"].as_bool(),
            body["instructions"].as_str()
        ),
        (Some("test-model"), Some(true), Some("你是主笔"))
    );
    assert_eq!(
        (body["input"][0]["content"].as_str(), body["tools"][0]["name"].as_str()),
        (Some("写一段"), Some("chapter_get"))
    );

    let with_history = responses::body(
        &ChatRequest {
            chat_messages: history(),
            ..request()
        },
        true,
    );
    let input = with_history["input"].as_array().unwrap();
    let call = input.iter().find(|item| item["type"] == "function_call").unwrap();
    assert_eq!(
        (
            call["call_id"].as_str(),
            call["name"].as_str(),
            call["arguments"].as_str()
        ),
        (Some("c1"), Some("chapter_get"), Some("{\"chapter_id\":7}"))
    );
    let output = input
        .iter()
        .find(|item| item["type"] == "function_call_output")
        .unwrap();
    assert_eq!(
        (output["call_id"].as_str(), output["output"].as_str()),
        (Some("c1"), Some("开端"))
    );

    let mut state = responses::Stream::new();
    let mut seen = Vec::new();
    for payload in [
        json!({ "type": "response.output_text.delta", "delta": "正文" }),
        json!({ "type": "response.reasoning_summary_text.delta", "delta": "先想" }),
        json!({ "type": "response.output_item.added", "output_index": 0, "item": { "type": "function_call" } }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": { "type": "function_call", "call_id": "c1", "name": "chapter_get", "arguments": "{}" } }),
    ] {
        responses::on_event(&mut state, &payload, &mut |event| seen.push(event)).unwrap();
    }
    responses::finish(&mut state, &mut |event| seen.push(event));
    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Text(_))));
    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Reasoning(_))));
    assert!(
        seen.iter()
            .any(|event| matches!(event, StreamEvent::ToolCall(call) if call.tool_name == "chapter_get"))
    );

    let mut state = responses::Stream::new();
    let mut seen = Vec::new();
    responses::on_event(
        &mut state,
        &json!({ "type": "response.output_item.done", "item": { "type": "message", "content": [{ "type": "output_text", "text": "正文" }] } }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    responses::finish(&mut state, &mut |event| seen.push(event));
    assert!(!seen.iter().any(|event| matches!(event, StreamEvent::ToolCall(_))));
    let result = responses::parse_response(&json!({
        "output": [{ "type": "message", "content": [{ "type": "output_text", "text": "整段回复" }] }]
    }))
    .unwrap();
    assert_eq!(result.reply_message.message_content, "整段回复");
    assert_eq!(responses::parse_models(&json!({ "data": [{ "id": "a" }] })), ["a"]);
}

/// 四协议往返 + HTTP 流式/非流式/模型列表/错误/取消 + SSE 解析。
#[test]
fn gateway_round_trip_flow() {
    openai_round_trip();
    anthropic_round_trip();
    gemini_round_trip();
    responses_round_trip();

    // HTTP 流式：请求头/路径、增量事件、工具调用与用量。
    let client = Client::new();
    let body = "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n\
                data: {\"choices\":[{\"delta\":{\"content\":\"，世界\"}}]}\n\n\
                data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\ndata: [DONE]\n\n";
    let (url, handle) = serve_once(http("200 OK", body));
    let mut seen = Vec::new();
    let result = client
        .chat(
            &Endpoint::new(Protocol::OpenAi, &url, "sk-test"),
            &request(),
            &AtomicBool::new(false),
            &mut |event| seen.push(event),
        )
        .unwrap();
    let sent = handle.join().unwrap().to_ascii_lowercase();
    assert!(sent.starts_with("post /chat/completions http/1.1"), "{sent}");
    assert!(
        sent.contains("authorization: bearer sk-test") && sent.contains("\"stream\": true"),
        "{sent}"
    );
    assert_eq!(result.reply_message.message_content, "你好，世界");
    assert_eq!(
        result.token_usage.unwrap(),
        Usage {
            input_tokens: 3,
            output_tokens: 2,
            ..Usage::default()
        }
    );
    assert_eq!(seen.len(), 3);

    // Anthropic 流式：路径、鉴权头、两段用量合并。
    let body = "event: message_start\ndata: {\"message\":{\"usage\":{\"input_tokens\":5}}}\n\n\
                event: content_block_start\ndata: {\"content_block\":{\"type\":\"text\"}}\n\n\
                event: content_block_delta\ndata: {\"delta\":{\"type\":\"text_delta\",\"text\":\"正文\"}}\n\n\
                event: message_delta\ndata: {\"usage\":{\"output_tokens\":9}}\n\n\
                event: message_stop\ndata: {}\n\n";
    let (url, handle) = serve_once(http("200 OK", body));
    let result = client
        .chat(
            &Endpoint::new(Protocol::Anthropic, &url, "sk-ant"),
            &request(),
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap();
    let sent = handle.join().unwrap().to_ascii_lowercase();
    assert!(sent.starts_with("post /v1/messages http/1.1"), "{sent}");
    assert!(
        sent.contains("x-api-key: sk-ant") && sent.contains("anthropic-version: 2023-06-01"),
        "{sent}"
    );
    assert_eq!(result.reply_message.message_content, "正文");
    assert_eq!(
        (
            result.token_usage.unwrap().input_tokens,
            result.token_usage.unwrap().output_tokens
        ),
        (5, 9)
    );

    // 模型列表、非流式 OpenAI 与 Gemini。
    let (url, handle) = serve_once(http("200 OK", "{\"data\":[{\"id\":\"model-a\"},{\"id\":\"model-b\"}]}"));
    let models = client
        .models(&Endpoint::new(Protocol::OpenAi, &url, "sk-test"))
        .unwrap();
    let sent = handle.join().unwrap().to_ascii_lowercase();
    assert!(sent.starts_with("get /models http/1.1") && models == ["model-a", "model-b"]);
    let body = "{\"choices\":[{\"message\":{\"content\":\"整段回复\"}}],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":2}}";
    let (url, handle) = serve_once(http("200 OK", body));
    let result = client
        .complete(&Endpoint::new(Protocol::OpenAi, &url, "sk-test"), &request())
        .unwrap();
    assert!(!handle.join().unwrap().contains("\"stream\": true") && result.reply_message.message_content == "整段回复");
    let body = "{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"整段\"}]}}]}";
    let (url, handle) = serve_once(http("200 OK", body));
    let result = client
        .complete(
            &Endpoint::new(Protocol::Gemini, format!("{url}/v1beta"), "key"),
            &request(),
        )
        .unwrap();
    let sent = handle.join().unwrap().to_ascii_lowercase();
    assert!(
        sent.starts_with("post /v1beta/models/test-model/generatecontent http/1.1"),
        "{sent}"
    );
    assert!(sent.contains("x-goog-api-key: key") && result.reply_message.message_content == "整段");

    // 配置校验、HTTP 错误、流内错误、取消与 Collector 累积。
    let cancel = AtomicBool::new(false);
    for endpoint in [
        Endpoint::new(Protocol::OpenAi, "", "k"),
        Endpoint::new(Protocol::OpenAi, "api.openai.com/v1", "k"),
        Endpoint::new(Protocol::OpenAi, "https://api.openai.com/v1", "  "),
    ] {
        assert!(matches!(
            client.chat(&endpoint, &request(), &cancel, &mut |_| {}),
            Err(Error::Config(_))
        ));
        assert!(matches!(client.models(&endpoint), Err(Error::Config(_))));
    }
    assert!(wink_ai::has_endpoint("https://api.openai.com/v1/chat/completions"));
    assert!(!wink_ai::has_endpoint("https://api.openai.com/v1"));
    assert_eq!(
        wink_ai::strip_endpoint("https://api.openai.com/v1/chat/completions"),
        "https://api.openai.com/v1"
    );

    let (url, handle) = serve_once(http(
        "401 Unauthorized",
        "{\"error\":{\"message\":\"invalid api key\"}}",
    ));
    let result = client.chat(
        &Endpoint::new(Protocol::OpenAi, &url, "bad"),
        &request(),
        &cancel,
        &mut |_| {},
    );
    handle.join().unwrap();
    assert!(matches!(result, Err(Error::Status { status: 401, body }) if body.contains("invalid api key")));

    let (url, handle) = serve_once(http("200 OK", "data: {\"error\":{\"message\":\"rate limited\"}}\n\n"));
    let result = client.chat(
        &Endpoint::new(Protocol::OpenAi, &url, "sk"),
        &request(),
        &cancel,
        &mut |_| {},
    );
    handle.join().unwrap();
    assert!(matches!(result, Err(Error::Stream(reason)) if reason.contains("rate limited")));

    let body = "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"世界\"}}]}\n\n";
    let (url, handle) = serve_once(http("200 OK", body));
    let cancel = AtomicBool::new(false);
    let result = client.chat(
        &Endpoint::new(Protocol::OpenAi, &url, "sk"),
        &request(),
        &cancel,
        &mut |_| {
            cancel.store(true, Ordering::Relaxed);
        },
    );
    handle.join().unwrap();
    assert!(matches!(result, Err(Error::Cancelled)));

    let (url, handle) = serve_once(http(
        "200 OK",
        "data: {\"choices\":[{\"delta\":{\"content\":\"经由接口\"}}]}\n\n",
    ));
    let gateway = Gateway::new(Endpoint::new(Protocol::OpenAi, &url, "sk"));
    let result = gateway
        .stream(&request(), &AtomicBool::new(false), &mut |_| {})
        .unwrap();
    handle.join().unwrap();
    assert_eq!(result.reply_message.message_content, "经由接口");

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
    assert_eq!(
        (
            result.reply_message.message_content.as_str(),
            result.reply_message.reasoning_content.as_deref()
        ),
        ("a", Some("r"))
    );
    assert_eq!((result.reply_message.tool_calls.len(), seen.len()), (1, 5));
    let usage = result.token_usage.unwrap();
    assert_eq!((usage.input_tokens, usage.output_tokens), (1, 2));

    // SSE 解析：空行切事件、多行 data、event 名、注释/CRLF、取消与坏 UTF-8。
    let collect = |text: &[u8]| {
        let mut out = Vec::new();
        events(text, &AtomicBool::new(false), |event| {
            out.push(event);
            Ok(())
        })
        .map(|_| out)
    };
    let parsed = collect(b"event: content_block_delta\ndata: one\ndata: two\n\ndata: {\"a\":1}\n\n").unwrap();
    assert_eq!(
        parsed,
        [
            SseEvent {
                event_name: "content_block_delta".to_owned(),
                event_data: "one\ntwo".to_owned(),
            },
            SseEvent {
                event_name: String::new(),
                event_data: "{\"a\":1}".to_owned(),
            },
        ]
    );
    assert!(collect(b": keep-alive\r\nid: 7\r\ndata: x\r\n\r\n").unwrap()[0].event_data == "x");
    assert_eq!(json_data("[DONE]").unwrap(), None);
    assert!(json_data("{oops").is_err());
    assert_eq!(truncate("你好世界", 2), "你好…");
    let cancel = AtomicBool::new(true);
    assert!(matches!(
        events(b"data: x\n\n".as_slice(), &cancel, |_| Ok(())),
        Err(Error::Cancelled)
    ));
    assert!(matches!(
        events([0xff, 0xfe, b'\n'].as_slice(), &AtomicBool::new(false), |_| Ok(())),
        Err(Error::Parse(_))
    ));
}
