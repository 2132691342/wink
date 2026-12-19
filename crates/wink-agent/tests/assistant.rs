//! 助手能力长链路：提示组装、内置内容、记忆、快捷动作/消痕，以及技能包导入导出。

mod support;

use support::Fixture;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use wink_agent::actions::{self, ActionInput, ActionKind, Strength, TraceKind};
use wink_agent::builtin::{self, install_agents, install_skills, skill_from, skills};
use wink_agent::memory as agent_memory;
use wink_agent::prompt::{PromptOptions, assemble, filter_tools, skill_index};
use wink_agent::skills::{
    GitHost, GitLocation, export_to_dir, from_dir, install, is_reference_name, parse as parse_pack,
};
use wink_agent::tools;
use wink_core::ai::{Agent, AgentRole, MemoryKind, MemoryPriority, ReferenceKind, Scope, Skill, SkillReference};
use wink_core::chat::{ChatMessage, ChatResult, StreamEvent};
use wink_core::model::{ChapterKind, ChapterStatus};
use wink_core::skill::{is_valid_call_name, parse};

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

fn input() -> ActionInput {
    ActionInput {
        selected_text: "他站起来，走到门口，推开门。".to_owned(),
        context_before: "上文".to_owned(),
        context_after: "下文".to_owned(),
        action_instruction: "改得更自然".to_owned(),
        work_rules: String::new(),
    }
}

fn conversation() -> Vec<ChatMessage> {
    vec![
        ChatMessage::user("我喜欢短句。"),
        ChatMessage::assistant("好，以后按短句写。"),
    ]
}

