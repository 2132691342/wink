//! 智能体的提示、内置内容、记忆与快捷动作。

mod support;

use support::Fixture;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use wink_agent::actions::{self, ActionInput, ActionKind, Strength, TraceKind};
use wink_agent::builtin;
use wink_agent::builtin::{install_skills, skill_from, skills};
use wink_agent::memory::{self as agent_memory, DreamReport};
use wink_agent::prompt::{PromptOptions, assemble, core_memories, filter_tools, skill_index};
use wink_agent::skills::{
    GitHost, GitLocation, Pack, export_to_dir, from_dir, install, is_reference_name, parse as parse_pack,
};
use wink_agent::tools;
use wink_core::ai::{
    Agent, AgentRole, Memory, MemoryKind, MemoryPriority, ReferenceKind, Scope, Skill, SkillReference,
};
use wink_core::chat::{ChatMessage, ChatResult, StreamEvent};
use wink_core::model::{ChapterKind, ChapterStatus};
use wink_core::skill::{is_valid_call_name, parse};

/// 按剧本回复的模型。
fn saying(text: impl Into<String>) -> impl wink_core::chat::ChatModel {
    let text = text.into();
    struct Saying(String);
    impl wink_core::chat::ChatModel for Saying {
        fn stream(
            &self,
            _request: &wink_core::chat::ChatRequest,
            _cancel: &AtomicBool,
            _sink: &mut dyn FnMut(StreamEvent),
        ) -> wink_core::Result<ChatResult> {
            Ok(ChatResult {
                reply_message: ChatMessage::assistant(&self.0),
                token_usage: None,
            })
        }
        fn list_models(&self) -> wink_core::Result<Vec<String>> {
            Ok(Vec::new())
        }
    }
    Saying(text)
}

/// 一段对话。
fn conversation() -> Vec<ChatMessage> {
    vec![
        ChatMessage::user("我喜欢短句。"),
        ChatMessage::assistant("好，以后按短句写。"),
    ]
}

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

/// 动作的输入。
fn input() -> ActionInput {
    ActionInput {
        selected_text: "他站起来，走到门口，推开门。".to_owned(),
        context_before: "上文".to_owned(),
        context_after: "下文".to_owned(),
        action_instruction: "改得更自然".to_owned(),
        work_rules: String::new(),
    }
}

