//! 人物工具：档案的列表、读取、新建与修改、删除。

use serde_json::{Value, json};
use wink_core::model::{BehaviorTag, Character};

use super::args::{display_text, id_arg, id_text, opt_id, str_arg, string_list, upsert_verb};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 人物档案可以写入的字段名，与 [`Character`] 的字段一致。
const CHARACTER_FIELDS: &str = "character_role、character_gender、character_identity、character_age、character_motive、\
    character_arc、character_appearance、character_biography、character_speech、character_personality、\
    character_behavior_tags、current_location、current_injuries、current_possessions、current_abilities、\
    current_emotion、current_goal、public_identity、knowledge_boundary、character_aliases、character_groups、first_chapter_id";

/// 人物相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![
        tool(
            "character_list",
            "列出人物档案的摘要：标识、姓名、定位、身份、当前状态。",
            Effect::Read,
            &[],
            json!({}),
            |_| "列出人物".to_owned(),
        ),
        tool(
            "character_get",
            "读取一个人物的完整档案：身份、动机、弧光、外貌、生平、说话方式、性格、行为标签、故事状态、别名。",
            Effect::Read,
            &["character_id"],
            json!({ "character_id": { "type": "integer", "description": "人物标识" } }),
            |args| format!("读取人物 {}", id_text(args, "character_id")),
        ),
        tool(
            "character_upsert",
            "新建或修改人物档案。省略 character_id 则新建。character_fields 里只写要改的字段，字段名与人物档案一致。",
            Effect::Write,
            &["character_name"],
            json!({
                "character_name": { "type": "string", "description": "姓名" },
                "character_fields": {
                    "type": "object",
                    "description": format!("要写入的字段：{CHARACTER_FIELDS}"),
                    "additionalProperties": true
                },
                "character_id": { "type": "integer", "description": "人物标识；省略则新建" },
            }),
            |args| {
                format!(
                    "{}人物「{}」",
                    upsert_verb(args, "character_id"),
                    display_text(args, "character_name")
                )
            },
        ),
        tool(
            "character_delete",
            "删除一个人物档案（指向他的关系一并删除）。不可逆。",
            Effect::Destructive,
            &["character_id"],
            json!({ "character_id": { "type": "integer", "description": "人物标识" } }),
            |args| format!("删除人物 {}", id_text(args, "character_id")),
        ),
    ]
}

/// 人物的摘要：列表里每人一条。
fn character_summary(character: &Character) -> Value {
    json!({
        "character_id": character.id,
        "character_name": character.character_name,
        "character_role": character.character_role,
        "character_identity": character.character_identity,
        "current_location": character.current_location,
        "current_emotion": character.current_emotion,
        "current_goal": character.current_goal,
        "character_aliases": character.character_aliases,
    })
}

/// 人物列表。
pub(crate) fn character_list(ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let characters = ctx.work_db.characters()?;
    Ok(json!({ "characters": characters.iter().map(character_summary).collect::<Vec<_>>() }))
}

/// 读取一个人物档案。
pub(crate) fn character_get(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let character_id = id_arg(args, "character_id")?;
    let character = ctx
        .work_db
        .character(character_id)?
        .ok_or_else(|| ToolError::NotFound(format!("人物 {character_id}")))?;
    Ok(serde_json::to_value(&character).map_err(wink_core::Error::from)?)
}

/// 新建或修改人物档案。
pub(crate) fn character_upsert(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let character_name = str_arg(args, "character_name")?;
    let mut character = match opt_id(args, "character_id") {
        Some(character_id) => ctx
            .work_db
            .character(character_id)?
            .ok_or_else(|| ToolError::NotFound(format!("人物 {character_id}")))?,
        None => ctx.work_db.create_character(character_name)?,
    };
    character.character_name = character_name.trim().to_owned();
    if let Some(character_fields) = args.get("character_fields").filter(|fields| fields.is_object()) {
        apply_character_fields(&mut character, character_fields)?;
    }
    ctx.work_db.update_character(&character)?;
    Ok(json!({ "character_id": character.id, "character_name": character.character_name }))
}

/// 把 `character_fields` 里的字段写进人物档案；未知的字段名报错，让模型自己纠正。
fn apply_character_fields(character: &mut Character, character_fields: &Value) -> ToolResult<()> {
    let object = character_fields
        .as_object()
        .ok_or_else(|| ToolError::Invalid("character_fields 必须是对象".to_owned()))?;
    for (field_name, value) in object {
        if value.is_null() {
            continue;
        }
        let text = value.as_str().unwrap_or_default().to_owned();
        match field_name.as_str() {
            "character_role" => character.character_role = text,
            "character_gender" => character.character_gender = text,
            "character_identity" => character.character_identity = text,
            "character_age" => character.character_age = text,
            "character_motive" => character.character_motive = text,
            "character_arc" => character.character_arc = text,
            "character_appearance" => character.character_appearance = text,
            "character_biography" => character.character_biography = text,
            "character_speech" => character.character_speech = text,
            "character_personality" => character.character_personality = text,
            "current_location" => character.current_location = text,
            "current_injuries" => character.current_injuries = text,
            "current_possessions" => character.current_possessions = text,
            "current_abilities" => character.current_abilities = text,
            "current_emotion" => character.current_emotion = text,
            "current_goal" => character.current_goal = text,
            "public_identity" => character.public_identity = text,
            "knowledge_boundary" => character.knowledge_boundary = text,
            "character_aliases" => character.character_aliases = string_list(value),
            "character_groups" => character.character_groups = string_list(value),
            "character_behavior_tags" => {
                character.character_behavior_tags = serde_json::from_value::<Vec<BehaviorTag>>(value.clone())
                    .map_err(|error| ToolError::Invalid(format!("character_behavior_tags 格式不对：{error}")))?;
            }
            "first_chapter_id" => character.first_chapter_id = value.as_i64(),
            other => return Err(ToolError::Invalid(format!("人物档案没有字段 {other}"))),
        }
    }
    Ok(())
}

/// 删除人物，连带隐藏其关系。
pub(crate) fn character_delete(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let character_id = id_arg(args, "character_id")?;
    let character = ctx
        .work_db
        .character(character_id)?
        .ok_or_else(|| ToolError::NotFound(format!("人物 {character_id}")))?;
    ctx.work_db.delete_character(character_id)?;
    Ok(json!({ "deleted_character_id": character_id, "character_name": character.character_name }))
}
