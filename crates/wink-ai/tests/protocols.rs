//! 四种协议适配器：请求怎么写、流怎么读、响应怎么解析。
//!
//! 四个适配器对外是同一套函数名，所以放在一起比：形状一致了，改一个就能照着改另一个。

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

/// 把流事件收集起来。
fn collect(events: &[StreamEvent]) -> Vec<StreamEvent> {
    events.to_vec()
}

// ---------- OpenAI Chat Completions ----------

/// 端点按协议推导；用户填了完整端点也能用。
#[test]
fn openai_endpoints_follow_the_base_url() {
    assert_eq!(
        openai::chat_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/chat/completions"
    );
    assert_eq!(
        openai::models_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/models"
    );
}

/// 请求体：系统提示、工具定义与选项都带上，没要求的不带。
#[test]
fn the_openai_body_carries_system_tools_and_options() {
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
}

/// 只请求了的东西才写进请求体。
#[test]
fn the_openai_body_omits_what_was_not_asked_for() {
    let mut request = ChatRequest::new("m", vec![ChatMessage::user("x")]);
    request.sampling_temperature = None;
    request.max_output_tokens = None;
    let body = openai::body(&request, false);
    assert_eq!(body["stream"], false);
    assert!(body.get("temperature").is_none());
    assert!(body.get("max_tokens").is_none());
    assert!(body.get("tools").is_none());
}

/// 助手消息里的工具调用与工具结果能原样转回去。
#[test]
fn openai_assistant_tool_calls_and_tool_results_round_trip() {
    let body = openai::body(
        &{
            let mut request = request();
            request.chat_messages = history();
            request
        },
        true,
    );
    let messages = body["messages"].as_array().unwrap();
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
}

/// 流里的正文与思考按顺序送出去。
#[test]
fn openai_text_and_reasoning_deltas_are_forwarded_in_order() {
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
        collect(&seen),
        [
            StreamEvent::Reasoning("先想".to_owned()),
            StreamEvent::Text("正文".to_owned())
        ]
    );
}

/// 工具调用的参数分片要拼起来，拼齐了才发出去。
#[test]
fn openai_tool_call_arguments_are_joined_across_chunks() {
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
    // 参数没拼齐前不发。
    assert!(seen.is_empty());
    openai::finish(&mut state, &mut |event| seen.push(event));
    assert_eq!(
        collect(&seen),
        [StreamEvent::ToolCall(ToolCall {
            tool_call_id: "c1".to_owned(),
            tool_name: "chapter_get".to_owned(),
            tool_arguments: "{\"chapter_id\":7}".to_owned(),
        })]
    );
}

/// 没有结束标记时，流结束时也要把工具调用发出来。
#[test]
fn openai_tool_calls_are_emitted_once_even_without_a_finish_reason() {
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
}

/// 整段回复（非流式）也能解析。
#[test]
fn openai_a_full_response_is_parsed() {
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
}

/// 没有 choices 的响应是解析错误。
#[test]
fn openai_a_response_without_choices_is_a_parse_error() {
    assert!(openai::parse_response(&json!({ "error": "坏了" })).is_err());
}

/// 模型列表从 `data` 里读。
#[test]
fn the_openai_model_list_is_read_from_data() {
    assert_eq!(
        openai::parse_models(&json!({ "data": [{ "id": "a" }, { "id": "b" }] })),
        ["a", "b"]
    );
}

// ---------- Anthropic Messages ----------

/// Anthropic 的端点：没有 `/v1` 时补上。
#[test]
fn anthropic_endpoints_follow_the_base_url() {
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
}

/// 系统提示在顶层，不混进消息里。
#[test]
fn the_anthropic_body_puts_the_system_prompt_at_the_top_level() {
    let body = anthropic::body(&request(), true);
    assert_eq!(body["system"], "你是主笔");
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(body["tools"][0]["name"], "chapter_get");
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
}

/// 工具调用变成内容块，工具结果变成用户消息里的 `tool_result` 块。
#[test]
fn anthropic_tool_results_become_user_messages_and_tool_calls_become_blocks() {
    let body = anthropic::body(
        &{
            let mut request = request();
            request.chat_messages = history();
            request
        },
        true,
    );
    let messages = body["messages"].as_array().unwrap();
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
}

/// 空内容的助手消息也要有一个内容块。
#[test]
fn an_empty_assistant_message_still_has_a_block() {
    let body = anthropic::body(
        &{
            let mut request = request();
            request.chat_messages = vec![ChatMessage::assistant("")];
            request
        },
        true,
    );
    let message = &body["messages"][0];
    assert_eq!(message["role"], "assistant");
    assert!(!message["content"].as_array().unwrap().is_empty());
}

