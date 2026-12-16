//! 设定与素材文档工具：文档树的列表、读取、新建与修改、删除。

use serde_json::{Value, json};

use super::args::{display_text, id_arg, id_text, opt_bool, opt_id, opt_str, str_arg, upsert_verb};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 文档相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![
        tool(
            "document_list",
            "列出设定与素材文档树（文件夹与文档的标识、标题、字数）。",
            Effect::Read,
            &[],
            json!({}),
            |_| "列出设定与素材文档".to_owned(),
        ),
        tool(
            "document_get",
            "读取一篇设定或素材文档的正文。",
            Effect::Read,
            &["document_id"],
            json!({ "document_id": { "type": "integer", "description": "文档标识" } }),
            |args| format!("读取文档 {}", id_text(args, "document_id")),
        ),
        tool(
            "document_upsert",
            "新建或修改设定、素材文档。省略 document_id 则新建。",
            Effect::Write,
            &["document_title"],
            json!({
                "document_title": { "type": "string" },
                "document_content": { "type": "string", "description": "Markdown 正文" },
                "parent_id": { "type": "integer", "description": "父文件夹；新建时有效" },
                "is_folder": { "type": "boolean", "description": "新建时是否为文件夹" },
                "document_id": { "type": "integer", "description": "文档标识；省略则新建" },
            }),
            |args| {
                format!(
                    "{}文档「{}」",
                    upsert_verb(args, "document_id"),
                    display_text(args, "document_title")
                )
            },
        ),
        tool(
            "document_delete",
            "删除一篇文档或文件夹（连同子文档）。不可逆。",
            Effect::Destructive,
            &["document_id"],
            json!({ "document_id": { "type": "integer", "description": "文档标识" } }),
            |args| format!("删除文档 {}", id_text(args, "document_id")),
        ),
    ]
}

/// 文档列表。
pub(crate) fn document_list(ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let documents = ctx.work_db.documents()?;
    Ok(json!({
        "documents": documents.iter().map(|document| json!({
            "document_id": document.id,
            "parent_id": document.parent_id,
            "is_folder": document.is_folder,
            "document_title": document.document_title,
            "chars": document.document_content.chars().count(),
        })).collect::<Vec<_>>()
    }))
}

/// 读取一篇设定文档。
pub(crate) fn document_get(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let document_id = id_arg(args, "document_id")?;
    let document = ctx
        .work_db
        .documents()?
        .into_iter()
        .find(|document| document.id == document_id)
        .ok_or_else(|| ToolError::NotFound(format!("文档 {document_id}")))?;
    Ok(serde_json::to_value(&document).map_err(wink_core::Error::from)?)
}

/// 新建或修改设定文档或文件夹。
pub(crate) fn document_upsert(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let document_title = str_arg(args, "document_title")?;
    let mut document = match opt_id(args, "document_id") {
        Some(document_id) => ctx
            .work_db
            .documents()?
            .into_iter()
            .find(|document| document.id == document_id)
            .ok_or_else(|| ToolError::NotFound(format!("文档 {document_id}")))?,
        None => ctx.work_db.create_document(
            opt_id(args, "parent_id"),
            opt_bool(args, "is_folder").unwrap_or(false),
            document_title,
        )?,
    };
    document.document_title = document_title.trim().to_owned();
    if let Some(value) = opt_str(args, "document_content") {
        document.document_content = value.to_owned();
    }
    ctx.work_db.update_document(&document)?;
    Ok(json!({ "document_id": document.id, "document_title": document.document_title }))
}

/// 删除文档或文件夹及其子项。
pub(crate) fn document_delete(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    let document_id = id_arg(args, "document_id")?;
    let document = ctx
        .work_db
        .documents()?
        .into_iter()
        .find(|document| document.id == document_id)
        .ok_or_else(|| ToolError::NotFound(format!("文档 {document_id}")))?;
    ctx.work_db.delete_document(document_id)?;
    Ok(json!({ "deleted_document_id": document_id, "document_title": document.document_title }))
}
