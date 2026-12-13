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

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ChatRequest {
        ChatRequest::new("gemini-2.5-pro", vec![ChatMessage::user("写一段")])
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
    fn endpoints_put_the_model_in_the_path() {
        assert_eq!(
            chat_url("https://generativelanguage.googleapis.com/v1beta", "gemini-2.5-pro"),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro/streamGenerateContent?alt=sse"
        );
        assert_eq!(
            chat_url("https://x.cn/v1beta/models/", "m"),
            "https://x.cn/v1beta/models/m/streamGenerateContent?alt=sse"
        );
        assert_eq!(
            sync_url("https://x.cn/v1beta", "m"),
            "https://x.cn/v1beta/models/m/generateContent"
        );
        assert_eq!(models_url("https://x.cn/v1beta"), "https://x.cn/v1beta/models");
        assert_eq!(models_url("https://x.cn/v1beta/models"), "https://x.cn/v1beta/models");
    }

    #[test]
    fn the_body_uses_contents_and_system_instruction() {
        let mut request = request();
        request.sampling_temperature = Some(0.4);
        request.max_output_tokens = Some(512);
        let body = body(&request);
        assert_eq!(body["systemInstruction"]["parts"][0]["text"], "你是写手");
        assert_eq!(body["contents"][0]["role"], "user");
        assert_eq!(body["contents"][0]["parts"][0]["text"], "写一段");
        assert_eq!(body["tools"][0]["functionDeclarations"][0]["name"], "chapter_get");
        assert_eq!(
            body["generationConfig"]["temperature"].as_f64(),
            Some(f64::from(0.4f32))
        );
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 512);
        // Gemini 不认 additionalProperties。
        assert!(
            body["tools"][0]["functionDeclarations"][0]["parameters"]
                .get("additionalProperties")
                .is_none()
        );
    }

    #[test]
    fn schemas_are_narrowed_to_what_gemini_accepts() {
        let schema = gemini_schema(&json!({
            "type": "OBJECT",
            "additionalProperties": false,
            "properties": { "id": { "type": "INTEGER" }, "tags": { "type": "ARRAY", "items": { "type": "STRING" } } }
        }));
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["properties"]["id"]["type"], "integer");
        assert_eq!(schema["properties"]["tags"]["items"]["type"], "string");
        assert!(schema.get("additionalProperties").is_none());
    }

    #[test]
    fn tool_calls_and_tool_results_map_to_function_calls_and_responses() {
        let messages = vec![
            ChatMessage::user("续写"),
            ChatMessage {
                message_role: ChatRole::Assistant,
                message_content: "好的".to_owned(),
                reasoning_content: None,
                tool_calls: vec![ToolCall {
                    tool_call_id: String::new(),
                    tool_name: "chapter_get".to_owned(),
                    tool_arguments: "{\"id\":3}".to_owned(),
                }],
                tool_call_id: None,
                tool_name: None,
            },
            ChatMessage::tool("c1", "chapter_get", "{\"title\":\"第三章\"}"),
            ChatMessage::tool("c2", "outline_get", "纯文本结果"),
        ];
        let body = body(&ChatRequest::new("m", messages));
        let contents = body["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 4);
        assert_eq!(contents[1]["role"], "model");
        assert_eq!(contents[1]["parts"][0]["text"], "好的");
        assert_eq!(contents[1]["parts"][1]["functionCall"]["args"]["id"], 3);
        assert_eq!(contents[2]["parts"][0]["functionResponse"]["name"], "chapter_get");
        assert_eq!(
            contents[2]["parts"][0]["functionResponse"]["response"]["title"],
            "第三章"
        );
        assert_eq!(
            contents[3]["parts"][0]["functionResponse"]["response"]["result"],
            "纯文本结果"
        );
    }

    #[test]
    fn text_thoughts_and_function_calls_stream_in_order() {
        let (events, _) = stream_events(&[
            json!({ "candidates": [{ "content": { "parts": [{ "text": "先想", "thought": true }] } }] }),
            json!({ "candidates": [{ "content": { "parts": [{ "text": "你好" }, { "text": "，世界" }] } }] }),
            json!({
                "candidates": [{ "content": { "parts": [{ "functionCall": { "name": "chapter_get", "args": { "id": 3 } } }] } }],
                "usageMetadata": { "promptTokenCount": 9, "candidatesTokenCount": 4, "thoughtsTokenCount": 2, "cachedContentTokenCount": 1 }
            }),
        ]);
        assert_eq!(
            events,
            [
                StreamEvent::Reasoning("先想".to_owned()),
                StreamEvent::Text("你好".to_owned()),
                StreamEvent::Text("，世界".to_owned()),
                StreamEvent::ToolCall(ToolCall {
                    tool_call_id: String::new(),
                    tool_name: "chapter_get".to_owned(),
                    tool_arguments: "{\"id\":3}".to_owned()
                }),
                StreamEvent::Usage(Usage {
                    input_tokens: 9,
                    output_tokens: 4,
                    cache_read_tokens: 1,
                    cache_write_tokens: 0,
                    reasoning_tokens: 2
                }),
            ]
        );
    }

    #[test]
    fn an_error_inside_the_stream_stops_it() {
        let mut state = Stream::new();
        let result = on_event(&mut state, &json!({ "error": { "message": "quota" } }), &mut |_| {});
        assert!(matches!(result, Err(Error::Stream(reason)) if reason.contains("quota")));
    }

    #[test]
    fn a_full_response_is_parsed() {
        let value = json!({
            "candidates": [{ "content": { "parts": [
                { "text": "思考", "thought": true },
                { "text": "正文" },
                { "functionCall": { "name": "chapter_get", "args": { "id": 3 } } }
            ] } }],
            "usageMetadata": { "promptTokenCount": 1, "candidatesTokenCount": 2 }
        });
        let result = parse_response(&value).unwrap();
        assert_eq!(result.reply_message.message_content, "正文");
        assert_eq!(result.reply_message.reasoning_content.as_deref(), Some("思考"));
        assert_eq!(result.reply_message.tool_calls[0].tool_name, "chapter_get");
        assert_eq!(result.token_usage.unwrap().output_tokens, 2);
        assert!(parse_response(&json!({})).is_err());
    }

    #[test]
    fn the_model_list_drops_the_models_prefix() {
        let models = parse_models(&json!({ "models": [{ "name": "models/gemini-2.5-pro" }, { "name": "tuned/x" }] }));
        assert_eq!(models, ["gemini-2.5-pro", "tuned/x"]);
        assert!(parse_models(&json!({})).is_empty());
    }
}