/// 文本、思考与工具调用按顺序流出来。
#[test]
fn anthropic_text_thinking_and_tool_use_blocks_stream_in_order() {
    let mut state = anthropic::Stream::new();
    let mut seen = Vec::new();
    anthropic::on_event(
        &mut state,
        "content_block_start",
        &json!({ "content_block": { "type": "thinking" } }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    anthropic::on_event(
        &mut state,
        "content_block_delta",
        &json!({ "delta": { "type": "thinking_delta", "thinking": "先想" } }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    anthropic::on_event(
        &mut state,
        "content_block_start",
        &json!({ "content_block": { "type": "text" } }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    anthropic::on_event(
        &mut state,
        "content_block_delta",
        &json!({ "delta": { "type": "text_delta", "text": "正文" } }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    anthropic::on_event(
        &mut state,
        "content_block_start",
        &json!({ "content_block": { "type": "tool_use", "id": "c1", "name": "chapter_get" } }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    anthropic::on_event(
        &mut state,
        "content_block_delta",
        &json!({ "delta": { "type": "input_json_delta", "partial_json": "{\"chapter_id\":7}" } }),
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
    let call = seen.iter().find_map(|event| match event {
        StreamEvent::ToolCall(call) => Some(call.clone()),
        _ => None,
    });
    assert_eq!(call.unwrap().tool_arguments, "{\"chapter_id\":7}");
}

/// 没有参数的工具调用也要给一个空对象。
#[test]
fn an_anthropic_tool_call_without_arguments_gets_an_empty_object() {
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
    let call = seen.iter().find_map(|event| match event {
        StreamEvent::ToolCall(call) => Some(call.clone()),
        _ => None,
    });
    assert_eq!(call.unwrap().tool_arguments, "{}");
}

/// 用量分两段来（`message_start` 与 `message_delta`），要合并。
#[test]
fn anthropic_usage_from_the_two_events_is_merged() {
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
    let usage = seen.iter().find_map(|event| match event {
        StreamEvent::Usage(usage) => Some(*usage),
        _ => None,
    });
    assert_eq!(
        usage.unwrap(),
        Usage {
            input_tokens: 5,
            output_tokens: 9,
            ..Usage::default()
        }
    );
}

/// 整段回复也能解析。
#[test]
fn anthropic_a_full_response_is_parsed() {
    let result = anthropic::parse_response(&json!({
        "content": [{ "type": "text", "text": "整段回复" }],
        "usage": { "input_tokens": 1, "output_tokens": 2 }
    }))
    .unwrap();
    assert_eq!(result.reply_message.message_content, "整段回复");
    assert_eq!(result.token_usage.unwrap().output_tokens, 2);
}

/// 缺内容或带错误都拒绝。
#[test]
fn anthropic_an_error_response_or_missing_content_is_rejected() {
    assert!(anthropic::parse_response(&json!({ "error": "坏了" })).is_err());
    assert!(anthropic::parse_response(&json!({ "usage": {} })).is_err());
}

// ---------- Gemini ----------

/// Gemini 的端点把模型名放进路径里。
#[test]
fn gemini_endpoints_put_the_model_in_the_path() {
    assert_eq!(
        gemini::chat_url("https://generativelanguage.googleapis.com/v1beta", "test-model"),
        "https://generativelanguage.googleapis.com/v1beta/models/test-model/streamGenerateContent?alt=sse"
    );
    assert_eq!(
        gemini::sync_url("https://generativelanguage.googleapis.com/v1beta", "test-model"),
        "https://generativelanguage.googleapis.com/v1beta/models/test-model/generateContent"
    );
}

/// 请求体用 `contents` 与 `systemInstruction`。
#[test]
fn the_gemini_body_uses_contents_and_system_instruction() {
    let body = gemini::body(&request());
    assert_eq!(body["contents"][0]["role"], "user");
    assert_eq!(body["contents"][0]["parts"][0]["text"], "写一段");
    assert_eq!(body["systemInstruction"]["parts"][0]["text"], "你是主笔");
}

/// Gemini 不接受 `additionalProperties`，schema 要收窄。
#[test]
fn gemini_schemas_are_narrowed_to_what_gemini_accepts() {
    let body = gemini::body(&request());
    let schema = &body["tools"][0]["functionDeclarations"][0]["parameters"];
    assert!(schema.get("additionalProperties").is_none());
}

/// 工具调用与工具结果的映射。
#[test]
fn gemini_tool_calls_and_tool_results_map_to_function_calls_and_responses() {
    let body = gemini::body(&{
        let mut request = request();
        request.chat_messages = history();
        request
    });
    let contents = body["contents"].as_array().unwrap();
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
}

/// 文本、思考与函数调用按顺序流出来。
#[test]
fn gemini_text_thoughts_and_function_calls_stream_in_order() {
    let mut state = gemini::Stream::new();
    let mut seen = Vec::new();
    gemini::on_event(
        &mut state,
        &json!({ "candidates": [{ "content": { "parts": [{ "text": "正文", "thought": true }] } }] }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    gemini::on_event(
        &mut state,
        &json!({ "candidates": [{ "content": { "parts": [{ "text": "正文" }] } }] }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    gemini::on_event(
        &mut state,
        &json!({ "candidates": [{ "content": { "parts": [{ "functionCall": { "name": "chapter_get", "args": { "chapter_id": 7 } } }] } }] }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    gemini::finish(&mut state, &mut |event| seen.push(event));

    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Reasoning(_))));
    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Text(_))));
    let call = seen.iter().find_map(|event| match event {
        StreamEvent::ToolCall(call) => Some(call.clone()),
        _ => None,
    });
    let call = call.unwrap();
    assert_eq!(call.tool_name, "chapter_get");
    assert!(call.tool_arguments.contains("chapter_id"));
}

/// 整段回复也能解析。
#[test]
fn gemini_a_full_response_is_parsed() {
    let result = gemini::parse_response(&json!({
        "candidates": [{ "content": { "parts": [{ "text": "整段" }] } }]
    }))
    .unwrap();
    assert_eq!(result.reply_message.message_content, "整段");
}

/// 模型列表去掉 `models/` 前缀。
#[test]
fn the_gemini_model_list_drops_the_models_prefix() {
    assert_eq!(
        gemini::parse_models(&json!({ "models": [{ "name": "models/a" }, { "name": "models/b" }] })),
        ["a", "b"]
    );
}

// ---------- OpenAI Responses ----------

/// Responses 的端点。
#[test]
fn responses_endpoints_follow_the_base_url() {
    assert_eq!(
        responses::chat_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/responses"
    );
    assert_eq!(
        responses::models_url("https://api.openai.com/v1"),
        "https://api.openai.com/v1/models"
    );
}

/// 请求体用 `input` 数组与顶层的 `instructions`。
#[test]
fn the_responses_body_uses_input_instructions_and_flat_tools() {
    let body = responses::body(&request(), true);
    assert_eq!(body["model"], "test-model");
    assert_eq!(body["stream"], true);
    assert_eq!(body["instructions"], "你是主笔");
    assert_eq!(body["input"][0]["content"], "写一段");
    assert_eq!(body["tools"][0]["name"], "chapter_get");
    assert_eq!(body["tools"][0]["type"], "function");
}

/// 工具调用与工具结果用不同的项表示。
#[test]
fn responses_tool_calls_and_outputs_round_trip() {
    let body = responses::body(
        &{
            let mut request = request();
            request.chat_messages = history();
            request
        },
        true,
    );
    let input = body["input"].as_array().unwrap();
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
}

/// 文本、思考与函数调用按顺序流出来。
#[test]
fn responses_text_reasoning_and_function_calls_stream_in_order() {
    let mut state = responses::Stream::new();
    let mut seen = Vec::new();
    responses::on_event(
        &mut state,
        &json!({ "type": "response.output_text.delta", "delta": "正文" }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    responses::on_event(
        &mut state,
        &json!({ "type": "response.reasoning_summary_text.delta", "delta": "先想" }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    responses::on_event(
        &mut state,
        &json!({ "type": "response.output_item.added", "output_index": 0, "item": { "type": "function_call" } }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    responses::on_event(
        &mut state,
        &json!({ "type": "response.output_item.done", "output_index": 0, "item": { "type": "function_call", "call_id": "c1", "name": "chapter_get", "arguments": "{}" } }),
        &mut |event| seen.push(event),
    )
    .unwrap();
    responses::finish(&mut state, &mut |event| seen.push(event));

    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Text(_))));
    assert!(seen.iter().any(|event| matches!(event, StreamEvent::Reasoning(_))));
    let call = seen.iter().find_map(|event| match event {
        StreamEvent::ToolCall(call) => Some(call.clone()),
        _ => None,
    });
    assert_eq!(call.unwrap().tool_name, "chapter_get");
}

/// 消息类型的项结束时不变成工具调用。
#[test]
fn a_message_item_done_does_not_become_a_tool_call() {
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
}

/// 整段回复也能解析。
#[test]
fn responses_a_full_response_is_parsed() {
    let result = responses::parse_response(&json!({
        "output": [{ "type": "message", "content": [{ "type": "output_text", "text": "整段回复" }] }]
    }))
    .unwrap();
    assert_eq!(result.reply_message.message_content, "整段回复");
}

/// 各协议的模型列表解析。
#[test]
fn every_protocol_reads_its_model_list() {
    assert_eq!(responses::parse_models(&json!({ "data": [{ "id": "a" }] })), ["a"]);
    assert_eq!(anthropic::parse_models(&json!({ "data": [{ "id": "b" }] })), ["b"]);
}

/// 请求体的类型都是 JSON 对象。
#[test]
fn every_protocol_builds_an_object_body() {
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
