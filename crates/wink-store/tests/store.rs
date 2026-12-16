//! 存储层长链路测试：库结构、迁移、全局库业务流与作品库业务流。

mod support;

use support::{TempStore, TempWork};

use wink_core::ai::{
    Agent, AgentRole, AgentRule, Feature, Memory, MemoryKind, MemoryPriority, Message, MessageKind, ModelCaps,
    Permission, PermissionScope, Protocol, ReferenceKind, Scope, SessionMode, Skill, SkillReference, SkillRevisionKind,
    Slot, ToolPermission, UsageRecord,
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

const AUDIT_COLUMNS: [&str; 6] = [
    "created_at",
    "created_by",
    "updated_at",
    "updated_by",
    "deleted_at",
    "remark",
];

fn run(connection: &rusqlite::Connection, migrations: &[(i64, &str)]) {
    for (_, sql) in migrations {
        connection.execute_batch(sql).unwrap();
    }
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

/// 库结构：表清单、审计列、外键级联、唯一约束、迁移原子性、顺序与幂等。
#[test]
fn schema_constraints_and_migrations_hold() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    run(&connection, &[(1, GLOBAL_1), (2, GLOBAL_V2)]);
    let global_tables = tables(&connection);
    let expected_global = "works collections collection_members providers models slots agents tool_permissions usage_records settings app_state";
    for expected in expected_global.split_whitespace() {
        assert!(
            global_tables.iter().any(|table_name| table_name == expected),
            "全局库缺少表 {expected}：{global_tables:?}"
        );
    }
    for table_name in ["works", "collections", "providers", "models", "agents"] {
        let found = columns(&connection, table_name);
        for expected in AUDIT_COLUMNS {
            assert!(
                found.iter().any(|column| column == expected),
                "{table_name} 缺少 {expected}：{found:?}"
            );
        }
    }

    let connection = rusqlite::Connection::open_in_memory().unwrap();
    run(&connection, &[(1, WORK_1), (2, WORK_V2), (3, WORK_V3)]);
    let work_tables = tables(&connection);
    let expected_work = "outline beats chapters characters entities relations foreshadowings documents revisions story_states sessions messages agent_rules skills skill_references skill_revisions memories tasks tips workflows workflow_nodes workflow_runs";
    for expected in expected_work.split_whitespace() {
        assert!(
            work_tables.iter().any(|table_name| table_name == expected),
            "作品库缺少表 {expected}：{work_tables:?}"
        );
    }
    let audit_work = "chapters characters entities relations foreshadowings documents skills memories tasks agent_rules workflows workflow_nodes workflow_runs";
    for table_name in audit_work.split_whitespace() {
        let found = columns(&connection, table_name);
        for expected in AUDIT_COLUMNS {
            assert!(
                found.iter().any(|column| column == expected),
                "{table_name} 缺少 {expected}：{found:?}"
            );
        }
    }

    // 外键级联：删卷连带删子章与版本；技能调用名唯一。
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    run(&connection, &[(1, WORK_1)]);
    connection
        .execute(
            "INSERT INTO chapters (id, chapter_title, created_at, updated_at) VALUES (1, '卷', 0, 0)",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO chapters (id, parent_id, chapter_title, created_at, updated_at) VALUES (2, 1, '章', 0, 0)",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO revisions (chapter_id, revision_content, created_at) VALUES (2, '正文', 0)",
            [],
        )
        .unwrap();
    connection.execute("DELETE FROM chapters WHERE id = 1", []).unwrap();
    let chapters: i64 = connection
        .query_row("SELECT COUNT(*) FROM chapters", [], |r| r.get(0))
        .unwrap();
    let revisions: i64 = connection
        .query_row("SELECT COUNT(*) FROM revisions", [], |r| r.get(0))
        .unwrap();
    assert_eq!((chapters, revisions), (0, 0), "删卷要连带删子章与版本");
    let insert = "INSERT INTO skills (call_name, skill_name, created_at, updated_at) VALUES ('a', 'A', 0, 0)";
    connection.execute(insert, []).unwrap();
    assert!(connection.execute(insert, []).is_err(), "调用名要唯一");

    // 迁移原子性：一条失败整体回滚，不留半张表。
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    let failing = [
        (1, "CREATE TABLE a (id INTEGER);"),
        (2, "CREATE TABLE b (id INTEGER); SYNTAX ERROR"),
    ];
    assert!(apply(&connection, &failing).is_err());
    assert_eq!(current_version(&connection).unwrap(), 0);
    for table_name in ["a", "b"] {
        let exists: Option<String> = connection
            .query_row("SELECT name FROM sqlite_master WHERE name = ?1", [table_name], |row| {
                row.get(0)
            })
            .ok();
        assert_eq!(exists, None, "表 {table_name} 不该留下");
    }

    // 幂等与顺序：跑过的不再跑；旧序号重放不报错；全局库与作品库各记各的序号。
    assert_eq!(migrate_global(&connection).unwrap(), 2);
    assert_eq!(migrate_global(&connection).unwrap(), 0);
    assert_eq!(integrity_check(&connection).unwrap(), "ok");
    assert_eq!(migrate_work(&connection).unwrap(), 1, "只补跑第 3 版工作流表");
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
}

/// 作品与书架：建库、改名、筛选、集合、键值表、软删与文件删除。
#[test]
fn works_collections_and_settings_flow() {
    let store = TempStore::new("work");
    let work = store.create_work("  剑与回响  ", " 作者 ").unwrap();
    assert_eq!(work.work_title, "剑与回响");
    assert_eq!(work.author_name, "作者");
    assert_eq!(work.work_status, WorkStatus::Drafting);
    assert_eq!(work.work_origin, WorkOrigin::Original);
    let path = store.paths().work_db(work.id);
    assert!(path.is_file());
    let db = store.open_work(work.id).unwrap();
    assert_eq!(db.work_id(), work.id);
    drop(db);

    let mut edited = work.clone();
    edited.work_title = "剑与回响 II".to_owned();
    edited.work_status = WorkStatus::Active;
    edited.work_tags = vec!["玄幻".to_owned(), "群像".to_owned()];
    store.update_work(&edited).unwrap();
    let back = store.work(work.id).unwrap().unwrap();
    assert_eq!(back.work_title, "剑与回响 II");
    assert_eq!(back.work_tags, ["玄幻", "群像"]);
    assert!(back.updated_at >= work.updated_at);

    // 筛选：按状态、按集合；集合成员去重，重命名与移出。
    let other = store.create_work("雨夜", "").unwrap();
    let mut done = other.clone();
    done.work_status = WorkStatus::Completed;
    store.update_work(&done).unwrap();
    let collection = store.create_collection("玄幻").unwrap();
    store.add_to_collection(collection.id, work.id).unwrap();
    store.add_to_collection(collection.id, work.id).unwrap();
    assert_eq!(store.works().unwrap().len(), 2);
    let done = store.work(other.id).unwrap().unwrap();
    assert_eq!(store.works_filtered(Some(WorkStatus::Completed), None).unwrap(), [done]);
    assert_eq!(
        store.works_filtered(None, Some(collection.id)).unwrap(),
        std::slice::from_ref(&back)
    );
    assert_eq!(store.collections_of(work.id).unwrap(), [collection.id]);
    store.rename_collection(collection.id, "奇幻").unwrap();
    assert_eq!(store.collections().unwrap()[0].collection_name, "奇幻");
    store.remove_from_collection(collection.id, work.id).unwrap();
    assert!(store.works_filtered(None, Some(collection.id)).unwrap().is_empty());
    store.delete_collection(collection.id).unwrap();
    assert!(store.collections().unwrap().is_empty());

    // 设置与应用状态是两套同构的键值表。
    assert_eq!(store.setting("theme").unwrap(), None);
    store.set_setting("theme", "ink").unwrap();
    store.set_setting("theme", "paper").unwrap();
    assert_eq!(store.setting("theme").unwrap().as_deref(), Some("paper"));
    store.set_state("last_work", "7").unwrap();
    assert_eq!(store.state("last_work").unwrap().as_deref(), Some("7"));
    assert_eq!(store.state("missing").unwrap(), None);

    // 删除：全局库软删，作品库文件真删。
    store.delete_work(work.id).unwrap();
    assert_eq!(store.work(work.id).unwrap(), None);
    assert!(!path.exists());
    assert!(store.open_work(work.id).is_err());
}

/// 供应商、模型、槽位回退链与用量汇总。
#[test]
fn providers_models_slots_and_usage_flow() {
    let store = TempStore::new("provider");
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
    // 同名模型只更新显示名与能力，标识不变。
    let again = store
        .upsert_model(provider.id, "deepseek-chat", "聊天", ModelCaps::default())
        .unwrap();
    assert_eq!(again.id, chat.id);
    assert_eq!(again.model_label, "聊天");
    assert!(!again.model_caps.supports_tools);
    let reasoner = store.upsert_model(provider.id, "deepseek-reasoner", "", caps).unwrap();
    assert_eq!(store.models_of(provider.id).unwrap().len(), 2);

    // 槽位回退链：未绑定或停用的槽位跟随主对话。
    assert_eq!(store.resolve_slot(Slot::Chat).unwrap(), None);
    store.set_slot(Slot::Chat, Some(chat.id), true).unwrap();
    store.set_slot(Slot::Review, Some(reasoner.id), true).unwrap();
    assert_eq!(store.resolve_slot(Slot::Chat).unwrap().unwrap().id, chat.id);
    assert_eq!(store.resolve_slot(Slot::Review).unwrap().unwrap().id, reasoner.id);
    assert_eq!(store.resolve_slot(Slot::Writer).unwrap().unwrap().id, chat.id);
    store.set_slot(Slot::Review, Some(reasoner.id), false).unwrap();
    assert_eq!(store.resolve_slot(Slot::Review).unwrap().unwrap().id, chat.id);
    assert_eq!(store.slots().unwrap().len(), Slot::ALL.len());

    // 删模型解绑槽位；删供应商连带软删模型并清空槽位。
    store.delete_model(reasoner.id).unwrap();
    assert_eq!(store.resolve_slot(Slot::Review).unwrap().unwrap().id, chat.id);
    store
        .update_provider(&wink_core::ai::Provider {
            is_enabled: false,
            ..provider.clone()
        })
        .unwrap();
    assert!(!store.provider(provider.id).unwrap().unwrap().is_enabled);
    store.delete_provider(provider.id).unwrap();
    assert!(store.models().unwrap().is_empty());
    assert_eq!(store.resolve_slot(Slot::Chat).unwrap(), None);

    // 用量按功能汇总，早于起点的记录不算。
    let record = |usage_feature: Feature, created_at: i64| UsageRecord {
        id: 0,
        work_id: None,
        session_id: None,
        provider_id: 1,
        model_id: 1,
        usage_feature,
        token_usage: Usage {
            input_tokens: 10,
            output_tokens: 5,
            ..Usage::default()
        },
        created_at,
    };
    store.record_usage(&record(Feature::Chat, 200)).unwrap();
    store.record_usage(&record(Feature::Chat, 300)).unwrap();
    store.record_usage(&record(Feature::Theater, 300)).unwrap();
    store.record_usage(&record(Feature::Chat, 50)).unwrap();
    let summary = store.usage_since(100).unwrap();
    assert_eq!(summary.usage_requests, 3);
    assert_eq!(summary.usage_total.input_tokens, 30);
    assert_eq!(summary.usage_total.output_tokens, 15);
    let chat_usage = summary
        .usage_by_feature
        .iter()
        .find(|(feature, _, _)| *feature == Feature::Chat)
        .unwrap();
    assert_eq!(chat_usage.1, 2);
}

/// 智能体作品级覆盖与工具权限替换语义。
#[test]
fn agents_and_permissions_flow() {
    let store = TempStore::new("agent");
    let global = Agent {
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
    };
    let global = store.create_agent(&global).unwrap();
    let custom = store
        .create_agent(&Agent {
            agent_name: "自定义".to_owned(),
            is_builtin: false,
            agent_slug: "custom".to_owned(),
            ..global.clone()
        })
        .unwrap();
    let work = store.create_work("作品", "").unwrap();
    let override_work = store
        .create_agent(&Agent {
            agent_scope: Scope::Work,
            work_id: Some(work.id),
            system_prompt: "作品提示".to_owned(),
            is_builtin: false,
            ..global.clone()
        })
        .unwrap();

    // 作品级同名条目盖住全局条目，自定义条目共存。
    let for_work = store.agents(Some(work.id)).unwrap();
    assert_eq!(for_work.len(), 2);
    let main = for_work.iter().find(|agent| agent.agent_name == "主笔").unwrap();
    assert_eq!(main.id, override_work.id);
    assert_eq!(main.system_prompt, "作品提示");
    assert_eq!(main.tool_allowlist, ["chapters"]);
    assert!(for_work.iter().any(|agent| agent.id == custom.id));
    assert_eq!(store.agents(None).unwrap().len(), 2);

    // 内置人格不可删；删掉作品级覆盖后全局条目重新生效。
    assert!(store.delete_agent(global.id).is_err());
    store.delete_agent(override_work.id).unwrap();
    let for_work = store.agents(Some(work.id)).unwrap();
    assert!(for_work.iter().any(|agent| agent.id == global.id));
    store.delete_agent(custom.id).unwrap();

    // 权限按（工具名、动作、范围、范围标识）替换；可空列用 IS 匹配。
    let global_rule = ToolPermission {
        tool_name: "chapters".to_owned(),
        tool_action: "*".to_owned(),
        permission_decision: Permission::Allow,
        permission_scope: PermissionScope::Global,
        permission_scope_id: None,
    };
    store.set_tool_permission(&global_rule).unwrap();
    store
        .set_tool_permission(&ToolPermission {
            permission_decision: Permission::Deny,
            ..global_rule.clone()
        })
        .unwrap();
    store
        .set_tool_permission(&ToolPermission {
            tool_name: "chapters".to_owned(),
            tool_action: "delete".to_owned(),
            permission_decision: Permission::Ask,
            permission_scope: PermissionScope::Work,
            permission_scope_id: Some(7),
        })
        .unwrap();
    let rules = store.tool_permissions().unwrap();
    assert_eq!(rules.len(), 2);
    assert!(
        rules.iter().any(
            |rule| rule.permission_decision == Permission::Deny && rule.permission_scope == PermissionScope::Global
        )
    );
    assert!(
        rules
            .iter()
            .any(|rule| rule.tool_action == "delete" && rule.permission_scope_id == Some(7))
    );
    store
        .clear_tool_permission("chapters", "*", PermissionScope::Global, None)
        .unwrap();
    assert_eq!(store.tool_permissions().unwrap().len(), 1);
}

/// 作品库写作对象：章节树、审计字段、版本、故事状态、大纲节拍、人物、实体关系、伏笔与文档。
#[test]
fn world_building_data_round_trips() {
    let db = TempWork::new("chapter");
    let volume = db.create_chapter(None, ChapterKind::Volume, "第一卷", None).unwrap();
    let a = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
        .unwrap();
    let b = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "异变", None)
        .unwrap();
    assert_eq!((a.sort_order, b.sort_order), (0, 1));
    assert_eq!(a.created_by, "user");

    // 字数由存储层重算，张力夹在 0–10，updated_by 记录改动来源。
    let mut edited = a.clone();
    edited.chapter_content = "你好，世界！Hello world。".to_owned();
    edited.chapter_status = ChapterStatus::Done;
    edited.chapter_tension = 99;
    edited.updated_by = wink_core::Actor::Agent.label().to_owned();
    db.update_chapter(&edited).unwrap();
    let back = db.chapter(a.id).unwrap().unwrap();
    assert_eq!(back.word_count, 6);
    assert_eq!(back.chapter_status, ChapterStatus::Done);
    assert_eq!(back.chapter_tension, 10);
    assert_eq!(back.updated_by, "agent");
    assert_eq!(back.created_by, "user");
    assert_eq!(db.total_word_count().unwrap(), 6);

    // 移动章节、删卷级联删章。
    db.move_chapter(b.id, None, 0).unwrap();
    let all = db.chapters().unwrap();
    assert_eq!(all.iter().find(|chapter| chapter.id == b.id).unwrap().parent_id, None);
    db.delete_chapter(volume.id).unwrap();
    assert_eq!(db.chapter(a.id).unwrap(), None);
    assert!(db.update_chapter(&edited).is_err());

    // 版本历史：最新在前、裁剪保留、回滚先留当前快照、章节删除后隐藏。
    let chapter = db.create_chapter(None, ChapterKind::Chapter, "第一章", None).unwrap();
    let mut with_body = chapter.clone();
    with_body.chapter_content = "初稿".to_owned();
    db.update_chapter(&with_body).unwrap();
    db.add_revision(chapter.id, "第一章", "初稿", ChangeSource::Manual)
        .unwrap();
    db.add_revision(chapter.id, "第一章", "AI 版", ChangeSource::Ai)
        .unwrap();
    db.add_revision(chapter.id, "第一章", "定稿", ChangeSource::Rollback)
        .unwrap();
    let revisions = db.revisions(chapter.id).unwrap();
    assert_eq!(revisions.len(), 3);
    assert_eq!(revisions[0].revision_content, "定稿");
    let kept = db.prune_revisions(chapter.id, 2).unwrap();
    assert_eq!(kept, 1);
    let remaining = db.revisions(chapter.id).unwrap();
    let earliest = remaining.last().unwrap().clone();
    let restored = db.restore_revision(chapter.id, earliest.id).unwrap();
    assert_eq!(restored.chapter_content, "AI 版");
    assert_eq!(restored.updated_by, "rollback");
    assert_eq!(db.revisions(chapter.id).unwrap().len(), 3, "回滚前留一份快照");
    db.delete_chapter(chapter.id).unwrap();
    assert!(db.revisions(chapter.id).unwrap().is_empty());

    // 故事状态只追加，取最近几份。
    for i in 0..5 {
        db.add_story_state(None, &format!("第 {i} 份"), &serde_json::json!({ "i": i }))
            .unwrap();
    }
    let states = db.story_states(2).unwrap();
    assert_eq!(states.len(), 2);
    assert_eq!(states[0].state_summary, "第 4 份");
    assert_eq!(states[0].state_payload["i"], 4);

    // 大纲单行覆盖，节拍按顺序且估算章数不为负。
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
    assert_eq!(db.outline().unwrap().outline_premise, "前提");
    assert_eq!(db.outline().unwrap().outline_goal, "新目标");
    let beat = db.create_beat("第 3 年冬", "主角失去导师").unwrap();
    let second = db.create_beat("第 4 年春", "").unwrap();
    assert_eq!((beat.sort_order, second.sort_order), (0, 1));
    let mut beat = beat;
    beat.estimated_chapters = -4;
    beat.beat_result = "导师留下遗物".to_owned();
    db.update_beat(&beat).unwrap();
    assert_eq!(db.beats().unwrap()[0].estimated_chapters, 0);
    assert_eq!(db.beats().unwrap()[0].beat_result, "导师留下遗物");
    db.delete_beat(beat.id).unwrap();
    assert_eq!(db.beats().unwrap().len(), 1);

    // 人物全档案。
    let hero = db.create_character(" 林渊 ").unwrap();
    assert_eq!(hero.character_name, "林渊");
    let mut hero = hero;
    hero.character_role = "主角".to_owned();
    hero.character_behavior_tags = vec![BehaviorTag {
        behavior_tag: "沉默".to_owned(),
        trigger_context: "被追问身世时".to_owned(),
    }];
    hero.character_aliases = vec!["渊哥".to_owned()];
    hero.knowledge_boundary = "不知道父亲还活着".to_owned();
    db.update_character(&hero).unwrap();
    let back = db.character(hero.id).unwrap().unwrap();
    assert_eq!(back.character_behavior_tags[0].trigger_context, "被追问身世时");
    assert_eq!(back.character_aliases, ["渊哥"]);
    assert_eq!(back.knowledge_boundary, "不知道父亲还活着");

    // 实体与关系：人物不在实体表，跨表查名；终止关系保留记录，删除连带清理。
    let sword = db.create_entity(EntityKind::Item, "断剑").unwrap();
    let city = db.create_entity(EntityKind::Location, "临渊城").unwrap();
    let mut sword = sword;
    sword.entity_tags = vec!["武器".to_owned()];
    sword.entity_properties = serde_json::json!({ "level": 3 });
    db.update_entity(&sword).unwrap();
    assert_eq!(db.entity(sword.id).unwrap().unwrap().entity_properties["level"], 3);
    assert_eq!(db.entities_of(EntityKind::Item).unwrap().len(), 1);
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
    assert_eq!(
        db.relations_of(EntityRef::new(EntityKind::Item, sword.id))
            .unwrap()
            .len(),
        1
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
    assert_eq!(db.relation(to_city.id).unwrap(), None);
    assert!(db.characters().unwrap().is_empty());

    // 伏笔账本按状态排序：未埋的在前，已兑的在后。
    let a = db.create_foreshadowing("玉佩", "母亲留下的玉佩会发光").unwrap();
    let b = db.create_foreshadowing("老仆", "老仆其实会武").unwrap();
    let mut planted = b.clone();
    planted.foreshadow_status = ForeshadowStatus::Planted;
    db.update_foreshadowing(&planted).unwrap();
    let order = |db: &TempWork| -> Vec<String> {
        db.foreshadowings()
            .unwrap()
            .into_iter()
            .map(|item| item.foreshadow_title)
            .collect()
    };
    assert_eq!(order(&db), ["玉佩", "老仆"]);
    let mut paid = a.clone();
    paid.foreshadow_status = ForeshadowStatus::Paid;
    paid.foreshadow_payoff = "玉佩是开启祖地的钥匙".to_owned();
    db.update_foreshadowing(&paid).unwrap();
    assert_eq!(order(&db), ["老仆", "玉佩"]);
    db.delete_foreshadowing(a.id).unwrap();
    assert_eq!(db.foreshadowings().unwrap().len(), 1);

    // 文档树：文件夹与子文档，删文件夹连带隐藏子文档。
    let folder = db.create_document(None, true, "世界观").unwrap();
    let document = db.create_document(Some(folder.id), false, "力量体系").unwrap();
    let mut edited = document;
    edited.document_content = "# 体系\n\n九品制。".to_owned();
    db.update_document(&edited).unwrap();
    assert_eq!(db.documents().unwrap().len(), 2);
    db.delete_document(folder.id).unwrap();
    assert!(db.documents().unwrap().is_empty());
}

/// 作品库智能体侧数据：会话消息、规则记忆待办灵感、技能安装升级与变更历史。
#[test]
fn sessions_rules_memories_and_skills_flow() {
    let db = TempWork::new("session");
    let session = db.create_session("  构思  ", SessionMode::Theater, None, None).unwrap();
    assert_eq!(session.session_title, "构思");
    assert_eq!(session.session_mode, SessionMode::Theater);
    assert_eq!(session.work_id, Some(db.work_id()));
    let mut edited = session.clone();
    edited.session_config = serde_json::json!({ "rounds": 3 });
    db.update_session(&edited).unwrap();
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
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].speaker_name.as_deref(), Some("林渊"));
    assert_eq!(messages[0].token_usage.unwrap().output_tokens, 20);
    assert_eq!(messages[1].message_content, "好");
    assert!(messages[0].id < messages[1].id);
    db.delete_session(session.id).unwrap();
    assert!(db.messages(session.id).unwrap().is_empty());

    // 规则、记忆、待办、灵感。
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
        None,
        "重复内容不新增"
    );
    assert_eq!(
        db.add_memory(MemoryKind::Fact, MemoryPriority::Context, "   ", None)
            .unwrap(),
        None,
        "空内容忽略"
    );
    // 来源会话不存在时留空，而不是拒绝这条记忆。
    assert!(
        db.add_memory(MemoryKind::Fact, MemoryPriority::Context, "来自会话", Some(session.id))
            .unwrap()
            .is_some()
    );
    assert!(
        db.add_memory(MemoryKind::Fact, MemoryPriority::Context, "来自已删除的会话", Some(999))
            .unwrap()
            .is_some()
    );
    let memories = db.memories().unwrap();
    assert_eq!(memories.len(), 3);
    assert_eq!(memories[0].memory_scope, Scope::Work);
    assert_eq!(memories[1].source_session_id, Some(session.id));
    assert_eq!(memories[2].source_session_id, None);
    db.update_memory(&Memory {
        memory_priority: MemoryPriority::Context,
        ..memories[0].clone()
    })
    .unwrap();
    assert_eq!(db.memories().unwrap()[0].memory_priority, MemoryPriority::Context);
    for memory in db.memories().unwrap() {
        db.delete_memory(memory.id).unwrap();
    }
    assert!(db.memories().unwrap().is_empty());

    let task = db.create_task(" 补完第三卷大纲 ", TaskSource::Ai).unwrap();
    assert_eq!(task.task_title, "补完第三卷大纲");
    assert_eq!(task.work_id, Some(db.work_id()));
    db.set_task_status(task.id, TaskStatus::Done).unwrap();
    assert_eq!(db.tasks().unwrap()[0].task_status, TaskStatus::Done);
    db.delete_task(task.id).unwrap();
    let tip = db.create_tip("  雨夜追车  ").unwrap();
    assert_eq!(tip.tip_content, "雨夜追车");
    db.delete_tip(tip.id).unwrap();
    assert!(db.tips().unwrap().is_empty());

    // 技能：调用名唯一，覆盖升级留历史，附件随版本替换；内置技能不可删。
    let (installed, existed) = db.install_skill(&sample_skill("chapter-writing", "v1"), false).unwrap();
    assert!(!existed);
    assert_eq!(installed.skill_version, 1);
    assert_eq!(
        installed.skill_references[0].reference_size,
        "300 字一个爽点".len() as i64
    );
    assert_eq!(
        db.skill_by_call_name("chapter-writing").unwrap().unwrap().id,
        installed.id
    );
    assert!(db.install_skill(&sample_skill("chapter-writing", "v2"), false).is_err());
    let (upgraded, existed) = db.install_skill(&sample_skill("chapter-writing", "v2"), true).unwrap();
    assert!(existed);
    assert_eq!(upgraded.id, installed.id);
    assert_eq!(upgraded.skill_version, 2);
    assert_eq!(upgraded.skill_body, "v2");
    let history = db.skill_revisions(installed.id).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].revision_kind, SkillRevisionKind::Upgrade);
    assert_eq!(history[1].revision_kind, SkillRevisionKind::Install);
    assert_eq!(
        db.reference(installed.id, "density.md")
            .unwrap()
            .unwrap()
            .reference_content,
        "300 字一个爽点"
    );
    assert_eq!(db.reference(installed.id, "missing.md").unwrap(), None);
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

