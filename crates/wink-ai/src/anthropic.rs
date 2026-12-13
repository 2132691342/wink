//! `Anthropic` Messages 协议（`/v1/messages`）。
//!
//! 与 `OpenAI` 的差别：系统提示是顶层字段；工具调用参数是 JSON 对象而不是字符串；工具结果作为用户消息里的 `tool_result` 内容块；思考内容以 `thinking` 内容块返回。

use serde_json::{Value, json};
use wink_core::chat::{ChatMessage, ChatRequest, ChatResult, ChatRole, StreamEvent, ToolCall, Usage};

use crate::sse::truncate;
use crate::{Error, Result, join_url};

/// 一次流式响应的累积状态。
#[derive(Debug, Default)]
pub struct Stream {
    /// 当前内容块的类型（`text` / `thinking` / `tool_use`）。
    block: String,
    /// 当前工具调用的标识。
    call_id: String,
    /// 当前工具调用的名字。
    call_name: String,
    /// 当前工具调用的参数（流里是 JSON 片段，拼起来后解析）。
    call_json: String,
    calls: Vec<ToolCall>,
    usage: Option<Usage>,
}

impl Stream {
    /// 新建一个空的累积状态。
    pub fn new() -> Stream {
        Stream::default()
    }

    /// 把当前拼完的工具调用收进列表。
    fn close_tool_call(&mut self) {
        if self.block != "tool_use" || self.call_name.is_empty() {
            return;
        }
        let arguments = if self.call_json.trim().is_empty() {
            "{}".to_owned()
        } else {
            self.call_json.trim().to_owned()
        };
        self.calls.push(ToolCall {
            tool_call_id: self.call_id.clone(),
            tool_name: self.call_name.clone(),
            tool_arguments: arguments,
        });
        self.call_json.clear();
        self.call_name.clear();
        self.call_id.clear();
    }
}

/// 对话端点。
pub fn chat_url(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if crate::has_endpoint(base) {
        return base.to_owned();
    }
    // 官方地址不带 `/v1`；第三方的 Anthropic 兼容服务通常带。
    if base.ends_with("/v1") {
        join_url(base, "/messages")
    } else {
        join_url(base, "/v1/messages")
    }
}

/// 模型列表端点。
pub fn models_url(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    let root = if base.ends_with("/v1") || crate::has_endpoint(base) {
        let cut = base.rfind('/').unwrap_or(base.len());
        &base[..cut]
    } else {
        base
    };
    join_url(root, "/v1/models")
}

/// 请求头。
pub fn headers(
    builder: ureq::RequestBuilder<ureq::typestate::WithBody>,
    api_key: &str,
) -> ureq::RequestBuilder<ureq::typestate::WithBody> {
    builder
        .header("x-api-key", api_key.trim())
        .header("anthropic-version", "2023-06-01")
}

/// 请求体。
///
/// 请求体一定是 JSON 对象，所以下面的 `expect` 不会触发。
/// # Panics
/// 不会 panic。
pub fn body(request: &ChatRequest, stream: bool) -> Value {
    let mut body = json!({
        "model": request.model_name,
        "max_tokens": request.max_output_tokens.unwrap_or(4096),
        "messages": request.chat_messages.iter().filter_map(message).collect::<Vec<_>>(),
        "stream": stream,
    });
    let object = body.as_object_mut().expect("请求体是对象");
    if let Some(system) = &request.system_prompt {
        object.insert("system".to_owned(), json!(system));
    }
    if !request.tool_specs.is_empty() {
        let tools: Vec<Value> = request
            .tool_specs
            .iter()
            .map(|spec| {
                json!({ "name": spec.tool_name, "description": spec.tool_description, "input_schema": spec.tool_parameters })
            })
            .collect();
        object.insert("tools".to_owned(), Value::Array(tools));
    }
    if let Some(temperature) = request.sampling_temperature {
        object.insert("temperature".to_owned(), json!(temperature));
    }
    body
}

/// 一条消息；系统消息由顶层 `system` 字段承载，这里返回 `None`。
fn message(message: &ChatMessage) -> Option<Value> {
    match message.message_role {
        ChatRole::System => None,
        ChatRole::User => Some(json!({ "role": "user", "content": text_block(&message.message_content) })),
        ChatRole::Tool => Some(json!({
            "role": "user",
            "content": [{
                "type": "tool_result",
                "tool_use_id": message.tool_call_id.clone().unwrap_or_default(),
                "content": message.message_content,
            }],
        })),
        ChatRole::Assistant => {
            let mut content = Vec::new();
            if !message.message_content.is_empty() {
                content.push(text_block(&message.message_content));
            }
            for call in &message.tool_calls {
                let input: Value = serde_json::from_str(&call.tool_arguments).unwrap_or_else(|_| json!({}));
                content.push(
                    json!({ "type": "tool_use", "id": call.tool_call_id, "name": call.tool_name, "input": input }),
                );
            }
            if content.is_empty() {
                content.push(text_block(""));
            }
            Some(json!({ "role": "assistant", "content": content }))
        }
    }
}

