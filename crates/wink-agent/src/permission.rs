//! 工具权限：模型要动手之前，先决定是直接执行、询问还是拒绝。规则按「作用范围 + 具体程度」取最具体的一条：
//! 会话 > 作品 > 全局；同名工具 > 命名空间；指定动作 > 全部动作；没有规则时按工具的效果取默认值。
//! 需要询问时，调用方向 [`Responder`] 发出 [`ApprovalRequest`]，由界面显示审批卡片并返回 [`ApprovalDecision`]。

use wink_core::Id;
use wink_core::ai::{Permission, PermissionScope, ToolPermission};
use wink_store::Store;

use crate::Result;
use crate::tools::{Effect, ToolDef};

/// 默认需要询问的工具（即使它只读）：会把数据发到外部。
const NETWORK_TOOLS: &[&str] = &["web_fetch"];

/// 没有规则时的默认权限。
pub fn default_permission(def: &ToolDef) -> Permission {
    match def.effect {
        Effect::Read if !NETWORK_TOOLS.contains(&def.tool_name()) => Permission::Allow,
        _ => Permission::Ask,
    }
}

/// 工具名里的命名空间：第一个 `_` 之前的部分（`chapter_update` → `chapter`）。
pub fn namespace(tool_name: &str) -> &str {
    tool_name.split_once('_').map_or(tool_name, |(head, _)| head)
}

/// 一条规则对某个工具的匹配程度：0 表示不匹配，数值越大越具体。
fn specificity(rule: &ToolPermission, tool_name: &str) -> u8 {
    let exact_tool = rule.tool_name == tool_name;
    let namespace_tool = rule.tool_name == namespace(tool_name);
    if !exact_tool && !namespace_tool {
        return 0;
    }
    if rule.tool_action == tool_name {
        return if exact_tool { 4 } else { 3 };
    }
    if rule.tool_action == "*" {
        return if exact_tool { 2 } else { 1 };
    }
    0
}

/// 越具体的范围越优先；同一范围里，越具体的规则越优先；完全并列时取更严格的。
fn stricter(left: Permission, right: Permission) -> Permission {
    fn rank(permission: Permission) -> u8 {
        match permission {
            Permission::Allow => 0,
            Permission::Ask => 1,
            Permission::Deny => 2,
        }
    }
    if rank(right) > rank(left) { right } else { left }
}

/// 按规则表决定 `def` 的权限。
///
/// `work_id` 与 `session_id` 是当前上下文；会话范围没有标识时与会话无关的规则照常生效。
pub fn resolve(rules: &[ToolPermission], def: &ToolDef, work_id: Option<Id>, session_id: Option<Id>) -> Permission {
    let tool_name = def.tool_name();
    let mut best: Option<((u8, u8), Permission)> = None;
    for rule in rules {
        let specific = specificity(rule, tool_name);
        if specific == 0 {
            continue;
        }
        let in_scope = match rule.permission_scope {
            PermissionScope::Global => true,
            PermissionScope::Work => work_id.is_some() && rule.permission_scope_id == work_id,
            PermissionScope::Session => session_id.is_some() && rule.permission_scope_id == session_id,
            // 「仅这一次」不落库，由审批结果直接决定。
            PermissionScope::Once => false,
        };
        if !in_scope {
            continue;
        }
        let key = (rule.permission_scope.rank(), specific);
        best = Some(match best {
            Some((best_key, best_permission)) if best_key > key => (best_key, best_permission),
            Some((best_key, best_permission)) if best_key == key => {
                (best_key, stricter(best_permission, rule.permission_decision))
            }
            _ => (key, rule.permission_decision),
        });
    }
    best.map_or_else(|| default_permission(def), |(_, permission)| permission)
}

/// 一次待审批的工具调用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRequest {
    /// 工具调用标识。
    pub call_id: String,
    /// 工具名。
    pub tool_name: String,
    /// 效果级别。
    pub effect: Effect,
    /// 一句话：这次调用即将做什么。
    pub summary: String,
    /// 完整参数（JSON）。
    pub arguments: serde_json::Value,
}

/// 审批的决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalDecision {
    /// 仅这一次允许。
    AllowOnce,
    /// 本次会话内都允许。
    AllowSession,
    /// 本部作品内都允许。
    AllowWork,
    /// 始终允许。
    AllowAlways,
    /// 拒绝。
    Deny,
}

