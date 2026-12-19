//! 工具循环与权限：模型请求、工具执行、审批、错误回传、取消与用量记录。

mod support;

use support::{Fixture, Scripted, reply, tool_reply};

use std::sync::atomic::{AtomicBool, Ordering};

use wink_agent::permission::{ApprovalDecision, Fixed, Responder, default_permission, remember, resolve};
use wink_agent::runner::{RunEvent, Stop, TurnConfig, TurnOutput, run_turn};
use wink_agent::tools::{Effect, ToolDef, find};
use wink_core::Id;
use wink_core::ai::{Permission, PermissionScope, ToolPermission};
use wink_core::chat::{ChatMessage, ChatRole};

fn run(
    fixture: &Fixture,
    model: &dyn wink_core::chat::ChatModel,
    config: &TurnConfig,
    responder: &mut dyn Responder,
) -> (Result<TurnOutput, wink_agent::Error>, Vec<RunEvent>) {
    let mut events = Vec::new();
    let output = run_turn(
        &fixture.store,
        Some(&fixture.db),
        Some(1),
        model,
        1,
        1,
        config,
        &[ChatMessage::user("写一段")],
        &AtomicBool::new(false),
        responder,
        &mut |event| events.push(event),
        |_| {},
    );
    (output, events)
}

fn config() -> TurnConfig {
    TurnConfig {
        model_name: "test-model".to_owned(),
        system_prompt: "你是主笔".to_owned(),
        ..TurnConfig::default()
    }
}

fn write_call(chapter_id: i64) -> wink_core::chat::ChatResult {
    tool_reply(vec![(
        "c1",
        "chapter_update",
        &format!("{{\"chapter_id\":{chapter_id},\"chapter_content\":\"新正文\"}}"),
    )])
}

