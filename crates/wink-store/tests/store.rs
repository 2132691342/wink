//! 存储层长链路：库结构与版本、写作数据与版本、全局配置与协作、导出与工作流。

use std::path::PathBuf;

use wink_core::ai::{
    Agent, AgentRole, AgentRule, Feature, MemoryKind, MemoryPriority, Message, MessageKind, ModelCaps, Permission,
    PermissionScope, Protocol, ReferenceKind, Scope, SessionMode, Skill, SkillReference, SkillRevisionKind, Slot,
    ToolPermission, UsageRecord,
};
use wink_core::chat::Usage;
use wink_core::model::{
    BehaviorTag, ChangeSource, ChapterKind, ChapterStatus, EntityKind, EntityRef, ForeshadowStatus, Outline,
    TaskSource, TaskStatus, WorkOrigin, WorkStatus,
};
use wink_core::text::{HeadingAlign, NumberStyle};
use wink_core::workflow::{WorkflowNodeKind, WorkflowRunStatus};
use wink_store::migrate::{apply, current_version, integrity_check, migrate_global, migrate_work};
use wink_store::schema::{GLOBAL_1, GLOBAL_V2, WORK_1, WORK_V2, WORK_V3};
use wink_store::work::{ExportFormat, ExportOptions};
use wink_store::{Paths, Store, WorkDb};

struct TempStore(Option<Store>, PathBuf);

impl TempStore {
    fn new(label: &str) -> TempStore {
        let root = temp_root("store", label);
        TempStore(Some(Store::open(Paths::new(&root)).unwrap()), root)
    }
}

impl std::ops::Deref for TempStore {
    type Target = Store;
    fn deref(&self) -> &Store {
        self.0.as_ref().unwrap()
    }
}

impl Drop for TempStore {
    fn drop(&mut self) {
        self.0 = None;
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

struct TempWork(Option<Store>, Option<WorkDb>, PathBuf);

impl TempWork {
    fn new(label: &str) -> TempWork {
        let root = temp_root("work", label);
        let store = Store::open(Paths::new(&root)).unwrap();
        let work = store.create_work("测试", "").unwrap();
        let db = store.open_work(work.id).unwrap();
        TempWork(Some(store), Some(db), root)
    }
}

impl std::ops::Deref for TempWork {
    type Target = WorkDb;
    fn deref(&self) -> &WorkDb {
        self.1.as_ref().unwrap()
    }
}

impl Drop for TempWork {
    fn drop(&mut self) {
        self.1 = None;
        self.0 = None;
        let _ = std::fs::remove_dir_all(&self.2);
    }
}

fn temp_root(prefix: &str, label: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("wink-{prefix}-{label}-{}-{serial}", std::process::id()))
}

fn tables(connection: &rusqlite::Connection) -> Vec<String> {
    let mut statement = connection
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap();
    statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

fn columns(connection: &rusqlite::Connection, table_name: &str) -> Vec<String> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT name FROM pragma_table_info('{table_name}') ORDER BY cid"
        ))
        .unwrap();
    statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

fn assert_audit_columns(connection: &rusqlite::Connection, table_names: &[&str]) {
    for table_name in table_names {
        let found = columns(connection, table_name);
        for expected in [
            "created_at",
            "created_by",
            "updated_at",
            "updated_by",
            "deleted_at",
            "remark",
        ] {
            assert!(
                found.iter().any(|column| column == expected),
                "{table_name} 缺少 {expected}"
            );
        }
    }
}

fn sample_skill(call_name: &str, body: &str) -> Skill {
    Skill {
        id: 0,
        call_name: call_name.to_owned(),
        skill_name: "章节写作".to_owned(),
        when_to_use: "写正文时".to_owned(),
        skill_description: "写作规则".to_owned(),
        skill_category: "结构".to_owned(),
        skill_body: body.to_owned(),
        skill_references: vec![SkillReference {
            id: 0,
            skill_id: 0,
            reference_path: "density.md".to_owned(),
            reference_kind: ReferenceKind::Markdown,
            reference_content: "300 字一个爽点".to_owned(),
            reference_size: 0,
        }],
        is_enabled: true,
        is_builtin: false,
        skill_version: 1,
        is_revoked: false,
        skill_source: "builtin".to_owned(),
        created_at: 0,
        created_by: String::new(),
        updated_at: 0,
        updated_by: String::new(),
        deleted_at: None,
        remark: String::new(),
    }
}

