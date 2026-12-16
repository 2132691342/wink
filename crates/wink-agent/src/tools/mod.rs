//! 模型可调用的工具：读作品库、写作品库、读技能与附件、抓取网页。
//! 每个工具是一个 [`ToolDef`] 加一个执行函数；[`all`] 列出内置工具，[`skill_tools`] 把技能变成动态工具，[`execute`] 执行调用。
//! 入参与返回的字段都带业务前缀，标识与路径类参数放最后；改章节正文会自动留版本快照，正文用 `read_offset` / `read_limit` 分页读。

mod args;
mod chapter;
mod character;
mod document;
mod entity;
mod foreshadow;
mod memory;
mod outline;
mod relation;
mod skill;
mod story;
mod task;
pub mod web;

use serde_json::{Value, json};
use wink_core::Id;
use wink_core::ai::Skill;
use wink_store::{Store, WorkDb};

/// 工具的效果级别，决定默认权限。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Effect {
    /// 只读。
    Read,
    /// 写入或修改。
    Write,
    /// 删除或不可逆的改动。
    Destructive,
}

impl Effect {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            Effect::Read => "读取",
            Effect::Write => "写入",
            Effect::Destructive => "删除",
        }
    }
}

/// 工具执行时的错误。文本会原样交回模型，让它自己纠正。
#[derive(Debug)]
pub enum ToolError {
    /// 参数不合法。
    Invalid(String),
    /// 找不到目标。
    NotFound(String),
    /// 权限被拒绝。
    Denied,
    /// 存储层错误。
    Store(wink_store::Error),
    /// 领域层错误。
    Core(wink_core::Error),
    /// 网络或文件错误。
    Io(String),
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ToolError::Invalid(reason) => write!(f, "参数不合法：{reason}"),
            ToolError::NotFound(what) => write!(f, "找不到：{what}"),
            ToolError::Denied => write!(f, "用户拒绝了这次操作"),
            ToolError::Store(error) => write!(f, "{error}"),
            ToolError::Core(error) => write!(f, "{error}"),
            ToolError::Io(reason) => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for ToolError {}

impl From<wink_store::Error> for ToolError {
    fn from(error: wink_store::Error) -> ToolError {
        ToolError::Store(error)
    }
}

impl From<wink_core::Error> for ToolError {
    fn from(error: wink_core::Error) -> ToolError {
        ToolError::Core(error)
    }
}

/// 工具的 `Result`。
pub type ToolResult<T, E = ToolError> = std::result::Result<T, E>;

/// 执行工具所需的上下文：全局库、作品库、当前会话。
pub struct ToolContext<'a> {
    /// 全局库。
    pub global_store: &'a Store,
    /// 作品库。
    pub work_db: &'a WorkDb,
    /// 当前会话（记忆的来源）。
    pub session_id: Option<Id>,
    /// 是否允许抓取网页。
    pub allow_web: bool,
}

/// 一个工具的定义。
#[derive(Debug, Clone)]
pub struct ToolDef {
    /// 名字、说明与参数 Schema。
    pub tool_spec: wink_core::chat::ToolSpec,
    /// 效果级别。
    pub tool_effect: Effect,
    /// 审批卡片上的一句话：这次调用即将做什么。
    pub tool_summary: fn(&Value) -> String,
}

impl ToolDef {
    /// 工具名。
    pub fn tool_name(&self) -> &str {
        &self.tool_spec.tool_name
    }

    /// 这次调用的摘要。
    pub fn describe(&self, args: &Value) -> String {
        (self.tool_summary)(args)
    }
}

/// 组装一个工具定义。
pub(crate) fn tool(
    tool_name: &str,
    tool_description: &str,
    effect: Effect,
    required: &[&str],
    properties: Value,
    tool_summary: fn(&Value) -> String,
) -> ToolDef {
    ToolDef {
        tool_spec: wink_core::chat::ToolSpec::object(tool_name, tool_description, required, properties),
        tool_effect: effect,
        tool_summary,
    }
}

/// 全部内置工具。
pub fn all() -> Vec<ToolDef> {
    let mut defs = Vec::new();
    defs.extend(chapter::defs());
    defs.extend(outline::defs());
    defs.extend(character::defs());
    defs.extend(entity::defs());
    defs.extend(relation::defs());
    defs.extend(foreshadow::defs());
    defs.extend(document::defs());
    defs.extend(story::defs());
    defs.extend(memory::defs());
    defs.extend(skill::defs());
    defs.extend(task::defs());
    defs.extend(web::defs());
    defs
}

