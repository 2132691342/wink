//! 后台任务：会话历史还原，保证工具调用与结果成对发给供应商。

use crate::runner::history;
use wink_core::Id;
use wink_core::ai::{Message, MessageKind};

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

#[test]
fn history_pairs_tool_calls_and_drops_orphans() {
    // 空消息丢掉，只留用户与助手的正文。
    let past = history(&[
        message(1, "user", MessageKind::Text, "写一段", "[]", None),
        message(2, "assistant", MessageKind::Text, "好的", "[]", None),
        message(3, "user", MessageKind::Text, "   ", "[]", None),
    ]);
    assert_eq!(past.len(), 2);
    assert_eq!(
        (past[0].message_content.as_str(), past[1].message_content.as_str()),
        ("写一段", "好的")
    );

    // 工具调用与结果成对发出：转成统一的 ChatMessage 结构。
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
    assert_eq!(
        (
            past[1].tool_calls[0].tool_name.as_str(),
            past[2].message_role,
            past[2].tool_call_id.as_deref()
        ),
        ("chapter_list", wink_core::chat::ChatRole::Tool, Some("c1"))
    );

    // 没有结果的工具调用（中途取消）连调用一起丢掉，不能把半截工具调用发给供应商。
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