/// 导出：章节顺序与编号、Markdown 与阿拉伯数字、范围包含大纲文档、跳过已删章节。
#[test]
fn exporting_covers_formats_scope_and_deleted_chapters() {
    let db = TempWork::new("export");
    let volume = db.create_chapter(None, ChapterKind::Volume, "少年游", None).unwrap();
    let mut first = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "下山", None)
        .unwrap();
    first.chapter_content = "他背着断剑下山。".to_owned();
    first.chapter_outline = "主角离开青石镇。".to_owned();
    db.update_chapter(&first).unwrap();
    let mut second = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "夜雨", None)
        .unwrap();
    second.chapter_content = "雨下了三天。".to_owned();
    db.update_chapter(&second).unwrap();

    let result = db.export(&ExportOptions::body_only()).unwrap();
    assert_eq!(result.chapter_count, 2);
    assert!(result.export_text.contains("第一卷 少年游"));
    assert!(result.export_text.contains("第一章 下山"));
    assert!(result.export_text.contains("第二章 夜雨"));
    assert!(!result.export_text.contains("主角离开青石镇。"), "默认不导出章纲");
    assert!(result.export_text.find("第一章").unwrap() < result.export_text.find("第二章").unwrap());

    // Markdown 与阿拉伯数字编号。
    let options = ExportOptions {
        export_format: ExportFormat::Markdown,
        number_style: NumberStyle::Arabic,
        heading_align: HeadingAlign::Left,
        ..ExportOptions::default()
    };
    let markdown = db.export(&options).unwrap();
    assert!(markdown.export_text.contains("# 第1卷 少年游"));
    assert!(markdown.export_text.contains("## 第1章 下山"));

    // 导出范围带上章纲、设定文档与全书大纲。
    let mut document = db.create_document(None, false, "力量体系").unwrap();
    document.document_content = "九品制。".to_owned();
    db.update_document(&document).unwrap();
    db.save_outline(&Outline {
        outline_premise: "断剑里封着剑意。".to_owned(),
        ..Outline::default()
    })
    .unwrap();
    let full = db
        .export(&ExportOptions {
            include_outline: true,
            include_documents: true,
            include_story_outline: true,
            ..ExportOptions::default()
        })
        .unwrap();
    assert!(full.export_text.contains("【章纲】"));
    assert!(full.export_text.contains("主角离开青石镇。"));
    assert!(full.export_text.contains("九品制。"));
    assert!(full.export_text.contains("【核心前提】"));
    assert!(full.export_text.contains("断剑里封着剑意。"));

    // 已删除的章节不进导出。
    db.delete_chapter(volume.id).unwrap();
    let empty = db.export(&ExportOptions::body_only()).unwrap();
    assert_eq!(empty.chapter_count, 0);
    assert!(!empty.export_text.contains("下山"));
}

