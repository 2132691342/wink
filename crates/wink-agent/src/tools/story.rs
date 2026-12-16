//! 故事进度快照与作品规则工具。

use serde_json::{Value, json};

use super::args::{display_text, opt_i64, opt_id, str_arg};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 故事状态与规则相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![
        tool(
            "story_state",
            "读取最近的故事进度快照：人物状态、关系变化、活跃伏笔、新增事实。写作前先读它。",
            Effect::Read,
            &[],
            json!({ "read_limit": { "type": "integer", "description": "最多读几份快照，默认 3" } }),
            |_| "读取故事进度快照".to_owned(),
        ),
        tool(
            "story_state_add",
            "记一份故事进度快照（写后事实提取）：state_summary 一句话，state_payload 是结构化内容。只提取正文里的硬事实，不改写正文。",
            Effect::Write,
            &["state_summary"],
            json!({
                "state_summary": { "type": "string", "description": "一句话摘要" },
                "state_payload": { "type": "object", "description": "结构化内容：character_states、relation_changes、active_foreshadowings、new_facts、timeline", "additionalProperties": true },
                "chapter_id": { "type": "integer", "description": "提取自哪一章" },
            }),
            |args| format!("记一份故事进度快照：{}", display_text(args, "state_summary")),
        ),
        tool(
            "rule_list",
            "列出本作品的硬约束规则（AgentRules）。",
            Effect::Read,
            &[],
            json!({}),
            |_| "列出作品规则".to_owned(),
        ),
    ]
}

/// 读取最近的故事进度快照。
pub(crate) fn story_state(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let read_limit = opt_i64(args, "read_limit").unwrap_or(3).clamp(1, 20) as usize;
    let states = ctx.work_db.story_states(read_limit)?;
    Ok(json!({ "story_states": states }))
}

/// 追加一份故事进度快照。
pub(crate) fn story_state_add(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let state_summary = str_arg(args, "state_summary")?;
    let state_payload = args.get("state_payload").cloned().unwrap_or_else(|| json!({}));
    if !state_payload.is_object() {
        return Err(ToolError::Invalid("state_payload 必须是对象".to_owned()));
    }
    let state_id = ctx
        .work_db
        .add_story_state(opt_id(args, "chapter_id"), state_summary.trim(), &state_payload)?;
    Ok(json!({ "state_id": state_id }))
}

/// 列出作品级规则。
pub(crate) fn rule_list(ctx: &ToolContext<'_>) -> ToolResult<Value> {
    Ok(json!({ "rules": ctx.work_db.rules()? }))
}