/// 库结构、迁移、作品库生命周期、章节树与版本回滚。
#[test]
fn schema_and_work_lifecycle_flow() {
    // 表清单与审计列。
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    for (_, sql) in [(1, GLOBAL_1), (2, GLOBAL_V2)] {
        connection.execute_batch(sql).unwrap();
    }
    let global_tables = tables(&connection);
    for expected in "works collections collection_members providers models slots agents tool_permissions usage_records settings app_state"
        .split_whitespace()
    {
        assert!(global_tables.iter().any(|name| name == expected), "全局库缺少表 {expected}");
    }
    assert_audit_columns(&connection, &["works", "collections", "providers", "models", "agents"]);

    let connection = rusqlite::Connection::open_in_memory().unwrap();
    for (_, sql) in [(1, WORK_1), (2, WORK_V2), (3, WORK_V3)] {
        connection.execute_batch(sql).unwrap();
    }
    let work_tables = tables(&connection);
    for expected in "outline beats chapters characters entities relations foreshadowings documents revisions story_states sessions messages agent_rules skills skill_references skill_revisions memories tasks tips workflows workflow_nodes workflow_runs"
        .split_whitespace()
    {
        assert!(work_tables.iter().any(|name| name == expected), "作品库缺少表 {expected}");
    }
    assert_audit_columns(
        &connection,
        &[
            "chapters",
            "characters",
            "entities",
            "relations",
            "foreshadowings",
            "documents",
            "memories",
            "tasks",
            "workflows",
        ],
    );

    // 外键级联删卷连带删章与版本；技能调用名唯一。
    connection.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    connection
        .execute_batch(
            "INSERT INTO chapters (id, chapter_title, created_at, updated_at) VALUES (1, '卷', 0, 0);
             INSERT INTO chapters (id, parent_id, chapter_title, created_at, updated_at) VALUES (2, 1, '章', 0, 0);
             INSERT INTO revisions (chapter_id, revision_content, created_at) VALUES (2, '正文', 0);
             DELETE FROM chapters WHERE id = 1;",
        )
        .unwrap();
    let count = |table: &str| -> i64 {
        connection
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!((count("chapters"), count("revisions")), (0, 0));
    let insert = "INSERT INTO skills (call_name, skill_name, created_at, updated_at) VALUES ('a', 'A', 0, 0)";
    connection.execute(insert, []).unwrap();
    assert!(connection.execute(insert, []).is_err());

    // 迁移原子性：中途失败整体回滚；成功后可重复执行且只补缺的版本。
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    let failing = [
        (1, "CREATE TABLE a (id INTEGER);"),
        (2, "CREATE TABLE b (id INTEGER); SYNTAX ERROR"),
    ];
    assert!(apply(&connection, &failing).is_err());
    assert_eq!(current_version(&connection).unwrap(), 0);
    assert!(!tables(&connection).iter().any(|name| name == "a" || name == "b"));
    assert_eq!(migrate_global(&connection).unwrap(), 2);
    assert_eq!(migrate_global(&connection).unwrap(), 0);
    assert_eq!(integrity_check(&connection).unwrap(), "ok");
    assert_eq!(migrate_work(&connection).unwrap(), 1);
    assert_eq!(migrate_work(&connection).unwrap(), 0);
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    apply(&connection, &[(1, "CREATE TABLE a (id INTEGER);")]).unwrap();
    apply(
        &connection,
        &[
            (1, "CREATE TABLE a (id INTEGER);"),
            (2, "ALTER TABLE a ADD COLUMN work_title TEXT;"),
        ],
    )
    .unwrap();
    connection
        .execute("INSERT INTO a (id, work_title) VALUES (1, 'x')", [])
        .unwrap();
    assert_eq!(current_version(&connection).unwrap(), 2);

    // 作品与书架：建库、改名、筛选、集合、键值表、软删与文件删除。
    let store = TempStore::new("library");
    let work = store.create_work("  剑与回响  ", " 作者 ").unwrap();
    assert_eq!(
        (work.work_title.as_str(), work.author_name.as_str()),
        ("剑与回响", "作者")
    );
    assert_eq!(
        (work.work_status, work.work_origin),
        (WorkStatus::Drafting, WorkOrigin::Original)
    );
    let path = store.paths().work_db(work.id);
    assert!(path.is_file());
    drop(store.open_work(work.id).unwrap());
    let mut edited = work.clone();
    edited.work_title = "剑与回响 II".to_owned();
    edited.work_status = WorkStatus::Active;
    edited.work_tags = vec!["玄幻".to_owned(), "群像".to_owned()];
    store.update_work(&edited).unwrap();
    let mut other = store.create_work("雨夜", "").unwrap();
    other.work_status = WorkStatus::Completed;
    store.update_work(&other).unwrap();
    let collection = store.create_collection("玄幻").unwrap();
    store.add_to_collection(collection.id, work.id).unwrap();
    store.add_to_collection(collection.id, work.id).unwrap();
    assert_eq!(
        store.works_filtered(Some(WorkStatus::Completed), None).unwrap().len(),
        1
    );
    assert_eq!(store.works_filtered(None, Some(collection.id)).unwrap().len(), 1);
    assert_eq!(store.collections_of(work.id).unwrap(), [collection.id]);
    store.rename_collection(collection.id, "奇幻").unwrap();
    assert_eq!(store.collections().unwrap()[0].collection_name, "奇幻");
    store.remove_from_collection(collection.id, work.id).unwrap();
    assert!(store.works_filtered(None, Some(collection.id)).unwrap().is_empty());
    store.delete_collection(collection.id).unwrap();
    store.set_setting("theme", "paper").unwrap();
    store.set_state("last_work", "7").unwrap();
    assert_eq!(store.setting("theme").unwrap().as_deref(), Some("paper"));
    assert_eq!(store.state("last_work").unwrap().as_deref(), Some("7"));
    store.delete_work(work.id).unwrap();
    assert!(store.work(work.id).unwrap().is_none() && !path.exists() && store.open_work(work.id).is_err());

    // 章节树、字数/张力/审计、移动与级联删除。
    let chapter_fixture = TempWork::new("chapters");
    let volume = chapter_fixture
        .create_chapter(None, ChapterKind::Volume, "第一卷", None)
        .unwrap();
    let a = chapter_fixture
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
        .unwrap();
    let b = chapter_fixture
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "异变", None)
        .unwrap();
    assert_eq!((a.sort_order, b.sort_order, a.created_by.as_str()), (0, 1, "user"));
    let mut edited = a.clone();
    edited.chapter_content = "你好，世界！Hello world。".to_owned();
    edited.chapter_status = ChapterStatus::Done;
    edited.chapter_tension = 99;
    edited.updated_by = wink_core::Actor::Agent.label().to_owned();
    chapter_fixture.update_chapter(&edited).unwrap();
    let back = chapter_fixture.chapter(a.id).unwrap().unwrap();
    assert_eq!(
        (back.word_count, back.chapter_status, back.chapter_tension),
        (6, ChapterStatus::Done, 10)
    );
    assert_eq!(
        (
            back.updated_by.as_str(),
            back.created_by.as_str(),
            chapter_fixture.total_word_count().unwrap()
        ),
        ("agent", "user", 6)
    );
    chapter_fixture.move_chapter(b.id, None, 0).unwrap();
    assert_eq!(
        chapter_fixture
            .chapters()
            .unwrap()
            .into_iter()
            .find(|c| c.id == b.id)
            .unwrap()
            .parent_id,
        None
    );
    chapter_fixture.delete_chapter(volume.id).unwrap();
    assert!(chapter_fixture.chapter(a.id).unwrap().is_none());
    assert!(chapter_fixture.update_chapter(&edited).is_err());

    // 版本历史：最新在前、裁剪保留、回滚前再留快照、删章后隐藏。
    let chapter = chapter_fixture
        .create_chapter(None, ChapterKind::Chapter, "第一章", None)
        .unwrap();
    let mut body = chapter.clone();
    body.chapter_content = "初稿".to_owned();
    chapter_fixture.update_chapter(&body).unwrap();
    for (content, source) in [
        ("初稿", ChangeSource::Manual),
        ("AI 版", ChangeSource::Ai),
        ("定稿", ChangeSource::Rollback),
    ] {
        chapter_fixture
            .add_revision(chapter.id, "第一章", content, source)
            .unwrap();
    }
    assert_eq!(chapter_fixture.revisions(chapter.id).unwrap().len(), 3);
    assert_eq!(chapter_fixture.prune_revisions(chapter.id, 2).unwrap(), 1);
    let remaining = chapter_fixture.revisions(chapter.id).unwrap();
    let restored = chapter_fixture
        .restore_revision(chapter.id, remaining.last().unwrap().id)
        .unwrap();
    assert_eq!(
        (restored.chapter_content.as_str(), restored.updated_by.as_str()),
        ("AI 版", "rollback")
    );
    assert_eq!(chapter_fixture.revisions(chapter.id).unwrap().len(), 3);
    chapter_fixture.delete_chapter(chapter.id).unwrap();
    assert!(chapter_fixture.revisions(chapter.id).unwrap().is_empty());

    // 故事状态只追加，取最近几份。
    for i in 0..5 {
        chapter_fixture
            .add_story_state(None, &format!("第 {i} 份"), &serde_json::json!({ "i": i }))
            .unwrap();
    }
    let states = chapter_fixture.story_states(2).unwrap();
    assert_eq!(states.len(), 2);
    assert_eq!(
        (states[0].state_summary.as_str(), states[0].state_payload["i"].as_i64()),
        ("第 4 份", Some(4))
    );
}

