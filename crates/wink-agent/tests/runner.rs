//! 工具循环：模型请求工具 → 权限检查 → 执行 → 把结果交回模型，直到得出最终回复。
//!
//! 这是整个智能体的主链路，一轮对话要经过它好几次，所以这里测的是完整流程而不是单个函数。

mod support;

use support::{Fixture, Scripted, reply, tool_reply};

use std::sync::atomic::{AtomicBool, Ordering};

use wink_agent::permission::{ApprovalDecision, Fixed};
use wink_agent::runner::{RunEvent, Stop, TurnConfig, TurnOutput, run_turn};
use wink_agent::tools::Effect;
use wink_core::ai::Feature;
use wink_core::chat::{ChatMessage, ChatRole, Usage};

/// 跑一轮对话，返回结果与事件序列。
fn run(
    fixture: &Fixture,
    model: &dyn wink_core::chat::ChatModel,
    config: &TurnConfig,
    responder: &mut dyn wink_agent::permission::Responder,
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

/// 默认的对话配置。
fn config() -> TurnConfig {
    TurnConfig {
        model_name: "test-model".to_owned(),
        system_prompt: "你是主笔".to_owned(),
        ..TurnConfig::default()
    }
}

/// 模型直接给答案：只发一次请求，不调工具。
fn step_a_plain_reply_ends_the_turn() {
    let fixture = Fixture::new();
    let model = Scripted::new(vec![reply("写好了。")]);
    let (output, events) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::Deny));
    let output = output.unwrap();
    assert_eq!(output.stop, Stop::Reply);
    assert_eq!(output.reply_message.message_content, "写好了。");
    assert_eq!(output.new_messages.len(), 1);
    assert!(output.tools_used.is_empty());
    assert_eq!(events.first(), Some(&RunEvent::ModelStart { round: 1 }));
    assert_eq!(events.last(), Some(&RunEvent::Finished { stop: Stop::Reply }));
    assert!(events.contains(&RunEvent::Text("写好了。".to_owned())));

    let requests = model.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].system_prompt.as_deref(), Some("你是主笔"));
    assert_eq!(requests[0].chat_messages.len(), 1);
    assert!(!requests[0].tool_specs.is_empty());
}
/// 只读工具直接执行，结果回到模型，模型据此作答。
fn step_a_read_tool_runs_without_asking_and_its_result_goes_back_to_the_model() {
    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![("c1", "chapter_list", "{}")]),
        reply("共一卷一章。"),
    ]);
    let (output, events) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::Deny));
    let output = output.unwrap();
    assert_eq!(output.stop, Stop::Reply);
    assert_eq!(output.reply_message.message_content, "共一卷一章。");
    assert_eq!(output.tools_used, ["chapter_list"]);
    // 工具调用、工具结果、最终回复。
    assert_eq!(output.new_messages.len(), 3);
    assert_eq!(output.new_messages[1].message_role, ChatRole::Tool);
    assert_eq!(output.new_messages[1].tool_call_id.as_deref(), Some("c1"));
    assert!(output.new_messages[1].message_content.contains("开端"));
    assert_eq!(
        output.total_usage,
        Usage {
            input_tokens: 10,
            output_tokens: 5,
            ..Usage::default()
        }
    );

    // 第二轮请求带着工具结果。
    let requests = model.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].chat_messages.len(), 3);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, RunEvent::ToolStart { tool_name, .. } if tool_name == "chapter_list"))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, RunEvent::ToolEnd { ok: true, .. }))
    );
}
/// 权限三态之一：写工具先问后做，用户拒绝就什么都不改。
fn step_a_write_tool_asks_first_and_is_refused_when_denied() {
    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![(
            "c1",
            "chapter_update",
            "{\"chapter_id\":2,\"chapter_content\":\"新正文\"}",
        )]),
        reply("好的，没有改。"),
    ]);
    let (output, events) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::Deny));
    let output = output.unwrap();
    assert!(output.tools_used.is_empty());
    assert!(output.new_messages[1].message_content.contains("拒绝"));
    assert_eq!(fixture.db.chapter(2).unwrap().unwrap().chapter_content, "");
    let approval = events.iter().find_map(|event| match event {
        RunEvent::Approval(request) => Some(request.clone()),
        _ => None,
    });
    let approval = approval.expect("应发出审批请求");
    assert_eq!(approval.tool_name, "chapter_update");
    assert_eq!(approval.effect, Effect::Write);
    assert_eq!(approval.approval_summary, "修改章节 2 的 正文");
    assert_eq!(approval.arguments["chapter_id"], 2);
    assert!(events.iter().any(|event| matches!(event, RunEvent::ToolDenied { .. })));
}
/// 权限三态之二：同意之后工具执行，作品库里真的改了，选择也记到会话里。
fn step_an_approved_write_runs_and_the_choice_is_remembered_for_the_session() {
    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![(
            "c1",
            "chapter_update",
            "{\"chapter_id\":2,\"chapter_content\":\"新正文\"}",
        )]),
        reply("改好了。"),
    ]);
    let (output, _) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::AllowSession));
    let output = output.unwrap();
    assert_eq!(output.tools_used, ["chapter_update"]);
    assert_eq!(fixture.db.chapter(2).unwrap().unwrap().chapter_content, "新正文");
    let rules = fixture.store.tool_permissions().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].permission_scope, wink_core::ai::PermissionScope::Session);
    assert_eq!(rules[0].permission_scope_id, Some(1));
}
/// 权限三态之三：规则直接拒绝时连审批都不发。
fn step_a_deny_rule_skips_the_approval_entirely() {
    let fixture = Fixture::new();
    fixture
        .store
        .set_tool_permission(&wink_core::ai::ToolPermission {
            tool_name: "chapter".to_owned(),
            tool_action: "*".to_owned(),
            permission_decision: wink_core::ai::Permission::Deny,
            permission_scope: wink_core::ai::PermissionScope::Global,
            permission_scope_id: None,
        })
        .unwrap();
    let model = Scripted::new(vec![
        tool_reply(vec![(
            "c1",
            "chapter_update",
            "{\"chapter_id\":2,\"chapter_content\":\"x\"}",
        )]),
        reply("无法修改。"),
    ]);
    let (output, events) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::AllowAlways));
    let output = output.unwrap();
    assert!(output.tools_used.is_empty());
    assert!(!events.iter().any(|event| matches!(event, RunEvent::Approval(_))));
    assert_eq!(fixture.db.chapter(2).unwrap().unwrap().chapter_content, "");
}
/// 工具出错不终止这一轮：结果照样回到模型，让模型自己纠正。
fn step_tool_errors_go_back_to_the_model_instead_of_ending_the_turn() {
    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![
            ("c1", "chapter_get", "{\"chapter_id\":999}"),
            ("c2", "chapter_get", "{oops"),
            ("c3", "no_such_tool", "{}"),
        ]),
        reply("没找到那一章。"),
    ]);
    let (output, events) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::Deny));
    let output = output.unwrap();
    assert_eq!(output.stop, Stop::Reply);
    // 找不到章节的那次调用确实执行了（虽然失败）；参数不是 JSON、工具不存在的不算。
    assert_eq!(output.tools_used, ["chapter_get"]);
    assert!(output.new_messages[1].message_content.contains("找不到"));
    assert!(output.new_messages[2].message_content.contains("JSON"));
    assert!(output.new_messages[3].message_content.contains("no_such_tool"));
    let failures = events
        .iter()
        .filter(|event| matches!(event, RunEvent::ToolEnd { ok: false, .. }))
        .count();
    assert_eq!(failures, 3);
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, RunEvent::ToolStart { .. }))
            .count(),
        1
    );
}
/// 工具轮数上限：到顶就停，不再请求模型。
fn step_the_loop_stops_after_the_configured_number_of_rounds() {
    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![("c1", "chapter_list", "{}")]),
        tool_reply(vec![("c2", "chapter_list", "{}")]),
        tool_reply(vec![("c3", "chapter_list", "{}")]),
    ]);
    let config = TurnConfig {
        max_tool_rounds: 2,
        ..config()
    };
    let (output, events) = run(&fixture, &model, &config, &mut Fixed(ApprovalDecision::Deny));
    let output = output.unwrap();
    assert_eq!(output.stop, Stop::MaxRounds);
    assert_eq!(model.requests().len(), 2);
    // 第二轮的工具调用执行了，第三轮没有。
    assert_eq!(output.tools_used, ["chapter_list", "chapter_list"]);
    assert!(events.contains(&RunEvent::Finished { stop: Stop::MaxRounds }));
}
/// 取消：在下一次请求模型之前停住。
fn step_cancellation_stops_before_the_next_model_call() {
    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![("c1", "chapter_list", "{}")]),
        reply("不会到这里"),
    ]);
    let cancel = AtomicBool::new(false);
    let mut events = Vec::new();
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
            events.push(event);
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(output.stop, Stop::Cancelled);
    assert_eq!(model.requests().len(), 1);
}
/// 没有打开作品时，工具不执行，只回一句话让模型直接作答。
fn step_without_a_work_database_tools_cannot_run() {
    let fixture = Fixture::new();
    let model = Scripted::new(vec![
        tool_reply(vec![("c1", "chapter_list", "{}")]),
        reply("没有打开作品。"),
    ]);
    let mut events = Vec::new();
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
        &mut |event| events.push(event),
        |_| {},
    )
    .unwrap();
    assert_eq!(output.stop, Stop::Reply);
    assert!(output.new_messages[1].message_content.contains("没有打开的作品"));
}
/// 工具白名单：只把允许的工具报给模型。
fn step_an_allowlist_narrows_the_tools_offered_to_the_model() {
    let fixture = Fixture::new();
    let model = Scripted::new(vec![reply("好")]);
    let config = TurnConfig {
        tool_allowlist: vec!["chapter".to_owned()],
        ..config()
    };
    let (output, _) = run(&fixture, &model, &config, &mut Fixed(ApprovalDecision::Deny));
    output.unwrap();
    let tools = &model.requests()[0].tool_specs;
    assert!(tools.iter().all(|spec| spec.tool_name.starts_with("chapter_")));
    assert!(!tools.is_empty());
}
/// 装了的技能会变成工具，模型可以加载它。
fn step_skill_tools_are_offered_when_skills_are_installed() {
    let fixture = Fixture::new();
    fixture
        .db
        .install_skill(
            &wink_core::ai::Skill {
                id: 0,
                call_name: "chapter-writing".to_owned(),
                skill_name: "章节写作".to_owned(),
                when_to_use: "写正文时".to_owned(),
                skill_description: String::new(),
                skill_category: String::new(),
                skill_body: "规则".to_owned(),
                skill_references: vec![],
                is_enabled: true,
                is_builtin: true,
                skill_version: 1,
                is_revoked: false,
                skill_source: String::new(),
                created_at: 0,
                created_by: String::new(),
                updated_at: 0,
                updated_by: String::new(),
                deleted_at: None,
                remark: String::new(),
            },
            true,
        )
        .unwrap();
    let model = Scripted::new(vec![
        tool_reply(vec![("c1", "skill_chapter-writing", "{}")]),
        reply("照规则写。"),
    ]);
    let (output, _) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::Deny));
    let output = output.unwrap();
    assert_eq!(output.tools_used, ["skill_chapter-writing"]);
    assert!(output.new_messages[1].message_content.contains("规则"));
    assert!(
        model.requests()[0]
            .tool_specs
            .iter()
            .any(|spec| spec.tool_name == "skill_chapter-writing")
    );
}
/// 每一次模型调用都记一条用量。
fn step_usage_is_recorded_for_every_model_call() {
    let fixture = Fixture::new();
    let model = Scripted::new(vec![tool_reply(vec![("c1", "chapter_list", "{}")]), reply("完成")]);
    let mut records = Vec::new();
    let mut events = Vec::new();
    run_turn(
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
        &mut |event| events.push(event),
        |record| records.push(record),
    )
    .unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].provider_id, 3);
    assert_eq!(records[0].model_id, 4);
    assert_eq!(records[0].session_id, Some(9));
    assert_eq!(records[0].work_id, Some(fixture.db.work_id()));
    assert_eq!(records[0].usage_feature, Feature::Chat);
    assert_eq!(records[0].token_usage.input_tokens, 10);
}
/// 供应商报错时，这一轮以错误结束，不吞掉。
fn step_a_model_error_is_reported() {
    let fixture = Fixture::new();
    let model = Scripted::new(vec![reply("x")]).failing_after(0);
    let (output, _) = run(&fixture, &model, &config(), &mut Fixed(ApprovalDecision::Deny));
    assert!(matches!(
        output,
        Err(wink_agent::Error::Core(wink_core::Error::Provider(_)))
    ));
}
/// 工具循环主链路：普通回复、只读工具、写入审批三态、错误回传、轮数上限、取消、无作品、白名单、技能工具、用量与模型错误。
#[test]
fn tool_loop_covers_stop_paths_and_permission_branches() {
    step_a_plain_reply_ends_the_turn();
    step_a_read_tool_runs_without_asking_and_its_result_goes_back_to_the_model();
    step_a_write_tool_asks_first_and_is_refused_when_denied();
    step_an_approved_write_runs_and_the_choice_is_remembered_for_the_session();
    step_a_deny_rule_skips_the_approval_entirely();
    step_tool_errors_go_back_to_the_model_instead_of_ending_the_turn();
    step_the_loop_stops_after_the_configured_number_of_rounds();
    step_cancellation_stops_before_the_next_model_call();
    step_without_a_work_database_tools_cannot_run();
    step_an_allowlist_narrows_the_tools_offered_to_the_model();
    step_skill_tools_are_offered_when_skills_are_installed();
    step_usage_is_recorded_for_every_model_call();
    step_a_model_error_is_reported();
}