/// 提示、记忆与快捷动作：内置内容自洽；提示分段可开关；结构化输出严格校验；消痕扫描并改写。
#[test]
fn prompt_memory_and_actions_flow() {
    // 内置人格与技能：标识唯一、内容非空、可解析、安装幂等且不覆盖用户改过的技能正文。
    let mut slugs: Vec<&str> = builtin::personas().iter().map(|persona| persona.persona_slug).collect();
    slugs.sort_unstable();
    slugs.dedup();
    assert_eq!(slugs.len(), builtin::personas().len());
    assert_eq!(builtin::fragments().len(), 3);
    let fixture = Fixture::new();
    assert_eq!(install_agents(&fixture.store).unwrap(), builtin::personas().len());
    assert_eq!(install_agents(&fixture.store).unwrap(), 0);
    for def in skills() {
        let pack = parse(def.skill_source).unwrap();
        let call_name = wink_core::skill::call_name(&pack.skill_meta.skill_name, pack.skill_meta.call_name.as_deref());
        assert!(is_valid_call_name(&call_name), "{call_name}");
    }
    let first = skill_from(skills().first().unwrap()).unwrap();
    assert!(first.is_builtin && is_valid_call_name(&first.call_name));
    assert_eq!(install_skills(&fixture.db).unwrap(), skills().len());
    assert_eq!(install_skills(&fixture.db).unwrap(), 0);
    let mut installed = fixture.db.skills().unwrap().remove(0);
    installed.skill_body = "我自己写的".to_owned();
    fixture.db.install_skill(&installed, true).unwrap();
    assert_eq!(install_skills(&fixture.db).unwrap(), 0);
    assert_eq!(
        fixture.db.skill(installed.id).unwrap().unwrap().skill_body,
        "我自己写的"
    );

    // 提示组装：人格在前；规则、技能索引、核心记忆与故事状态按需注入；技能正文不直接进上下文。
    let fixture = Fixture::new();
    let empty = assemble(None, None, Some(&fixture.db), &PromptOptions::default()).unwrap();
    assert!(empty.contains("# 核心规则") && empty.contains("# 事实仲裁"));
    fixture.db.create_rule("不写破折号", "正文中不用「——」。").unwrap();
    fixture
        .db
        .install_skill(
            &Skill {
                id: 0,
                call_name: "chapter-writing".to_owned(),
                skill_name: "章节写作".to_owned(),
                when_to_use: "写正文时".to_owned(),
                skill_description: String::new(),
                skill_category: String::new(),
                skill_body: "技能正文".to_owned(),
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
            },
            true,
        )
        .unwrap();
    fixture
        .db
        .add_memory(MemoryKind::Style, MemoryPriority::Core, "短句为主", None)
        .unwrap();
    fixture
        .db
        .add_memory(MemoryKind::Fact, MemoryPriority::Context, "上下文记忆不入提示", None)
        .unwrap();
    fixture
        .db
        .add_story_state(None, "主角下了山", &serde_json::json!({}))
        .unwrap();
    let volume = fixture
        .db
        .create_chapter(None, ChapterKind::Volume, "第一卷", None)
        .unwrap();
    let mut written = fixture
        .db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
        .unwrap();
    written.chapter_status = ChapterStatus::Done;
    written.chapter_content = "正文".to_owned();
    fixture.db.update_chapter(&written).unwrap();
    let work = fixture.store.work(fixture.db.work_id()).unwrap().unwrap();
    let prompt = assemble(
        Some(&agent("主笔")),
        Some(&work),
        Some(&fixture.db),
        &PromptOptions::default(),
    )
    .unwrap();
    assert!(prompt.starts_with("你是主笔。"));
    for expected in [
        "# 作品规则（硬约束）",
        "chapter-writing",
        "# 记忆",
        "短句为主",
        "主角下了山",
        "2 卷、2 章",
    ] {
        assert!(prompt.contains(expected), "提示缺少 {expected}");
    }
    assert!(
        prompt.contains("# 技能（AgentSkill）")
            && !prompt.contains("技能正文")
            && !prompt.contains("上下文记忆不入提示")
    );
    let writing = assemble(
        Some(&agent("主笔")),
        Some(&work),
        Some(&fixture.db),
        &PromptOptions::writing(),
    )
    .unwrap();
    assert!(
        writing.contains("# 核心规则") && !writing.contains("# 技能（AgentSkill）") && !writing.contains("# 作品\n")
    );
    let bare = assemble(Some(&agent("主笔")), None, None, &PromptOptions::bare()).unwrap();
    assert!(bare.starts_with("你是主笔。") && !bare.contains("# 核心规则"));
    assert!(skill_index(&[]).is_none());
    let defs = tools::all();
    assert_eq!(filter_tools(defs.clone(), &["chapter_get".to_owned()]).len(), 1);
    assert!(
        filter_tools(defs.clone(), &["chapter".to_owned()])
            .iter()
            .all(|def| def.tool_spec.tool_name.starts_with("chapter_"))
    );
    assert_eq!(filter_tools(defs.clone(), &[]).len(), defs.len());

    // 记忆提取：代码块里的 JSON 也认；坏格式报错且不改库。
    let fixture = Fixture::new();
    let model = saying(
        r#"```json
[{"kind":"style","priority":"core","content":"短句为主"},{"kind":"fact","priority":"context","content":"主角叫林渊"}]
```"#,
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
    assert_eq!((count, stored.len()), (2, 2));
    let memories = fixture.db.memories().unwrap();
    assert_eq!(
        (memories[0].memory_priority, memories[0].memory_content.as_str()),
        (MemoryPriority::Core, "短句为主")
    );
    let bad = saying("这不是 JSON");
    assert!(
        agent_memory::extract(
            &fixture.db,
            &conversation(),
            &bad,
            "m",
            None,
            &AtomicBool::new(false),
            |_| {}
        )
        .is_err()
    );
    assert_eq!(fixture.db.memories().unwrap().len(), 2);

    // 记忆整理：合并/移除/新增整批生效；有一条非法就整批放弃。
    let fixture = Fixture::new();
    for (kind, content) in [
        (MemoryKind::Style, "短句为主"),
        (MemoryKind::Style, "多用短句"),
        (MemoryKind::Fact, "过时的设定"),
    ] {
        fixture
            .db
            .add_memory(kind, MemoryPriority::Context, content, None)
            .unwrap();
    }
    let memories = fixture.db.memories().unwrap();
    let id_of = |content: &str| memories.iter().find(|m| m.memory_content == content).unwrap().id;
    let model = saying(format!(
        r#"[{{"op":"merge","ids":[{},{}],"memory":{{"kind":"style","priority":"core","content":"统一用短句"}}}},
            {{"op":"remove","id":{}}},
            {{"op":"add","memory":{{"kind":"decision","priority":"core","content":"第一人称叙述"}}}}]"#,
        id_of("短句为主"),
        id_of("多用短句"),
        id_of("过时的设定")
    ));
    let report = agent_memory::dream(&fixture.db, &model, "m", &AtomicBool::new(false)).unwrap();
    assert_eq!(
        (report.memory_merged, report.memory_removed, report.memory_added),
        (2, 1, 1)
    );
    let after = fixture.db.memories().unwrap();
    assert!(
        after
            .iter()
            .any(|m| m.memory_content == "统一用短句" && m.memory_priority == MemoryPriority::Core)
    );
    assert!(
        !after
            .iter()
            .any(|m| m.memory_content == "过时的设定" || m.memory_content == "多用短句")
    );

    let fixture = Fixture::new();
    fixture
        .db
        .add_memory(MemoryKind::Style, MemoryPriority::Context, "保留", None)
        .unwrap();
    let invalid = saying(
        r#"[{"op":"add","memory":{"kind":"style","priority":"core","content":"新"}},{"op":"remove","id":9999}]"#,
    );
    let report = agent_memory::dream(&fixture.db, &invalid, "m", &AtomicBool::new(false)).unwrap();
    assert_eq!(report, Default::default());
    assert_eq!(fixture.db.memories().unwrap()[0].memory_content, "保留");

    // 快捷动作：提示带直接生成声明；上下文截断；无选中文字时仅续写放行。
    for kind in ActionKind::ALL {
        let prompt = actions::system_prompt(kind, &input());
        assert!(
            prompt.contains("# 核心规则")
                && prompt.contains("没有提供任何工具")
                && prompt.contains("只输出改写后的文字")
        );
    }
    let mut with_rules = input();
    with_rules.work_rules = "不写破折号".to_owned();
    assert!(actions::system_prompt(ActionKind::Polish, &with_rules).contains("不写破折号"));
    let mut long = input();
    long.context_before = "甲".repeat(3000);
    long.context_after = "乙".repeat(3000);
    let message = actions::user_message(ActionKind::Polish, &long);
    assert!(message.contains("【上文】") && message.contains("【选中】") && message.chars().count() < 2200);
    assert!(!actions::user_message(ActionKind::Continue, &input()).contains("【选中】"));
    let model = saying("改好了。");
    assert_eq!(
        actions::run(
            ActionKind::Polish,
            &input(),
            &model,
            "m",
            Some(0.8),
            &AtomicBool::new(false),
            &mut |_| {}
        )
        .unwrap(),
        "改好了。"
    );
    let mut empty = input();
    empty.selected_text = "  ".to_owned();
    assert!(
        actions::run(
            ActionKind::Polish,
            &empty,
            &model,
            "m",
            None,
            &AtomicBool::new(false),
            &mut |_| {}
        )
        .is_err()
    );
    assert!(
        actions::run(
            ActionKind::Continue,
            &empty,
            &saying("续上了"),
            "m",
            None,
            &AtomicBool::new(false),
            &mut |_| {}
        )
        .is_ok()
    );

    // 痕迹扫描与消痕：覆盖常见 AI 痕迹且避开干净文本与误报。
    let long_line = "这".repeat(80);
    let scan = actions::scan(&format!(
        "他站了起来——然后笑了。\n与此同时，事情变得复杂起来。\n她的眼神中闪过一丝犹豫。\n\
         值得一提的是，这一夜很长。\n他很冷，他很累，他很怕。\n{long_line}。"
    ));
    let kinds: Vec<TraceKind> = scan.by_kind().into_iter().map(|(kind, _)| kind).collect();
    for expected in [
        TraceKind::Dash,
        TraceKind::Connector,
        TraceKind::Cliché,
        TraceKind::Triad,
    ] {
        assert!(kinds.contains(&expected), "缺少痕迹 {expected:?}：{kinds:?}");
    }
    assert!(kinds.contains(&TraceKind::LongSentence));
    assert!(
        actions::scan("他推开门，走进夜里。雨落在瓦片上，一声接一声。")
            .traces
            .is_empty()
    );
    assert!(
        !actions::scan("他站起来，走到门口，推开门")
            .by_kind()
            .iter()
            .any(|(kind, _)| *kind == TraceKind::Triad)
    );
    let rewritten = actions::humanize(
        "他站了起来——然后走了出去。",
        Strength::Strong,
        &input(),
        &saying("他站了起来，走了出去。"),
        "m",
        Some(0.7),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(rewritten.humanized_text, "他站了起来，走了出去。");
    assert!(rewritten.scan_before.traces.len() >= rewritten.scan_after.traces.len());
    let clean = actions::humanize(
        "他推开门，走进夜里。",
        Strength::Light,
        &input(),
        &saying("他推开门，走进夜里。"),
        "m",
        None,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert!(clean.scan_before.traces.is_empty() && clean.scan_after.traces.is_empty());
}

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

/// 技能包长链路：解析与调用名、目录读取、冲突覆盖、导出回读与路径清洗、Git 地址解析。
#[test]
fn skill_pack_import_export_and_git_locations_flow() {
    // 调用名稳定、显式值优先、坏内容被拒。
    let pack = parse_pack("---\nname: 章节写作\n---\n正文\n", "test").unwrap();
    assert!(pack.call_name().starts_with("skill-"));
    assert_eq!(
        pack.call_name(),
        parse_pack("---\nname: 章节写作\n---\n正文\n", "test")
            .unwrap()
            .call_name()
    );
    assert_eq!(
        parse_pack("---\nname: 章节写作\ncall_name: my-skill\n---\n正文\n", "test")
            .unwrap()
            .call_name(),
        "my-skill"
    );
    assert!(parse_pack("没有 frontmatter", "test").is_err());
    assert!(parse_pack("---\nname: A\n没有结束标记", "test").is_err());
    assert_eq!(
        parse_pack("---\nname: A\n---\n正文\n", "本地目录")
            .unwrap()
            .skill_source,
        "本地目录"
    );

    // 目录读取：带附件、缺 SKILL.md 报错、超大附件被拒。
    let dir = temp_dir("read");
    write_pack(&dir.0, "章节写作", &[("density.md", "300 字一个爽点")]);
    let pack = from_dir(&dir.0).unwrap();
    assert_eq!(
        (pack.pack.skill_meta.skill_name.as_str(), pack.references.len()),
        ("章节写作", 1)
    );
    assert_eq!(
        (pack.references[0].0.as_str(), pack.references[0].1.as_str()),
        ("density.md", "300 字一个爽点")
    );
    let empty = temp_dir("missing");
    std::fs::create_dir_all(&empty.0).unwrap();
    assert!(from_dir(&empty.0).is_err());
    let oversized = temp_dir("oversized");
    let big = "甲".repeat(1024 * 1024 + 1);
    write_pack(&oversized.0, "章节写作", &[("big.md", &big)]);
    assert!(from_dir(&oversized.0).is_err());

    // 安装：调用名冲突默认拒绝，显式覆盖才替换；导出再读回来一致。
    let fixture = Fixture::new();
    let pack = parse_pack("---\nname: 章节写作\ncall_name: chapter-writing\n---\n第一版\n", "test").unwrap();
    let installed = install(&fixture.db, pack.clone(), false).unwrap();
    assert!(!installed.replaced);
    assert!(install(&fixture.db, pack.clone(), false).is_err());
    assert!(install(&fixture.db, pack, true).unwrap().replaced);
    assert_eq!(
        fixture.db.skill(installed.skill.id).unwrap().unwrap().skill_body,
        "第一版"
    );

    let dir = temp_dir("export");
    let target = dir.0.join("out");
    export_to_dir(&installed.skill, &target).unwrap();
    let back = from_dir(&target).unwrap();
    assert_eq!(back.pack.skill_body, installed.skill.skill_body);
    assert_eq!(back.call_name(), installed.skill.call_name);

    // 导出目录逃逸：附件路径里的上级目录与分隔符会被清洗，目标外不多出文件。
    let mut escaped = installed.skill.clone();
    escaped.skill_references = vec![SkillReference {
        id: 0,
        skill_id: 0,
        reference_path: "../../etc/passwd".to_owned(),
        reference_kind: ReferenceKind::Text,
        reference_content: "x".to_owned(),
        reference_size: 1,
    }];
    let dir = temp_dir("escape");
    let target = dir.0.join("out");
    export_to_dir(&escaped, &target).unwrap();
    assert!(!dir.0.join("etc").exists());
    let written: Vec<String> = std::fs::read_dir(target.join("references"))
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect();
    assert_eq!(written.len(), 1);
    assert!(!written[0].contains("..") && !written[0].contains('/'), "{written:?}");
    for (name, ok) in [
        ("rules.md", true),
        ("rules.MARKDOWN", true),
        ("data.json", true),
        ("table.csv", true),
        ("image.png", false),
        ("binary.exe", false),
    ] {
        assert_eq!(is_reference_name(name), ok, "{name}");
    }

    // Git 地址解析：四类托管站点、分支与 `.git` 后缀；非法地址拒绝。
    for (url, host) in [
        ("https://github.com/owner/repo", GitHost::GitHub),
        ("https://gitlab.com/owner/repo", GitHost::GitLab),
        ("https://gitee.com/owner/repo", GitHost::Gitee),
        ("https://gitcode.com/owner/repo", GitHost::GitCode),
    ] {
        let location = GitLocation::parse(url).unwrap();
        assert_eq!(
            (
                location.git_host,
                location.git_repo.as_str(),
                location.git_reference.as_str()
            ),
            (host, "owner/repo", "HEAD")
        );
    }
    assert_eq!(
        GitLocation::parse("https://github.com/owner/repo/tree/main")
            .unwrap()
            .git_reference,
        "main"
    );
    assert_eq!(
        GitLocation::parse("https://github.com/owner/repo.git")
            .unwrap()
            .git_repo,
        "owner/repo"
    );
    for bad in ["https://example.com/owner/repo", "不是地址", "https://github.com/owner"] {
        assert!(GitLocation::parse(bad).is_err(), "{bad}");
    }
}
