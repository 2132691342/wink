//! `OpenAI` Responses 协议（`/responses`）。
//!
//! 与 Chat Completions 的差别：请求是 `input` 数组；工具调用是 `function_call` 项，参数是字符串；工具结果用 `function_call_output` 项；思考内容在 `reasoning` 项的 `summary` 里；流里的事件带 `type`（`response.output_text.delta` 等）。

use serde_json::{Value, json};
use wink_core::chat::{ChatMessage, ChatRequest, ChatResult, ChatRole, StreamEvent, ToolCall, Usage};

use crate::sse::truncate;
use crate::{Error, Result, join_url};

/// 一次流式响应的累积状态。
#[derive(Debug, Default)]
pub struct Stream {
    /// 各输出项的类型（按 `output_index`），用来判断完成事件说的是哪一项。
    kinds: Vec<String>,
    calls: Vec<ToolCall>,
    usage: Option<Usage>,
}

impl Stream {
    /// 新建一个空的累积状态。
    pub fn new() -> Stream {
        Stream::default()
    }
}

/// 对话端点。
pub fn chat_url(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if crate::has_endpoint(base) {
        return base.to_owned();
    }
    join_url(base, "/responses")
}

/// 模型列表端点：Base URL 里写了具体端点时，去掉那一段再加 `/models`。
pub fn models_url(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    let root = crate::strip_endpoint(base);
    join_url(root, "/models")
}

/// 请求头。
pub fn headers(
    builder: ureq::RequestBuilder<ureq::typestate::WithBody>,
    api_key: &str,
) -> ureq::RequestBuilder<ureq::typestate::WithBody> {
    builder.header("Authorization", format!("Bearer {}", api_key.trim()))
}

/// 请求体。
pub fn body(request: &ChatRequest, stream: bool) -> Value {
    let mut input = Vec::with_capacity(request.chat_messages.len());
    for item in &request.chat_messages {
        input.extend(message(item));
    }
    let mut body = json!({ "model": request.model_name, "input": input, "stream": stream });
    let object = body.as_object_mut().expect("请求体是对象");
    if let Some(system) = &request.system_prompt {
        object.insert("instructions".to_owned(), json!(system));
    }
    if !request.tool_specs.is_empty() {
        let tools: Vec<Value> = request
            .tool_specs
            .iter()
            .map(|spec| json!({ "type": "function", "name": spec.tool_name, "description": spec.tool_description, "parameters": spec.tool_parameters }))
            .collect();
        object.insert("tools".to_owned(), Value::Array(tools));
    }
    if let Some(temperature) = request.sampling_temperature {
        object.insert("temperature".to_owned(), json!(temperature));
    }
    if let Some(max_tokens) = request.max_output_tokens {
        object.insert("max_output_tokens".to_owned(), json!(max_tokens));
    }
    if let Some(effort) = request.reasoning_effort {
        object.insert(
            "reasoning".to_owned(),
            json!({ "effort": effort.label(), "summary": "auto" }),
        );
    }
    body
}

/// 一条消息对应的一个或多个输入项。
fn message(message: &ChatMessage) -> Vec<Value> {
    match message.message_role {
        ChatRole::System => vec![json!({ "role": "system", "content": message.message_content })],
        ChatRole::User => vec![json!({ "role": "user", "content": message.message_content })],
        ChatRole::Tool => vec![json!({
            "type": "function_call_output",
            "call_id": message.tool_call_id.clone().unwrap_or_default(),
            "output": message.message_content,
        })],
        ChatRole::Assistant => {
            let mut items = Vec::new();
            if !message.message_content.is_empty() {
                items.push(json!({ "role": "assistant", "content": message.message_content }));
            }
            for call in &message.tool_calls {
                items.push(json!({
                    "type": "function_call",
                    "call_id": call.tool_call_id,
                    "name": call.tool_name,
                    "arguments": call.tool_arguments,
                }));
            }
            items
        }
    }
}