/// 全局配置与协作：供应商/模型/槽位/用量、人格覆盖/权限规则、会话/记忆/技能。
#[test]
fn global_config_and_collaboration_flow() {
    // 供应商、模型、槽位回退链与用量汇总。
    let store = TempStore::new("config");
    let provider = store
        .create_provider("DeepSeek", Protocol::OpenAi, "https://api.deepseek.com/v1", "sk-1")
        .unwrap();
    let caps = ModelCaps {
        supports_tools: true,
        supports_streaming: true,
        supports_vision: false,
        supports_reasoning: true,
    };
    let chat = store
        .upsert_model(provider.id, "deepseek-chat", "DeepSeek Chat", caps)
        .unwrap();
    let again = store
        .upsert_model(provider.id, "deepseek-chat", "聊天", ModelCaps::default())
        .unwrap();
    assert_eq!(
        (again.id, again.model_label.as_str(), again.model_caps.supports_tools),
        (chat.id, "聊天", false)
    );
    let reasoner = store.upsert_model(provider.id, "deepseek-reasoner", "", caps).unwrap();
    assert_eq!(store.models_of(provider.id).unwrap().len(), 2);
    assert_eq!(store.resolve_slot(Slot::Chat).unwrap(), None);
    store.set_slot(Slot::Chat, Some(chat.id), true).unwrap();
    store.set_slot(Slot::Review, Some(reasoner.id), true).unwrap();
    assert_eq!(store.resolve_slot(Slot::Review).unwrap().unwrap().id, reasoner.id);
    assert_eq!(store.resolve_slot(Slot::Writer).unwrap().unwrap().id, chat.id);
    store.set_slot(Slot::Review, Some(reasoner.id), false).unwrap();
    assert_eq!(store.resolve_slot(Slot::Review).unwrap().unwrap().id, chat.id);
    store.delete_model(reasoner.id).unwrap();
    assert_eq!(store.resolve_slot(Slot::Review).unwrap().unwrap().id, chat.id);
    store.delete_provider(provider.id).unwrap();
    assert!(store.models().unwrap().is_empty() && store.resolve_slot(Slot::Chat).unwrap().is_none());
    let record = |feature: Feature, created_at: i64| UsageRecord {
        id: 0,
        work_id: None,
        session_id: None,
        provider_id: 1,
        model_id: 1,
        usage_feature: feature,
        token_usage: Usage {
            input_tokens: 10,
            output_tokens: 5,
            ..Usage::default()
        },
        created_at,
    };
    for record in [
        record(Feature::Chat, 200),
        record(Feature::Chat, 300),
        record(Feature::Theater, 300),
        record(Feature::Chat, 50),
    ] {
        store.record_usage(&record).unwrap();
    }
    let summary = store.usage_since(100).unwrap();
    assert_eq!(
        (
            summary.usage_requests,
            summary.usage_total.input_tokens,
            summary.usage_total.output_tokens
        ),
        (3, 30, 15)
    );
    assert!(
        summary
            .usage_by_feature
            .iter()
            .any(|(feature, requests, _)| *feature == Feature::Chat && *requests == 2)
    );

    // 人格作品级覆盖、内置不可删、删覆盖后全局生效。
    let global = store
        .create_agent(&Agent {
            id: 0,
            agent_scope: Scope::Global,
            work_id: None,
            agent_name: "主笔".to_owned(),
            agent_description: "全局".to_owned(),
            system_prompt: "全局提示".to_owned(),
            agent_role: AgentRole::Writer,
            is_enabled: true,
            model_id: None,
            tool_allowlist: vec!["chapters".to_owned()],
            is_builtin: true,
            agent_slug: "orchestrator".to_owned(),
            sort_order: 0,
            created_at: 0,
            created_by: String::new(),
            updated_at: 0,
            updated_by: String::new(),
            deleted_at: None,
            remark: String::new(),
        })
        .unwrap();
    let custom = store
        .create_agent(&Agent {
            agent_name: "自定义".to_owned(),
            is_builtin: false,
            agent_slug: "custom".to_owned(),
            ..global.clone()
        })
        .unwrap();
    let work = store.create_work("作品", "").unwrap();
    let override_agent = store
        .create_agent(&Agent {
            agent_scope: Scope::Work,
            work_id: Some(work.id),
            system_prompt: "作品提示".to_owned(),
            is_builtin: false,
            ..global.clone()
        })
        .unwrap();
    let for_work = store.agents(Some(work.id)).unwrap();
    assert_eq!(for_work.len(), 2);
    assert_eq!(
        for_work
            .iter()
            .find(|agent| agent.agent_name == "主笔")
            .unwrap()
            .system_prompt,
        "作品提示"
    );
    assert!(store.delete_agent(global.id).is_err());
    store.delete_agent(override_agent.id).unwrap();
    assert!(
        store
            .agents(Some(work.id))
            .unwrap()
            .iter()
            .any(|agent| agent.id == global.id)
    );
    store.delete_agent(custom.id).unwrap();

    // 权限按（工具名、动作、范围、范围标识）替换；可空列用 IS 匹配。
    let base_rule = ToolPermission {
        tool_name: "chapters".to_owned(),
        tool_action: "*".to_owned(),
        permission_decision: Permission::Allow,
        permission_scope: PermissionScope::Global,
        permission_scope_id: None,
    };
    store.set_tool_permission(&base_rule).unwrap();
    store
        .set_tool_permission(&ToolPermission {
            permission_decision: Permission::Deny,
            ..base_rule.clone()
        })
        .unwrap();
    store
        .set_tool_permission(&ToolPermission {
            tool_action: "delete".to_owned(),
            permission_decision: Permission::Ask,
            permission_scope: PermissionScope::Work,
            permission_scope_id: Some(7),
            ..base_rule.clone()
        })
        .unwrap();
    let rules = store.tool_permissions().unwrap();
    assert_eq!(rules.len(), 2);
    assert!(rules.iter().any(|rule| rule.permission_decision == Permission::Deny));
    assert!(
        rules
            .iter()
            .any(|rule| rule.tool_action == "delete" && rule.permission_scope_id == Some(7))
    );
    store
        .clear_tool_permission("chapters", "*", PermissionScope::Global, None)
        .unwrap();
    assert_eq!(store.tool_permissions().unwrap().len(), 1);

    // 作品库协作数据：会话消息、规则、记忆、待办、灵感。
    let db = TempWork::new("collab");
    let session = db.create_session("  构思  ", SessionMode::Theater, None, None).unwrap();
    assert_eq!(
        (session.session_title.as_str(), session.session_mode),
        ("构思", SessionMode::Theater)
    );
    let mut session_edit = session.clone();
    session_edit.session_config = serde_json::json!({ "rounds": 3 });
    db.update_session(&session_edit).unwrap();
    assert_eq!(db.session(session.id).unwrap().unwrap().session_config["rounds"], 3);
    let message = Message {
        id: 0,
        session_id: session.id,
        message_role: "assistant".to_owned(),
        message_kind: MessageKind::Text,
        speaker_name: Some("林渊".to_owned()),
        message_content: "三幕结构".to_owned(),
        reasoning_content: Some("先想结构".to_owned()),
        message_tool_calls: "[]".to_owned(),
        tool_call_id: None,
        token_usage: Some(Usage {
            input_tokens: 10,
            output_tokens: 20,
            ..Usage::default()
        }),
        model_id: None,
        created_at: 0,
    };
    db.add_message(&message).unwrap();
    db.add_message(&Message {
        message_content: "好".to_owned(),
        message_role: "user".to_owned(),
        token_usage: None,
        ..message.clone()
    })
    .unwrap();
    let messages = db.messages(session.id).unwrap();
    assert_eq!((messages.len(), messages[0].speaker_name.as_deref()), (2, Some("林渊")));
    assert_eq!(messages[0].token_usage.unwrap().output_tokens, 20);
    db.delete_session(session.id).unwrap();
    assert!(db.messages(session.id).unwrap().is_empty());

    let rule = db.create_rule("  不写破折号  ", "正文中不用「——」。").unwrap();
    assert_eq!(rule.rule_name, "不写破折号");
    db.update_rule(&AgentRule {
        is_enabled: false,
        ..rule.clone()
    })
    .unwrap();
    assert!(!db.rules().unwrap()[0].is_enabled);
    db.delete_rule(rule.id).unwrap();
    let session = db.create_session("构思", SessionMode::Chat, None, None).unwrap();
    assert!(
        db.add_memory(MemoryKind::Style, MemoryPriority::Core, " 短句为主 ", None)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        db.add_memory(MemoryKind::Style, MemoryPriority::Core, "短句为主", None)
            .unwrap(),
        None
    );
    assert_eq!(
        db.add_memory(MemoryKind::Fact, MemoryPriority::Context, "   ", None)
            .unwrap(),
        None
    );
    assert!(
        db.add_memory(MemoryKind::Fact, MemoryPriority::Context, "来自会话", Some(session.id))
            .unwrap()
            .is_some()
    );
    assert!(
        db.add_memory(MemoryKind::Fact, MemoryPriority::Context, "来源不存在", Some(999))
            .unwrap()
            .is_some()
    );
    let memories = db.memories().unwrap();
    assert_eq!(
        (memories.len(), memories[0].memory_scope, memories[1].source_session_id),
        (3, Scope::Work, Some(session.id))
    );
    assert_eq!(memories[2].source_session_id, None);
    for memory in memories {
        db.delete_memory(memory.id).unwrap();
    }
    let task = db.create_task(" 补完第三卷大纲 ", TaskSource::Ai).unwrap();
    assert_eq!(task.task_title, "补完第三卷大纲");
    db.set_task_status(task.id, TaskStatus::Done).unwrap();
    assert_eq!(db.tasks().unwrap()[0].task_status, TaskStatus::Done);
    db.delete_task(task.id).unwrap();
    let tip = db.create_tip("  雨夜追车  ").unwrap();
    assert_eq!(tip.tip_content, "雨夜追车");
    db.delete_tip(tip.id).unwrap();

    // 技能：唯一调用名、冲突拒绝、升级留历史、附件随版本替换、撤销与内置不可删。
    let (installed, existed) = db.install_skill(&sample_skill("chapter-writing", "v1"), false).unwrap();
    assert!(!existed);
    assert_eq!(
        (installed.skill_version, installed.skill_references[0].reference_size),
        (1, "300 字一个爽点".len() as i64)
    );
    assert_eq!(
        db.skill_by_call_name("chapter-writing").unwrap().unwrap().id,
        installed.id
    );
    assert!(db.install_skill(&sample_skill("chapter-writing", "v2"), false).is_err());
    let (upgraded, existed) = db.install_skill(&sample_skill("chapter-writing", "v2"), true).unwrap();
    assert_eq!(
        (
            existed,
            upgraded.id,
            upgraded.skill_version,
            upgraded.skill_body.as_str()
        ),
        (true, installed.id, 2, "v2")
    );
    let history = db.skill_revisions(installed.id).unwrap();
    assert_eq!(
        (history.len(), history[0].revision_kind, history[1].revision_kind),
        (2, SkillRevisionKind::Upgrade, SkillRevisionKind::Install)
    );
    assert_eq!(
        db.reference(installed.id, "density.md")
            .unwrap()
            .unwrap()
            .reference_content,
        "300 字一个爽点"
    );
    db.set_skill_state(installed.id, false, true).unwrap();
    let revoked = db.skill(installed.id).unwrap().unwrap();
    assert!(!revoked.is_enabled && revoked.is_revoked);
    db.delete_skill(installed.id).unwrap();
    assert!(db.skills().unwrap().is_empty());
    let mut builtin = sample_skill("builtin-one", "正文");
    builtin.is_builtin = true;
    let (installed, _) = db.install_skill(&builtin, true).unwrap();
    assert!(db.delete_skill(installed.id).is_err());
    db.set_skill_state(installed.id, false, false).unwrap();
    assert!(!db.skill(installed.id).unwrap().unwrap().is_enabled);
}

