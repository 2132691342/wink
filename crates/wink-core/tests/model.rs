//! 领域模型的取值约定：枚举的显示名与存储值、标签列表的互转。
//!
//! 这些是全局约定，各处都依赖：一处写错，界面显示与数据库落库会同时偏掉。

use wink_core::ai::{
    AgentRole, Feature, MemoryKind, MessageKind, Permission, PermissionScope, Protocol, ReferenceKind, SessionMode,
    Slot,
};
use wink_core::model::{
    ChangeSource, ChapterKind, ChapterStatus, EntityKind, ForeshadowStatus, WorkOrigin, WorkStatus,
};
use wink_core::{join_list, split_list};

/// 显示名反查：每个枚举的 `label()` 都能被 `from_label()` 找回来。
///
/// 中文标签是界面上的唯一标识，改了它就等于改了整个界面。
#[test]
fn enum_labels_round_trip() {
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

    // 认不出来的名字一律为 None，不猜。
    assert_eq!(WorkStatus::from_label("连载中"), None);
    assert_eq!(Slot::from_key("nope"), None);
    assert_eq!(PermissionScope::from_label("nope"), None);
}

/// 存储值用 `snake_case`，和界面上显示的中文名是两套东西。
#[test]
fn enums_serialize_as_snake_case() {
    assert_eq!(serde_json::to_string(&WorkStatus::Completed).unwrap(), "\"completed\"");
    assert_eq!(serde_json::to_string(&EntityKind::Item).unwrap(), "\"item\"");
    let status: ForeshadowStatus = serde_json::from_str("\"paid\"").unwrap();
    assert_eq!(status, ForeshadowStatus::Paid);
}

/// 附件的种类由扩展名决定，认不出来的扩展名不硬塞成文本。
#[test]
fn reference_kind_follows_the_extension() {
    assert_eq!(ReferenceKind::from_extension("rules.MD"), Some(ReferenceKind::Markdown));
    assert_eq!(ReferenceKind::from_extension("data.json"), Some(ReferenceKind::Json));
    assert_eq!(ReferenceKind::from_extension("README"), None);
    assert_eq!(ReferenceKind::from_extension("a.exe"), None);
}

/// 标签在数据库里是 JSON 数组，在界面上是一串逗号分隔的文本。
#[test]
fn lists_round_trip_without_empty_items() {
    let items = split_list(" 玄幻 , , 热血,群像 ");
    assert_eq!(items, ["玄幻", "热血", "群像"]);
    assert_eq!(join_list(&items), "玄幻, 热血, 群像");
    assert!(split_list(" , ").is_empty());
}
