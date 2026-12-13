//! 后台任务的调度：会话历史怎么还原、任务怎么标记、审批怎么等回复。

use super::*;
use crate::runner::history;
use wink_agent::actions::{ActionInput, ActionKind, Strength};
use wink_core::Id;
use wink_core::ai::{Message, MessageKind};

/// 一条会话消息。
fn message(
    id: Id,
    role: &str,
    kind: MessageKind,
    content: &str,
    tool_calls: &str,
    tool_call_id: Option<&str>,
) -> Message {
    Message {
        id,
        session_id: 1,
        message_role: role.to_owned(),
        message_kind: kind,
        speaker_name: None,
        message_content: content.to_owned(),
        reasoning_content: None,
        message_tool_calls: tool_calls.to_owned(),
        tool_call_id: tool_call_id.map(str::to_owned),
        token_usage: None,
        model_id: None,
        created_at: 0,
    }
}

/// 会话历史：只留用户与助手的正文，空消息丢掉。
#[test]
fn history_keeps_user_and_assistant_messages() {
    let past = history(&[
        message(1, "user", MessageKind::Text, "写一段", "[]", None),
        message(2, "assistant", MessageKind::Text, "好的", "[]", None),
        message(3, "user", MessageKind::Text, "   ", "[]", None),
    ]);
    assert_eq!(past.len(), 2);
    assert_eq!(past[0].message_content, "写一段");
    assert_eq!(past[1].message_content, "好的");
}

/// 工具调用与它的结果要成对发出去。
///
/// 会话里存的是内部格式的工具调用（`tool_call_id` / `tool_name` / `tool_arguments`），
/// 不是供应商线上的 `id` / `name` / `arguments`。
#[test]
fn tool_calls_and_their_results_travel_together() {
    let past = history(&[
        message(1, "user", MessageKind::Text, "写一段", "[]", None),
        message(
            2,
            "assistant",
            MessageKind::ToolCall,
            "",
            r#"[{"tool_call_id":"c1","tool_name":"chapter_list","tool_arguments":"{}"}]"#,
            None,
        ),
        message(3, "tool", MessageKind::ToolResult, "章节列表", "[]", Some("c1")),
    ]);
    assert_eq!(past.len(), 3);
    assert_eq!(past[1].tool_calls[0].tool_name, "chapter_list");
    assert_eq!(past[2].message_role, wink_core::chat::ChatRole::Tool);
    assert_eq!(past[2].tool_call_id.as_deref(), Some("c1"));
}

/// 工具调用没有结果时要连它一起丢掉。
///
/// 用户在工具循环中途取消时，会话里可能留下一条没有结果的工具调用：
/// 不能原样再发给供应商。
#[test]
fn an_unanswered_tool_call_is_dropped_with_its_result() {
    let past = history(&[
        message(1, "user", MessageKind::Text, "写一段", "[]", None),
        message(
            2,
            "assistant",
            MessageKind::ToolCall,
            "",
            r#"[{"id":"c1","name":"chapter_list","arguments":"{}"}]"#,
            None,
        ),
    ]);
    assert_eq!(past.len(), 1);
    assert_eq!(past[0].message_content, "写一段");
}

/// 任务的标识跟它要动的东西走：会话、章节、全局。
#[test]
fn job_tags_follow_their_target() {
    let chat = Job::Chat {
        work: 1,
        session: 3,
        agent: None,
        model: 1,
        allowlist: Vec::new(),
    };
    assert_eq!(chat.tag(), JobTag::Session(3));
    let action = Job::Action {
        work: 1,
        chapter: 5,
        kind: ActionKind::Polish,
        input: Box::new(ActionInput::default()),
        model: 1,
        strength: Strength::Medium,
    };
    assert_eq!(action.tag(), JobTag::Chapter(5));
    assert_eq!(Job::Dream { model: 1 }.tag(), JobTag::Global);
}

/// 取消标志按任务记：发起时登记，取消或结束后清掉。
#[test]
fn cancel_flags_are_tracked_per_job() {
    let tag = JobTag::Session(9001);
    register_cancel(tag);
    assert!(is_running(tag));
    cancel_job(tag);
    assert!(!is_running(tag));
    finish_job(tag);
    assert!(!is_running(tag));
    assert!(!register_cancel(tag).load(Ordering::Relaxed));
    finish_job(tag);
}

/// 审批：后台线程等界面的答复；界面关了按拒绝处理。
#[test]
fn a_responder_waits_for_the_decision_and_denies_when_the_channel_closes() {
    let (sender, jobs) = std::sync::mpsc::channel();
    set_sender(sender);
    let request = ApprovalRequest {
        call_id: "c1".to_owned(),
        tool_name: "chapter_update".to_owned(),
        effect: wink_agent::tools::Effect::Write,
        summary: "修改章节 1 的 正文".to_owned(),
        arguments: serde_json::json!({ "id": 1 }),
    };
    let worker = std::thread::spawn(move || {
        let mut responder = ChannelResponder;
        responder.ask(&request)
    });
    match jobs.recv().unwrap() {
        JobResult::Approval { request, answer } => {
            assert_eq!(request.tool_name, "chapter_update");
            answer.send(ApprovalDecision::AllowOnce).unwrap();
        }
        other => panic!("应收到审批请求：{other:?}"),
    }
    assert_eq!(worker.join().unwrap(), ApprovalDecision::AllowOnce);

    // 界面已经关闭（结果通道断开）：应答通道随之关闭，按拒绝处理。
    drop(jobs);
    let request = ApprovalRequest {
        call_id: "c2".to_owned(),
        tool_name: "chapter_update".to_owned(),
        effect: wink_agent::tools::Effect::Write,
        summary: String::new(),
        arguments: serde_json::Value::Null,
    };
    let mut responder = ChannelResponder;
    assert_eq!(responder.ask(&request), ApprovalDecision::Deny);
}