/// 工作流建改删、节点增删改与重排、运行记录追加摘要与结束。
#[test]
fn workflow_nodes_and_runs_flow() {
    let db = TempWork::new("workflow");
    let workflow = db.create_workflow("  整本书流水线  ", "从设定到正文").unwrap();
    assert_eq!(workflow.workflow_name, "整本书流水线");
    assert_eq!(workflow.target_chapter_count, 3);
    assert_eq!(workflow.created_by, "user");
    assert!(db.workflow(workflow.id).unwrap().is_some());

    let mut edited = workflow.clone();
    edited.workflow_name = "短篇流水线".to_owned();
    edited.target_chapter_count = 5;
    edited.is_enabled = false;
    db.update_workflow(&edited).unwrap();
    let back = db.workflow(workflow.id).unwrap().unwrap();
    assert_eq!(back.workflow_name, "短篇流水线");
    assert_eq!(back.target_chapter_count, 5);
    assert!(!back.is_enabled);

    let character = db
        .create_workflow_node(workflow.id, WorkflowNodeKind::Character)
        .unwrap();
    let outline = db.create_workflow_node(workflow.id, WorkflowNodeKind::Outline).unwrap();
    let write = db.create_workflow_node(workflow.id, WorkflowNodeKind::Write).unwrap();
    assert_eq!(character.sort_order, 0);
    assert_eq!(outline.sort_order, 1);
    assert_eq!(write.sort_order, 2);
    assert_eq!(character.node_title, "人物素材节点");
    assert_eq!(write.node_word_count, 2000);
    assert!(write.is_auto_fix);
    let nodes = db.workflow_nodes(workflow.id).unwrap();
    assert_eq!(nodes.len(), 3);

    let mut changed = write.clone();
    changed.node_content = "多用短句".to_owned();
    changed.node_word_count = 3000;
    changed.is_auto_fix = false;
    db.update_workflow_node(&changed).unwrap();
    let reloaded = db.workflow_node(write.id).unwrap().unwrap();
    assert_eq!(reloaded.node_content, "多用短句");
    assert_eq!(reloaded.node_word_count, 3000);
    assert!(!reloaded.is_auto_fix);

    // 重排：把正文节点挪到最前。
    db.reorder_workflow_nodes(workflow.id, &[write.id, character.id, outline.id])
        .unwrap();
    let nodes = db.workflow_nodes(workflow.id).unwrap();
    assert_eq!(
        nodes.iter().map(|node| node.id).collect::<Vec<_>>(),
        [write.id, character.id, outline.id]
    );

    // 删除单个节点：软删除。
    db.delete_workflow_node(outline.id).unwrap();
    assert_eq!(db.workflow_nodes(workflow.id).unwrap().len(), 2);
    assert!(db.workflow_node(outline.id).unwrap().is_none());

    // 运行记录：创建、追加摘要、结束。
    let run = db.create_workflow_run(workflow.id).unwrap();
    assert_eq!(run.run_status, WorkflowRunStatus::Running);
    assert!(run.finished_at.is_none());
    db.append_workflow_run_summary(run.id, "章纲规划完成").unwrap();
    db.append_workflow_run_summary(run.id, "已写出第 1 章").unwrap();
    db.finish_workflow_run(run.id, WorkflowRunStatus::Completed, "全部完成")
        .unwrap();
    let finished = db.workflow_run(run.id).unwrap().unwrap();
    assert_eq!(finished.run_status, WorkflowRunStatus::Completed);
    assert_eq!(finished.run_summary, "全部完成");
    assert!(finished.finished_at.is_some());
    assert_eq!(db.workflow_runs(workflow.id, 8).unwrap().len(), 1);

    // 删除工作流：软删除，节点与运行记录一并隐藏。
    db.delete_workflow(workflow.id).unwrap();
    assert!(db.workflow(workflow.id).unwrap().is_none());
    assert!(db.workflow_nodes(workflow.id).unwrap().is_empty());
    assert!(db.workflow_runs(workflow.id, 8).unwrap().is_empty());
}
