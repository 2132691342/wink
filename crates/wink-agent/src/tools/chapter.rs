//! 章节工具：章节树、章节读写、版本历史与回滚。

use serde_json::{Value, json};
use wink_core::model::{ChangeSource, Chapter, ChapterKind, ChapterStatus};

use super::args::{
    display_text, field_labels, id_arg, id_text, opt_bool, opt_i64, opt_id, opt_str, present_keys, str_arg,
};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 章节相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![
        tool(
            "chapter_list",
            "列出章节树（卷、章、番外）：标识、标题、字数、进度、张力。写作前先看结构。",
            Effect::Read,
            &[],
            json!({}),
            |_| "列出章节树".to_owned(),
        ),
        tool(
            "chapter_get",
            "读取一章：标题、章纲、细纲、正文、字数、进度、张力、情绪、事件。正文很长时用 read_offset/read_limit 分页（按字符）。",
            Effect::Read,
            &["chapter_id"],
            json!({
                "without_content": { "type": "boolean", "description": "只要章纲与元信息，不读正文" },
                "read_offset": { "type": "integer", "description": "正文的起始字符位置，从 0 起" },
                "read_limit": { "type": "integer", "description": "最多读多少个字符；省略则读全部" },
                "chapter_id": { "type": "integer", "description": "章节标识" },
            }),
            |args| format!("读取章节 {}", id_text(args, "chapter_id")),
        ),
        tool(
            "chapter_create",
            "新建卷、章或番外。章必须挂在某个卷下；没有卷时先建卷。",
            Effect::Write,
            &["chapter_title"],
            json!({
                "chapter_title": { "type": "string", "description": "标题" },
                "chapter_kind": { "type": "string", "enum": ["volume", "chapter", "extra"], "description": "种类，默认 chapter" },
                "parent_id": { "type": "integer", "description": "父卷的标识；章与番外必填" },
            }),
            |args| {
                format!(
                    "新建{}《{}》",
                    super::args::chapter_kind_text(args),
                    display_text(args, "chapter_title")
                )
            },
        ),
        tool(
            "chapter_update",
            "修改一章的标题、章纲、细纲、正文、进度、张力、情绪或事件。只写要改的字段。改正文会自动留一个版本快照。",
            Effect::Write,
            &["chapter_id"],
            json!({
                "chapter_title": { "type": "string" },
                "chapter_outline": { "type": "string", "description": "章纲：本章要发生什么" },
                "chapter_brief": { "type": "string", "description": "细纲：写作时的补充说明" },
                "chapter_content": { "type": "string", "description": "正文全文（替换原有正文）" },
                "chapter_status": { "type": "string", "enum": ["outline", "draft", "done"] },
                "chapter_tension": { "type": "integer", "minimum": 0, "maximum": 10, "description": "张力值 0–10" },
                "chapter_emotion": { "type": "string" },
                "chapter_events": { "type": "string", "description": "本章事件，按顺序" },
                "chapter_id": { "type": "integer", "description": "章节标识" },
            }),
            |args| {
                let changed = present_keys(
                    args,
                    &[
                        "chapter_title",
                        "chapter_outline",
                        "chapter_brief",
                        "chapter_content",
                        "chapter_status",
                        "chapter_tension",
                        "chapter_emotion",
                        "chapter_events",
                    ],
                );
                format!("修改章节 {} 的 {}", id_text(args, "chapter_id"), field_labels(&changed))
            },
        ),
        tool(
            "chapter_delete",
            "删除一章或一卷（连同它的子章节）。不可逆。",
            Effect::Destructive,
            &["chapter_id"],
            json!({ "chapter_id": { "type": "integer", "description": "章节标识" } }),
            |args| format!("删除章节 {}", id_text(args, "chapter_id")),
        ),
        tool(
            "chapter_revisions",
            "列出一章的版本历史（标识、来源、时间、字数）。",
            Effect::Read,
            &["chapter_id"],
            json!({ "chapter_id": { "type": "integer", "description": "章节标识" } }),
            |args| format!("查看章节 {} 的版本历史", id_text(args, "chapter_id")),
        ),
        tool(
            "chapter_restore",
            "把一章恢复到某个历史版本。当前内容会先留一个快照。",
            Effect::Destructive,
            &["chapter_id", "revision_id"],
            json!({
                "chapter_id": { "type": "integer", "description": "章节标识" },
                "revision_id": { "type": "integer", "description": "版本标识" },
            }),
            |args| {
                format!(
                    "把章节 {} 恢复到版本 {}",
                    id_text(args, "chapter_id"),
                    id_text(args, "revision_id")
                )
            },
        ),
    ]
}

