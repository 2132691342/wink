//! 实体工具：物品、势力、生物、技能、地点的列表、读取、新建与修改、删除。

use serde_json::{Value, json};
use wink_core::model::EntityKind;

use super::args::{display_text, entity_kind, id_arg, id_text, opt_id, str_arg, string_list, upsert_verb};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 实体相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![
        tool(
            "entity_list",
            "列出物品、势力、生物、技能、地点等实体的摘要。可按种类筛选。",
            Effect::Read,
            &[],
            json!({ "entity_kind": { "type": "string", "enum": ["item", "faction", "creature", "skill", "location"], "description": "种类；省略则全部" } }),
            |args| match args.get("entity_kind").and_then(Value::as_str) {
                Some(entity_kind) => format!("列出{entity_kind}类实体"),
                None => "列出全部实体".to_owned(),
            },
        ),
        tool(
            "entity_get",
            "读取一个实体的完整设定。",
            Effect::Read,
            &["entity_id"],
            json!({ "entity_id": { "type": "integer", "description": "实体标识" } }),
            |args| format!("读取实体 {}", id_text(args, "entity_id")),
        ),
        tool(
            "entity_upsert",
            "新建或修改物品、势力、生物、技能、地点。省略 entity_id 则新建。entity_fields 里只写要改的字段：entity_summary、entity_detail、entity_tags、parent_id、entity_properties。",
            Effect::Write,
            &["entity_name", "entity_kind"],
            json!({
                "entity_name": { "type": "string" },
                "entity_kind": { "type": "string", "enum": ["item", "faction", "creature", "skill", "location"] },
                "entity_fields": { "type": "object", "additionalProperties": true },
                "entity_id": { "type": "integer", "description": "实体标识；省略则新建" },
            }),
            |args| {
                format!(
                    "{}实体「{}」",
                    upsert_verb(args, "entity_id"),
                    display_text(args, "entity_name")
                )
            },
        ),
        tool(
            "entity_delete",
            "删除一个实体（指向它的关系一并删除）。不可逆。",
            Effect::Destructive,
            &["entity_id"],
            json!({ "entity_id": { "type": "integer", "description": "实体标识" } }),
            |args| format!("删除实体 {}", id_text(args, "entity_id")),
        ),
    ]
}

/// 实体列表。
pub(crate) fn entity_list(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let entities = match args.get("entity_kind").and_then(Value::as_str) {
        Some(_) => ctx.work_db.entities_of(entity_kind(args, "entity_kind")?)?,
        None => ctx.work_db.entities()?,
    };
    Ok(json!({
        "entities": entities.iter().map(|entity| json!({
            "entity_id": entity.id,
            "entity_kind": entity.entity_kind,
            "entity_name": entity.entity_name,
            "entity_summary": entity.entity_summary,
            "parent_id": entity.parent_id,
            "entity_tags": entity.entity_tags,
        })).collect::<Vec<_>>()
    }))
}

/// 读取一个实体。
pub(crate) fn entity_get(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let entity_id = id_arg(args, "entity_id")?;
    let entity = ctx
        .work_db
        .entity(entity_id)?
        .ok_or_else(|| ToolError::NotFound(format!("实体 {entity_id}")))?;
    Ok(serde_json::to_value(&entity).map_err(wink_core::Error::from)?)
}

/// 新建或修改实体。
pub(crate) fn entity_upsert(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let entity_name = str_arg(args, "entity_name")?;
    let kind = entity_kind(args, "entity_kind")?;
    if kind == EntityKind::Character {
        return Err(ToolError::Invalid("人物请用 character_upsert".to_owned()));
    }
    let mut entity = match opt_id(args, "entity_id") {
        Some(entity_id) => ctx
            .work_db
            .entity(entity_id)?
            .ok_or_else(|| ToolError::NotFound(format!("实体 {entity_id}")))?,
        None => ctx.work_db.create_entity(kind, entity_name)?,
    };
    entity.entity_kind = kind;
    entity.entity_name = entity_name.trim().to_owned();
    if let Some(entity_fields) = args.get("entity_fields").filter(|fields| fields.is_object()) {
        let object = entity_fields.as_object().expect("已确认是对象");
        for (field_name, value) in object {
            if value.is_null() {
                continue;
            }
            match field_name.as_str() {
                "entity_summary" => entity.entity_summary = value.as_str().unwrap_or_default().to_owned(),
                "entity_detail" => entity.entity_detail = value.as_str().unwrap_or_default().to_owned(),
                "entity_tags" => entity.entity_tags = string_list(value),
                "parent_id" => entity.parent_id = value.as_i64(),
                "entity_properties" => entity.entity_properties = value.clone(),
                other => return Err(ToolError::Invalid(format!("实体没有字段 {other}"))),
            }
        }
    }
    ctx.work_db.update_entity(&entity)?;
    Ok(json!({ "entity_id": entity.id, "entity_kind": entity.entity_kind, "entity_name": entity.entity_name }))
}

/// 删除实体及其关系。
pub(crate) fn entity_delete(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let entity_id = id_arg(args, "entity_id")?;
    let entity = ctx
        .work_db
        .entity(entity_id)?
        .ok_or_else(|| ToolError::NotFound(format!("实体 {entity_id}")))?;
    ctx.work_db.delete_entity(entity_id)?;
    Ok(json!({ "deleted_entity_id": entity_id, "entity_name": entity.entity_name }))
}
