//! 创作待办与灵感工具。

use serde_json::{Value, json};
use wink_core::model::{TaskSource, TaskStatus};

use super::args::{display_text, id_arg, id_text, str_arg};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 待办与灵感相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![
        tool(
            "task_create",
            "新建一条创作待办。",
            Effect::Write,
            &["task_title"],
            json!({ "task_title": { "type": "string" } }),
            |args| format!("新建待办「{}」", display_text(args, "task_title")),
        ),
        tool(
            "task_list",
            "列出创作待办。",
            Effect::Read,
            &[],
            json!({}),
            |_| "列出待办".to_owned(),
        ),
        tool(
            "task_update",
            "修改一条待办的状态。",
            Effect::Write,
            &["task_id", "task_status"],
            json!({
                "task_status": { "type": "string", "enum": ["todo", "doing", "done"] },
                "task_id": { "type": "integer" },
            }),
            |args| {
                format!(
                    "把待办 {} 标为 {}",
                    id_text(args, "task_id"),
                    display_text(args, "task_status")
                )
            },
        ),
        tool(
            "tip_create",
            "记一条灵感。",
            Effect::Write,
            &["tip_content"],
            json!({ "tip_content": { "type": "string" } }),
            |args| format!("记一条灵感：{}", display_text(args, "tip_content")),
        ),
    ]
}

/// 新建一条创作待办。
pub(crate) fn task_create(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let task_title = str_arg(args, "task_title")?;
    let task = ctx.work_db.create_task(task_title, TaskSource::Ai)?;
    Ok(json!({ "task_id": task.id, "task_title": task.task_title }))
}

/// 列出创作待办。
pub(crate) fn task_list(ctx: &ToolContext<'_>) -> ToolResult<Value> {
    Ok(json!({ "tasks": ctx.work_db.tasks()? }))
}

/// 修改待办状态。
pub(crate) fn task_update(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let task_id = id_arg(args, "task_id")?;
    let task_status = match str_arg(args, "task_status")? {
        "todo" => TaskStatus::Todo,
        "doing" => TaskStatus::Doing,
        "done" => TaskStatus::Done,
        other => return Err(ToolError::Invalid(format!("未知的待办状态 {other}"))),
    };
    ctx.work_db.set_task_status(task_id, task_status)?;
    Ok(json!({ "task_id": task_id, "task_status": task_status }))
}

/// 记录一条灵感。
pub(crate) fn tip_create(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let tip_content = str_arg(args, "tip_content")?;
    let tip = ctx.work_db.create_tip(tip_content)?;
    Ok(json!({ "tip_id": tip.id }))
}
