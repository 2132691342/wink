//! 与供应商无关的对话报文：消息、工具定义、请求、流式事件。
//! [`wink-ai`](https://docs.rs/wink-ai) 的各协议适配器把供应商的报文换成本模块的类型；
//! [`wink-agent`](https://docs.rs/wink-agent) 的工具循环只认这里的类型。

use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use crate::Result;

/// 消息的作者。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    /// 系统提示。
    System,
    /// 用户。
    User,
    /// 模型。
    Assistant,
    /// 工具调用的结果。
    Tool,
}

/// 模型请求的一次工具调用。`arguments` 是 JSON 文本，尚未校验。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCall {
    /// 供应商给出的调用标识，结果消息用它对应。
    pub tool_call_id: String,
    /// 工具名。
    pub tool_name: String,
    /// 参数，JSON 文本。
    pub tool_arguments: String,
}

/// 一次请求的 token 用量；供应商没有报告的项为 0。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// 输入 token。
    pub input_tokens: i64,
    /// 输出 token。
    pub output_tokens: i64,
    /// 从缓存读取的输入 token。
    pub cache_read_tokens: i64,
    /// 写入缓存的输入 token。
    pub cache_write_tokens: i64,
    /// 输出中属于推理的 token。
    pub reasoning_tokens: i64,
}

impl Usage {
    /// 各项之和。
    pub fn total(&self) -> i64 {
        self.input_tokens + self.output_tokens + self.cache_read_tokens + self.cache_write_tokens
    }

    /// 把 `other` 的各项累加进来。
    pub fn add(&mut self, other: &Usage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_write_tokens += other.cache_write_tokens;
        self.reasoning_tokens += other.reasoning_tokens;
    }
}

/// 一条对话消息。工具结果用 [`ChatRole::Tool`] 加 `tool_call_id` 表示。
/// 序列化时沿用会话历史里的标准字段名（`role`、`content`、`reasoning`、`name`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    /// 作者。
    #[serde(rename = "role")]
    pub message_role: ChatRole,
    /// 正文。
    #[serde(rename = "content")]
    pub message_content: String,
    /// 模型的思考内容（供应商提供时）。
    #[serde(default, rename = "reasoning", skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
    /// 模型请求的工具调用。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    /// 这条工具结果对应的调用标识。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// 工具名（工具结果消息）。
    #[serde(default, rename = "name", skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
}

impl ChatMessage {
    /// 一条用户消息。
    pub fn user(content: impl Into<String>) -> ChatMessage {
        ChatMessage::simple(ChatRole::User, content)
    }

    /// 一条系统消息。
    pub fn system(content: impl Into<String>) -> ChatMessage {
        ChatMessage::simple(ChatRole::System, content)
    }

    /// 一条没有工具调用、没有思考内容的助手消息。
    pub fn assistant(content: impl Into<String>) -> ChatMessage {
        ChatMessage::simple(ChatRole::Assistant, content)
    }

    /// 一条工具结果。
    pub fn tool(call_id: impl Into<String>, tool_name: impl Into<String>, content: impl Into<String>) -> ChatMessage {
        ChatMessage {
            message_role: ChatRole::Tool,
            message_content: content.into(),
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: Some(call_id.into()),
            tool_name: Some(tool_name.into()),
        }
    }

    fn simple(message_role: ChatRole, message_content: impl Into<String>) -> ChatMessage {
        ChatMessage {
            message_role,
            message_content: message_content.into(),
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: None,
            tool_name: None,
        }
    }
}

/// 一个工具的说明：`tool_parameters` 是 JSON Schema（对象）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSpec {
    /// 工具名，在一次请求里唯一。
    pub tool_name: String,
    /// 何时用、做什么；也是模型判断是否调用的依据。
    pub tool_description: String,
    /// 参数的 JSON Schema。
    pub tool_parameters: serde_json::Value,
}

impl ToolSpec {
    /// 以 `properties` 和 `required` 构造一个对象类型的工具说明。
    pub fn object(
        tool_name: impl Into<String>,
        tool_description: impl Into<String>,
        required: &[&str],
        properties: serde_json::Value,
    ) -> ToolSpec {
        let tool_parameters = serde_json::json!({
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        });
        ToolSpec {
            tool_name: tool_name.into(),
            tool_description: tool_description.into(),
            tool_parameters,
        }
    }
}

/// 推理强度；只有支持它的模型会采用。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningEffort {
    /// 最少推理。
    Low,
    /// 适中。
    Medium,
    /// 最多推理。
    High,
}

