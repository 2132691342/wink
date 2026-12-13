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

#[cfg(test)]
mod tests {
    use super::*;
    use wink_core::ai::{MemoryKind, Scope, SkillReference};
    use wink_core::model::{ChapterStatus, StoryState};
    use wink_store::{Paths, Store};

    struct Fixture {
        store: Store,
        db: WorkDb,
        work: Work,
        root: std::path::PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn fixture() -> Fixture {
        // 每个测试一个自己的目录：同一进程里的测试并行跑，共用目录会互相抢库。
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("wink-prompt-test-{}-{serial}", std::process::id()));
        let store = Store::open(Paths::new(&root)).unwrap();
        let work = store.create_work("剑与回响", "某人").unwrap();
        let db = store.open_work(work.id).unwrap();
        let work = store.work(work.id).unwrap().unwrap();
        Fixture { store, db, work, root }
    }

    fn skill(call_name: &str) -> Skill {
        Skill {
            id: 0,
            call_name: call_name.to_owned(),
            skill_name: "章节写作".to_owned(),
            when_to_use: "写正文时".to_owned(),
            skill_description: String::new(),
            skill_category: String::new(),
            skill_body: "正文".to_owned(),
            skill_references: vec![SkillReference {
                id: 0,
                skill_id: 0,
                reference_path: "density.md".to_owned(),
                reference_kind: wink_core::ai::ReferenceKind::Markdown,
                reference_content: "x".to_owned(),
                reference_size: 1,
            }],
            is_enabled: true,
            is_builtin: true,
            skill_version: 1,
            is_revoked: false,
            skill_source: String::new(),
            created_at: 0,
            created_by: String::new(),
            updated_at: 0,
            updated_by: String::new(),
            deleted_at: None,
            remark: String::new(),
        }
    }

    #[test]
    fn an_empty_workspace_still_yields_fragments_and_arbitration() {
        let fixture = fixture();
        let prompt = assemble(None, Some(&fixture.work), Some(&fixture.db), &PromptOptions::default()).unwrap();
        assert!(prompt.contains("核心规则"));
        assert!(prompt.contains("正文质量基线"));
        assert!(prompt.contains("事实仲裁"));
        assert!(prompt.contains("《剑与回响》"));
        assert!(prompt.contains("0 卷、0 章"));
        assert!(!prompt.contains("# 作品规则"));
        assert!(!prompt.contains("# 技能"));
        assert!(!prompt.contains("# 记忆"));
        assert!(!prompt.contains("# 故事进度"));
    }

    #[test]
    fn the_persona_comes_first_and_sections_are_separated_by_blank_lines() {
        let fixture = fixture();
        let agent = Agent {
            id: 1,
            agent_scope: Scope::Global,
            work_id: None,
            agent_name: "主笔".to_owned(),
            agent_description: String::new(),
            system_prompt: "你是主笔。".to_owned(),
            agent_role: wink_core::ai::AgentRole::Writer,
            is_enabled: true,
            model_id: None,
            tool_allowlist: vec![],
            is_builtin: true,
            agent_slug: "orchestrator".to_owned(),
            sort_order: 0,
            created_at: 0,
            created_by: String::new(),
            updated_at: 0,
            updated_by: String::new(),
            deleted_at: None,
            remark: String::new(),
        };
        let prompt = assemble(
            Some(&agent),
            Some(&fixture.work),
            Some(&fixture.db),
            &PromptOptions::default(),
        )
        .unwrap();
        assert!(prompt.starts_with("你是主笔。\n\n"));
        assert!(!prompt.contains("\n\n\n"));
    }

    #[test]
    fn rules_skills_memories_and_state_are_included_when_present() {
        let fixture = fixture();
        fixture.db.create_rule("不写破折号", "正文中不用「——」。").unwrap();
        fixture.db.create_rule("停用的规则", "不应出现").unwrap();
        let mut disabled = fixture
            .db
            .rules()
            .unwrap()
            .into_iter()
            .find(|rule| rule.rule_name == "停用的规则")
            .unwrap();
        disabled.is_enabled = false;
        fixture.db.update_rule(&disabled).unwrap();

        fixture.db.install_skill(&skill("chapter-writing"), true).unwrap();
        let mut off = skill("off");
        off.is_enabled = false;
        fixture.db.install_skill(&off, true).unwrap();
        fixture
            .db
            .add_memory(MemoryKind::Style, MemoryPriority::Core, "短句为主", None)
            .unwrap();
        fixture
            .db
            .add_memory(MemoryKind::Fact, MemoryPriority::Context, "上下文记忆不注入", None)
            .unwrap();
        fixture
            .db
            .add_story_state(None, "林渊得到断剑", &serde_json::json!({}))
            .unwrap();

        let prompt = assemble(None, Some(&fixture.work), Some(&fixture.db), &PromptOptions::default()).unwrap();
        assert!(prompt.contains("# 作品规则（硬约束）"));
        assert!(prompt.contains("不写破折号"));
        assert!(!prompt.contains("停用的规则"));
        assert!(prompt.contains("`skill_chapter-writing`（章节写作）：写正文时"));
        assert!(prompt.contains("另有 1 份附件"));
        assert!(!prompt.contains("skill_off"));
        assert!(prompt.contains("- [文风] 短句为主"));
        assert!(!prompt.contains("上下文记忆不注入"));
        assert!(prompt.contains("林渊得到断剑"));
    }