/// 处理流里的一项数据。
/// # Errors
/// 这一项是供应商在流中报告的错误。
pub fn on_event(state: &mut Stream, value: &Value, sink: &mut dyn FnMut(StreamEvent)) -> Result<()> {
    let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "error" | "response.failed" => return Err(Error::Stream(truncate(&value.to_string(), 500))),
        "response.output_text.delta" => {
            if let Some(text) = value
                .get("delta")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
            {
                sink(StreamEvent::Text(text.to_owned()));
            }
        }
        "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
            if let Some(text) = value
                .get("delta")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
            {
                sink(StreamEvent::Reasoning(text.to_owned()));
            }
        }
        "response.output_item.added" => {
            let index = output_index(value);
            let item = value.get("item");
            let item_kind = item
                .and_then(|item| item.get("type"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if state.kinds.len() <= index {
                state.kinds.resize(index + 1, String::new());
            }
            state.kinds[index] = item_kind;
        }
        "response.output_item.done" => {
            let index = output_index(value);
            let kind = state.kinds.get(index).map(String::as_str).unwrap_or("");
            if kind == "function_call"
                && let Some(call) = value.get("item").and_then(function_call)
            {
                state.calls.push(call);
            }
        }
        "response.completed" | "response.incomplete" => {
            if let Some(usage) = value.get("response").and_then(|response| response.get("usage")) {
                state.usage = Some(usage_from(usage));
            }
        }
        _ => {}
    }
    Ok(())
}

fn output_index(value: &Value) -> usize {
    value.get("output_index").and_then(Value::as_u64).unwrap_or(0) as usize
}

/// 从一个输出项里读出工具调用。
fn function_call(item: &Value) -> Option<ToolCall> {
    if item.get("type").and_then(Value::as_str) != Some("function_call") {
        return None;
    }
    let tool_name = item.get("name").and_then(Value::as_str)?.to_owned();
    Some(ToolCall {
        tool_call_id: item
            .get("call_id")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        tool_name,
        tool_arguments: item.get("arguments").and_then(Value::as_str).unwrap_or("{}").to_owned(),
    })
}

/// 流结束：送出收好的工具调用和用量。
pub fn finish(state: &mut Stream, sink: &mut dyn FnMut(StreamEvent)) {
    for call in state.calls.drain(..) {
        sink(StreamEvent::ToolCall(call));
    }
    if let Some(usage) = state.usage.take() {
        sink(StreamEvent::Usage(usage));
    }
}

/// 解析一次非流式的完整响应。
/// # Errors
/// 响应缺少 `output`，或它是供应商报告的错误。
pub fn parse_response(value: &Value) -> Result<ChatResult> {
    if let Some(error) = value.get("error").filter(|error| !error.is_null()) {
        return Err(Error::Stream(truncate(&error.to_string(), 500)));
    }
    let output = value
        .get("output")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Parse("响应缺少 output".to_owned()))?;
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut tool_calls = Vec::new();
    for item in output {
        match item.get("type").and_then(Value::as_str) {
            Some("message") => {
                let texts = item
                    .get("content")
                    .and_then(Value::as_array)
                    .map(|blocks| {
                        blocks
                            .iter()
                            .filter(|block| block.get("type").and_then(Value::as_str) == Some("output_text"))
                            .filter_map(|block| block.get("text").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join("")
                    })
                    .unwrap_or_default();
                content.push_str(&texts);
            }
            Some("reasoning") => {
                let texts = item
                    .get("summary")
                    .and_then(Value::as_array)
                    .map(|blocks| {
                        blocks
                            .iter()
                            .filter_map(|block| block.get("text").and_then(Value::as_str))
                            .collect::<Vec<_>>()
                            .join("")
                    })
                    .unwrap_or_default();
                reasoning.push_str(&texts);
            }
            Some("function_call") => {
                if let Some(call) = function_call(item) {
                    tool_calls.push(call);
                }
            }
            _ => {}
        }
    }
    Ok(ChatResult {
        reply_message: ChatMessage {
            message_role: ChatRole::Assistant,
            message_content: content,
            reasoning_content: (!reasoning.is_empty()).then_some(reasoning),
            tool_calls,
            tool_call_id: None,
            tool_name: None,
        },
        token_usage: value.get("usage").filter(|usage| !usage.is_null()).map(usage_from),
    })
}

