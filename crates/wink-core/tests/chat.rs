//! 与供应商无关的对话报文。
//!
//! 这一层是 `wink-ai` 与 `wink-agent` 之间的契约：形状变了，两侧都要跟着改，
//! 所以把形状钉在测试里。

use wink_core::chat::{ChatMessage, ChatRole, ReasoningEffort, ToolSpec, Usage};

/// 用量按字段累加；推理 token 计入累加但不计入总量（它是输出的子集）。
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

/// 工具定义是严格的 object schema：多余的参数一律被模型拒绝。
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

/// 消息序列化时不带空的可选字段，读回来还是原来那条。
#[test]
fn messages_serialize_without_empty_optional_fields() {
    let json = serde_json::to_string(&ChatMessage::user("你好")).unwrap();
    assert_eq!(json, r#"{"role":"user","content":"你好"}"#);
    assert_eq!(
        serde_json::from_str::<ChatMessage>(&json).unwrap(),
        ChatMessage::user("你好")
    );
}

/// 推理档位的中文标签可以反查。
#[test]
fn reasoning_effort_labels_round_trip() {
    for effort in [ReasoningEffort::Low, ReasoningEffort::Medium, ReasoningEffort::High] {
        assert_eq!(ReasoningEffort::from_label(effort.label()), Some(effort));
    }
    assert_eq!(ReasoningEffort::from_label("extreme"), None);
}

/// 角色是报文里的固定取值。
#[test]
fn chat_roles_are_the_four_kinds() {
    assert_eq!(ChatMessage::user("你好").message_role, ChatRole::User);
    assert_eq!(ChatMessage::system("你好").message_role, ChatRole::System);
    assert_eq!(ChatMessage::assistant("你好").message_role, ChatRole::Assistant);
    assert_eq!(
        ChatMessage::tool("c1", "chapter_get", "内容").message_role,
        ChatRole::Tool
    );
}
