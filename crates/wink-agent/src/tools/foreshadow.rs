//! 伏笔工具：伏笔账本的列表、新建与修改、删除。

use serde_json::{Value, json};
use wink_core::model::{ForeshadowStatus, Foreshadowing};

use super::args::{display_text, id_arg, id_text, opt_id, opt_str, str_arg, upsert_verb};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 伏笔相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![
        tool(
            "foreshadow_list",
            "列出伏笔账本：待埋、已埋、已兑、废弃，以及铺垫与兑现的章节。",
            Effect::Read,
            &[],
            json!({ "foreshadow_status": { "type": "string", "enum": ["pending", "planted", "paid", "dropped"], "description": "状态；省略则全部" } }),
            |args| match args.get("foreshadow_status").and_then(Value::as_str) {
                Some(foreshadow_status) => format!("列出状态为 {foreshadow_status} 的伏笔"),
                None => "列出全部伏笔".to_owned(),
            },
        ),
        tool(
            "foreshadow_upsert",
            "新建或修改一条伏笔：铺垫内容、兑现内容、铺垫章节、兑现章节、状态。",
            Effect::Write,
            &["foreshadow_title"],
            json!({
                "foreshadow_title": { "type": "string" },
                "foreshadow_setup": { "type": "string", "description": "铺垫内容" },
                "foreshadow_payoff": { "type": "string", "description": "兑现内容" },
                "setup_chapter_id": { "type": "integer" },
                "payoff_chapter_id": { "type": "integer" },
                "foreshadow_status": { "type": "string", "enum": ["pending", "planted", "paid", "dropped"] },
                "remark": { "type": "string" },
                "foreshadow_id": { "type": "integer", "description": "伏笔标识；省略则新建" },
            }),
            |args| {
                format!(
                    "{}伏笔「{}」",
                    upsert_verb(args, "foreshadow_id"),
                    display_text(args, "foreshadow_title")
                )
            },
        ),
        tool(
            "foreshadow_delete",
            "删除一条伏笔。不可逆。",
            Effect::Destructive,
            &["foreshadow_id"],
            json!({ "foreshadow_id": { "type": "integer", "description": "伏笔标识" } }),
            |args| format!("删除伏笔 {}", id_text(args, "foreshadow_id")),
        ),
    ]
}

/// 伏笔列表。
pub(crate) fn foreshadow_list(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let all = ctx.work_db.foreshadowings()?;
    let foreshadow_status = args.get("foreshadow_status").and_then(Value::as_str);
    let items: Vec<&Foreshadowing> = all
        .iter()
        .filter(|item| {
            foreshadow_status.is_none_or(|foreshadow_status| {
                serde_json::to_value(item.foreshadow_status)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_owned))
                    .as_deref()
                    == Some(foreshadow_status)
            })
        })
        .collect();
    Ok(json!({ "foreshadowings": items }))
}

/// 新建或修改伏笔。
pub(crate) fn foreshadow_upsert(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let foreshadow_title = str_arg(args, "foreshadow_title")?;
    let mut item = match opt_id(args, "foreshadow_id") {
        Some(foreshadow_id) => ctx
            .work_db
            .foreshadowing(foreshadow_id)?
            .ok_or_else(|| ToolError::NotFound(format!("伏笔 {foreshadow_id}")))?,
        None => ctx.work_db.create_foreshadowing(foreshadow_title, "")?,
    };
    item.foreshadow_title = foreshadow_title.trim().to_owned();
    if let Some(value) = opt_str(args, "foreshadow_setup") {
        item.foreshadow_setup = value.to_owned();
    }
    if let Some(value) = opt_str(args, "foreshadow_payoff") {
        item.foreshadow_payoff = value.to_owned();
    }
    if let Some(value) = opt_id(args, "setup_chapter_id") {
        item.setup_chapter_id = Some(value);
    }
    if let Some(value) = opt_id(args, "payoff_chapter_id") {
        item.payoff_chapter_id = Some(value);
    }
    if let Some(value) = opt_str(args, "foreshadow_status") {
        item.foreshadow_status = match value {
            "pending" => ForeshadowStatus::Pending,
            "planted" => ForeshadowStatus::Planted,
            "paid" => ForeshadowStatus::Paid,
            "dropped" => ForeshadowStatus::Dropped,
            other => return Err(ToolError::Invalid(format!("未知的伏笔状态 {other}"))),
        };
    }
    if let Some(value) = opt_str(args, "remark") {
        item.remark = value.to_owned();
    }
    ctx.work_db.update_foreshadowing(&item)?;
    Ok(
        json!({ "foreshadow_id": item.id, "foreshadow_title": item.foreshadow_title, "foreshadow_status": item.foreshadow_status }),
    )
}

/// 删除一条伏笔。
pub(crate) fn foreshadow_delete(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let foreshadow_id = id_arg(args, "foreshadow_id")?;
    let item = ctx
        .work_db
        .foreshadowing(foreshadow_id)?
        .ok_or_else(|| ToolError::NotFound(format!("伏笔 {foreshadow_id}")))?;
    ctx.work_db.delete_foreshadowing(foreshadow_id)?;
    Ok(json!({ "deleted_foreshadow_id": foreshadow_id, "foreshadow_title": item.foreshadow_title }))
}