/// 解析模型列表：`{"data": [{"id": "..."}]}`。
pub fn parse_models(value: &Value) -> Vec<String> {
    value
        .get("data")
        .and_then(Value::as_array)
        .map(|models| {
            models
                .iter()
                .filter_map(|model| model.get("id").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn usage_from(value: &Value) -> Usage {
    let number = |key: &str| value.get(key).and_then(Value::as_i64).unwrap_or(0);
    let nested = |outer: &str, key: &str| {
        value
            .get(outer)
            .and_then(|details| details.get(key))
            .and_then(Value::as_i64)
            .unwrap_or(0)
    };
    Usage {
        input_tokens: number("input_tokens"),
        output_tokens: number("output_tokens"),
        cache_read_tokens: nested("input_tokens_details", "cached_tokens"),
        cache_write_tokens: 0,
        reasoning_tokens: nested("output_tokens_details", "reasoning_tokens"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ChatRequest {
        ChatRequest::new("gpt-5", vec![ChatMessage::user("写一段")])
            .system_prompt("你是写手")
            .tool_specs(vec![wink_core::chat::ToolSpec::object(
                "chapter_get",
                "读取章节",
                &["id"],
                json!({ "id": { "type": "integer" } }),
            )])
    }

    fn stream_events(chunks: &[Value]) -> (Vec<StreamEvent>, Stream) {
        let mut state = Stream::new();
        let mut out = Vec::new();
        for chunk in chunks {
            on_event(&mut state, chunk, &mut |event| out.push(event)).unwrap();
        }
        finish(&mut state, &mut |event| out.push(event));
        (out, state)
    }

    #[test]
    fn endpoints_follow_the_base_url() {
        assert_eq!(
            chat_url("https://api.openai.com/v1"),
            "https://api.openai.com/v1/responses"
        );
        assert_eq!(chat_url("https://x.cn/v1/responses/"), "https://x.cn/v1/responses");
        assert_eq!(
            models_url("https://api.openai.com/v1"),
            "https://api.openai.com/v1/models"
        );
        assert_eq!(models_url("https://x.cn/v1/responses"), "https://x.cn/v1/models");
    }

    #[test]
    fn the_body_uses_input_instructions_and_flat_tools() {
        let mut request = request();
        request.max_output_tokens = Some(800);
        request.reasoning_effort = Some(wink_core::chat::ReasoningEffort::Medium);
        let body = body(&request, true);
        assert_eq!(body["instructions"], "你是写手");
        assert_eq!(body["input"][0]["role"], "user");
        assert_eq!(body["tools"][0]["type"], "function");
        assert_eq!(body["tools"][0]["name"], "chapter_get");
        assert_eq!(body["max_output_tokens"], 800);
        assert_eq!(body["reasoning"]["effort"], "medium");
        assert_eq!(body["stream"], true);
    }

    #[test]
    fn tool_calls_and_outputs_round_trip() {
        let messages = vec![
            ChatMessage::user("续写"),
            ChatMessage {
                message_role: ChatRole::Assistant,
                message_content: "好的".to_owned(),
                reasoning_content: None,
                tool_calls: vec![ToolCall {
                    tool_call_id: "c1".to_owned(),
                    tool_name: "chapter_get".to_owned(),
                    tool_arguments: "{\"id\":3}".to_owned(),
                }],
                tool_call_id: None,
                tool_name: None,
            },
            ChatMessage::tool("c1", "chapter_get", "第三章正文"),
        ];
        let body = body(&ChatRequest::new("m", messages), false);
        let input = body["input"].as_array().unwrap();
        assert_eq!(input.len(), 4);
        assert_eq!(input[1]["role"], "assistant");
        assert_eq!(input[2]["type"], "function_call");
        assert_eq!(input[2]["call_id"], "c1");
        assert_eq!(input[3]["type"], "function_call_output");
        assert_eq!(input[3]["output"], "第三章正文");
    }

    #[test]
    fn text_reasoning_and_function_calls_stream_in_order() {
        let (events, _) = stream_events(&[
            json!({ "type": "response.reasoning_summary_text.delta", "delta": "先想" }),
            json!({ "type": "response.output_text.delta", "delta": "你好" }),
            json!({ "type": "response.output_text.delta", "delta": "，世界" }),
            json!({ "type": "response.output_item.added", "output_index": 0, "item": { "type": "message" } }),
            json!({ "type": "response.output_item.done", "output_index": 0, "item": { "type": "message" } }),
            json!({ "type": "response.output_item.added", "output_index": 1, "item": { "type": "function_call" } }),
            json!({
                "type": "response.output_item.done",
                "output_index": 1,
                "item": { "type": "function_call", "call_id": "c1", "name": "chapter_get", "arguments": "{\"id\":3}" }
            }),
            json!({
                "type": "response.completed",
                "response": { "usage": { "input_tokens": 11, "output_tokens": 5, "input_tokens_details": { "cached_tokens": 4 } } }
            }),
        ]);
        assert_eq!(
            events,
            [
                StreamEvent::Reasoning("先想".to_owned()),
                StreamEvent::Text("你好".to_owned()),
                StreamEvent::Text("，世界".to_owned()),
                StreamEvent::ToolCall(ToolCall {
                    tool_call_id: "c1".to_owned(),
                    tool_name: "chapter_get".to_owned(),
                    tool_arguments: "{\"id\":3}".to_owned()
                }),
                StreamEvent::Usage(Usage {
                    input_tokens: 11,
                    output_tokens: 5,
                    cache_read_tokens: 4,
                    cache_write_tokens: 0,
                    reasoning_tokens: 0
                }),
            ]
        );
    }

    #[test]
    fn a_message_item_done_does_not_become_a_tool_call() {
        let (events, _) = stream_events(&[
            json!({ "type": "response.output_item.added", "output_index": 0, "item": { "type": "message" } }),
            json!({ "type": "response.output_item.done", "output_index": 0, "item": { "type": "message", "content": [] } }),
        ]);
        assert!(events.is_empty());
    }

    #[test]
    fn an_error_event_stops_the_stream() {
        let mut state = Stream::new();
        let result = on_event(&mut state, &json!({ "type": "error", "message": "boom" }), &mut |_| {});
        assert!(matches!(result, Err(Error::Stream(reason)) if reason.contains("boom")));
    }

    #[test]
    fn a_full_response_is_parsed() {
        let value = json!({
            "output": [
                { "type": "reasoning", "summary": [{ "type": "summary_text", "text": "思考" }] },
                { "type": "message", "content": [{ "type": "output_text", "text": "正文" }, { "type": "refusal", "refusal": "不" }] },
                { "type": "function_call", "call_id": "c1", "name": "chapter_get", "arguments": "{\"id\":3}" }
            ],
            "usage": { "input_tokens": 3, "output_tokens": 4, "output_tokens_details": { "reasoning_tokens": 2 } }
        });
        let result = parse_response(&value).unwrap();
        assert_eq!(result.reply_message.message_content, "正文");
        assert_eq!(result.reply_message.reasoning_content.as_deref(), Some("思考"));
        assert_eq!(result.reply_message.tool_calls[0].tool_call_id, "c1");
        assert_eq!(result.token_usage.unwrap().reasoning_tokens, 2);
        assert!(parse_response(&json!({ "id": "x" })).is_err());
    }
}