/// 工具循环全链路：普通回复、只读/写入/拒绝、错误回传、轮数、取消、白名单、技能与用量，再到权限判定。
#[test]
fn tool_loop_and_permission_flow() {
    // 普通回复：只调一次模型，不执行工具。
    let fixture = Fixture::new();
    let model = Scripted::new(vec![reply("写好了。")]);
    let (output, events) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::Deny));
    let output = output.unwrap();
    assert_eq!(output.stop, Stop::Reply);
    assert_eq!(output.reply_message.message_content, "写好了。");
    assert!(output.tools_used.is_empty());
    assert_eq!(events.last(), Some(&RunEvent::Finished { stop: Stop::Reply }));
    assert_eq!(model.requests()[0].chat_messages.len(), 1);
    assert!(!model.requests()[0].tool_specs.is_empty());

    // 只读工具直接执行，结果回到模型，第二轮请求带着工具结果。
    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![("c1", "chapter_list", "{}")]),
        reply("共一卷一章。"),
    ]);
    let (output, events) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::Deny));
    let output = output.unwrap();
    assert_eq!(output.tools_used, ["chapter_list"]);
    assert_eq!(output.new_messages[1].message_role, ChatRole::Tool);
    assert_eq!(output.new_messages[1].tool_call_id.as_deref(), Some("c1"));
    assert!(output.new_messages[1].message_content.contains("开端"));
    assert_eq!(model.requests().len(), 2);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, RunEvent::ToolEnd { ok: true, .. }))
    );

    // 写入工具先审批：拒绝不落库、不记规则；允许本会话则执行并记下会话规则。
    let fixture = Fixture::new();
    let model = Scripted::new(vec![write_call(2), reply("没有改。")]);
    let (output, events) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::Deny));
    output.unwrap();
    assert!(fixture.db.chapter(2).unwrap().unwrap().chapter_content.is_empty());
    let approval = events.iter().find_map(|event| match event {
        RunEvent::Approval(request) => Some(request),
        _ => None,
    });
    let approval = approval.expect("写入前必须审批");
    assert_eq!(approval.tool_name, "chapter_update");
    assert_eq!(approval.tool_effect, Effect::Write);
    assert_eq!(approval.approval_summary, "修改章节 2 的 正文");
    assert!(events.iter().any(|event| matches!(event, RunEvent::ToolDenied { .. })));

    let fixture = Fixture::new();
    let model = Scripted::new(vec![write_call(2), reply("改好了。")]);
    let (output, _) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::AllowSession));
    assert_eq!(output.unwrap().tools_used, ["chapter_update"]);
    assert_eq!(fixture.db.chapter(2).unwrap().unwrap().chapter_content, "新正文");
    let rules = fixture.store.tool_permissions().unwrap();
    assert_eq!((rules.len(), rules[0].permission_scope), (1, PermissionScope::Session));

    // 全局拒绝规则直接挡住，连审批都不发。
    let fixture = Fixture::new();
    fixture
        .store
        .set_tool_permission(&rule("chapter", "*", Permission::Deny, PermissionScope::Global, None))
        .unwrap();
    let model = Scripted::new(vec![write_call(2), reply("无法修改。")]);
    let (output, events) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::AllowAlways));
    output.unwrap();
    assert!(fixture.db.chapter(2).unwrap().unwrap().chapter_content.is_empty());
    assert!(!events.iter().any(|event| matches!(event, RunEvent::Approval(_))));

    // 工具失败不终止对话：找不到、坏参数、未知工具的结果都回到模型。
    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![
            ("c1", "chapter_get", "{\"chapter_id\":999}"),
            ("c2", "chapter_get", "{oops"),
            ("c3", "no_such_tool", "{}"),
        ]),
        reply("没找到那一章。"),
    ]);
    let (output, _) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::Deny));
    let output = output.unwrap();
    assert_eq!(output.tools_used, ["chapter_get"]);
    assert!(output.new_messages[1].message_content.contains("找不到"));
    assert!(output.new_messages[2].message_content.contains("JSON"));
    assert!(output.new_messages[3].message_content.contains("no_such_tool"));

    // 轮数上限与取消。
    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![("c1", "chapter_list", "{}")]),
        tool_reply(vec![("c2", "chapter_list", "{}")]),
        tool_reply(vec![("c3", "chapter_list", "{}")]),
    ]);
    let (output, _) = run(
        &fixture,
        &model,
        &TurnConfig {
            max_tool_rounds: 2,
            ..config()
        },
        &mut Fixed(ApprovalDecision::Deny),
    );
    assert_eq!(output.unwrap().stop, Stop::MaxRounds);
    assert_eq!(model.requests().len(), 2);

    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![("c1", "chapter_list", "{}")]),
        reply("不会到这里"),
    ]);
    let cancel = AtomicBool::new(false);
    let output = run_turn(
        &fixture.store,
        Some(&fixture.db),
        Some(1),
        &model,
        1,
        1,
        &config(),
        &[ChatMessage::user("写一段")],
        &cancel,
        &mut Fixed(ApprovalDecision::Deny),
        &mut |event| {
            if matches!(event, RunEvent::ToolEnd { .. }) {
                cancel.store(true, Ordering::Relaxed);
            }
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(output.stop, Stop::Cancelled);
    assert_eq!(model.requests().len(), 1);

    // 没有打开作品时工具不执行；白名单只暴露指定命名空间。
    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![("c1", "chapter_list", "{}")]),
        reply("没有打开作品。"),
    ]);
    let output = run_turn(
        &fixture.store,
        None,
        None,
        &model,
        1,
        1,
        &config(),
        &[],
        &AtomicBool::new(false),
        &mut Fixed(ApprovalDecision::Deny),
        &mut |_| {},
        |_| {},
    )
    .unwrap();
    assert!(output.new_messages[1].message_content.contains("没有打开的作品"));

    let model = Scripted::new(vec![reply("好")]);
    run(
        &fixture,
        &model,
        &TurnConfig {
            tool_allowlist: vec!["chapter".to_owned()],
            ..config()
        },
        &mut Fixed(ApprovalDecision::Deny),
    )
    .0
    .unwrap();
    assert!(
        model.requests()[0]
            .tool_specs
            .iter()
            .all(|spec| spec.tool_name.starts_with("chapter_"))
    );

    // 已安装技能变成可按需加载的工具；每次模型调用都记一条用量。
    let fixture = Fixture::new();
    wink_agent::builtin::install_skills(&fixture.db).unwrap();
    let skill = fixture.db.skills().unwrap().remove(0);
    let skill_tool = format!("skill_{}", skill.call_name);
    let model = Scripted::new(vec![tool_reply(vec![("c1", &skill_tool, "{}")]), reply("照规则写。")]);
    let mut records = Vec::new();
    let output = run_turn(
        &fixture.store,
        Some(&fixture.db),
        Some(9),
        &model,
        3,
        4,
        &config(),
        &[],
        &AtomicBool::new(false),
        &mut Fixed(ApprovalDecision::Deny),
        &mut |_| {},
        |record| records.push(record),
    )
    .unwrap();
    assert_eq!(output.tools_used, [skill_tool.as_str()]);
    let tool_result: serde_json::Value = serde_json::from_str(&output.new_messages[1].message_content).unwrap();
    assert_eq!(tool_result["skill_body"].as_str(), Some(skill.skill_body.as_str()));
    assert!(
        model.requests()[0]
            .tool_specs
            .iter()
            .any(|spec| spec.tool_name == skill_tool)
    );
    assert_eq!(records.len(), 1);
    assert_eq!(
        (
            records[0].work_id,
            records[0].provider_id,
            records[0].model_id,
            records[0].token_usage.input_tokens
        ),
        (Some(fixture.db.work_id()), 3, 4, 10)
    );

    // 模型报错原样向上传递。
    let fixture = Fixture::new();
    let model = Scripted::new(vec![reply("x")]).failing_after(0);
    let (output, _) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::Deny));
    assert!(matches!(
        output,
        Err(wink_agent::Error::Core(wink_core::Error::Provider(_)))
    ));

    // 权限判定：默认按效果；范围越具体越优先；动作与工具越具体越优先。
    assert_eq!(default_permission(&def("chapter_get")), Permission::Allow);
    assert_eq!(default_permission(&def("chapter_update")), Permission::Ask);
    let scoped = [
        rule("chapter_update", "*", Permission::Allow, PermissionScope::Global, None),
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
        resolve(&scoped, &def("chapter_update"), Some(7), Some(42)),
        Permission::Allow
    );
    assert_eq!(
        resolve(&scoped, &def("chapter_update"), Some(7), Some(43)),
        Permission::Deny
    );
    assert_eq!(
        resolve(&scoped, &def("chapter_update"), Some(8), None),
        Permission::Allow
    );
    let action_specific = [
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
    assert_eq!(
        resolve(&action_specific, &def("chapter_delete"), None, None),
        Permission::Deny
    );
    assert_eq!(
        resolve(&action_specific, &def("chapter_update"), None, None),
        Permission::Ask
    );
    assert_eq!(
        resolve(&action_specific, &def("chapter_get"), None, None),
        Permission::Allow
    );
    let tool_specific = [
        rule("chapter", "*", Permission::Allow, PermissionScope::Global, None),
        rule("chapter_update", "*", Permission::Deny, PermissionScope::Global, None),
        rule("character_upsert", "*", Permission::Allow, PermissionScope::Once, None),
    ];
    assert_eq!(
        resolve(&tool_specific, &def("chapter_update"), None, None),
        Permission::Deny
    );
    assert_eq!(
        resolve(&tool_specific, &def("chapter_get"), None, None),
        Permission::Allow
    );
    assert_eq!(
        resolve(&tool_specific, &def("character_upsert"), None, None),
        Permission::Ask
    );

    // 审批落规则：仅这一次不记；会话/作品/始终按范围写入并参与后续判定。
    let fixture = Fixture::new();
    remember(
        &fixture.store,
        ApprovalDecision::AllowOnce,
        "chapter_update",
        Some(7),
        Some(42),
    )
    .unwrap();
    assert!(fixture.store.tool_permissions().unwrap().is_empty());
    remember(
        &fixture.store,
        ApprovalDecision::AllowSession,
        "chapter_update",
        Some(7),
        Some(42),
    )
    .unwrap();
    remember(
        &fixture.store,
        ApprovalDecision::AllowWork,
        "chapter_delete",
        Some(7),
        Some(42),
    )
    .unwrap();
    remember(
        &fixture.store,
        ApprovalDecision::AllowAlways,
        "web_fetch",
        Some(7),
        Some(42),
    )
    .unwrap();
    let rules = fixture.store.tool_permissions().unwrap();
    assert_eq!(rules.len(), 3);
    assert_eq!(
        resolve(&rules, &def("chapter_update"), Some(7), Some(42)),
        Permission::Allow
    );
    assert_eq!(
        resolve(&rules, &def("chapter_update"), Some(7), Some(43)),
        Permission::Ask
    );
    assert_eq!(resolve(&rules, &def("web_fetch"), None, None), Permission::Allow);
}

fn def(tool_name: &str) -> ToolDef {
    find(tool_name).unwrap()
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