impl ReasoningEffort {
    /// 界面与配置中使用的名字。
    pub fn label(self) -> &'static str {
        match self {
            ReasoningEffort::Low => "low",
            ReasoningEffort::Medium => "medium",
            ReasoningEffort::High => "high",
        }
    }

    /// 按名字取值。
    pub fn from_label(text: &str) -> Option<ReasoningEffort> {
        match text {
            "low" => Some(ReasoningEffort::Low),
            "medium" => Some(ReasoningEffort::Medium),
            "high" => Some(ReasoningEffort::High),
            _ => None,
        }
    }
}

/// 一次模型请求。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatRequest {
    /// 模型名（供应商内的标识）。
    pub model_name: String,
    /// 对话消息，不含系统消息。
    pub chat_messages: Vec<ChatMessage>,
    /// 系统提示；各协议按自己的方式放置。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_prompt: Option<String>,
    /// 可调用的工具；空则不请求工具。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_specs: Vec<ToolSpec>,
    /// 采样温度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampling_temperature: Option<f32>,
    /// 输出的 token 上限。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u32>,
    /// 推理强度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<ReasoningEffort>,
}

impl ChatRequest {
    /// 以模型名和消息构造请求，不带工具和可选参数。
    pub fn new(model_name: impl Into<String>, chat_messages: Vec<ChatMessage>) -> ChatRequest {
        ChatRequest {
            model_name: model_name.into(),
            chat_messages,
            system_prompt: None,
            tool_specs: Vec::new(),
            sampling_temperature: None,
            max_output_tokens: None,
            reasoning_effort: None,
        }
    }

    /// 设置系统提示。
    pub fn system_prompt(mut self, system_prompt: impl Into<String>) -> ChatRequest {
        self.system_prompt = Some(system_prompt.into());
        self
    }

    /// 设置可调用的工具。
    pub fn tool_specs(mut self, tool_specs: Vec<ToolSpec>) -> ChatRequest {
        self.tool_specs = tool_specs;
        self
    }
}

/// 流式响应中的一项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// 一段正文增量。
    Text(String),
    /// 一段思考内容增量。
    Reasoning(String),
    /// 一个完整的工具调用（参数已拼齐）。
    ToolCall(ToolCall),
    /// 用量统计（通常在末尾）。
    Usage(Usage),
}

/// 一次请求的完整结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatResult {
    /// 模型回复的消息，可能带工具调用。
    pub reply_message: ChatMessage,
    /// 供应商报告的用量。
    pub token_usage: Option<Usage>,
}

/// 一个可对话的模型。实现方负责网络、鉴权和协议细节。
pub trait ChatModel: Send + Sync {
    /// 发起一次请求。流式增量通过 `sink` 送出；`cancel` 置位后尽快返回 [`Error::Cancelled`]。
    /// # Errors
    /// 网络失败、供应商返回错误、响应无法解析，或请求被取消。
    fn stream(
        &self,
        request: &ChatRequest,
        cancel: &AtomicBool,
        sink: &mut dyn FnMut(StreamEvent),
    ) -> Result<ChatResult>;

    /// 供应商账号下可用的模型名。
    /// # Errors
    /// 网络失败、鉴权失败或响应无法解析。
    fn list_models(&self) -> Result<Vec<String>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_adds_every_field() {
        let mut total = Usage {
            input_tokens: 10,
            output_tokens: 5,
            ..Usage::default()
        };
        total.add(&Usage {
            input_tokens: 1,
            cache_read_tokens: 100,
            reasoning_tokens: 7,
            ..Usage::default()
        });
        assert_eq!(
            total,
            Usage {
                input_tokens: 11,
                output_tokens: 5,
                cache_read_tokens: 100,
                reasoning_tokens: 7,
                ..Usage::default()
            }
        );
        assert_eq!(total.total(), 116);
    }

    #[test]
    fn tool_spec_builds_a_strict_object_schema() {
        let spec = ToolSpec::object(
            "chapter_get",
            "读取章节",
            &["id"],
            serde_json::json!({ "id": { "type": "integer" } }),
        );
        assert_eq!(spec.tool_parameters["type"], "object");
        assert_eq!(spec.tool_parameters["required"][0], "id");
        assert_eq!(spec.tool_parameters["additionalProperties"], false);
    }

    #[test]
    fn messages_serialize_without_empty_optional_fields() {
        let json = serde_json::to_string(&ChatMessage::user("你好")).unwrap();
        assert_eq!(json, r#"{"role":"user","content":"你好"}"#);
        let back: ChatMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ChatMessage::user("你好"));
    }

    #[test]
    fn reasoning_effort_labels_round_trip() {
        for effort in [ReasoningEffort::Low, ReasoningEffort::Medium, ReasoningEffort::High] {
            assert_eq!(ReasoningEffort::from_label(effort.label()), Some(effort));
        }
        assert_eq!(ReasoningEffort::from_label("extreme"), None);
    }
}
