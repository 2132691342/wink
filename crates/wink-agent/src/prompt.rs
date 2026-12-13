//! 系统提示的组装。各段以空行分隔，顺序固定：智能体人格、共享提示片段、作品概况、作品规则、技能索引、
//! 核心记忆、故事状态、事实仲裁。段落的取舍由 [`PromptOptions`] 决定：快捷动作只要片段和规则。

use wink_core::ai::{Agent, Memory, MemoryPriority, Skill};
use wink_core::model::{ChapterKind, Work};
use wink_store::WorkDb;

use crate::Result;
use crate::builtin;
use crate::permission::namespace;
use crate::tools;

/// 一次组装的输入。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptOptions {
    /// 是否带共享提示片段（核心规则与正文质量基线）。
    pub fragments: bool,
    /// 是否带作品概况。
    pub work_overview: bool,
    /// 是否带作品规则（硬约束）。
    pub rules: bool,
    /// 是否带技能索引。
    pub skills: bool,
    /// 是否带核心记忆。
    pub memories: bool,
    /// 是否带故事状态快照。
    pub story_state: bool,
}

impl Default for PromptOptions {
    fn default() -> PromptOptions {
        PromptOptions {
            fragments: true,
            work_overview: true,
            rules: true,
            skills: true,
            memories: true,
            story_state: true,
        }
    }
}

impl PromptOptions {
    /// 写正文或改文字的快捷动作：只要质量基线和作品规则。
    pub fn writing() -> PromptOptions {
        PromptOptions {
            fragments: true,
            work_overview: false,
            rules: true,
            skills: false,
            memories: false,
            story_state: false,
        }
    }

    /// 只要人格，不带任何作品上下文。
    pub fn bare() -> PromptOptions {
        PromptOptions {
            fragments: false,
            work_overview: false,
            rules: false,
            skills: false,
            memories: false,
            story_state: false,
        }
    }
}

/// 组装系统提示。
/// # Errors
/// 读取作品库失败。
pub fn assemble(
    agent: Option<&Agent>,
    work: Option<&Work>,
    db: Option<&WorkDb>,
    options: &PromptOptions,
) -> Result<String> {
    let mut sections: Vec<String> = Vec::new();
    if let Some(agent) = agent.filter(|agent| !agent.system_prompt.trim().is_empty()) {
        sections.push(agent.system_prompt.trim().to_owned());
    }
    if options.fragments {
        sections.extend(builtin::fragments().iter().map(|fragment| fragment.to_string()));
    }
    if let Some(work) = work.filter(|_| options.work_overview) {
        sections.push(work_overview(work, db)?);
    }
    if let Some(db) = db {
        if options.rules
            && let Some(rules) = rules(db)?
        {
            sections.push(rules);
        }
        if options.skills
            && let Some(index) = skill_index(&db.skills()?)
        {
            sections.push(index);
        }
        if options.memories
            && let Some(memories) = core_memories(&db.memories()?)
        {
            sections.push(memories);
        }
        if options.story_state
            && let Some(state) = story_state(db)?
        {
            sections.push(state);
        }
    }
    sections.push(builtin::ARBITRATION.to_owned());
    Ok(sections.join("\n\n"))
}

/// 作品概况一段。
/// # Errors
/// 读取作品库失败。
fn work_overview(work: &Work, db: Option<&WorkDb>) -> Result<String> {
    let mut out = format!("# 作品\n\n书名：《{}》", work.work_title);
    if !work.author_name.is_empty() {
        out.push_str(&format!("\n作者：{}", work.author_name));
    }
    if !work.work_category.is_empty() {
        out.push_str(&format!("\n分类：{}", work.work_category));
    }
    if !work.work_tags.is_empty() {
        out.push_str(&format!("\n标签：{}", work.work_tags.join("、")));
    }
    if !work.work_synopsis.trim().is_empty() {
        out.push_str(&format!("\n简介：{}", work.work_synopsis.trim()));
    }
    if let Some(db) = db {
        let chapters = db.chapters()?;
        let volumes = chapters
            .iter()
            .filter(|chapter| chapter.chapter_kind == ChapterKind::Volume)
            .count();
        let written = chapters
            .iter()
            .filter(|chapter| chapter.chapter_kind != ChapterKind::Volume && chapter.word_count > 0)
            .count();
        out.push_str(&format!(
            "\n结构：{} 卷、{} 章，共 {} 字。",
            volumes,
            chapters.len() - volumes,
            db.total_word_count()?
        ));
        if written > 0 {
            out.push_str(&format!("其中 {written} 章已有正文。"));
        }
        out.push_str("\n章节树、章纲与正文请用工具读取，不要凭记忆作答。");
    }
    Ok(out)
}