/// 章节的摘要：列表里每章一条。
fn chapter_summary(chapter: &Chapter) -> Value {
    json!({
        "chapter_id": chapter.id,
        "parent_id": chapter.parent_id,
        "chapter_kind": chapter.chapter_kind,
        "chapter_title": chapter.chapter_title,
        "word_count": chapter.word_count,
        "chapter_status": chapter.chapter_status,
        "chapter_tension": chapter.chapter_tension,
        "chapter_emotion": chapter.chapter_emotion,
        "has_outline": !chapter.chapter_outline.is_empty(),
    })
}

/// 列出章节树。
pub(crate) fn chapter_list(ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let chapters = ctx.work_db.chapters()?;
    Ok(json!({ "chapters": chapters.iter().map(chapter_summary).collect::<Vec<_>>() }))
}

/// 读取一章，正文支持按字符偏移分页。
pub(crate) fn chapter_get(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let chapter_id = id_arg(args, "chapter_id")?;
    let chapter = ctx
        .work_db
        .chapter(chapter_id)?
        .ok_or_else(|| ToolError::NotFound(format!("章节 {chapter_id}")))?;
    let total = chapter.chapter_content.chars().count();
    let read_offset = opt_i64(args, "read_offset").unwrap_or(0).max(0) as usize;
    let read_offset = read_offset.min(total);
    let read_limit = opt_i64(args, "read_limit").map(|read_limit| read_limit.max(0) as usize);
    let without_content = opt_bool(args, "without_content").unwrap_or(false);
    let slice: String = if without_content {
        String::new()
    } else {
        chapter
            .chapter_content
            .chars()
            .skip(read_offset)
            .take(read_limit.unwrap_or(usize::MAX))
            .collect()
    };
    Ok(json!({
        "chapter_id": chapter.id,
        "parent_id": chapter.parent_id,
        "chapter_kind": chapter.chapter_kind,
        "chapter_title": chapter.chapter_title,
        "chapter_outline": chapter.chapter_outline,
        "chapter_brief": chapter.chapter_brief,
        "chapter_status": chapter.chapter_status,
        "chapter_tension": chapter.chapter_tension,
        "chapter_emotion": chapter.chapter_emotion,
        "chapter_events": chapter.chapter_events,
        "word_count": chapter.word_count,
        "content_offset": read_offset,
        "content_total_chars": total,
        "content_truncated": !without_content && read_offset + slice.chars().count() < total,
        "chapter_content": slice,
    }))
}

/// 新建卷、章或番外，校验父子关系。
pub(crate) fn chapter_create(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let chapter_title = str_arg(args, "chapter_title")?;
    let chapter_kind = match args.get("chapter_kind").and_then(Value::as_str).unwrap_or("chapter") {
        "volume" => ChapterKind::Volume,
        "chapter" => ChapterKind::Chapter,
        "extra" => ChapterKind::Extra,
        other => return Err(ToolError::Invalid(format!("未知的章节种类 {other}"))),
    };
    let parent_id = opt_id(args, "parent_id");
    if chapter_kind == ChapterKind::Volume && parent_id.is_some() {
        return Err(ToolError::Invalid("卷不能挂在别的节点下面".to_owned()));
    }
    if chapter_kind != ChapterKind::Volume {
        let parent_id =
            parent_id.ok_or_else(|| ToolError::Invalid("章与番外必须指定 parent_id（所在的卷）".to_owned()))?;
        let volume = ctx
            .work_db
            .chapter(parent_id)?
            .ok_or_else(|| ToolError::NotFound(format!("父卷 {parent_id}")))?;
        if volume.chapter_kind != ChapterKind::Volume {
            return Err(ToolError::Invalid(format!("父节点 {parent_id} 不是卷")));
        }
    }
    let chapter = ctx
        .work_db
        .create_chapter(parent_id, chapter_kind, chapter_title, None)?;
    Ok(json!({
        "chapter_id": chapter.id,
        "chapter_kind": chapter.chapter_kind,
        "chapter_title": chapter.chapter_title,
        "parent_id": chapter.parent_id,
    }))
}

