//! 记忆工具：列出与本作品有关的记忆，记一条长期记忆。

use serde_json::{Value, json};
use wink_core::ai::{MemoryKind, MemoryPriority};

use super::args::{display_text, str_arg};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 记忆相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![
        tool(
            "memory_list",
            "列出与本作品有关的记忆：偏好、事实、决策、文风、世界观、人物。",
            Effect::Read,
            &[],
            json!({}),
            |_| "列出记忆".to_owned(),
        ),
        tool(
            "memory_add",
            "记一条长期记忆：用户的写作偏好、已做的决定、世界观事实等。内容要具体、可复用。",
            Effect::Write,
            &["memory_content"],
            json!({
                "memory_content": { "type": "string" },
                "memory_kind": { "type": "string", "enum": ["preference", "fact", "decision", "style", "world", "character"] },
                "memory_priority": { "type": "string", "enum": ["core", "context"], "description": "core 每次都注入；context 按需" },
            }),
            |args| format!("记一条记忆：{}", display_text(args, "memory_content")),
        ),
    ]
}

/// 列出作品记忆。
pub(crate) fn memory_list(ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let memories = ctx.work_db.memories()?;
    Ok(json!({
        "memories": memories.iter().map(|memory| json!({
            "memory_id": memory.id,
            "memory_kind": memory.memory_kind,
            "memory_priority": memory.memory_priority,
            "memory_content": memory.memory_content,
        })).collect::<Vec<_>>()
    }))
}

/// 记一条作品记忆，重复内容不新增。
pub(crate) fn memory_add(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let memory_content = str_arg(args, "memory_content")?;
    let memory_kind = match args.get("memory_kind").and_then(Value::as_str).unwrap_or("fact") {
        "preference" => MemoryKind::Preference,
        "fact" => MemoryKind::Fact,
        "decision" => MemoryKind::Decision,
        "style" => MemoryKind::Style,
        "world" => MemoryKind::World,
        "character" => MemoryKind::Character,
        other => return Err(ToolError::Invalid(format!("未知的记忆分类 {other}"))),
    };
    let memory_priority = match args.get("memory_priority").and_then(Value::as_str).unwrap_or("context") {
        "core" => MemoryPriority::Core,
        "context" => MemoryPriority::Context,
        other => return Err(ToolError::Invalid(format!("未知的记忆优先级 {other}"))),
    };
    match ctx
        .work_db
        .add_memory(memory_kind, memory_priority, memory_content, ctx.session_id)?
    {
        Some(memory_id) => Ok(json!({ "memory_id": memory_id, "stored": true })),
        None => Ok(json!({ "stored": false, "reason": "内容为空或已有相同的记忆" })),
    }
}
