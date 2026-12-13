//! `OpenAI` Chat Completions 协议（`/chat/completions`）。
//!
//! DeepSeek、豆包、月之暗面、智谱、通义千问、火山引擎以及多数聚合服务都兼容这个协议；思考内容各家字段名不同（`reasoning_content`、`reasoning`），都读。

use serde_json::{Value, json};
use wink_core::chat::{ChatMessage, ChatRequest, ChatResult, ChatRole, StreamEvent, ToolCall, ToolSpec, Usage};

use crate::sse::truncate;
use crate::{Error, Result, join_url};

/// 尚未拼完的一次工具调用。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct PartialCall {
    tool_call_id: String,
    tool_name: String,
    tool_arguments: String,
}

/// 一次流式响应的累积状态。
#[derive(Debug, Default)]
pub struct Stream {
    calls: Vec<PartialCall>,
    usage: Option<Usage>,
    emitted: bool,
}

impl Stream {
    /// 新建一个空的累积状态。
    pub fn new() -> Stream {
        Stream::default()
    }

    /// 把拼完的工具调用按顺序送出；只送一次。
    fn emit_calls(&mut self, sink: &mut dyn FnMut(StreamEvent)) {
        if self.emitted {
            return;
        }
        self.emitted = true;
        for call in self.calls.drain(..) {
            if call.tool_name.is_empty() {
                continue;
            }
            let tool_call_id = if call.tool_call_id.is_empty() {
                format!("call_{}", call.tool_name)
            } else {
                call.tool_call_id
            };
            sink(StreamEvent::ToolCall(ToolCall {
                tool_call_id,
                tool_name: call.tool_name,
                tool_arguments: call.tool_arguments,
            }));
        }
    }
}

/// 对话端点：用户把端点写进 Base URL 时原样使用。
pub fn chat_url(base_url: &str) -> String {
    if crate::has_endpoint(base_url) {
        return base_url.trim().trim_end_matches('/').to_owned();
    }
    join_url(base_url, "/chat/completions")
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
///
/// 请求体一定是 JSON 对象，所以下面的 `expect` 不会触发。
/// # Panics
/// 不会 panic。
pub fn body(request: &ChatRequest, stream: bool) -> Value {
    let mut messages = Vec::with_capacity(request.chat_messages.len() + 1);
    if let Some(system) = &request.system_prompt {
        messages.push(json!({ "role": "system", "content": system }));
    }
    messages.extend(request.chat_messages.iter().map(message));
    let mut body = json!({
        "model": request.model_name,
        "messages": messages,
        "stream": stream,
    });
    let object = body.as_object_mut().expect("请求体是对象");
    if !request.tool_specs.is_empty() {
        object.insert(
            "tools".to_owned(),
            Value::Array(request.tool_specs.iter().map(tool).collect()),
        );
    }
    if let Some(temperature) = request.sampling_temperature {
        object.insert("temperature".to_owned(), json!(temperature));
    }
    if let Some(max_tokens) = request.max_output_tokens {
        object.insert("max_tokens".to_owned(), json!(max_tokens));
    }
    if let Some(effort) = request.reasoning_effort {
        object.insert("reasoning_effort".to_owned(), json!(effort.label()));
    }
    if stream {
        // 让供应商在流的末尾附上用量统计；不支持的供应商会忽略这个字段。
        object.insert("stream_options".to_owned(), json!({ "include_usage": true }));
    }
    body
}

fn message(message: &ChatMessage) -> Value {
    let mut object = serde_json::Map::new();
    let role = match message.message_role {
        ChatRole::System => "system",
        ChatRole::User => "user",
        ChatRole::Assistant => "assistant",
        ChatRole::Tool => "tool",
    };
    object.insert("role".to_owned(), json!(role));
    object.insert("content".to_owned(), json!(message.message_content));
    match message.message_role {
        ChatRole::Tool => {
            if let Some(id) = &message.tool_call_id {
                object.insert("tool_call_id".to_owned(), json!(id));
            }
        }
        ChatRole::Assistant => {
            if !message.tool_calls.is_empty() {
                let calls: Vec<Value> = message
                    .tool_calls
                    .iter()
                    .map(|call| {
                        json!({
                            "id": call.tool_call_id,
                            "type": "function",
                            "function": { "name": call.tool_name, "arguments": call.tool_arguments },
                        })
                    })
                    .collect();
                object.insert("tool_calls".to_owned(), Value::Array(calls));
            }
        }
        ChatRole::User | ChatRole::System => {
            if let Some(tool_name) = &message.tool_name {
                object.insert("name".to_owned(), json!(tool_name));
            }
        }
    }
    Value::Object(object)
}

fn tool(spec: &ToolSpec) -> Value {
    json!({
        "type": "function",
        "function": { "name": spec.tool_name, "description": spec.tool_description, "parameters": spec.tool_parameters },
    })
}

/// 处理流里的一项数据。
/// # Errors
/// 这一项是供应商在流中报告的错误。
pub fn on_event(state: &mut Stream, value: &Value, sink: &mut dyn FnMut(StreamEvent)) -> Result<()> {
    if let Some(error) = value.get("error") {
        return Err(Error::Stream(truncate(&error.to_string(), 500)));
    }
    if let Some(usage) = value.get("usage").filter(|usage| !usage.is_null()) {
        state.usage = Some(usage_from(usage));
    }
    let Some(choice) = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
    else {
        return Ok(());
    };
    if let Some(delta) = choice.get("delta") {
        if let Some(text) = delta
            .get("content")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
        {
            sink(StreamEvent::Text(text.to_owned()));
        }
        for key in ["reasoning_content", "reasoning"] {
            if let Some(text) = delta.get(key).and_then(Value::as_str).filter(|text| !text.is_empty()) {
                sink(StreamEvent::Reasoning(text.to_owned()));
                break;
            }
        }
        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for call in calls {
                let index = call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if state.calls.len() <= index {
                    state.calls.resize(index + 1, PartialCall::default());
                }
                let slot = &mut state.calls[index];
                if let Some(tool_call_id) = call.get("id").and_then(Value::as_str) {
                    slot.tool_call_id = tool_call_id.to_owned();
                }
                if let Some(function) = call.get("function") {
                    if let Some(tool_name) = function.get("name").and_then(Value::as_str) {
                        slot.tool_name.push_str(tool_name);
                    }
                    if let Some(tool_arguments) = function.get("arguments").and_then(Value::as_str) {
                        slot.tool_arguments.push_str(tool_arguments);
                    }
                }
            }
        }
    }
    if choice.get("finish_reason").is_some_and(|reason| !reason.is_null()) {
        state.emit_calls(sink);
    }
    Ok(())
}

