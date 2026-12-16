//! 模型网关：SSE 读取、协议适配、HTTP 客户端与错误处理。

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::json;

use wink_ai::sse::{SseEvent, events, json_data, truncate};
use wink_ai::{Client, Collector, Endpoint, Error, Gateway, anthropic, gemini, openai, responses};
use wink_core::ai::Protocol;
use wink_core::chat::{
    ChatMessage, ChatModel, ChatRequest, ChatResult, ChatRole, StreamEvent, ToolCall, ToolSpec, Usage,
};

/// 一个只服务一次请求的本地 HTTP 服务：读完整请求后返回 `response`。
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

/// 一个带系统提示、一条用户消息、一个工具定义的请求。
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

/// 一个带工具调用与工具结果的历史。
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

/// `OpenAI` Chat Completions：端点、请求体、流式增量、工具调用拼装、整段响应、模型列表。
fn openai_chat_completions_round_trips() {
    assert_eq!(
        openai::chat_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/chat/completions"
    );
    assert_eq!(
        openai::models_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/models"
    );

    // 系统提示、工具定义与选项都带上。
    let body = openai::body(&request(), true);
    assert_eq!(body["model"], "test-model");
    assert_eq!(body["stream"], true);
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][0]["content"], "你是主笔");
    assert_eq!(body["tools"][0]["function"]["name"], "chapter_get");
    assert_eq!(
        body["tools"][0]["function"]["parameters"]["additionalProperties"],
        false
    );

    // 只请求了的东西才写进请求体。
    let mut bare = ChatRequest::new("m", vec![ChatMessage::user("x")]);
    bare.sampling_temperature = None;
    bare.max_output_tokens = None;
    let bare_body = openai::body(&bare, false);
    assert_eq!(bare_body["stream"], false);
    assert!(bare_body.get("temperature").is_none());
    assert!(bare_body.get("max_tokens").is_none());
    assert!(bare_body.get("tools").is_none());

    // 工具调用与工具结果能原样转回去。
    let with_history = openai::body(
        &{
            let mut request = request();
            request.chat_messages = history();
            request
        },
        true,
    );
    let messages = with_history["messages"].as_array().unwrap();
    let assistant = messages
        .iter()
        .find(|message| message["role"] == "assistant" && message["tool_calls"].is_array())
        .unwrap();
    assert_eq!(assistant["tool_calls"][0]["id"], "c1");
    assert_eq!(assistant["tool_calls"][0]["function"]["name"], "chapter_get");
    assert_eq!(
        assistant["tool_calls"][0]["function"]["arguments"],
        "{\"chapter_id\":7}"
    );
    let tool = messages.iter().find(|message| message["role"] == "tool").unwrap();
    assert_eq!(tool["tool_call_id"], "c1");
    assert_eq!(tool["content"], "开端");

    // 正文与思考按顺序送出去。
    let mut state = openai::Stream::new();
    let mut seen = Vec::new();
    openai::on_event(
        &mut state,
        &json!({ "choices": [{ "delta": { "reasoning_content": "先想" } }] }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    openai::on_event(
        &mut state,
        &json!({ "choices": [{ "delta": { "content": "正文" } }] }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    assert_eq!(
        seen,
        [
            StreamEvent::Reasoning("先想".to_owned()),
            StreamEvent::Text("正文".to_owned())
        ]
    );

    // 工具调用的参数分片要拼起来，拼齐了才发出去。
    let mut state = openai::Stream::new();
    let mut seen = Vec::new();
    openai::on_event(
        &mut state,
        &json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "c1", "function": { "name": "chapter_get", "arguments": "{\"chapter_" } }] } }] }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    openai::on_event(
        &mut state,
        &json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "function": { "arguments": "id\":7}" } }] } }] }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    assert!(seen.is_empty(), "参数没拼齐前不发");
    openai::finish(&mut state, &mut |event| seen.push(event));
    assert_eq!(
        seen,
        [StreamEvent::ToolCall(ToolCall {
            tool_call_id: "c1".to_owned(),
            tool_name: "chapter_get".to_owned(),
            tool_arguments: "{\"chapter_id\":7}".to_owned(),
        })]
    );

    // 没有结束标记时，流结束时也要把工具调用发出来，且只发一次。
    let mut state = openai::Stream::new();
    let mut seen = Vec::new();
    openai::on_event(
        &mut state,
        &json!({ "choices": [{ "delta": { "tool_calls": [{ "index": 0, "id": "c1", "function": { "name": "chapter_get", "arguments": "{}" } }] } }] }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    openai::finish(&mut state, &mut |event| seen.push(event));
    assert_eq!(seen.len(), 1);

    // 整段回复也能解析；没有 choices 是解析错误。
    let result = openai::parse_response(&json!({
        "choices": [{ "message": { "content": "整段回复", "reasoning_content": "先想" } }],
        "usage": { "prompt_tokens": 3, "completion_tokens": 2 }
    }))
    .unwrap();
    assert_eq!(result.reply_message.message_content, "整段回复");
    assert_eq!(result.reply_message.reasoning_content.as_deref(), Some("先想"));
    assert_eq!(
        result.token_usage.unwrap(),
        Usage {
            input_tokens: 3,
            output_tokens: 2,
            ..Usage::default()
        }
    );
    assert!(openai::parse_response(&json!({ "error": "坏了" })).is_err());

    assert_eq!(
        openai::parse_models(&json!({ "data": [{ "id": "a" }, { "id": "b" }] })),
        ["a", "b"]
    );
}

/// Anthropic Messages：系统提示在顶层，工具调用是内容块，用量分两段合并。
fn anthropic_messages_round_trips() {
    // 没有 `/v1` 时补上。
    assert_eq!(
        anthropic::chat_url("https://api.anthropic.com/v1"),
        "https://api.anthropic.com/v1/messages"
    );
    assert_eq!(
        anthropic::chat_url("https://api.anthropic.com"),
        "https://api.anthropic.com/v1/messages"
    );
    assert_eq!(
        anthropic::models_url("https://api.anthropic.com/v1"),
        "https://api.anthropic.com/v1/models"
    );

    let body = anthropic::body(&request(), true);
    assert_eq!(body["system"], "你是主笔");
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(body["tools"][0]["name"], "chapter_get");
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");

    // 工具调用变成内容块，工具结果变成用户消息里的 `tool_result` 块。
    let with_history = anthropic::body(
        &{
            let mut request = request();
            request.chat_messages = history();
            request
        },
        true,
    );
    let messages = with_history["messages"].as_array().unwrap();
    let assistant = messages
        .iter()
        .find(|message| {
            message["content"]
                .as_array()
                .is_some_and(|blocks| blocks.iter().any(|block| block["type"] == "tool_use"))
        })
        .unwrap();
    let block = assistant["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["type"] == "tool_use")
        .unwrap();
    assert_eq!(block["id"], "c1");
    assert_eq!(block["name"], "chapter_get");
    assert_eq!(block["input"]["chapter_id"], 7);
    let user = messages
        .iter()
        .find(|message| {
            message["role"] == "user"
                && message["content"]
                    .as_array()
                    .is_some_and(|blocks| blocks.iter().any(|block| block["type"] == "tool_result"))
        })
        .unwrap();
    let result = user["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["type"] == "tool_result")
        .unwrap();
    assert_eq!(result["tool_use_id"], "c1");
    assert_eq!(result["content"], "开端");

    // 空内容的助手消息也要有一个内容块。
    let empty = anthropic::body(
        &{
            let mut request = request();
            request.chat_messages = vec![ChatMessage::assistant("")];
            request
        },
        true,
    );
    assert!(!empty["messages"][0]["content"].as_array().unwrap().is_empty());

    // 文本、思考与工具调用按顺序流出来。
    let mut state = anthropic::Stream::new();
    let mut seen = Vec::new();
    for (name, payload) in [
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
    ] {
        anthropic::on_event(&mut state, name, &payload, &mut |event| seen.push(event)).unwrap();
    }
    anthropic::finish(&mut state, &mut |event| seen.push(event));
    assert_eq!(
        seen.iter()
            .filter(|event| matches!(event, StreamEvent::Reasoning(_)))
            .count(),
        1
    );
    assert_eq!(
        seen.iter()
            .filter(|event| matches!(event, StreamEvent::Text(_)))
            .count(),
        1
    );
    let call = seen
        .iter()
        .find_map(|event| match event {
            StreamEvent::ToolCall(call) => Some(call.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(call.tool_arguments, "{\"chapter_id\":7}");

    // 没有参数的工具调用也要给一个空对象。
    let mut state = anthropic::Stream::new();
    let mut seen = Vec::new();
    anthropic::on_event(
        &mut state,
        "content_block_start",
        &json!({ "content_block": { "type": "tool_use", "id": "c1", "name": "chapter_list" } }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    anthropic::on_event(
        &mut state,
        "content_block_stop",
        &json!({ "content_block": { "type": "tool_use" }, "delta": {} }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    anthropic::finish(&mut state, &mut |event| seen.push(event));
    let call = seen
        .iter()
        .find_map(|event| match event {
            StreamEvent::ToolCall(call) => Some(call.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(call.tool_arguments, "{}");

    // 用量分两段来，要合并。
    let mut state = anthropic::Stream::new();
    let mut seen = Vec::new();
    anthropic::on_event(
        &mut state,
        "message_start",
        &json!({ "message": { "usage": { "input_tokens": 5 } } }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    anthropic::on_event(
        &mut state,
        "message_delta",
        &json!({ "usage": { "output_tokens": 9 } }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    anthropic::finish(&mut state, &mut |event| seen.push(event));
    let usage = seen
        .iter()
        .find_map(|event| match event {
            StreamEvent::Usage(usage) => Some(*usage),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        usage,
        Usage {
            input_tokens: 5,
            output_tokens: 9,
            ..Usage::default()
        }
    );

    // 整段回复；缺内容或带错误都拒绝。
    let result = anthropic::parse_response(&json!({
        "content": [{ "type": "text", "text": "整段回复" }],
        "usage": { "input_tokens": 1, "output_tokens": 2 }
    }))
    .unwrap();
    assert_eq!(result.reply_message.message_content, "整段回复");
    assert_eq!(result.token_usage.unwrap().output_tokens, 2);
    assert!(anthropic::parse_response(&json!({ "error": "坏了" })).is_err());
    assert!(anthropic::parse_response(&json!({ "usage": {} })).is_err());

    assert_eq!(anthropic::parse_models(&json!({ "data": [{ "id": "b" }] })), ["b"]);
}

/// Gemini：模型名进路径，用 `contents` 与 `systemInstruction`，schema 要收窄。
fn gemini_generate_content_round_trips() {
    assert_eq!(
        gemini::chat_url("https://generativelanguage.googleapis.com/v1beta", "test-model"),
        "https://generativelanguage.googleapis.com/v1beta/models/test-model/streamGenerateContent?alt=sse"
    );
    assert_eq!(
        gemini::sync_url("https://generativelanguage.googleapis.com/v1beta", "test-model"),
        "https://generativelanguage.googleapis.com/v1beta/models/test-model/generateContent"
    );

    let body = gemini::body(&request());
    assert_eq!(body["contents"][0]["role"], "user");
    assert_eq!(body["contents"][0]["parts"][0]["text"], "写一段");
    assert_eq!(body["systemInstruction"]["parts"][0]["text"], "你是主笔");

    // Gemini 不接受 `additionalProperties`，schema 要收窄。
    let schema = &body["tools"][0]["functionDeclarations"][0]["parameters"];
    assert!(schema.get("additionalProperties").is_none());

    // 工具调用与工具结果的映射。
    let with_history = gemini::body(&{
        let mut request = request();
        request.chat_messages = history();
        request
    });
    let contents = with_history["contents"].as_array().unwrap();
    let model = contents
        .iter()
        .find(|content| {
            content["role"] == "model"
                && content["parts"]
                    .as_array()
                    .is_some_and(|parts| parts.iter().any(|part| part.get("functionCall").is_some()))
        })
        .unwrap();
    let call = model["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part.get("functionCall").is_some())
        .unwrap();
    assert_eq!(call["functionCall"]["name"], "chapter_get");
    assert_eq!(call["functionCall"]["args"]["chapter_id"], 7);
    let user = contents
        .iter()
        .find(|content| {
            content["role"] == "user"
                && content["parts"]
                    .as_array()
                    .is_some_and(|parts| parts.iter().any(|part| part.get("functionResponse").is_some()))
        })
        .unwrap();
    assert_eq!(user["parts"][0]["functionResponse"]["name"], "chapter_get");
    assert_eq!(user["parts"][0]["functionResponse"]["response"]["result"], "开端");

    // 文本、思考与函数调用按顺序流出来。
    let mut state = gemini::Stream::new();
    let mut seen = Vec::new();
    for payload in [
        json!({ "candidates": [{ "content": { "parts": [{ "text": "正文", "thought": true }] } }] }),
        json!({ "candidates": [{ "content": { "parts": [{ "text": "正文" }] } }] }),
        json!({ "candidates": [{ "content": { "parts": [{ "functionCall": { "name": "chapter_get", "args": { "chapter_id": 7 } } }] } }] }),
    ] {
        gemini::on_event(&mut state, &payload, &mut |event| seen.push(event)).unwrap();
    }
    gemini::finish(&mut state, &mut |event| seen.push(event));
    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Reasoning(_))));
    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Text(_))));
    let call = seen
        .iter()
        .find_map(|event| match event {
            StreamEvent::ToolCall(call) => Some(call.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(call.tool_name, "chapter_get");
    assert!(call.tool_arguments.contains("chapter_id"));

    let result = gemini::parse_response(&json!({
        "candidates": [{ "content": { "parts": [{ "text": "整段" }] } }]
    }))
    .unwrap();
    assert_eq!(result.reply_message.message_content, "整段");

    // 模型列表去掉 `models/` 前缀。
    assert_eq!(
        gemini::parse_models(&json!({ "models": [{ "name": "models/a" }, { "name": "models/b" }] })),
        ["a", "b"]
    );
}

/// `OpenAI` Responses：`input` 数组与顶层 `instructions`，工具调用与输出是不同的项。
fn responses_api_round_trips() {
    assert_eq!(
        responses::chat_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/responses"
    );
    assert_eq!(
        responses::models_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/models"
    );

    let body = responses::body(&request(), true);
    assert_eq!(body["model"], "test-model");
    assert_eq!(body["stream"], true);
    assert_eq!(body["instructions"], "你是主笔");
    assert_eq!(body["input"][0]["content"], "写一段");
    assert_eq!(body["tools"][0]["name"], "chapter_get");
    assert_eq!(body["tools"][0]["type"], "function");

    let with_history = responses::body(
        &{
            let mut request = request();
            request.chat_messages = history();
            request
        },
        true,
    );
    let input = with_history["input"].as_array().unwrap();
    let call = input.iter().find(|item| item["type"] == "function_call").unwrap();
    assert_eq!(call["call_id"], "c1");
    assert_eq!(call["name"], "chapter_get");
    assert_eq!(call["arguments"], "{\"chapter_id\":7}");
    let output = input
        .iter()
        .find(|item| item["type"] == "function_call_output")
        .unwrap();
    assert_eq!(output["call_id"], "c1");
    assert_eq!(output["output"], "开端");

    // 文本、思考与函数调用按顺序流出来。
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
    let call = seen
        .iter()
        .find_map(|event| match event {
            StreamEvent::ToolCall(call) => Some(call.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(call.tool_name, "chapter_get");

    // 消息类型的项结束时不变成工具调用。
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

/// SSE 流按空行切事件，容忍行格式细节，取消与坏数据明确报错。
#[test]
fn sse_reader_splits_events_tolerates_details_and_stops_on_cancel_or_bad_data() {
    let collect = |text: &str| {
        let mut out = Vec::new();
        events(text.as_bytes(), &AtomicBool::new(false), |event| {
            out.push(event);
            Ok(())
        })
        .unwrap();
        out
    };

    let streamed = collect("data: {\"a\":1}\n\ndata: {\"b\":2}\n\n");
    assert_eq!(
        streamed,
        [
            SseEvent {
                event_name: String::new(),
                event_data: "{\"a\":1}".to_owned()
            },
            SseEvent {
                event_name: String::new(),
                event_data: "{\"b\":2}".to_owned()
            }
        ]
    );
    let multiline = collect("data: one\ndata: two\n");
    assert_eq!(multiline.len(), 1);
    assert_eq!(multiline[0].event_data, "one\ntwo");
    let named = collect("event: content_block_delta\ndata: {\"x\":1}\n\nevent: message_stop\ndata: {}\n\n");
    assert_eq!(
        (named[0].event_name.as_str(), named[0].event_data.as_str()),
        ("content_block_delta", "{\"x\":1}")
    );
    assert_eq!(named[1].event_name, "message_stop");
    assert!(collect("event: ping\n\n").is_empty());
    let next_name = collect("event: a\n\nevent: b\ndata: x\n\n");
    assert_eq!((next_name.len(), next_name[0].event_name.as_str()), (1, "b"));

    let tolerated = collect(": keep-alive\r\nevent: message\r\nid: 7\r\ndata: hello\r\n\r\ndata: bye\r\n\r\n");
    assert_eq!(tolerated.len(), 2);
    assert_eq!(
        (tolerated[0].event_name.as_str(), tolerated[0].event_data.as_str()),
        ("message", "hello")
    );
    assert_eq!(tolerated[1].event_data, "bye");
    assert_eq!(collect("data:x\n\n")[0].event_data, "x");
    assert!(collect("database: x\n\n").is_empty());
    assert!(collect("").is_empty());
    assert!(collect("\n\n\n").is_empty());

    let cancel = AtomicBool::new(true);
    assert!(matches!(
        events("data: x\n\n".as_bytes(), &cancel, |_| Ok(())),
        Err(Error::Cancelled)
    ));
    assert!(matches!(
        events([0xff, 0xfe, b'\n'].as_slice(), &AtomicBool::new(false), |_| Ok(())),
        Err(Error::Parse(_))
    ));
    assert_eq!(json_data("[DONE]").unwrap(), None);
    assert_eq!(json_data("  ").unwrap(), None);
    assert_eq!(json_data(" {\"a\":1} ").unwrap(), Some(serde_json::json!({ "a": 1 })));
    assert!(json_data("{oops").is_err());
    assert_eq!(truncate("你好世界", 4), "你好世界");
    assert_eq!(truncate("你好世界", 2), "你好…");
}

/// 配置校验、地址归一、错误分类、取消与事件累积。
#[test]
fn configuration_errors_cancellation_and_event_collection_hold() {
    let client = Client::new();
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
    assert!(
        Endpoint::new(Protocol::OpenAi, "https://api.openai.com/v1", "k")
            .validate()
            .is_ok()
    );
    use wink_ai::{has_endpoint, strip_endpoint};
    assert!(has_endpoint("https://api.openai.com/v1/chat/completions"));
    assert!(!has_endpoint("https://api.openai.com/v1"));
    assert_eq!(
        strip_endpoint("https://api.openai.com/v1/chat/completions"),
        "https://api.openai.com/v1"
    );
    assert_eq!(strip_endpoint("https://api.openai.com/v1"), "https://api.openai.com/v1");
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
    assert!(matches!(&result, Err(Error::Status { status: 401, body }) if body.contains("invalid api key")));

    let (url, handle) = serve_once(http("200 OK", "data: {\"error\":{\"message\":\"rate limited\"}}\n\n"));
    let result = client.chat(
        &Endpoint::new(Protocol::OpenAi, &url, "sk-test"),
        &request(),
        &cancel,
        &mut |_| {},
    );
    handle.join().unwrap();
    assert!(matches!(&result, Err(Error::Stream(reason)) if reason.contains("rate limited")));

    let body = "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"世界\"}}]}\n\n";
    let (url, handle) = serve_once(http("200 OK", body));
    let cancel = AtomicBool::new(false);
    let result = client.chat(
        &Endpoint::new(Protocol::OpenAi, &url, "sk-test"),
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
    let gateway = Gateway::new(Endpoint::new(Protocol::OpenAi, &url, "sk-test"));
    let result: ChatResult = gateway
        .stream(&request(), &AtomicBool::new(false), &mut |_| {})
        .unwrap();
    handle.join().unwrap();
    assert_eq!(result.reply_message.message_content, "经由接口");
    assert_eq!(result.reply_message.message_role, wink_core::chat::ChatRole::Assistant);
    assert!(result.reply_message.tool_calls.is_empty());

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

/// 流式、非流式、模型列表与各协议的请求头/路径。
#[test]
fn streaming_non_streaming_models_and_protocol_headers_work() {
    let client = Client::new();
    let body = "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\n\
                data: {\"choices\":[{\"delta\":{\"content\":\"，世界\"},\"finish_reason\":\"stop\"}]}\n\n\
                data: {\"choices\":[],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2}}\n\n\
                data: [DONE]\n\n";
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

    let (url, handle) = serve_once(http("200 OK", "{\"data\":[{\"id\":\"model-a\"},{\"id\":\"model-b\"}]}"));
    let models = client
        .models(&Endpoint::new(Protocol::OpenAi, &url, "sk-test"))
        .unwrap();
    let sent = handle.join().unwrap().to_ascii_lowercase();
    assert!(sent.starts_with("get /models http/1.1"), "{sent}");
    assert_eq!(models, ["model-a", "model-b"]);

    let body = "{\"choices\":[{\"message\":{\"content\":\"整段回复\"}}],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":2}}";
    let (url, handle) = serve_once(http("200 OK", body));
    let result = client
        .complete(&Endpoint::new(Protocol::OpenAi, &url, "sk-test"), &request())
        .unwrap();
    let sent = handle.join().unwrap();
    assert!(sent.contains("\"stream\": false"), "{sent}");
    assert_eq!(result.reply_message.message_content, "整段回复");
    assert_eq!(result.token_usage.unwrap().output_tokens, 2);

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
    assert!(sent.contains("x-goog-api-key: key"), "{sent}");
    assert_eq!(result.reply_message.message_content, "整段");
}

/// 四种协议（OpenAI Chat / Anthropic / Gemini / Responses）的请求与响应报文往返：
/// 端点、请求体、流式增量、工具调用拼装与用量统计都对得上。
#[test]
fn four_protocols_round_trip_their_wire_contracts() {
    openai_chat_completions_round_trips();
    anthropic_messages_round_trips();
    gemini_generate_content_round_trips();
    responses_api_round_trips();
}