/// 内置人格与提示片段自洽：人格标识唯一、提示词非空；片段按固定顺序。
fn step_personas_have_unique_slugs_and_non_empty_prompts() {
    let personas = builtin::personas();
    let mut slugs: Vec<&str> = personas.iter().map(|persona| persona.persona_slug).collect();
    slugs.sort_unstable();
    let unique = slugs.len();
    slugs.dedup();
    assert_eq!(slugs.len(), unique, "人格标识重复");
    for persona in personas {
        assert!(!persona.persona_name.is_empty());
        assert!(!persona.persona_description.is_empty());
        assert!(!persona.persona_prompt.is_empty());
    }

    // 片段按固定顺序：核心规则、正文质量基线、写作手艺。
    let fragments = builtin::fragments();
    assert_eq!(fragments.len(), 3);
    assert!(fragments[0].starts_with("# 核心规则"));
    assert!(fragments[1].starts_with("# 正文质量基线"));
    assert!(fragments[2].starts_with("# 写作手艺"));
    assert!(builtin::ARBITRATION.starts_with("# 事实仲裁"));

    // 安装内置人格：第二次不重复写，装进来的都是内置项。
    let fixture = Fixture::new();
    let created = builtin::install_agents(&fixture.store).unwrap();
    assert_eq!(created, builtin::personas().len());
    assert_eq!(
        builtin::install_agents(&fixture.store).unwrap(),
        0,
        "第二次安装不该重复写"
    );
    let agents = fixture.store.agents(None).unwrap();
    assert_eq!(agents.len(), builtin::personas().len());
    assert!(agents.iter().all(|agent| agent.is_builtin));
}
/// 内置技能：每个都能解析、调用名合法、能变成可安装的技能，装进作品库后不覆盖用户改过的正文。
fn step_builtin_skills_parse_install_and_keep_user_edits() {
    for def in skills() {
        let pack = parse(def.skill_source).unwrap();
        assert!(!pack.skill_meta.skill_name.is_empty());
        let call_name = wink_core::skill::call_name(&pack.skill_meta.skill_name, pack.skill_meta.call_name.as_deref());
        assert!(is_valid_call_name(&call_name), "{call_name}");
        // 工具名要用调用名，所以不能有下划线以外的怪字符。
        assert!(!call_name.contains(' '), "{call_name}");
    }

    // 能解析成可安装的技能。
    let def = skills().first().unwrap();
    let skill = skill_from(def).unwrap();
    assert!(is_valid_call_name(&skill.call_name));
    assert!(skill.is_builtin);
    assert_eq!(skill.skill_references.len(), def.references.len());

    // 装进作品库：全部装上；用户改过的正文再装一次不被覆盖。
    let fixture = Fixture::new();
    assert_eq!(install_skills(&fixture.db).unwrap(), skills().len());
    assert_eq!(fixture.db.skills().unwrap().len(), skills().len());
    let mut installed = fixture.db.skills().unwrap().remove(0);
    installed.skill_body = "我自己写的".to_owned();
    fixture.db.install_skill(&installed, true).unwrap();
    assert_eq!(install_skills(&fixture.db).unwrap(), 0);
    assert_eq!(
        fixture.db.skill(installed.id).unwrap().unwrap().skill_body,
        "我自己写的"
    );
}
/// 空的作品库也要给得出提示；人格排在最前，各段之间空行分隔。
fn step_the_persona_comes_first_and_sections_are_separated_by_blank_lines() {
    let fixture = Fixture::new();
    let empty = assemble(None, None, Some(&fixture.db), &PromptOptions::default()).unwrap();
    assert!(empty.contains("# 核心规则"), "共享片段永远在");
    assert!(empty.contains("# 事实仲裁"), "事实仲裁永远在");

    let prompt = assemble(Some(&agent("主笔")), None, Some(&fixture.db), &PromptOptions::default()).unwrap();
    assert!(prompt.starts_with("你是主笔。"), "{prompt}");
    assert!(prompt.contains("\n\n# 核心规则"));
}
/// 作品规则、技能索引、核心记忆、故事状态都进去；技能只进索引，正文不注入。
fn step_rules_skills_memories_and_state_are_included_when_present() {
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
fn step_options_switch_the_sections_off() {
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
/// 作品概况数出卷与已写章节的章数；技能索引只给索引不给正文，只有核心记忆进上下文。
fn step_the_overview_counts_volumes_and_written_chapters() {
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

    // 没有可用条目时就不出这一段。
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

    // 工具白名单：可以写具体工具名，也可以写命名空间；空表示全都给。
    let defs = tools::all();
    let filtered = filter_tools(defs.clone(), &["chapter".to_owned()]);
    assert!(!filtered.is_empty());
    assert!(
        filtered
            .iter()
            .all(|def| def.tool_spec.tool_name.starts_with("chapter_"))
    );
    let filtered = filter_tools(defs.clone(), &["chapter_get".to_owned()]);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].tool_spec.tool_name, "chapter_get");
    assert_eq!(filter_tools(defs.clone(), &[]).len(), defs.len());

    // 故事状态按新到旧列出。
    let fixture = Fixture::new();
    for text in ["第一份", "第二份", "第三份"] {
        fixture.db.add_story_state(None, text, &serde_json::json!({})).unwrap();
    }
    let prompt = assemble(None, None, Some(&fixture.db), &PromptOptions::default()).unwrap();
    let position = |text: &str| prompt.find(text).expect(text);
    assert!(position("第三份") < position("第二份"));
    assert!(position("第二份") < position("第一份"));
}
/// 提取：模型给出的记忆存进作品库；包在代码块里的数组也认，空数组不算错误。
fn step_extraction_stores_what_the_model_returns() {
    let fixture = Fixture::new();
    let model = saying(
        r#"[{"kind":"style","priority":"core","content":"短句为主"},{"kind":"fact","priority":"context","content":"主角叫林渊"}]"#
            .to_owned(),
    );
    let mut stored = Vec::new();
    let count = agent_memory::extract(
        &fixture.db,
        &conversation(),
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        |memory| stored.push(memory.memory_content.clone()),
    )
    .unwrap();
    assert_eq!(count, 2);
    assert_eq!(stored.len(), 2);

    let memories = fixture.db.memories().unwrap();
    assert_eq!(memories.len(), 2);
    // 核心记忆排在前面。
    assert_eq!(memories[0].memory_priority, MemoryPriority::Core);
    assert_eq!(memories[0].memory_content, "短句为主");
    assert_eq!(memories[1].memory_content, "主角叫林渊");

    // 包在代码块里的数组也认。
    let fixture = Fixture::new();
    let model =
        saying("```json\n[{\"kind\":\"style\",\"priority\":\"core\",\"content\":\"短句为主\"}]\n```".to_owned());
    let count = agent_memory::extract(
        &fixture.db,
        &conversation(),
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(count, 1);

    // 空数组不算错误。
    let fixture = Fixture::new();
    let model = saying("[]".to_owned());
    let count = agent_memory::extract(
        &fixture.db,
        &conversation(),
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(count, 0);
    assert!(fixture.db.memories().unwrap().is_empty());
}
/// 模型给的东西不是约定格式：报错，但一条记忆都不动。
fn step_malformed_extraction_changes_nothing() {
    let fixture = Fixture::new();
    let model = saying("这不是 JSON".to_owned());
    let result = agent_memory::extract(
        &fixture.db,
        &conversation(),
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        |_| {},
    );
    assert!(result.is_err());
    assert!(fixture.db.memories().unwrap().is_empty());
}
/// 整理：每种操作都照做并报出条数；空库时是空操作；结果不是约定格式就报错。
fn step_dreaming_applies_every_kind_of_operation() {
    let fixture = Fixture::new();
    fixture
        .db
        .add_memory(
            wink_core::ai::MemoryKind::Style,
            MemoryPriority::Context,
            "短句为主",
            None,
        )
        .unwrap();
    fixture
        .db
        .add_memory(
            wink_core::ai::MemoryKind::Style,
            MemoryPriority::Context,
            "多用短句",
            None,
        )
        .unwrap();
    fixture
        .db
        .add_memory(
            wink_core::ai::MemoryKind::Fact,
            MemoryPriority::Context,
            "过时的设定",
            None,
        )
        .unwrap();
    let memories = fixture.db.memories().unwrap();
    let id_of = |content: &str| {
        memories
            .iter()
            .find(|memory| memory.memory_content == content)
            .unwrap()
            .id
    };
    let first_style = id_of("短句为主");
    let second_style = id_of("多用短句");
    let fact_id = id_of("过时的设定");

    let model = saying(format!(
        r#"[{{"op":"merge","ids":[{first_style},{second_style}],"memory":{{"kind":"style","priority":"core","content":"统一用短句"}}}},
           {{"op":"remove","id":{fact_id}}},
           {{"op":"add","memory":{{"kind":"decision","priority":"core","content":"第一人称叙述"}}}}]"#
    ));
    let report: DreamReport = agent_memory::dream(&fixture.db, &model, "test-model", &AtomicBool::new(false)).unwrap();
    assert_eq!(report.memory_removed, 1);
    assert_eq!(report.memory_added, 1);
    assert_eq!(report.memory_merged, 2);

    let after = fixture.db.memories().unwrap();
    assert!(
        after
            .iter()
            .any(|memory| memory.memory_content == "统一用短句" && memory.memory_priority == MemoryPriority::Core)
    );
    assert!(after.iter().any(|memory| memory.memory_content == "第一人称叙述"));
    assert!(!after.iter().any(|memory| memory.memory_content == "过时的设定"));
    assert!(!after.iter().any(|memory| memory.memory_content == "多用短句"));
}
/// 有一条操作不合法：整批放弃，记忆库原样不动。
fn step_dreaming_drops_the_whole_batch_when_one_operation_is_invalid() {
    let fixture = Fixture::new();
    fixture
        .db
        .add_memory(
            wink_core::ai::MemoryKind::Style,
            MemoryPriority::Context,
            "短句为主",
            None,
        )
        .unwrap();
    let model = saying(
        r#"[{"op":"add","memory":{"kind":"style","priority":"core","content":"新记忆"}},
            {"op":"remove","id":9999}]"#
            .to_owned(),
    );
    let report = agent_memory::dream(&fixture.db, &model, "test-model", &AtomicBool::new(false)).unwrap();
    assert_eq!(report, DreamReport::default());
    let memories = fixture.db.memories().unwrap();
    assert_eq!(memories.len(), 1);
    assert_eq!(memories[0].memory_content, "短句为主");

    // 记忆库空的时候整理是空操作。
    let fixture = Fixture::new();
    let model = saying(r#"[{"op":"add","memory":{"kind":"style","priority":"core","content":"x"}}]"#.to_owned());
    let report = agent_memory::dream(&fixture.db, &model, "test-model", &AtomicBool::new(false)).unwrap();
    assert_eq!(report, DreamReport::default());
    assert!(fixture.db.memories().unwrap().is_empty());

    // 结果不是约定格式：报错，记忆不动。
    let fixture = Fixture::new();
    fixture
        .db
        .add_memory(
            wink_core::ai::MemoryKind::Style,
            MemoryPriority::Context,
            "短句为主",
            None,
        )
        .unwrap();
    let model = saying("随便写点什么".to_owned());
    let result = agent_memory::dream(&fixture.db, &model, "test-model", &AtomicBool::new(false));
    assert!(result.is_err());
    assert_eq!(fixture.db.memories().unwrap().len(), 1);
}
/// 快捷动作：每个动作的系统提示都带共享规则与自己的指令；上下文分块并截断；没有选中文字时只有续写放行。
fn step_actions_frame_the_selection_and_call_the_model_once() {
    for kind in [
        ActionKind::Expand,
        ActionKind::Polish,
        ActionKind::Continue,
        ActionKind::Humanize,
    ] {
        assert_eq!(ActionKind::from_label(kind.label()), Some(kind));
        let prompt = actions::system_prompt(kind, &input());
        assert!(prompt.contains("# 核心规则"), "{kind:?} 缺共享规则");
    }
    let mut with_rules = input();
    with_rules.work_rules = "不写破折号".to_owned();
    assert!(actions::system_prompt(ActionKind::Polish, &with_rules).contains("不写破折号"));

    // 上文留尾部、下文留头部，超长时截断。
    let mut long = input();
    long.context_before = "甲".repeat(3000);
    long.context_after = "乙".repeat(3000);
    let message = actions::user_message(ActionKind::Polish, &long);
    assert!(message.contains("【上文】") && message.contains("【选中】") && message.contains("【要求】"));
    assert!(
        message.chars().count() < 2200,
        "上下文没有截断：{}",
        message.chars().count()
    );
    assert!(!actions::user_message(ActionKind::Continue, &input()).contains("【选中】"));

    // 动作只调一次模型；没有选中文字时续写放行，其余拒绝。
    let model = saying("改好了。");
    let text = actions::run(
        ActionKind::Polish,
        &input(),
        &model,
        "test-model",
        Some(0.8),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(text, "改好了。");
    let mut empty = input();
    empty.selected_text = "   ".to_owned();
    assert!(
        actions::run(
            ActionKind::Polish,
            &empty,
            &saying("x"),
            "test-model",
            None,
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .is_err()
    );
    assert!(
        actions::run(
            ActionKind::Continue,
            &empty,
            &saying("续上了"),
            "test-model",
            None,
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .is_ok()
    );
}
/// 工具消息与空消息不进提取用的对话文本。
fn step_the_scan_finds_each_kind_of_trace_and_avoids_false_positives() {
    let long = "这".repeat(80);
    let text = format!(
        "他站了起来——然后笑了。
与此同时，事情变得复杂起来。
她的眼神中闪过一丝犹豫。
值得一提的是，这一夜很长。
{long}。"
    );
    let result = actions::scan(&text);
    let kinds: Vec<TraceKind> = result.by_kind().into_iter().map(|(kind, _)| kind).collect();
    assert!(kinds.contains(&TraceKind::Dash), "{kinds:?}");
    assert!(kinds.contains(&TraceKind::Connector), "{kinds:?}");
    assert!(kinds.contains(&TraceKind::Cliché), "{kinds:?}");
    assert!(kinds.contains(&TraceKind::LongSentence), "{kinds:?}");
    assert!(result.density() > 0);

    // 干净文字没有痕迹。
    let clean = actions::scan("他推开门，走进夜里。雨落在瓦片上，一声接一声。");
    assert!(clean.traces.is_empty(), "{:?}", clean.traces);

    // 长句只记一次。
    let count = actions::scan(&format!("{long}。"))
        .by_kind()
        .into_iter()
        .find(|(kind, _)| *kind == TraceKind::LongSentence)
        .map(|(_, count)| count)
        .unwrap_or(0);
    assert_eq!(count, 1);

    // 三段式：恰好三个短分句，长度相近，而且共用同一个句式骨架字。
    let triad = "他很冷，他很累，他很怕";
    assert!(
        actions::scan(triad)
            .by_kind()
            .into_iter()
            .any(|(kind, count)| kind == TraceKind::Triad && count > 0),
        "共用骨架字的三个短句要认出来"
    );
    for plain in [
        "他站起来，走到门口，推开门",               // 没有共同骨架
        "他很冷，他很累",                           // 只有两个分句
        "他很冷，他很累，他在这里站了很久很久很久", // 长度差太多
    ] {
        assert!(
            !actions::scan(plain)
                .by_kind()
                .into_iter()
                .any(|(kind, count)| kind == TraceKind::Triad && count > 0),
            "{plain} 不该算三段式"
        );
    }
}
/// 消痕：先扫描，再把命中的句子交给模型改写，最后再扫一次验收；干净文本只轻微顺句。
fn step_humanize_passes_the_traces_and_the_strength_to_the_model() {
    let model = saying("他站了起来，走了出去。");
    let result = actions::humanize(
        "他站了起来——然后走了出去。",
        Strength::Strong,
        &input(),
        &model,
        "test-model",
        Some(0.7),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(result.humanized_text, "他站了起来，走了出去。");
    assert!(result.scan_before.traces.len() >= result.scan_after.traces.len());

    // 干净的文本只让模型轻微顺句。
    let model = saying("他推开门，走进夜里。");
    let result = actions::humanize(
        "他推开门，走进夜里。",
        Strength::Light,
        &input(),
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert!(result.scan_before.traces.is_empty());
    assert_eq!(result.scan_after.traces.len(), 0);
}
/// 内置人格、提示片段与技能的自洽与安装幂等。
#[test]
fn builtin_content_is_consistent_and_install_is_idempotent() {
    step_personas_have_unique_slugs_and_non_empty_prompts();
    step_builtin_skills_parse_install_and_keep_user_edits();
}

/// 系统提示组装：人格优先、分段齐全、开关可关、概况统计与白名单过滤。
#[test]
fn prompt_assembly_respects_order_switches_and_allowlist() {
    step_the_persona_comes_first_and_sections_are_separated_by_blank_lines();
    step_rules_skills_memories_and_state_are_included_when_present();
    step_options_switch_the_sections_off();
    step_the_overview_counts_volumes_and_written_chapters();
}

/// 记忆提取与整理：结构化输出校验严格，坏数据一条不动。
#[test]
fn memory_extraction_and_dreaming_are_atomic() {
    step_extraction_stores_what_the_model_returns();
    step_malformed_extraction_changes_nothing();
    step_dreaming_applies_every_kind_of_operation();
    step_dreaming_drops_the_whole_batch_when_one_operation_is_invalid();
}

/// 快捷动作与消痕长链路：提示与上下文分块、扫描各类痕迹并避开误报、把痕迹与强度交给模型定点改写。
#[test]
fn actions_and_humanize_scan_traces_and_rewrite_the_chapter() {
    step_actions_frame_the_selection_and_call_the_model_once();
    step_the_scan_finds_each_kind_of_trace_and_avoids_false_positives();
    step_humanize_passes_the_traces_and_the_strength_to_the_model();
}

/// 一个临时目录，用完删掉。
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_dir(tag: &str) -> TempDir {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    TempDir(std::env::temp_dir().join(format!("wink-skill-{tag}-{}-{serial}", std::process::id())))
}

/// 写一个技能包目录。
fn write_pack(dir: &Path, name: &str, references: &[(&str, &str)]) {
    std::fs::create_dir_all(dir.join("references")).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\nwhen_to_use: 写正文时\ndescription: 规则\n---\n承接上一章的钩子。\n"),
    )
    .unwrap();
    for (file_name, content) in references {
        std::fs::write(dir.join("references").join(file_name), content).unwrap();
    }
}

/// 解析：调用名合法且稳定，显式给的优先，坏内容被拒。
fn step_parsing_yields_a_stable_call_name_and_rejects_malformed_sources() {
    let pack = parse_pack("---\nname: 章节写作\n---\n正文\n", "test").unwrap();
    assert!(pack.call_name().starts_with("skill-"), "{}", pack.call_name());
    assert_eq!(
        pack.call_name(),
        parse_pack("---\nname: 章节写作\n---\n正文\n", "test")
            .unwrap()
            .call_name()
    );

    // 显式给的调用名优先。
    let pack = parse_pack("---\nname: 章节写作\ncall_name: my-skill\n---\n正文\n", "test").unwrap();
    assert_eq!(pack.call_name(), "my-skill");

    // 坏内容被拒。
    assert!(parse_pack("没有 frontmatter", "test").is_err());
    assert!(parse_pack("---\nname: A\n没有结束标记", "test").is_err());

    // 来源跟着包走：导出与升级时用它说明这个技能从哪来。
    let pack: Pack = parse_pack("---\nname: A\n---\n正文\n", "本地目录").unwrap();
    assert_eq!(pack.skill_source, "本地目录");
}
/// 从目录读入技能包，连附件一起读；没有 `SKILL.md` 报错；超过 1 MB 的附件被拒。
fn step_a_directory_is_read_with_its_references() {
    let dir = temp_dir("read");
    write_pack(&dir.0, "章节写作", &[("density.md", "300 字一个爽点")]);

    let pack = from_dir(&dir.0).unwrap();
    assert_eq!(pack.pack.skill_meta.skill_name, "章节写作");
    assert_eq!(pack.references.len(), 1);
    assert_eq!(pack.references[0].0, "density.md");
    assert_eq!(pack.references[0].1, "300 字一个爽点");

    // 没有 SKILL.md。
    let empty = temp_dir("missing");
    std::fs::create_dir_all(&empty.0).unwrap();
    assert!(from_dir(&empty.0).is_err());

    // 超过 1 MB 的附件。
    let oversized = temp_dir("oversized");
    let big = "甲".repeat(1024 * 1024 + 1);
    write_pack(&oversized.0, "章节写作", &[("big.md", &big)]);
    assert!(from_dir(&oversized.0).is_err());
}
/// 安装：调用名冲突时报错，同意覆盖才替换。
fn step_install_reports_conflicts_and_overwrites_on_request() {
    let fixture = Fixture::new();
    let pack = parse_pack("---\nname: 章节写作\ncall_name: chapter-writing\n---\n第一版\n", "test").unwrap();
    let installed = install(&fixture.db, pack.clone(), false).unwrap();
    assert!(!installed.replaced);

    // 同名再装一次：默认拒绝。
    assert!(install(&fixture.db, pack.clone(), false).is_err());

    let replaced = install(&fixture.db, pack, true).unwrap();
    assert!(replaced.replaced);
    assert_eq!(replaced.skill.skill_body, "第一版");
}
/// 导出再读回来，内容一致。
fn step_export_writes_a_directory_that_reads_back_identically() {
    let fixture = Fixture::new();
    let pack = parse_pack(
        "---\nname: 章节写作\ncall_name: chapter-writing\n---\n正文规则。\n",
        "test",
    )
    .unwrap();
    let installed = install(&fixture.db, pack, true).unwrap();

    let dir = temp_dir("export");
    let target = dir.0.join("out");
    export_to_dir(&installed.skill, &target).unwrap();
    let back = from_dir(&target).unwrap();
    assert_eq!(back.pack.skill_body, installed.skill.skill_body);
    assert_eq!(back.call_name(), installed.skill.call_name);
    assert_eq!(back.references.len(), installed.skill.skill_references.len());

    // 导出不会写到目标目录之外：附件文件名里的路径成分被清洗掉。
    let mut skill = wink_core::ai::Skill {
        id: 0,
        call_name: "chapter-writing".to_owned(),
        skill_name: "章节写作".to_owned(),
        when_to_use: "写正文时".to_owned(),
        skill_description: String::new(),
        skill_category: String::new(),
        skill_body: "正文".to_owned(),
        skill_references: vec![],
        is_enabled: true,
        is_builtin: false,
        skill_version: 1,
        is_revoked: false,
        skill_source: String::new(),
        created_at: 0,
        created_by: String::new(),
        updated_at: 0,
        updated_by: String::new(),
        deleted_at: None,
        remark: String::new(),
    };
    // 附件路径里带上级目录与特殊字符。
    skill.skill_references = vec![wink_core::ai::SkillReference {
        id: 0,
        skill_id: 0,
        reference_path: "../../etc/passwd".to_owned(),
        reference_kind: wink_core::ai::ReferenceKind::Text,
        reference_content: "x".to_owned(),
        reference_size: 1,
    }];

    let dir = temp_dir("escape");
    let target = dir.0.join("out");
    export_to_dir(&skill, &target).unwrap();

    // 目标目录之外没有多出文件。
    assert!(!dir.0.join("etc").exists());
    assert!(!target.parent().unwrap().join("passwd").exists());
    let written: Vec<String> = std::fs::read_dir(target.join("references"))
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect();
    assert_eq!(written.len(), 1);
    assert!(!written[0].contains(".."), "{written:?}");
    assert!(!written[0].contains('/'), "{written:?}");
    // 只有文本类的附件名算数。
    assert!(is_reference_name("rules.md"));
    assert!(is_reference_name("rules.MARKDOWN"));
    assert!(is_reference_name("notes.txt"));
    assert!(is_reference_name("data.json"));
    assert!(is_reference_name("config.yaml"));
    assert!(is_reference_name("table.csv"));
    assert!(is_reference_name("doc.xml"));
    assert!(!is_reference_name("image.png"));
    assert!(!is_reference_name("binary.exe"));
}
/// 各个 Git 托管站点都能解析出地址。
fn step_git_urls_are_parsed_for_every_supported_host() {
    for (url, host) in [
        ("https://github.com/owner/repo", GitHost::GitHub),
        ("https://gitlab.com/owner/repo", GitHost::GitLab),
        ("https://gitee.com/owner/repo", GitHost::Gitee),
        ("https://gitcode.com/owner/repo", GitHost::GitCode),
    ] {
        let location = GitLocation::parse(url).unwrap();
        assert_eq!(location.git_host, host, "{url}");
        assert_eq!(location.git_repo, "owner/repo", "{url}");
        assert_eq!(location.git_reference, "HEAD", "{url}");
    }

    // 带分支的写法。
    let location = GitLocation::parse("https://github.com/owner/repo/tree/main").unwrap();
    assert_eq!(location.git_reference, "main");

    // 带 `.git` 后缀也行。
    let location = GitLocation::parse("https://github.com/owner/repo.git").unwrap();
    assert_eq!(location.git_repo, "owner/repo");

    // 认不出的地址被拒。
    assert!(GitLocation::parse("https://example.com/owner/repo").is_err());
    assert!(GitLocation::parse("不是地址").is_err());
    assert!(GitLocation::parse("https://github.com/owner").is_err());
}
/// 技能包导入导出：解析、目录读取、安装冲突、导出回读与路径清洗、Git 地址解析。
#[test]
fn skill_pack_import_export_and_git_locations_flow() {
    step_parsing_yields_a_stable_call_name_and_rejects_malformed_sources();
    step_a_directory_is_read_with_its_references();
    step_install_reports_conflicts_and_overwrites_on_request();
    step_export_writes_a_directory_that_reads_back_identically();
    step_git_urls_are_parsed_for_every_supported_host();
}
