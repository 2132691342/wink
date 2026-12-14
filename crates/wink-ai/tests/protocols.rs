//! 四种协议适配器：请求怎么写、流怎么读、响应怎么解析。
//!
//! 四个适配器对外是同一套函数名，所以每个协议各用一个测试把整条链路走一遍：
//! 端点 → 请求体 → 流式增量 → 整段响应 → 模型列表。改一个协议就照着改另一个。

use serde_json::{Value, json};

use wink_core::chat::{ChatMessage, ChatRequest, ChatRole, StreamEvent, ToolCall, ToolSpec, Usage};

use wink_ai::{anthropic, gemini, openai, responses};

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
#[test]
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
#[test]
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
#[test]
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
#[test]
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

/// 四个协议对外形状一致：都能给出对象请求体，都能读模型列表。
#[test]
fn every_protocol_shares_the_same_shape() {
    let bodies: [Value; 4] = [
        openai::body(&request(), true),
        anthropic::body(&request(), true),
        gemini::body(&request()),
        responses::body(&request(), true),
    ];
    for body in bodies {
        assert!(body.is_object());
    }
}
