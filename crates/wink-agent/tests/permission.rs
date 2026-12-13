//! 工具权限：模型要动手之前，先决定是直接执行、询问还是拒绝。
//!
//! 规则的优先级是「作用范围 + 具体程度」，两条一样具体时取更严格的那条。

use wink_agent::permission::{
    ApprovalDecision, ApprovalRequest, Fixed, Responder, default_permission, namespace, resolve,
};
use wink_agent::tools::{Effect, ToolDef, find};
use wink_core::Id;
use wink_core::ai::{Permission, PermissionScope, ToolPermission};
use wink_store::{Paths, Store};

/// 取一个工具的定义。
fn def(tool_name: &str) -> ToolDef {
    find(tool_name).unwrap_or_else(|| panic!("没有工具 {tool_name}"))
}

/// 造一条规则。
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

/// 没有规则时的默认：只读放行，写入与删除询问，联网也询问。
#[test]
fn defaults_follow_the_effect() {
    assert_eq!(default_permission(&def("chapter_get")), Permission::Allow);
    assert_eq!(default_permission(&def("chapter_update")), Permission::Ask);
    assert_eq!(default_permission(&def("chapter_delete")), Permission::Ask);
    assert_eq!(default_permission(&def("web_fetch")), Permission::Ask);
}

/// 范围越具体越优先：会话 > 作品 > 全局。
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

/// 具体程度：同名工具 > 命名空间，指定动作 > 全部动作。
#[test]
fn the_most_specific_rule_wins() {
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

    // 同名工具的规则压过命名空间的规则。
    let rules = [
        rule("chapter", "*", Permission::Allow, PermissionScope::Global, None),
        rule("chapter_update", "*", Permission::Deny, PermissionScope::Global, None),
    ];
    assert_eq!(resolve(&rules, &def("chapter_update"), None, None), Permission::Deny);
    assert_eq!(resolve(&rules, &def("chapter_get"), None, None), Permission::Allow);
}

/// 一样具体时取更严格的那条：拒绝 > 询问 > 放行。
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

/// 别的工具的规则不管；「仅这一次」不落库，也不参与匹配。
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

/// 审批结果落成规则：仅这一次不记，其余按范围记。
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

/// 把审批决定写成规则。
fn remember(
    store: &Store,
    decision: ApprovalDecision,
    tool_name: &str,
    work_id: Option<Id>,
    session_id: Option<Id>,
) -> wink_agent::Result<()> {
    wink_agent::permission::remember(store, decision, tool_name, work_id, session_id)
}

/// 命名空间是工具名里第一个下划线之前的那一段。
#[test]
fn namespaces_are_the_prefix_before_the_first_underscore() {
    assert_eq!(namespace("chapter_update"), "chapter");
    assert_eq!(namespace("story_state_add"), "story");
    assert_eq!(namespace("web_fetch"), "web");
    assert_eq!(namespace("nope"), "nope");
}

/// 固定的应答者始终给同一个答复。
#[test]
fn a_fixed_responder_always_answers_the_same() {
    let request = ApprovalRequest {
        call_id: "c1".to_owned(),
        tool_name: "chapter_update".to_owned(),
        effect: Effect::Write,
        summary: "修改章节 1 的 正文".to_owned(),
        arguments: serde_json::json!({ "id": 1 }),
    };
    assert!(Fixed(ApprovalDecision::AllowOnce).ask(&request).allowed());
    assert!(!Fixed(ApprovalDecision::Deny).ask(&request).allowed());
}