/// 作品规则一段；没有启用的规则时返回 `None`。
/// # Errors
/// 读取作品库失败。
fn rules(db: &WorkDb) -> Result<Option<String>> {
    let rules: Vec<_> = db.rules()?.into_iter().filter(|rule| rule.is_enabled).collect();
    if rules.is_empty() {
        return Ok(None);
    }
    let mut out = String::from("# 作品规则（硬约束）\n\n以下规则在任何情况下都不得违反：\n");
    for rule in rules {
        out.push_str(&format!("\n## {}\n\n{}\n", rule.rule_name, rule.rule_content.trim()));
    }
    Ok(Some(out))
}

/// 技能索引一段：只列调用名和何时使用，正文按需加载。
pub fn skill_index(skills: &[Skill]) -> Option<String> {
    let usable: Vec<&Skill> = skills
        .iter()
        .filter(|skill| skill.is_enabled && !skill.is_revoked)
        .collect();
    if usable.is_empty() {
        return None;
    }
    let mut out = String::from(
        "# 技能（AgentSkill）\n\n下面是可用的技能。任务与某条「何时使用」相符时，先调用对应的工具加载它的完整规则，再照着做。\n",
    );
    for skill in usable {
        out.push_str(&format!(
            "\n- `skill_{}`（{}）：{}",
            skill.call_name, skill.skill_name, skill.when_to_use
        ));
        if !skill.skill_references.is_empty() {
            out.push_str(&format!(" 另有 {} 份附件。", skill.skill_references.len()));
        }
    }
    out.push_str("\n\n加载后如需附件，用 skill_reference_list 与 skill_reference_get 按需读取，不要一次读完。");
    Some(out)
}

/// 核心记忆一段。
pub fn core_memories(memories: &[Memory]) -> Option<String> {
    let core: Vec<&Memory> = memories
        .iter()
        .filter(|memory| memory.memory_priority == MemoryPriority::Core)
        .collect();
    if core.is_empty() {
        return None;
    }
    let mut out = String::from("# 记忆\n\n用户确认过的偏好与决定：\n");
    for memory in core {
        out.push_str(&format!(
            "\n- [{}] {}",
            memory.memory_kind.label(),
            memory.memory_content
        ));
    }
    Some(out)
}

/// 最近几份故事状态快照的摘要。
/// # Errors
/// 读取作品库失败。
fn story_state(db: &WorkDb) -> Result<Option<String>> {
    let states = db.story_states(3)?;
    if states.is_empty() {
        return Ok(None);
    }
    let mut out = String::from(
        "# 故事进度\n\n以下是最近几章写完后提取的硬事实。写作前以它为连续性基线；需要细节时用 story_state 工具读取。\n",
    );
    for state in states {
        out.push_str(&format!("\n- {}", state.state_summary));
    }
    Ok(Some(out))
}

/// 工具白名单：空表示允许全部；否则只保留名字在白名单里的工具。
pub fn filter_tools(defs: Vec<tools::ToolDef>, allow: &[String]) -> Vec<tools::ToolDef> {
    if allow.is_empty() {
        return defs;
    }
    defs.into_iter()
        .filter(|def| {
            allow
                .iter()
                .any(|allowed| allowed == def.tool_name() || allowed == namespace(def.tool_name()))
        })
        .collect()
}
