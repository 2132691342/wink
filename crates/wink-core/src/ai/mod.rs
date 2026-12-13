//! AI 系统的数据：供应商、模型、用途槽位、智能体、规则、技能、记忆、会话与用量。
//!
//! 与作品绑定的那部分存在作品库里，其余存在全局库；全部是 BYOK，密钥只保存在本机。
//! 分两个文件：[`base`] 放供应商、模型、槽位与智能体，[`skill`] 放技能、记忆、会话、消息与用量。

mod base;
mod skill;

pub use base::{Agent, AgentRole, AgentRule, Model, ModelCaps, Protocol, Provider, Scope, Slot, SlotBinding};
pub use skill::{
    Feature, Memory, MemoryKind, MemoryPriority, Message, MessageKind, Permission, PermissionScope, ReferenceKind,
    Session, SessionMode, Skill, SkillReference, SkillRevision, SkillRevisionKind, ToolPermission, UsageRecord,
};
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_and_keys_round_trip() {
        for protocol in Protocol::ALL {
            assert_eq!(Protocol::from_label(protocol.label()), Some(protocol));
        }
        for slot in Slot::ALL {
            assert_eq!(Slot::from_key(slot.key()), Some(slot));
            assert!(!slot.hint().is_empty());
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
        for kind in [
            MessageKind::Text,
            MessageKind::ToolCall,
            MessageKind::ToolResult,
            MessageKind::Prompt,
            MessageKind::Error,
        ] {
            assert_eq!(MessageKind::from_key(kind.key()), Some(kind));
        }
        assert_eq!(Slot::from_key("nope"), None);
    }

    #[test]
    fn more_specific_permission_scopes_win() {
        assert!(PermissionScope::Session.rank() > PermissionScope::Work.rank());
        assert!(PermissionScope::Work.rank() > PermissionScope::Global.rank());
        assert!(PermissionScope::Once.rank() > PermissionScope::Session.rank());
    }

    #[test]
    fn reference_kind_follows_the_extension() {
        assert_eq!(ReferenceKind::from_extension("rules.MD"), Some(ReferenceKind::Markdown));
        assert_eq!(ReferenceKind::from_extension("data.json"), Some(ReferenceKind::Json));
        assert_eq!(ReferenceKind::from_extension("README"), None);
        assert_eq!(ReferenceKind::from_extension("a.exe"), None);
    }

    #[test]
    fn permission_labels_round_trip() {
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
    }
}
