//! Google `Gemini` 的 `generateContent` 协议。
//!
//! 与 `OpenAI` 的差别：系统提示是 `systemInstruction`；消息是 `contents`，角色只有 `user` 和 `model`；工具调用参数是对象；工具结果用 `functionResponse`；流式端点是 `streamGenerateContent?alt=sse`，思考内容在 `parts[].thought` 里。

use serde_json::{Value, json};
use wink_core::chat::{ChatMessage, ChatRequest, ChatResult, ChatRole, StreamEvent, ToolCall, Usage};

use crate::sse::truncate;
use crate::{Error, Result, join_url};

/// 一次流式响应的累积状态。
#[derive(Debug, Default)]
pub struct Stream {
    calls: Vec<ToolCall>,
    usage: Option<Usage>,
}

impl Stream {
    /// 新建一个空的累积状态。
    pub fn new() -> Stream {
        Stream::default()
    }
}

/// 对话端点。流式响应按 SSE 返回。
pub fn chat_url(base_url: &str, model: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    // 用户可能把 `.../v1beta` 或 `.../v1beta/models` 填进了 Base URL。
    let root = base.strip_suffix("/models").unwrap_or(base);
    format!("{}/{}/streamGenerateContent?alt=sse", join_url(root, "/models"), model)
}

/// 非流式对话端点。
pub fn sync_url(base_url: &str, model: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    let root = base.strip_suffix("/models").unwrap_or(base);
    format!("{}/{}/generateContent", join_url(root, "/models"), model)
}

/// 模型列表端点。
pub fn models_url(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    let root = base.strip_suffix("/models").unwrap_or(base);
    join_url(root, "/models")
}

/// 请求头。
pub fn headers(
    builder: ureq::RequestBuilder<ureq::typestate::WithBody>,
    api_key: &str,
) -> ureq::RequestBuilder<ureq::typestate::WithBody> {
    builder.header("x-goog-api-key", api_key.trim())
}

/// 请求体。
///
/// 请求体一定是 JSON 对象，所以下面的 `expect` 不会触发。
/// # Panics
/// 不会 panic。
pub fn body(request: &ChatRequest) -> Value {
    let mut body = json!({ "contents": request.chat_messages.iter().filter_map(message).collect::<Vec<_>>() });
    let object = body.as_object_mut().expect("请求体是对象");
    if let Some(system) = &request.system_prompt {
        object.insert("systemInstruction".to_owned(), json!({ "parts": [{ "text": system }] }));
    }
    if !request.tool_specs.is_empty() {
        let declarations: Vec<Value> = request
            .tool_specs
            .iter()
            .map(|spec| {
                json!({ "name": spec.tool_name, "description": spec.tool_description, "parameters": gemini_schema(&spec.tool_parameters) })
            })
            .collect();
        object.insert("tools".to_owned(), json!([{ "functionDeclarations": declarations }]));
    }
    let mut generation = serde_json::Map::new();
    if let Some(temperature) = request.sampling_temperature {
        generation.insert("temperature".to_owned(), json!(temperature));
    }
    if let Some(max_tokens) = request.max_output_tokens {
        generation.insert("maxOutputTokens".to_owned(), json!(max_tokens));
    }
    if !generation.is_empty() {
        object.insert("generationConfig".to_owned(), Value::Object(generation));
    }
    body
}

/// `Gemini` 的参数声明只接受它自己的 Schema 子集：去掉 `additionalProperties` 等字段，
/// 把 `type` 的大写枚举值（如 `OBJECT`）统一成小写。
fn gemini_schema(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (key, item) in map {
                if key == "additionalProperties" {
                    continue;
                }
                if key == "type"
                    && let Some(text) = item.as_str()
                {
                    out.insert(key.clone(), json!(text.to_ascii_lowercase()));
                    continue;
                }
                out.insert(key.clone(), gemini_schema(item));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(gemini_schema).collect()),
        other => other.clone(),
    }
}

/// 一条消息。系统消息由 `systemInstruction` 承载，这里返回 `None`。
fn message(message: &ChatMessage) -> Option<Value> {
    match message.message_role {
        ChatRole::System => None,
        ChatRole::User => Some(json!({ "role": "user", "parts": [{ "text": message.message_content }] })),
        ChatRole::Tool => {
            let tool_name = message.tool_name.clone().unwrap_or_default();
            Some(json!({
                "role": "user",
                "parts": [{
                    "functionResponse": { "name": tool_name, "response": tool_response(&message.message_content) },
                }],
            }))
        }
        ChatRole::Assistant => {
            let mut parts = Vec::new();
            if !message.message_content.is_empty() {
                parts.push(json!({ "text": message.message_content }));
            }
            for call in &message.tool_calls {
                let args: Value = serde_json::from_str(&call.tool_arguments).unwrap_or_else(|_| json!({}));
                parts.push(json!({ "functionCall": { "name": call.tool_name, "args": args } }));
            }
            if parts.is_empty() {
                parts.push(json!({ "text": "" }));
            }
            Some(json!({ "role": "model", "parts": parts }))
        }
    }
}

