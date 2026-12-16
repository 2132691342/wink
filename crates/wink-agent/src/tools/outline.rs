//! 大纲与时间线节拍工具。

use serde_json::{Value, json};
use wink_core::model::Beat;

use super::args::{display_text, field_labels, opt_i64, opt_id, opt_str, present_keys, str_arg, upsert_verb};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 大纲与节拍相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![
        tool(
            "outline_get",
            "读取全书大纲（核心前提、主线目标、核心冲突、赌注、结局兑现、备注）和时间线节拍。",
            Effect::Read,
            &[],
            json!({}),
            |_| "读取全书大纲与节拍".to_owned(),
        ),
        tool(
            "outline_set",
            "修改全书大纲。只写要改的字段。",
            Effect::Write,
            &[],
            json!({
                "outline_premise": { "type": "string", "description": "核心前提" },
                "outline_goal": { "type": "string", "description": "主线目标" },
                "outline_conflict": { "type": "string", "description": "核心冲突" },
                "outline_stakes": { "type": "string", "description": "赌注" },
                "outline_payoff": { "type": "string", "description": "结局兑现" },
                "outline_remark": { "type": "string", "description": "备注" },
            }),
            |args| {
                let changed = present_keys(
                    args,
                    &[
                        "outline_premise",
                        "outline_goal",
                        "outline_conflict",
                        "outline_stakes",
                        "outline_payoff",
                        "outline_remark",
                    ],
                );
                format!("修改全书大纲的 {}", field_labels(&changed))
            },
        ),
        tool(
            "beat_upsert",
            "新建或修改时间线节拍。节拍按时间排列：时点、关联章节、目标、障碍、结果、预估章数。",
            Effect::Write,
            &["beat_timepoint"],
            json!({
                "beat_timepoint": { "type": "string", "description": "时点，如「第 3 年冬」" },
                "chapter_id": { "type": "integer" },
                "beat_goal": { "type": "string" },
                "beat_obstacle": { "type": "string" },
                "beat_result": { "type": "string" },
                "estimated_chapters": { "type": "integer", "minimum": 0 },
                "sort_order": { "type": "integer" },
                "beat_id": { "type": "integer", "description": "节拍标识；省略则新建" },
            }),
            |args| {
                format!(
                    "{}时间线节拍「{}」",
                    upsert_verb(args, "beat_id"),
                    display_text(args, "beat_timepoint")
                )
            },
        ),
    ]
}

/// 读取全书大纲与节拍。
pub(crate) fn outline_get(ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let outline = ctx.work_db.outline()?;
    let beats = ctx.work_db.beats()?;
    Ok(json!({ "outline": outline, "beats": beats }))
}

/// 保存全书大纲。
pub(crate) fn outline_set(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let mut outline = ctx.work_db.outline()?;
    let mut changed = Vec::new();
    for arg_key in [
        "outline_premise",
        "outline_goal",
        "outline_conflict",
        "outline_stakes",
        "outline_payoff",
        "outline_remark",
    ] {
        if let Some(value) = opt_str(args, arg_key) {
            match arg_key {
                "outline_premise" => outline.outline_premise = value.to_owned(),
                "outline_goal" => outline.outline_goal = value.to_owned(),
                "outline_conflict" => outline.outline_conflict = value.to_owned(),
                "outline_stakes" => outline.outline_stakes = value.to_owned(),
                "outline_payoff" => outline.outline_payoff = value.to_owned(),
                _ => outline.remark = value.to_owned(),
            }
            changed.push(arg_key);
        }
    }
    if changed.is_empty() {
        return Err(ToolError::Invalid("没有要修改的字段".to_owned()));
    }
    ctx.work_db.save_outline(&outline)?;
    Ok(json!({ "changed": changed }))
}

/// 新建或修改时间线节拍。
pub(crate) fn beat_upsert(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let beat_timepoint = str_arg(args, "beat_timepoint")?;
    let mut beat: Beat = match opt_id(args, "beat_id") {
        Some(beat_id) => ctx
            .work_db
            .beats()?
            .into_iter()
            .find(|beat| beat.id == beat_id)
            .ok_or_else(|| ToolError::NotFound(format!("节拍 {beat_id}")))?,
        None => ctx.work_db.create_beat(beat_timepoint, "")?,
    };
    beat.beat_timepoint = beat_timepoint.trim().to_owned();
    if let Some(value) = opt_id(args, "chapter_id") {
        beat.chapter_id = Some(value);
    }
    if let Some(value) = opt_str(args, "beat_goal") {
        beat.beat_goal = value.to_owned();
    }
    if let Some(value) = opt_str(args, "beat_obstacle") {
        beat.beat_obstacle = value.to_owned();
    }
    if let Some(value) = opt_str(args, "beat_result") {
        beat.beat_result = value.to_owned();
    }
    if let Some(value) = opt_i64(args, "estimated_chapters") {
        beat.estimated_chapters = value.max(0);
    }
    if let Some(value) = opt_i64(args, "sort_order") {
        beat.sort_order = value;
    }
    ctx.work_db.update_beat(&beat)?;
    Ok(json!({ "beat_id": beat.id, "beat_timepoint": beat.beat_timepoint }))
}