impl ApprovalDecision {
    /// 是否允许执行。
    pub fn allowed(self) -> bool {
        !matches!(self, ApprovalDecision::Deny)
    }
}

/// 回答审批请求的一方（界面、测试或自动策略）。
pub trait Responder {
    /// 决定是否放行。
    fn ask(&mut self, request: &ApprovalRequest) -> ApprovalDecision;
}

/// 固定策略的应答者：直接返回同一种决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fixed(pub ApprovalDecision);

impl Responder for Fixed {
    fn ask(&mut self, _request: &ApprovalRequest) -> ApprovalDecision {
        self.0
    }
}

/// 把「本次会话 / 本部作品 / 始终」的放行写进规则表。
/// # Errors
/// 写入规则表失败。
pub fn remember(
    store: &Store,
    decision: ApprovalDecision,
    tool_name: &str,
    work_id: Option<Id>,
    session_id: Option<Id>,
) -> Result<()> {
    let (scope, scope_id) = match decision {
        ApprovalDecision::AllowSession => (PermissionScope::Session, session_id),
        ApprovalDecision::AllowWork => (PermissionScope::Work, work_id),
        ApprovalDecision::AllowAlways => (PermissionScope::Global, None),
        ApprovalDecision::AllowOnce | ApprovalDecision::Deny => return Ok(()),
    };
    // 会话或作品没有标识时无处可记，退回「仅这一次」。
    if matches!(scope, PermissionScope::Session | PermissionScope::Work) && scope_id.is_none() {
        return Ok(());
    }
    store.set_tool_permission(&ToolPermission {
        tool_name: tool_name.to_owned(),
        tool_action: "*".to_owned(),
        permission_decision: Permission::Allow,
        permission_scope: scope,
        permission_scope_id: scope_id,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wink_store::Paths;

    fn def(tool_name: &str) -> ToolDef {
        crate::tools::find(tool_name).unwrap_or_else(|| panic!("没有工具 {tool_name}"))
    }

    fn rule(
        tool: &str,
        action: &str,
        permission: Permission,
        scope: PermissionScope,
        scope_id: Option<Id>,
    ) -> ToolPermission {
        ToolPermission {
            tool_name: tool.to_owned(),
            tool_action: action.to_owned(),
            permission_decision: permission,
            permission_scope: scope,
            permission_scope_id: scope_id,
        }
    }

    #[test]
    fn defaults_follow_the_effect() {
        assert_eq!(default_permission(&def("chapter_get")), Permission::Allow);
        assert_eq!(default_permission(&def("chapter_update")), Permission::Ask);
        assert_eq!(default_permission(&def("chapter_delete")), Permission::Ask);
        assert_eq!(default_permission(&def("web_fetch")), Permission::Ask);
    }

    #[test]
    fn a_more_specific_scope_wins() {
        let rules = [
            rule("chapter_update", "*", Permission::Allow, PermissionScope::Global, None),
            rule("chapter_update", "*", Permission::Deny, PermissionScope::Work, Some(7)),
        ];
        assert_eq!(resolve(&rules, &def("chapter_update"), Some(7), None), Permission::Deny);
        // 另一部作品不受作品级规则影响。
        assert_eq!(
            resolve(&rules, &def("chapter_update"), Some(8), None),
            Permission::Allow
        );
        assert_eq!(resolve(&rules, &def("chapter_update"), None, None), Permission::Allow);
    }

    #[test]
    fn a_session_rule_beats_a_work_rule() {
        let rules = [
            rule("chapter_update", "*", Permission::Deny, PermissionScope::Work, Some(7)),
            rule(
                "chapter_update",
                "*",
                Permission::Allow,
                PermissionScope::Session,
                Some(42),
            ),
        ];
        assert_eq!(
            resolve(&rules, &def("chapter_update"), Some(7), Some(42)),
            Permission::Allow
        );
        assert_eq!(
            resolve(&rules, &def("chapter_update"), Some(7), Some(43)),
            Permission::Deny
        );
    }

    #[test]
    fn an_exact_action_beats_a_wildcard() {
        let rules = [
            rule("chapter", "*", Permission::Allow, PermissionScope::Global, None),
            rule(
                "chapter",
                "chapter_delete",
                Permission::Deny,
                PermissionScope::Global,
                None,
            ),
            rule(
                "chapter",
                "chapter_update",
                Permission::Ask,
                PermissionScope::Global,
                None,
            ),
        ];
        assert_eq!(resolve(&rules, &def("chapter_delete"), None, None), Permission::Deny);
        assert_eq!(resolve(&rules, &def("chapter_update"), None, None), Permission::Ask);
        assert_eq!(resolve(&rules, &def("chapter_get"), None, None), Permission::Allow);
        assert_eq!(resolve(&rules, &def("character_list"), None, None), Permission::Allow);
    }

    #[test]
    fn an_exact_tool_rule_beats_a_namespace_rule_of_the_same_scope() {
        let rules = [
            rule("chapter", "*", Permission::Allow, PermissionScope::Global, None),
            rule("chapter_update", "*", Permission::Deny, PermissionScope::Global, None),
        ];
        assert_eq!(resolve(&rules, &def("chapter_update"), None, None), Permission::Deny);
        assert_eq!(resolve(&rules, &def("chapter_get"), None, None), Permission::Allow);
    }

    #[test]
    fn equal_rules_take_the_stricter_permission() {
        let rules = [
            rule("chapter_update", "*", Permission::Allow, PermissionScope::Global, None),
            rule(
                "chapter",
                "chapter_update",
                Permission::Deny,
                PermissionScope::Global,
                None,
            ),
        ];
        assert_eq!(resolve(&rules, &def("chapter_update"), None, None), Permission::Deny);
    }

    #[test]
    fn rules_for_other_tools_and_once_scopes_are_ignored() {
        let rules = [
            rule("character_upsert", "*", Permission::Deny, PermissionScope::Global, None),
            rule("chapter_update", "*", Permission::Allow, PermissionScope::Once, None),
        ];
        assert_eq!(resolve(&rules, &def("chapter_update"), None, None), Permission::Ask);
        assert_eq!(resolve(&rules, &def("character_upsert"), None, None), Permission::Deny);
        assert_eq!(resolve(&[], &def("chapter_update"), None, None), Permission::Ask);
    }

    #[test]
    fn approved_decisions_are_written_as_rules() {
        let store = Store::in_memory(Paths::new(std::env::temp_dir().join("wink-permission-test"))).unwrap();
        remember(&store, ApprovalDecision::AllowOnce, "chapter_update", Some(7), Some(42)).unwrap();
        assert!(store.tool_permissions().unwrap().is_empty());

        remember(
            &store,
            ApprovalDecision::AllowSession,
            "chapter_update",
            Some(7),
            Some(42),
        )
        .unwrap();
        remember(&store, ApprovalDecision::AllowWork, "chapter_delete", Some(7), Some(42)).unwrap();
        remember(&store, ApprovalDecision::AllowAlways, "web_fetch", Some(7), Some(42)).unwrap();
        let rules = store.tool_permissions().unwrap();
        assert_eq!(rules.len(), 3);
        assert_eq!(
            resolve(&rules, &def("chapter_update"), Some(7), Some(42)),
            Permission::Allow
        );
        assert_eq!(
            resolve(&rules, &def("chapter_update"), Some(7), Some(43)),
            Permission::Ask
        );
        assert_eq!(
            resolve(&rules, &def("chapter_delete"), Some(7), None),
            Permission::Allow
        );
        assert_eq!(resolve(&rules, &def("chapter_delete"), Some(8), None), Permission::Ask);
        assert_eq!(resolve(&rules, &def("web_fetch"), None, None), Permission::Allow);

        // 没有会话标识时无处记会话规则。
        remember(&store, ApprovalDecision::AllowSession, "chapter_create", Some(7), None).unwrap();
        assert_eq!(store.tool_permissions().unwrap().len(), 3);
    }

    #[test]
    fn a_fixed_responder_always_answers_the_same() {
        let request = ApprovalRequest {
            call_id: "c1".to_owned(),
            tool_name: "chapter_update".to_owned(),
            effect: Effect::Write,
            summary: "修改章节 1 的 正文".to_owned(),
            arguments: json!({ "id": 1 }),
        };
        assert!(Fixed(ApprovalDecision::AllowOnce).ask(&request).allowed());
        assert!(!Fixed(ApprovalDecision::Deny).ask(&request).allowed());
    }

    #[test]
    fn namespaces_are_the_prefix_before_the_first_underscore() {
        assert_eq!(namespace("chapter_update"), "chapter");
        assert_eq!(namespace("story_state_add"), "story");
        assert_eq!(namespace("web_fetch"), "web");
        assert_eq!(namespace("nope"), "nope");
    }
}