/// 工具结果必须是对象：能解析成 JSON 对象就原样传，否则包在 `result` 字段里。
fn tool_response(content: &str) -> Value {
    if let Ok(value @ Value::Object(_)) = serde_json::from_str::<Value>(content) {
        return value;
    }
    json!({ "result": content })
}

/// 处理流里的一项数据。
/// # Errors
/// 这一项是供应商在流中报告的错误。
pub fn on_event(state: &mut Stream, value: &Value, sink: &mut dyn FnMut(StreamEvent)) -> Result<()> {
    if let Some(error) = value.get("error") {
        return Err(Error::Stream(truncate(&error.to_string(), 500)));
    }
    if let Some(usage) = value.get("usageMetadata") {
        state.usage = Some(usage_from(usage));
    }
    let Some(parts) = value
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|candidates| candidates.first())
        .and_then(|candidate| candidate.get("content"))
        .and_then(|content| content.get("parts"))
        .and_then(Value::as_array)
    else {
        return Ok(());
    };
    for part in parts {
        if let Some(call) = part.get("functionCall") {
            let Some(tool_name) = call.get("name").and_then(Value::as_str) else {
                continue;
            };
            state.calls.push(ToolCall {
                tool_call_id: call.get("id").and_then(Value::as_str).unwrap_or("").to_owned(),
                tool_name: tool_name.to_owned(),
                tool_arguments: call.get("args").cloned().unwrap_or_else(|| json!({})).to_string(),
            });
            continue;
        }
        let Some(text) = part.get("text").and_then(Value::as_str).filter(|text| !text.is_empty()) else {
            continue;
        };
        if part.get("thought").and_then(Value::as_bool).unwrap_or(false) {
            sink(StreamEvent::Reasoning(text.to_owned()));
        } else {
            sink(StreamEvent::Text(text.to_owned()));
        }
    }
    Ok(())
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
/// 响应缺少 `candidates[0].content.parts`，或它是供应商报告的错误。
pub fn parse_response(value: &Value) -> Result<ChatResult> {
    if let Some(error) = value.get("error") {
        return Err(Error::Stream(truncate(&error.to_string(), 500)));
    }
    let parts = value
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|candidates| candidates.first())
        .and_then(|candidate| candidate.get("content"))
        .and_then(|content| content.get("parts"))
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Parse("响应缺少 candidates[0].content.parts".to_owned()))?;
    let mut state = Stream::new();
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut sink = |event: StreamEvent| match event {
        StreamEvent::Text(text) => content.push_str(&text),
        StreamEvent::Reasoning(text) => reasoning.push_str(&text),
        _ => {}
    };
    for part in parts {
        if let Some(call) = part.get("functionCall") {
            let Some(tool_name) = call.get("name").and_then(Value::as_str) else {
                continue;
            };
            state.calls.push(ToolCall {
                tool_call_id: call.get("id").and_then(Value::as_str).unwrap_or("").to_owned(),
                tool_name: tool_name.to_owned(),
                tool_arguments: call.get("args").cloned().unwrap_or_else(|| json!({})).to_string(),
            });
            continue;
        }
        let Some(text) = part.get("text").and_then(Value::as_str).filter(|text| !text.is_empty()) else {
            continue;
        };
        if part.get("thought").and_then(Value::as_bool).unwrap_or(false) {
            sink(StreamEvent::Reasoning(text.to_owned()));
        } else {
            sink(StreamEvent::Text(text.to_owned()));
        }
    }
    Ok(ChatResult {
        reply_message: ChatMessage {
            message_role: ChatRole::Assistant,
            message_content: content,
            reasoning_content: (!reasoning.is_empty()).then_some(reasoning),
            tool_calls: state.calls,
            tool_call_id: None,
            tool_name: None,
        },
        token_usage: value.get("usageMetadata").map(usage_from),
    })
}

/// 解析模型列表：`{"models": [{"name": "models/gemini-2.5-pro"}]}`，返回去掉 `models/` 前缀的名字。
pub fn parse_models(value: &Value) -> Vec<String> {
    value
        .get("models")
        .and_then(Value::as_array)
        .map(|models| {
            models
                .iter()
                .filter_map(|model| model.get("name").and_then(Value::as_str))
                .map(|model_name| model_name.strip_prefix("models/").unwrap_or(model_name).to_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn usage_from(value: &Value) -> Usage {
    let number = |key: &str| value.get(key).and_then(Value::as_i64).unwrap_or(0);
    Usage {
        input_tokens: number("promptTokenCount"),
        output_tokens: number("candidatesTokenCount"),
        cache_read_tokens: number("cachedContentTokenCount"),
        cache_write_tokens: 0,
        reasoning_tokens: number("thoughtsTokenCount"),
    }
}