    #[test]
    fn options_switch_the_sections_off() {
        let fixture = fixture();
        fixture.db.create_rule("规则", "内容").unwrap();
        fixture.db.install_skill(&skill("chapter-writing"), true).unwrap();
        fixture
            .db
            .add_memory(MemoryKind::Style, MemoryPriority::Core, "短句", None)
            .unwrap();
        fixture
            .db
            .add_story_state(None, "进度", &serde_json::json!({}))
            .unwrap();

        let writing = assemble(None, Some(&fixture.work), Some(&fixture.db), &PromptOptions::writing()).unwrap();
        assert!(writing.contains("# 作品规则"));
        assert!(writing.contains("核心规则"));
        assert!(!writing.contains("# 作品\n"));
        assert!(!writing.contains("# 技能"));
        assert!(!writing.contains("# 记忆"));
        assert!(!writing.contains("# 故事进度"));

        let bare = assemble(None, Some(&fixture.work), Some(&fixture.db), &PromptOptions::bare()).unwrap();
        assert!(!bare.contains("核心规则"));
        assert!(!bare.contains("# 作品规则"));
        assert!(!bare.contains("# 作品\n"));
        assert!(bare.contains("事实仲裁"));

        let no_skills = PromptOptions {
            skills: false,
            ..PromptOptions::default()
        };
        let prompt = assemble(None, Some(&fixture.work), Some(&fixture.db), &no_skills).unwrap();
        assert!(!prompt.contains("# 技能"));
        assert!(prompt.contains("# 记忆"));
    }

    #[test]
    fn the_overview_counts_volumes_and_written_chapters() {
        let fixture = fixture();
        let volume = fixture
            .db
            .create_chapter(None, ChapterKind::Volume, "第一卷", None)
            .unwrap();
        let mut chapter = fixture
            .db
            .create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
            .unwrap();
        chapter.chapter_content = "一二三四五".to_owned();
        chapter.chapter_status = ChapterStatus::Done;
        fixture.db.update_chapter(&chapter).unwrap();
        fixture
            .db
            .create_chapter(Some(volume.id), ChapterKind::Chapter, "异变", None)
            .unwrap();

        let prompt = assemble(None, Some(&fixture.work), Some(&fixture.db), &PromptOptions::default()).unwrap();
        assert!(prompt.contains("1 卷、2 章，共 5 字。"), "{prompt}");
        assert!(prompt.contains("其中 1 章已有正文。"));
    }

    #[test]
    fn skill_index_and_memories_are_empty_without_usable_entries() {
        assert!(skill_index(&[]).is_none());
        let mut off = skill("off");
        off.is_enabled = false;
        assert!(skill_index(&[off]).is_none());
        assert!(core_memories(&[]).is_none());
        let context = Memory {
            id: 1,
            memory_scope: Scope::Work,
            work_id: Some(1),
            memory_kind: MemoryKind::Fact,
            memory_priority: MemoryPriority::Context,
            memory_content: "x".to_owned(),
            source_session_id: None,
            created_at: 0,
            created_by: String::new(),
            updated_at: 0,
            updated_by: String::new(),
            deleted_at: None,
            remark: String::new(),
        };
        assert!(core_memories(&[context]).is_none());
    }

    #[test]
    fn a_tool_allowlist_keeps_named_tools_and_namespaces() {
        let defs = tools::all();
        let total = defs.len();
        let filtered = filter_tools(defs.clone(), &["chapter".to_owned(), "outline_get".to_owned()]);
        assert!(filtered.len() < total);
        assert!(filtered.iter().any(|def| def.tool_name() == "chapter_update"));
        assert!(filtered.iter().any(|def| def.tool_name() == "outline_get"));
        assert!(!filtered.iter().any(|def| def.tool_name() == "character_list"));
        assert_eq!(filter_tools(defs.clone(), &[]).len(), total);
        assert!(filter_tools(defs, &["no_such_tool".to_owned()]).is_empty());
    }

    #[test]
    fn story_state_snaps_are_listed_newest_first() {
        let fixture = fixture();
        for i in 0..5 {
            let state = StoryState {
                id: i,
                chapter_id: None,
                state_summary: format!("第 {i} 份"),
                state_payload: serde_json::Value::Null,
                created_at: i,
            };
            fixture
                .db
                .add_story_state(state.chapter_id, &state.state_summary, &state.state_payload)
                .unwrap();
        }
        let prompt = assemble(None, Some(&fixture.work), Some(&fixture.db), &PromptOptions::default()).unwrap();
        assert!(prompt.contains("第 4 份"));
        assert!(prompt.contains("第 2 份"));
        assert!(!prompt.contains("第 1 份"));
        let _ = &fixture.store;
    }
}
