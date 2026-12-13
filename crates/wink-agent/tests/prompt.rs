//! 系统提示的组装。
//!
//! 提示是模型唯一的上下文来源，所以顺序与取舍都是有意定的：
//! 人格在前、作品上下文居中、事实仲裁垫底。

mod support;

use support::Fixture;

use wink_agent::prompt::{PromptOptions, assemble, core_memories, filter_tools, skill_index};
use wink_agent::tools;
use wink_core::ai::{
    Agent, AgentRole, Memory, MemoryKind, MemoryPriority, ReferenceKind, Scope, Skill, SkillReference,
};
use wink_core::model::{ChapterKind, ChapterStatus};

/// 一个智能体人格。
fn agent(name: &str) -> Agent {
    Agent {
        id: 0,
        agent_scope: Scope::Global,
        work_id: None,
        agent_name: name.to_owned(),
        agent_description: String::new(),
        system_prompt: format!("你是{name}。"),
        agent_role: AgentRole::Writer,
        is_enabled: true,
        model_id: None,
        tool_allowlist: vec![],
        is_builtin: false,
        agent_slug: name.to_owned(),
        sort_order: 0,
        created_at: 0,
        created_by: String::new(),
        updated_at: 0,
        updated_by: String::new(),
        deleted_at: None,
        remark: String::new(),
    }
}

