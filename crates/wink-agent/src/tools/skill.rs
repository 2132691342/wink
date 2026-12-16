//! 技能工具：技能索引、加载技能正文、按需读取附件。

use serde_json::{Value, json};
use wink_core::ai::Skill;

use super::args::{display_text, str_arg};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 技能相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![
        tool(
            "skill_list",
            "列出已安装的技能（AgentSkill）：调用名、何时使用。任务匹配某个技能时，先用对应的 skill_ 工具加载它。",
            Effect::Read,
            &[],
            json!({}),
            |_| "列出已安装的技能".to_owned(),
        ),
        tool(
            "skill_reference_list",
            "列出一个技能有哪些附件（references），按需读取，不一次性载入。",
            Effect::Read,
            &["call_name"],
            json!({ "call_name": { "type": "string", "description": "技能的调用名" } }),
            |args| format!("列出技能 {} 的附件", display_text(args, "call_name")),
        ),
        tool(
            "skill_reference_get",
            "读取一个技能的某份附件。",
            Effect::Read,
            &["call_name", "reference_path"],
            json!({
                "call_name": { "type": "string", "description": "技能的调用名" },
                "reference_path": { "type": "string", "description": "附件名，如 density.md" },
            }),
            |args| {
                format!(
                    "读取技能 {} 的附件 {}",
                    display_text(args, "call_name"),
                    display_text(args, "reference_path")
                )
            },
        ),
    ]
}

/// 按调用名找技能。
fn skill_by_call_name(call_name: &str, ctx: &ToolContext<'_>) -> ToolResult<Skill> {
    ctx.work_db
        .skill_by_call_name(call_name)?
        .ok_or_else(|| ToolError::NotFound(format!("技能 {call_name}")))
}

/// 技能列表。
pub(crate) fn skill_list(ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let skills = ctx.work_db.skills()?;
    Ok(json!({
        "skills": skills.iter().filter(|skill| skill.is_enabled && !skill.is_revoked).map(|skill| json!({
            "call_name": skill.call_name,
            "skill_name": skill.skill_name,
            "when_to_use": skill.when_to_use,
            "reference_count": skill.skill_references.len(),
        })).collect::<Vec<_>>()
    }))
}

/// 按调用名加载技能正文与附件清单。
pub(crate) fn skill_load(call_name: &str, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let skill = skill_by_call_name(call_name, ctx)?;
    if !skill.is_enabled || skill.is_revoked {
        return Err(ToolError::Invalid(format!("技能 {call_name} 已停用或已撤销")));
    }
    Ok(json!({
        "call_name": skill.call_name,
        "skill_name": skill.skill_name,
        "when_to_use": skill.when_to_use,
        "skill_body": skill.skill_body,
        "reference_paths": skill.skill_references.iter().map(|reference| reference.reference_path.clone()).collect::<Vec<_>>(),
    }))
}

/// 列出一个技能的附件。
pub(crate) fn skill_reference_list(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let call_name = str_arg(args, "call_name")?;
    let skill = skill_by_call_name(call_name, ctx)?;
    Ok(json!({
        "call_name": skill.call_name,
        "references": skill.skill_references.iter().map(|reference| json!({
            "reference_path": reference.reference_path,
            "reference_kind": reference.reference_kind,
            "reference_size": reference.reference_size,
        })).collect::<Vec<_>>()
    }))
}

/// 读取一份技能附件。
pub(crate) fn skill_reference_get(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let call_name = str_arg(args, "call_name")?;
    let reference_path = str_arg(args, "reference_path")?;
    let skill = skill_by_call_name(call_name, ctx)?;
    let reference = ctx
        .work_db
        .reference(skill.id, reference_path)?
        .ok_or_else(|| ToolError::NotFound(format!("技能 {call_name} 的附件 {reference_path}")))?;
    Ok(json!({
        "reference_path": reference.reference_path,
        "reference_kind": reference.reference_kind,
        "reference_content": reference.reference_content,
    }))
}
