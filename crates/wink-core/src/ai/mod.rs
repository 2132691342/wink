//! AI 系统的数据：供应商、模型、用途槽位、智能体、规则、技能、记忆、会话与用量。
//!
//! 与作品绑定的那部分存在作品库里，其余存在全局库；全部是 BYOK，密钥只保存在本机。

mod base;
mod skill;

pub use base::{Agent, AgentRole, AgentRule, Model, ModelCaps, Protocol, Provider, Scope, Slot, SlotBinding};
pub use skill::{
    Feature, Memory, MemoryKind, MemoryPriority, Message, MessageKind, Permission, PermissionScope, ReferenceKind,
    Session, SessionMode, Skill, SkillReference, SkillRevision, SkillRevisionKind, ToolPermission, UsageRecord,
};