fn text_block(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

/// 处理流里的一项数据（`sse_event_name` 是 SSE 的 `event:` 名，`data` 是 `data:` 的内容）。
/// # Errors
/// 这一项是供应商在流中报告的错误。
pub fn on_event(
    state: &mut Stream,
    sse_event_name: &str,
    data: &Value,
    sink: &mut dyn FnMut(StreamEvent),
) -> Result<()> {
    match sse_event_name {
        "error" => return Err(Error::Stream(truncate(&data.to_string(), 500))),
        "message_start" => {
            if let Some(usage) = data.get("message").and_then(|message| message.get("usage")) {
                state.usage = Some(merge_usage(state.usage, usage));
            }
        }
        "content_block_start" => {
            state.close_tool_call();
            let block = data.get("content_block");
            state.block = block
                .and_then(|block| block.get("type"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            if state.block == "tool_use" {
                state.call_id = block
                    .and_then(|block| block.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                state.call_name = block
                    .and_then(|block| block.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                state.call_json.clear();
            }
        }
        "content_block_delta" => {
            let Some(delta) = data.get("delta") else { return Ok(()) };
            let text = match delta.get("type").and_then(Value::as_str) {
                Some("text_delta") => delta.get("text"),
                Some("thinking_delta") => delta.get("thinking"),
                Some("input_json_delta") => delta.get("partial_json"),
                _ => None,
            };
            let Some(text) = text.and_then(Value::as_str).filter(|text| !text.is_empty()) else {
                return Ok(());
            };
            match delta.get("type").and_then(Value::as_str) {
                Some("text_delta") => sink(StreamEvent::Text(text.to_owned())),
                Some("thinking_delta") => sink(StreamEvent::Reasoning(text.to_owned())),
                Some("input_json_delta") => state.call_json.push_str(text),
                _ => {}
            }
        }
        "content_block_stop" => state.close_tool_call(),
        "message_delta" => {
            if let Some(usage) = data.get("usage") {
                state.usage = Some(merge_usage(state.usage, usage));
            }
        }
        "message_stop" => {}
        _ => {}
    }
    Ok(())
}

/// 流结束：送出收好的工具调用和用量。
pub fn finish(state: &mut Stream, sink: &mut dyn FnMut(StreamEvent)) {
    state.close_tool_call();
    for call in state.calls.drain(..) {
        sink(StreamEvent::ToolCall(call));
    }
    if let Some(usage) = state.usage.take() {
        sink(StreamEvent::Usage(usage));
    }
}

/// 解析一次非流式的完整响应。
/// # Errors
/// 响应缺少 `content`，或它是供应商报告的错误。
pub fn parse_response(value: &Value) -> Result<ChatResult> {
    if value.get("type").and_then(Value::as_str) == Some("error") || value.get("error").is_some() {
        return Err(Error::Stream(truncate(&value.to_string(), 500)));
    }
    let blocks = value
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Parse("响应缺少 content".to_owned()))?;
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut tool_calls = Vec::new();
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => content.push_str(block.get("text").and_then(Value::as_str).unwrap_or("")),
            Some("thinking") => reasoning.push_str(block.get("thinking").and_then(Value::as_str).unwrap_or("")),
            Some("tool_use") => {
                let tool_name = block.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
                if tool_name.is_empty() {
                    continue;
                }
                let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                tool_calls.push(ToolCall {
                    tool_call_id: block.get("id").and_then(Value::as_str).unwrap_or("").to_owned(),
                    tool_name,
                    tool_arguments: input.to_string(),
                });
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
        token_usage: value.get("usage").map(|usage| merge_usage(None, usage)),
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

/// `message_start` 和 `message_delta` 各报一部分用量，合并成一笔。
fn merge_usage(current: Option<Usage>, value: &Value) -> Usage {
    let number = |key: &str| value.get(key).and_then(Value::as_i64).unwrap_or(0);
    let fresh = Usage {
        input_tokens: number("input_tokens"),
        output_tokens: number("output_tokens"),
        cache_read_tokens: number("cache_read_input_tokens"),
        cache_write_tokens: number("cache_creation_input_tokens"),
        reasoning_tokens: 0,
    };
    let mut total = current.unwrap_or_default();
    // `message_delta` 的 `output_tokens` 是累计值，`message_start` 的 `input_tokens` 才是完整的。
    if fresh.input_tokens > 0 {
        total.input_tokens = fresh.input_tokens;
    }
    if fresh.cache_read_tokens > 0 {
        total.cache_read_tokens = fresh.cache_read_tokens;
    }
    if fresh.cache_write_tokens > 0 {
        total.cache_write_tokens = fresh.cache_write_tokens;
    }
    total.output_tokens = total.output_tokens.max(fresh.output_tokens);
    total
}
