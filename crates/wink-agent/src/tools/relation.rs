//! 关系工具：实体之间关系的列表、新建与修改、删除。

use serde_json::{Value, json};
use wink_core::model::{EntityRef, Relation};

use super::args::{display_text, entity_kind, id_arg, id_text, opt_bool, opt_id, opt_str, str_arg, upsert_verb};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 关系相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![
        tool(
            "relation_list",
            "列出实体之间的关系（带依据与证据）。可按实体筛选。",
            Effect::Read,
            &[],
            json!({
                "active_only": { "type": "boolean", "description": "只要仍然生效的关系" },
                "entity_kind": { "type": "string", "enum": ["character", "item", "faction", "creature", "skill", "location"] },
                "entity_id": { "type": "integer" },
            }),
            |args| match (args.get("entity_kind").and_then(Value::as_str), args.get("entity_id")) {
                (Some(entity_kind), Some(entity_id)) => format!("列出与 {entity_kind} {entity_id} 相连的关系"),
                _ => "列出全部关系".to_owned(),
            },
        ),
        tool(
            "relation_upsert",
            "新建或修改一条关系。关系要有依据（relation_proof）和证据位置（relation_evidence），便于日后追溯。",
            Effect::Write,
            &["source_kind", "source_id", "target_kind", "target_id", "relation_name"],
            json!({
                "source_kind": { "type": "string", "enum": ["character", "item", "faction", "creature", "skill", "location"] },
                "target_kind": { "type": "string", "enum": ["character", "item", "faction", "creature", "skill", "location"] },
                "relation_name": { "type": "string", "description": "关系类型，如「师徒」「敌对」「持有」" },
                "relation_proof": { "type": "string", "description": "依据：为什么认为他们是这样" },
                "relation_evidence": { "type": "string", "description": "证据位置：章节与段落" },
                "established_chapter_id": { "type": "integer" },
                "is_active": { "type": "boolean", "description": "是否仍然生效" },
                "change_reason": { "type": "string", "description": "变更原因" },
                "source_id": { "type": "integer" },
                "target_id": { "type": "integer" },
                "relation_id": { "type": "integer", "description": "关系标识；省略则新建" },
            }),
            |args| {
                format!(
                    "{}关系：{} {} → {}",
                    upsert_verb(args, "relation_id"),
                    display_text(args, "relation_name"),
                    id_text(args, "source_id"),
                    id_text(args, "target_id")
                )
            },
        ),
        tool(
            "relation_delete",
            "删除一条关系。不可逆。",
            Effect::Destructive,
            &["relation_id"],
            json!({ "relation_id": { "type": "integer", "description": "关系标识" } }),
            |args| format!("删除关系 {}", id_text(args, "relation_id")),
        ),
    ]
}

/// 一条关系的完整视图：两端带上名字。
fn relation_view(relation: &Relation, ctx: &ToolContext<'_>) -> Value {
    json!({
        "relation_id": relation.id,
        "source": {
            "entity_kind": relation.source_ref.entity_kind,
            "entity_id": relation.source_ref.entity_id,
            "entity_name": ctx.work_db.entity_name(relation.source_ref).ok().flatten(),
        },
        "target": {
            "entity_kind": relation.target_ref.entity_kind,
            "entity_id": relation.target_ref.entity_id,
            "entity_name": ctx.work_db.entity_name(relation.target_ref).ok().flatten(),
        },
        "relation_name": relation.relation_name,
        "relation_proof": relation.relation_proof,
        "relation_evidence": relation.relation_evidence,
        "is_active": relation.is_active,
        "change_reason": relation.change_reason,
    })
}

/// 列出实体的关系。
pub(crate) fn relation_list(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let active_only = opt_bool(args, "active_only").unwrap_or(false);
    let relations = match (
        args.get("entity_kind").and_then(Value::as_str),
        opt_id(args, "entity_id"),
    ) {
        (Some(_), Some(entity_id)) => ctx
            .work_db
            .relations_of(EntityRef::new(entity_kind(args, "entity_kind")?, entity_id))?,
        (Some(_), None) => {
            return Err(ToolError::Invalid(
                "按实体筛选时需要同时给出 entity_kind 和 entity_id".to_owned(),
            ));
        }
        _ => ctx.work_db.relations(active_only)?,
    };
    Ok(json!({ "relations": relations.iter().map(|relation| relation_view(relation, ctx)).collect::<Vec<_>>() }))
}

/// 新建或修改关系，校验两端存在。
pub(crate) fn relation_upsert(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let source = EntityRef::new(entity_kind(args, "source_kind")?, id_arg(args, "source_id")?);
    let target = EntityRef::new(entity_kind(args, "target_kind")?, id_arg(args, "target_id")?);
    let relation_name = str_arg(args, "relation_name")?;
    for reference in [source, target] {
        if ctx.work_db.entity_name(reference)?.is_none() {
            return Err(ToolError::NotFound(format!(
                "{} {}",
                reference.entity_kind.key(),
                reference.entity_id
            )));
        }
    }
    let mut relation = match opt_id(args, "relation_id") {
        Some(relation_id) => ctx
            .work_db
            .relation(relation_id)?
            .ok_or_else(|| ToolError::NotFound(format!("关系 {relation_id}")))?,
        None => ctx.work_db.create_relation(source, target, relation_name)?,
    };
    relation.source_ref = source;
    relation.target_ref = target;
    relation.relation_name = relation_name.trim().to_owned();
    if let Some(value) = opt_str(args, "relation_proof") {
        relation.relation_proof = value.to_owned();
    }
    if let Some(value) = opt_str(args, "relation_evidence") {
        relation.relation_evidence = value.to_owned();
    }
    if let Some(value) = opt_id(args, "established_chapter_id") {
        relation.established_chapter_id = Some(value);
    }
    if let Some(value) = opt_bool(args, "is_active") {
        relation.is_active = value;
    }
    if let Some(value) = opt_str(args, "change_reason") {
        relation.change_reason = value.to_owned();
    }
    ctx.work_db.update_relation(&relation)?;
    Ok(json!({ "relation_id": relation.id, "relation_name": relation.relation_name }))
}

/// 删除一条关系。
pub(crate) fn relation_delete(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let relation_id = id_arg(args, "relation_id")?;
    ctx.work_db
        .relation(relation_id)?
        .ok_or_else(|| ToolError::NotFound(format!("关系 {relation_id}")))?;
    ctx.work_db.delete_relation(relation_id)?;
    Ok(json!({ "deleted_relation_id": relation_id }))
}