/// 按名字找内置工具。
pub fn find(tool_name: &str) -> Option<ToolDef> {
    all().into_iter().find(|def| def.tool_name() == tool_name)
}

/// 技能变成的工具：调用 `skill_<调用名>` 即加载该技能的正文。
pub fn skill_tools(skills: &[Skill]) -> Vec<ToolDef> {
    skills
        .iter()
        .filter(|skill| skill.is_enabled && !skill.is_revoked)
        .map(|skill| {
            let tool_name = format!("skill_{}", skill.call_name);
            let tool_description = format!(
                "加载技能「{}」的完整规则。{} {}",
                skill.skill_name,
                skill.when_to_use,
                if skill.skill_references.is_empty() {
                    String::new()
                } else {
                    format!("另有 {} 份附件，可用 skill_reference_list 查看。", skill.skill_references.len())
                }
            );
            ToolDef {
                tool_spec: wink_core::chat::ToolSpec {
                    tool_name,
                    tool_description,
                    tool_parameters: json!({ "type": "object", "properties": {}, "required": [], "additionalProperties": false }),
                },
                tool_effect: Effect::Read,
                tool_summary: |_| "加载技能".to_owned(),
            }
        })
        .collect()
}

/// 执行一个工具调用，返回给模型看的 JSON 文本。
/// # Errors
/// 参数不合法、目标不存在，或存储失败。
pub fn execute(tool_name: &str, args: &Value, ctx: &ToolContext<'_>) -> ToolResult<String> {
    let output = match tool_name {
        "chapter_list" => chapter::chapter_list(ctx)?,
        "chapter_get" => chapter::chapter_get(args, ctx)?,
        "chapter_create" => chapter::chapter_create(args, ctx)?,
        "chapter_update" => chapter::chapter_update(args, ctx)?,
        "chapter_delete" => chapter::chapter_delete(args, ctx)?,
        "chapter_revisions" => chapter::chapter_revisions(args, ctx)?,
        "chapter_restore" => chapter::chapter_restore(args, ctx)?,
        "outline_get" => outline::outline_get(ctx)?,
        "outline_set" => outline::outline_set(args, ctx)?,
        "beat_upsert" => outline::beat_upsert(args, ctx)?,
        "character_list" => character::character_list(ctx)?,
        "character_get" => character::character_get(args, ctx)?,
        "character_upsert" => character::character_upsert(args, ctx)?,
        "character_delete" => character::character_delete(args, ctx)?,
        "entity_list" => entity::entity_list(args, ctx)?,
        "entity_get" => entity::entity_get(args, ctx)?,
        "entity_upsert" => entity::entity_upsert(args, ctx)?,
        "entity_delete" => entity::entity_delete(args, ctx)?,
        "relation_list" => relation::relation_list(args, ctx)?,
        "relation_upsert" => relation::relation_upsert(args, ctx)?,
        "relation_delete" => relation::relation_delete(args, ctx)?,
        "foreshadow_list" => foreshadow::foreshadow_list(args, ctx)?,
        "foreshadow_upsert" => foreshadow::foreshadow_upsert(args, ctx)?,
        "foreshadow_delete" => foreshadow::foreshadow_delete(args, ctx)?,
        "document_list" => document::document_list(ctx)?,
        "document_get" => document::document_get(args, ctx)?,
        "document_upsert" => document::document_upsert(args, ctx)?,
        "document_delete" => document::document_delete(args, ctx)?,
        "story_state" => story::story_state(args, ctx)?,
        "story_state_add" => story::story_state_add(args, ctx)?,
        "rule_list" => story::rule_list(ctx)?,
        "memory_list" => memory::memory_list(ctx)?,
        "memory_add" => memory::memory_add(args, ctx)?,
        "skill_list" => skill::skill_list(ctx)?,
        "skill_reference_list" => skill::skill_reference_list(args, ctx)?,
        "skill_reference_get" => skill::skill_reference_get(args, ctx)?,
        "task_create" => task::task_create(args, ctx)?,
        "task_list" => task::task_list(ctx)?,
        "task_update" => task::task_update(args, ctx)?,
        "tip_create" => task::tip_create(args, ctx)?,
        "web_fetch" => web::web_fetch(args, ctx)?,
        other => {
            if let Some(call_name) = other.strip_prefix("skill_") {
                skill::skill_load(call_name, ctx)?
            } else {
                return Err(ToolError::NotFound(format!("工具 {other}")));
            }
        }
    };
    Ok(output.to_string())
}