/// 修改章节字段，改正文时先留版本快照。
pub(crate) fn chapter_update(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let chapter_id = id_arg(args, "chapter_id")?;
    let mut chapter = ctx
        .work_db
        .chapter(chapter_id)?
        .ok_or_else(|| ToolError::NotFound(format!("章节 {chapter_id}")))?;
    let mut changed = Vec::new();
    if let Some(value) = opt_str(args, "chapter_title") {
        chapter.chapter_title = value.trim().to_owned();
        changed.push("chapter_title");
    }
    if let Some(value) = opt_str(args, "chapter_outline") {
        chapter.chapter_outline = value.to_owned();
        changed.push("chapter_outline");
    }
    if let Some(value) = opt_str(args, "chapter_brief") {
        chapter.chapter_brief = value.to_owned();
        changed.push("chapter_brief");
    }
    if let Some(value) = opt_str(args, "chapter_content")
        && value != chapter.chapter_content
    {
        ctx.work_db.add_revision(
            chapter.id,
            &chapter.chapter_title,
            &chapter.chapter_content,
            ChangeSource::Ai,
        )?;
        chapter.chapter_content = value.to_owned();
        changed.push("chapter_content");
    }
    if let Some(value) = opt_str(args, "chapter_status") {
        chapter.chapter_status = match value {
            "outline" => ChapterStatus::Outline,
            "draft" => ChapterStatus::Draft,
            "done" => ChapterStatus::Done,
            other => return Err(ToolError::Invalid(format!("未知的进度 {other}"))),
        };
        changed.push("chapter_status");
    }
    if let Some(value) = opt_i64(args, "chapter_tension") {
        chapter.chapter_tension = value.clamp(0, 10);
        changed.push("chapter_tension");
    }
    if let Some(value) = opt_str(args, "chapter_emotion") {
        chapter.chapter_emotion = value.to_owned();
        changed.push("chapter_emotion");
    }
    if let Some(value) = opt_str(args, "chapter_events") {
        chapter.chapter_events = value.to_owned();
        changed.push("chapter_events");
    }
    if changed.is_empty() {
        return Err(ToolError::Invalid("没有要修改的字段".to_owned()));
    }
    // AI 改的稿：审计字段记下来，用户在版本历史里能分清哪些不是自己写的。
    chapter.updated_by = wink_core::Actor::Agent.label().to_owned();
    ctx.work_db.update_chapter(&chapter)?;
    let work_word_count = ctx.work_db.total_word_count()?;
    ctx.global_store.refresh_word_count(ctx.work_db.work_id())?;
    Ok(json!({
        "chapter_id": chapter.id,
        "changed": changed,
        "word_count": wink_core::text::stats(&chapter.chapter_content).words(),
        "work_word_count": work_word_count,
    }))
}

/// 删除章节，连带隐藏子章节。
pub(crate) fn chapter_delete(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let chapter_id = id_arg(args, "chapter_id")?;
    let chapter = ctx
        .work_db
        .chapter(chapter_id)?
        .ok_or_else(|| ToolError::NotFound(format!("章节 {chapter_id}")))?;
    ctx.work_db.delete_chapter(chapter_id)?;
    ctx.global_store.refresh_word_count(ctx.work_db.work_id())?;
    Ok(json!({ "deleted_chapter_id": chapter_id, "chapter_title": chapter.chapter_title }))
}

/// 列出章节的版本历史。
pub(crate) fn chapter_revisions(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let chapter_id = id_arg(args, "chapter_id")?;
    let revisions = ctx.work_db.revisions(chapter_id)?;
    Ok(json!({
        "revisions": revisions.iter().map(|revision| json!({
            "revision_id": revision.id,
            "change_source": revision.change_source,
            "created_at": revision.created_at,
            "word_count": wink_core::text::stats(&revision.revision_content).words(),
        })).collect::<Vec<_>>()
    }))
}

/// 把章节恢复到指定历史版本。
pub(crate) fn chapter_restore(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let chapter_id = id_arg(args, "chapter_id")?;
    let revision_id = id_arg(args, "revision_id")?;
    let chapter = ctx
        .work_db
        .restore_revision(chapter_id, revision_id)
        .map_err(|error| ToolError::Invalid(error.to_string()))?;
    ctx.global_store.refresh_word_count(ctx.work_db.work_id())?;
    Ok(json!({
        "chapter_id": chapter_id,
        "restored_from_revision_id": revision_id,
        "word_count": wink_core::text::stats(&chapter.chapter_content).words(),
    }))
}
