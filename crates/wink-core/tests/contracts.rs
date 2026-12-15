//! 跨 crate 的取值契约：对话报文、枚举标签与存储值、列表与附件的文本形态。这是
//! `wink-ai`、`wink-agent`、`wink-store` 与界面之间的公共约定，一处写错会同时影响报文、落库与显示。

use wink_core::ai::{
    AgentRole, Feature, MemoryKind, MessageKind, Permission, PermissionScope, Protocol, ReferenceKind, SessionMode,
    Slot,
};
use wink_core::chat::{ChatMessage, ChatRole, ReasoningEffort, ToolSpec, Usage};
use wink_core::model::{
    ChangeSource, ChapterKind, ChapterStatus, EntityKind, ForeshadowStatus, WorkOrigin, WorkStatus,
};
use wink_core::{join_list, split_list};

/// 对话报文：用量累加、工具 schema 严格、空字段不进报文、四种角色固定。
#[test]
fn the_chat_wire_format_is_stable() {
    // 推理 token 计入累加但不计入总量（它是输出的子集）。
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

    // 多余的参数一律被模型拒绝。
    let spec = ToolSpec::object(
        "chapter_get",
        "读取章节",
        &["id"],
        serde_json::json!({ "id": { "type": "integer" } }),
    );
    assert_eq!(spec.tool_parameters["type"], "object");
    assert_eq!(spec.tool_parameters["required"][0], "id");
    assert_eq!(spec.tool_parameters["additionalProperties"], false);

    // 空的可选字段不写进报文，读回来还是原来那条。
    let json = serde_json::to_string(&ChatMessage::user("你好")).unwrap();
    assert_eq!(json, r#"{"role":"user","content":"你好"}"#);
    assert_eq!(
        serde_json::from_str::<ChatMessage>(&json).unwrap(),
        ChatMessage::user("你好")
    );

    assert_eq!(ChatMessage::user("你好").message_role, ChatRole::User);
    assert_eq!(ChatMessage::system("你好").message_role, ChatRole::System);
    assert_eq!(ChatMessage::assistant("你好").message_role, ChatRole::Assistant);
    assert_eq!(
        ChatMessage::tool("c1", "chapter_get", "内容").message_role,
        ChatRole::Tool
    );
}

/// 枚举的显示名与存储值：中文标签能反查回自己，落库用 `snake_case`，认不出的名字不猜。
#[test]
fn labels_and_keys_round_trip_and_reject_unknown_values() {
    for protocol in Protocol::ALL {
        assert_eq!(Protocol::from_label(protocol.label()), Some(protocol));
    }
    for slot in Slot::ALL {
        assert_eq!(Slot::from_key(slot.key()), Some(slot));
        assert!(!slot.hint().is_empty(), "{} 的用途说明是空的", slot.key());
    }
    for role in AgentRole::ALL {
        assert_eq!(AgentRole::from_label(role.label()), Some(role));
    }
    for kind in MemoryKind::ALL {
        assert_eq!(MemoryKind::from_label(kind.label()), Some(kind));
    }
    for feature in Feature::ALL {
        assert_eq!(Feature::from_label(feature.label()), Some(feature));
    }
    for mode in SessionMode::ALL {
        assert_eq!(SessionMode::from_label(mode.label()), Some(mode));
    }
    for status in WorkStatus::ALL {
        assert_eq!(WorkStatus::from_label(status.label()), Some(status));
    }
    for origin in WorkOrigin::ALL {
        assert_eq!(WorkOrigin::from_label(origin.label()), Some(origin));
    }
    for kind in EntityKind::ALL {
        assert_eq!(EntityKind::from_key(kind.key()), Some(kind));
    }
    for status in ForeshadowStatus::ALL {
        assert_eq!(ForeshadowStatus::from_label(status.label()), Some(status));
    }
    for kind in [ChapterKind::Volume, ChapterKind::Chapter, ChapterKind::Extra] {
        assert_eq!(ChapterKind::from_label(kind.label()), Some(kind));
    }
    for status in [ChapterStatus::Outline, ChapterStatus::Draft, ChapterStatus::Done] {
        assert_eq!(ChapterStatus::from_label(status.label()), Some(status));
    }
    for source in [
        ChangeSource::Manual,
        ChangeSource::Ai,
        ChangeSource::Humanize,
        ChangeSource::Workflow,
        ChangeSource::Rollback,
        ChangeSource::Import,
    ] {
        assert_eq!(ChangeSource::from_label(source.label()), Some(source));
    }
    for kind in [
        MessageKind::Text,
        MessageKind::ToolCall,
        MessageKind::ToolResult,
        MessageKind::Prompt,
        MessageKind::Error,
    ] {
        assert_eq!(MessageKind::from_key(kind.key()), Some(kind));
    }
    for permission in [Permission::Allow, Permission::Ask, Permission::Deny] {
        assert_eq!(Permission::from_label(permission.label()), Some(permission));
    }
    for scope in [
        PermissionScope::Global,
        PermissionScope::Work,
        PermissionScope::Session,
        PermissionScope::Once,
    ] {
        assert_eq!(PermissionScope::from_label(scope.label()), Some(scope));
    }
    for effort in [ReasoningEffort::Low, ReasoningEffort::Medium, ReasoningEffort::High] {
        assert_eq!(ReasoningEffort::from_label(effort.label()), Some(effort));
    }

    // 认不出来的名字一律为 None，不猜。
    assert_eq!(WorkStatus::from_label("连载中"), None);
    assert_eq!(Slot::from_key("nope"), None);
    assert_eq!(PermissionScope::from_label("nope"), None);
    assert_eq!(ReasoningEffort::from_label("extreme"), None);

    // 落库用 snake_case，与界面上的中文名是两套东西。
    assert_eq!(serde_json::to_string(&WorkStatus::Completed).unwrap(), "\"completed\"");
    assert_eq!(serde_json::to_string(&EntityKind::Item).unwrap(), "\"item\"");
    let status: ForeshadowStatus = serde_json::from_str("\"paid\"").unwrap();
    assert_eq!(status, ForeshadowStatus::Paid);
}

/// 附件的种类由扩展名决定；标签在库里是数组、在界面是一串逗号分隔的文本。
#[test]
fn attachments_and_tag_lists_follow_their_text_form() {
    assert_eq!(ReferenceKind::from_extension("rules.MD"), Some(ReferenceKind::Markdown));
    assert_eq!(ReferenceKind::from_extension("data.json"), Some(ReferenceKind::Json));
    assert_eq!(ReferenceKind::from_extension("README"), None);
    assert_eq!(ReferenceKind::from_extension("a.exe"), None);

    let items = split_list(" 玄幻 , , 热血,群像 ");
    assert_eq!(items, ["玄幻", "热血", "群像"]);
    assert_eq!(join_list(&items), "玄幻, 热血, 群像");
    assert!(split_list(" , ").is_empty());
}