/// 流结束：送出还没送出的工具调用和用量。
pub fn finish(state: &mut Stream, sink: &mut dyn FnMut(StreamEvent)) {
    state.emit_calls(sink);
    if let Some(usage) = state.usage.take() {
        sink(StreamEvent::Usage(usage));
    }
}

/// 解析一次非流式的完整响应。
/// # Errors
/// 响应缺少 `choices[0].message`，或它的结构不对。
pub fn parse_response(value: &Value) -> Result<ChatResult> {
    if let Some(error) = value.get("error") {
        return Err(Error::Stream(truncate(&error.to_string(), 500)));
    }
    let message = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .ok_or_else(|| Error::Parse("响应缺少 choices[0].message".to_owned()))?;
    let tool_calls = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .map(|calls| {
            calls
                .iter()
                .filter_map(|call| {
                    let function = call.get("function")?;
                    let tool_name = function.get("name")?.as_str()?.to_owned();
                    Some(ToolCall {
                        tool_call_id: call.get("id").and_then(Value::as_str).unwrap_or("").to_owned(),
                        tool_name,
                        tool_arguments: function
                            .get("arguments")
                            .and_then(Value::as_str)
                            .unwrap_or("{}")
                            .to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let reasoning = ["reasoning_content", "reasoning"]
        .into_iter()
        .find_map(|key| message.get(key).and_then(Value::as_str))
        .filter(|text| !text.is_empty())
        .map(str::to_owned);
    Ok(ChatResult {
        reply_message: ChatMessage {
            message_role: ChatRole::Assistant,
            message_content: message.get("content").and_then(Value::as_str).unwrap_or("").to_owned(),
            reasoning_content: reasoning,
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
        input_tokens: number("prompt_tokens"),
        output_tokens: number("completion_tokens"),
        cache_read_tokens: nested("prompt_tokens_details", "cached_tokens"),
        cache_write_tokens: 0,
        reasoning_tokens: nested("completion_tokens_details", "reasoning_tokens"),
    }
}