/// 一个技能。
fn skill(call_name: &str, when_to_use: &str) -> Skill {
    Skill {
        id: 0,
        call_name: call_name.to_owned(),
        skill_name: "章节写作".to_owned(),
        when_to_use: when_to_use.to_owned(),
        skill_description: String::new(),
        skill_category: String::new(),
        skill_body: "正文".to_owned(),
        skill_references: vec![SkillReference {
            id: 0,
            skill_id: 0,
            reference_path: "density.md".to_owned(),
            reference_kind: ReferenceKind::Markdown,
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

/// 记忆。
fn memory(priority: MemoryPriority, content: &str) -> Memory {
    Memory {
        id: 0,
        memory_scope: Scope::Work,
        work_id: None,
        memory_kind: MemoryKind::Style,
        memory_priority: priority,
        memory_content: content.to_owned(),
        source_session_id: None,
        created_at: 0,
        created_by: String::new(),
        updated_at: 0,
        updated_by: String::new(),
        deleted_at: None,
        remark: String::new(),
    }
}

/// 空的作品库也要给得出提示：共享片段与事实仲裁永远在。
#[test]
fn an_empty_workspace_still_yields_fragments_and_arbitration() {
    let fixture = Fixture::new();
    let prompt = assemble(None, None, Some(&fixture.db), &PromptOptions::default()).unwrap();
    assert!(prompt.contains("# 核心规则"));
    assert!(prompt.contains("# 事实仲裁"));
}

/// 人格排在最前，各段之间空行分隔。
#[test]
fn the_persona_comes_first_and_sections_are_separated_by_blank_lines() {
    let fixture = Fixture::new();
    let prompt = assemble(Some(&agent("主笔")), None, Some(&fixture.db), &PromptOptions::default()).unwrap();
    assert!(prompt.starts_with("你是主笔。"), "{prompt}");
    assert!(prompt.contains("\n\n# 核心规则"));
}

/// 作品规则、技能索引、核心记忆、故事状态都进去；技能只进索引，正文不注入。
#[test]
fn rules_skills_memories_and_state_are_included_when_present() {
    let fixture = Fixture::new();
    fixture.db.create_rule("不写破折号", "正文中不用「——」。").unwrap();
    fixture
        .db
        .install_skill(&skill("chapter-writing", "写正文时"), true)
        .unwrap();
    fixture
        .db
        .add_memory(MemoryKind::Style, MemoryPriority::Core, "短句为主", None)
        .unwrap();
    fixture
        .db
        .add_story_state(None, "主角下了山", &serde_json::json!({}))
        .unwrap();

    let prompt = assemble(
        Some(&agent("主笔")),
        Some(&fixture.store.work(fixture.db.work_id()).unwrap().unwrap().clone()),
        Some(&fixture.db),
        &PromptOptions::default(),
    )
    .unwrap();
    assert!(prompt.contains("# 作品规则（硬约束）"), "{prompt}");
    assert!(prompt.contains("不写破折号"));
    assert!(prompt.contains("# 技能（AgentSkill）"), "{prompt}");
    assert!(prompt.contains("写正文时"));
    // 技能正文不注入，按需用工具加载。
    assert!(!prompt.contains("\n正文\n"), "{prompt}");
    assert!(prompt.contains("# 记忆"));
    assert!(prompt.contains("短句为主"));
    assert!(prompt.contains("# 故事进度"));
    assert!(prompt.contains("主角下了山"));
}

/// 各段可以单独关掉：快捷动作只要片段与规则。
#[test]
fn options_switch_the_sections_off() {
    let fixture = Fixture::new();
    fixture.db.create_rule("不写破折号", "正文中不用「——」。").unwrap();
    fixture
        .db
        .install_skill(&skill("chapter-writing", "写正文时"), true)
        .unwrap();

    let prompt = assemble(
        Some(&agent("主笔")),
        Some(&fixture.store.work(fixture.db.work_id()).unwrap().unwrap().clone()),
        Some(&fixture.db),
        &PromptOptions::writing(),
    )
    .unwrap();
    assert!(prompt.contains("# 核心规则"));
    assert!(prompt.contains("不写破折号"));
    assert!(!prompt.contains("# 技能（AgentSkill）"), "{prompt}");
    // 作品概况里没有「书名」，所以不含「# 作品」这一段。
    assert!(!prompt.contains("# 作品\n"), "{prompt}");

    let prompt = assemble(Some(&agent("主笔")), None, None, &PromptOptions::bare()).unwrap();
    assert!(prompt.starts_with("你是主笔。"), "{prompt}");
    assert!(prompt.contains("# 事实仲裁"), "{prompt}");
    assert!(!prompt.contains("# 核心规则"), "{prompt}");
}

/// 作品概况数出卷与已写章节的章数。
#[test]
fn the_overview_counts_volumes_and_written_chapters() {
    let fixture = Fixture::new();
    let volume = fixture
        .db
        .create_chapter(None, ChapterKind::Volume, "第一卷", None)
        .unwrap();
    let mut written = fixture
        .db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
        .unwrap();
    fixture
        .db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "异变", None)
        .unwrap();
    written.chapter_status = ChapterStatus::Done;
    written.chapter_content = "正文".to_owned();
    fixture.db.update_chapter(&written).unwrap();

    let work = fixture.store.work(fixture.db.work_id()).unwrap().unwrap();
    let prompt = assemble(None, Some(&work), Some(&fixture.db), &PromptOptions::default()).unwrap();
    assert!(prompt.contains("# 作品"), "{prompt}");
    assert!(prompt.contains("书名：《测试》"), "{prompt}");
    // 装置里已有一卷一章，这里又加了一卷两章。
    assert!(prompt.contains("2 卷、3 章"), "{prompt}");
    assert!(prompt.contains("其中 1 章已有正文"), "{prompt}");
    assert!(prompt.contains("用工具读取"), "{prompt}");
}

/// 技能索引与核心记忆：没有可用条目时就不出这一段。
#[test]
fn skill_index_and_memories_are_empty_without_usable_entries() {
    assert!(skill_index(&[]).is_none());
    assert!(core_memories(&[]).is_none());

    let index = skill_index(&[skill("chapter-writing", "写正文时")]).unwrap();
    assert!(index.contains("chapter-writing"));
    assert!(index.contains("写正文时"));
    // 只列索引，不给正文。
    assert!(!index.contains("\n正文\n"), "{index}");

    // 只有核心记忆进上下文。
    let memories = core_memories(&[
        memory(MemoryPriority::Core, "短句为主"),
        memory(MemoryPriority::Context, "按需读取"),
    ])
    .unwrap();
    assert!(memories.contains("短句为主"));
    assert!(!memories.contains("按需读取"), "{memories}");
}

/// 工具白名单可以写具体工具名，也可以写命名空间。
#[test]
fn a_tool_allowlist_keeps_named_tools_and_namespaces() {
    let defs = tools::all();
    let filtered = filter_tools(defs.clone(), &["chapter".to_owned()]);
    assert!(!filtered.is_empty());
    assert!(filtered.iter().all(|def| def.spec.tool_name.starts_with("chapter_")));

    let filtered = filter_tools(defs.clone(), &["chapter_get".to_owned()]);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].spec.tool_name, "chapter_get");

    // 白名单为空表示全都给。
    assert_eq!(filter_tools(defs.clone(), &[]).len(), defs.len());
}

/// 故事状态按新到旧列出。
#[test]
fn story_state_snaps_are_listed_newest_first() {
    let fixture = Fixture::new();
    for text in ["第一份", "第二份", "第三份"] {
        fixture.db.add_story_state(None, text, &serde_json::json!({})).unwrap();
    }
    let prompt = assemble(None, None, Some(&fixture.db), &PromptOptions::default()).unwrap();
    let position = |text: &str| prompt.find(text).expect(text);
    assert!(position("第三份") < position("第二份"));
    assert!(position("第二份") < position("第一份"));
}