/// 世界观数据、导出与工作流：实体关系清理、伏笔/文档层级、导出范围，以及工作流节点与运行记录。
#[test]
fn world_data_export_and_workflow_flow() {
    let db = TempWork::new("world");
    // 大纲与节拍：单行覆盖、估算章数不为负。
    assert_eq!(db.outline().unwrap(), Outline::default());
    db.save_outline(&Outline {
        outline_premise: "前提".to_owned(),
        outline_goal: "目标".to_owned(),
        ..Outline::default()
    })
    .unwrap();
    db.save_outline(&Outline {
        outline_premise: "前提".to_owned(),
        outline_goal: "新目标".to_owned(),
        ..Outline::default()
    })
    .unwrap();
    assert_eq!(
        (
            db.outline().unwrap().outline_premise.as_str(),
            db.outline().unwrap().outline_goal.as_str()
        ),
        ("前提", "新目标")
    );
    let mut beat = db.create_beat("第 3 年冬", "主角失去导师").unwrap();
    let second = db.create_beat("第 4 年春", "").unwrap();
    assert_eq!((beat.sort_order, second.sort_order), (0, 1));
    beat.estimated_chapters = -4;
    beat.beat_result = "导师留下遗物".to_owned();
    db.update_beat(&beat).unwrap();
    assert_eq!(
        (
            db.beats().unwrap()[0].estimated_chapters,
            db.beats().unwrap()[0].beat_result.as_str()
        ),
        (0, "导师留下遗物")
    );
    db.delete_beat(beat.id).unwrap();
    assert_eq!(db.beats().unwrap().len(), 1);

    // 人物、实体、关系：跨表查名、终止保留记录、删除连带清理。
    let mut hero = db.create_character(" 林渊 ").unwrap();
    assert_eq!(hero.character_name, "林渊");
    hero.character_role = "主角".to_owned();
    hero.character_behavior_tags = vec![BehaviorTag {
        behavior_tag: "沉默".to_owned(),
        trigger_context: "被追问身世时".to_owned(),
    }];
    hero.character_aliases = vec!["渊哥".to_owned()];
    hero.knowledge_boundary = "不知道父亲还活着".to_owned();
    db.update_character(&hero).unwrap();
    let back = db.character(hero.id).unwrap().unwrap();
    assert_eq!(
        (
            back.character_behavior_tags[0].trigger_context.as_str(),
            back.knowledge_boundary.as_str()
        ),
        ("被追问身世时", "不知道父亲还活着")
    );
    let sword = db.create_entity(EntityKind::Item, "断剑").unwrap();
    let city = db.create_entity(EntityKind::Location, "临渊城").unwrap();
    let mut sword_edit = sword.clone();
    sword_edit.entity_properties = serde_json::json!({ "level": 3 });
    db.update_entity(&sword_edit).unwrap();
    let relation = db
        .create_relation(
            EntityRef::new(EntityKind::Character, hero.id),
            EntityRef::new(EntityKind::Item, sword.id),
            "持有",
        )
        .unwrap();
    assert_eq!(
        db.entity_name(EntityRef::new(EntityKind::Character, hero.id))
            .unwrap()
            .as_deref(),
        Some("林渊")
    );
    let mut terminated = relation;
    terminated.is_active = false;
    terminated.change_reason = "断剑被夺".to_owned();
    db.update_relation(&terminated).unwrap();
    assert!(db.relations(true).unwrap().is_empty());
    assert_eq!(db.relations(false).unwrap()[0].change_reason, "断剑被夺");
    db.delete_entity(sword.id).unwrap();
    assert!(db.relations(false).unwrap().is_empty());
    let to_city = db
        .create_relation(
            EntityRef::new(EntityKind::Character, hero.id),
            EntityRef::new(EntityKind::Location, city.id),
            "居住",
        )
        .unwrap();
    db.delete_character(hero.id).unwrap();
    assert_eq!(
        (db.relation(to_city.id).unwrap(), db.characters().unwrap().len()),
        (None, 0)
    );

    // 伏笔状态排序与文档树级联。
    let a = db.create_foreshadowing("玉佩", "母亲留下的玉佩会发光").unwrap();
    let b = db.create_foreshadowing("老仆", "老仆其实会武").unwrap();
    let mut planted = b.clone();
    planted.foreshadow_status = ForeshadowStatus::Planted;
    db.update_foreshadowing(&planted).unwrap();
    assert_eq!(
        db.foreshadowings()
            .unwrap()
            .into_iter()
            .map(|f| f.foreshadow_title)
            .collect::<Vec<_>>(),
        ["玉佩", "老仆"]
    );
    let mut paid = a.clone();
    paid.foreshadow_status = ForeshadowStatus::Paid;
    paid.foreshadow_payoff = "玉佩是开启祖地的钥匙".to_owned();
    db.update_foreshadowing(&paid).unwrap();
    assert_eq!(
        db.foreshadowings()
            .unwrap()
            .into_iter()
            .map(|f| f.foreshadow_title)
            .collect::<Vec<_>>(),
        ["老仆", "玉佩"]
    );
    db.delete_foreshadowing(a.id).unwrap();
    let folder = db.create_document(None, true, "世界观").unwrap();
    let mut document = db.create_document(Some(folder.id), false, "力量体系").unwrap();
    document.document_content = "# 体系\n\n九品制。".to_owned();
    db.update_document(&document).unwrap();
    assert_eq!(db.documents().unwrap().len(), 2);
    db.delete_document(folder.id).unwrap();
    assert!(db.documents().unwrap().is_empty());

    // 导出：章节顺序与编号、Markdown、范围与已删章节。
    let volume = db.create_chapter(None, ChapterKind::Volume, "少年游", None).unwrap();
    let mut first = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "下山", None)
        .unwrap();
    first.chapter_content = "他背着断剑下山。".to_owned();
    first.chapter_outline = "主角离开青石镇。".to_owned();
    db.update_chapter(&first).unwrap();
    let mut second_doc = db.create_document(None, false, "力量体系").unwrap();
    second_doc.document_content = "九品制。".to_owned();
    db.update_document(&second_doc).unwrap();
    let body = db.export(&ExportOptions::body_only()).unwrap();
    assert_eq!(body.chapter_count, 1);
    assert!(body.export_text.contains("第一章 下山") && !body.export_text.contains("主角离开青石镇。"));
    let markdown = db
        .export(&ExportOptions {
            export_format: ExportFormat::Markdown,
            number_style: NumberStyle::Arabic,
            heading_align: HeadingAlign::Left,
            ..ExportOptions::default()
        })
        .unwrap();
    assert!(markdown.export_text.contains("# 第1卷 少年游") && markdown.export_text.contains("## 第1章 下山"));
    let full = db
        .export(&ExportOptions {
            include_outline: true,
            include_documents: true,
            include_story_outline: true,
            ..ExportOptions::default()
        })
        .unwrap();
    assert!(
        full.export_text.contains("【章纲】")
            && full.export_text.contains("九品制。")
            && full.export_text.contains("【核心前提】")
    );
    db.delete_chapter(volume.id).unwrap();
    assert_eq!(db.export(&ExportOptions::body_only()).unwrap().chapter_count, 0);

    // 工作流：建改、节点重排/软删、运行记录追加与结束、整条删除级联隐藏。
    let workflow = db.create_workflow("  整本书流水线  ", "从设定到正文").unwrap();
    assert_eq!(
        (
            workflow.workflow_name.as_str(),
            workflow.target_chapter_count,
            workflow.created_by.as_str()
        ),
        ("整本书流水线", 3, "user")
    );
    let mut edited = workflow.clone();
    edited.workflow_name = "短篇流水线".to_owned();
    edited.target_chapter_count = 5;
    edited.is_enabled = false;
    db.update_workflow(&edited).unwrap();
    assert_eq!(
        (
            db.workflow(workflow.id).unwrap().unwrap().workflow_name.as_str(),
            db.workflow(workflow.id).unwrap().unwrap().target_chapter_count
        ),
        ("短篇流水线", 5)
    );
    let character = db
        .create_workflow_node(workflow.id, WorkflowNodeKind::Character)
        .unwrap();
    let outline = db.create_workflow_node(workflow.id, WorkflowNodeKind::Outline).unwrap();
    let mut write = db.create_workflow_node(workflow.id, WorkflowNodeKind::Write).unwrap();
    assert_eq!(
        (
            character.sort_order,
            outline.sort_order,
            write.sort_order,
            write.node_word_count
        ),
        (0, 1, 2, 2000)
    );
    write.node_content = "多用短句".to_owned();
    write.node_word_count = 3000;
    write.is_auto_fix = false;
    db.update_workflow_node(&write).unwrap();
    let reloaded = db.workflow_node(write.id).unwrap().unwrap();
    assert_eq!(
        (
            reloaded.node_content.as_str(),
            reloaded.node_word_count,
            reloaded.is_auto_fix
        ),
        ("多用短句", 3000, false)
    );
    db.reorder_workflow_nodes(workflow.id, &[write.id, character.id, outline.id])
        .unwrap();
    assert_eq!(
        db.workflow_nodes(workflow.id)
            .unwrap()
            .into_iter()
            .map(|n| n.id)
            .collect::<Vec<_>>(),
        [write.id, character.id, outline.id]
    );
    db.delete_workflow_node(outline.id).unwrap();
    assert_eq!(db.workflow_nodes(workflow.id).unwrap().len(), 2);
    let run = db.create_workflow_run(workflow.id).unwrap();
    assert_eq!((run.run_status, run.finished_at), (WorkflowRunStatus::Running, None));
    db.append_workflow_run_summary(run.id, "章纲规划完成").unwrap();
    db.append_workflow_run_summary(run.id, "已写出第 1 章").unwrap();
    db.finish_workflow_run(run.id, WorkflowRunStatus::Completed, "全部完成")
        .unwrap();
    let finished = db.workflow_run(run.id).unwrap().unwrap();
    assert_eq!(
        (
            finished.run_status,
            finished.run_summary.as_str(),
            finished.finished_at.is_some()
        ),
        (WorkflowRunStatus::Completed, "全部完成", true)
    );
    db.delete_workflow(workflow.id).unwrap();
    assert!(db.workflow(workflow.id).unwrap().is_none());
    assert!(db.workflow_nodes(workflow.id).unwrap().is_empty() && db.workflow_runs(workflow.id, 8).unwrap().is_empty());
}
