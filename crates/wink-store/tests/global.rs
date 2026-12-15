//! 全局库与库结构：表清单、约束、迁移，以及作品、集合、供应商、槽位、智能体、权限与用量。

mod support;

use support::TempStore;

use wink_core::ai::{
    Agent, AgentRole, Feature, ModelCaps, Permission, PermissionScope, Protocol, Scope, Slot, ToolPermission,
    UsageRecord,
};
use wink_core::chat::Usage;
use wink_core::model::{WorkOrigin, WorkStatus};
use wink_store::migrate::{apply, current_version, integrity_check, migrate_global, migrate_work};
use wink_store::schema::{GLOBAL_1, GLOBAL_V2, WORK_1, WORK_V2};

/// 执行一批迁移脚本。
fn run(connection: &rusqlite::Connection, migrations: &[(i64, &str)]) {
    for (_, sql) in migrations {
        connection.execute_batch(sql).unwrap();
    }
}

/// 全部表名。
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

/// 某张表的全部列名。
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

/// 两个库的建表脚本覆盖各自需要的全部表；第二版迁移给每张表补上审计与软删的列。
fn step_both_schemas_create_every_table_with_audit_columns() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    run(&connection, &[(1, GLOBAL_1), (2, GLOBAL_V2)]);
    let global_tables = tables(&connection);
    for expected in [
        "works",
        "collections",
        "collection_members",
        "providers",
        "models",
        "slots",
        "agents",
        "tool_permissions",
        "usage_records",
        "settings",
        "app_state",
    ] {
        assert!(
            global_tables.iter().any(|table_name| table_name == expected),
            "全局库缺少表 {expected}：{global_tables:?}"
        );
    }
    for table_name in ["works", "collections", "providers", "models", "agents"] {
        let found = columns(&connection, table_name);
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
                "{table_name} 缺少 {expected}：{found:?}"
            );
        }
    }

    let connection = rusqlite::Connection::open_in_memory().unwrap();
    run(&connection, &[(1, WORK_1), (2, WORK_V2)]);
    let work_tables = tables(&connection);
    for expected in [
        "outline",
        "beats",
        "chapters",
        "characters",
        "entities",
        "relations",
        "foreshadowings",
        "documents",
        "revisions",
        "story_states",
        "sessions",
        "messages",
        "agent_rules",
        "skills",
        "skill_references",
        "skill_revisions",
        "memories",
        "tasks",
        "tips",
    ] {
        assert!(
            work_tables.iter().any(|table_name| table_name == expected),
            "作品库缺少表 {expected}：{work_tables:?}"
        );
    }
    for table_name in [
        "chapters",
        "characters",
        "entities",
        "relations",
        "foreshadowings",
        "documents",
        "skills",
        "memories",
        "tasks",
        "agent_rules",
    ] {
        let found = columns(&connection, table_name);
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
                "{table_name} 缺少 {expected}：{found:?}"
            );
        }
    }
}
/// 约束真的生效：删卷级联删子章与版本记录，作品内的调用名不能重复。
fn step_foreign_keys_cascade_and_call_names_stay_unique() {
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
}
/// 迁移的原子性与幂等：一条脚本失败整个事务回滚；跑过的序号不再跑，按序执行。
fn step_migrations_are_atomic_ordered_and_idempotent() {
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

    assert_eq!(migrate_global(&connection).unwrap(), 2);
    assert_eq!(current_version(&connection).unwrap(), 2);
    assert_eq!(migrate_global(&connection).unwrap(), 0, "跑过的不再跑");
    assert_eq!(integrity_check(&connection).unwrap(), "ok");

    // 已有库补跑更大的序号，旧脚本重放也不出错。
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

    // 全局库与作品库各记各的序号，同一个文件里也不冲突。
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    migrate_global(&connection).unwrap();
    migrate_work(&connection).unwrap();
    let global_only: i64 = connection
        .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'works'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(global_only, 1);
}
/// 作品是「全局库一行 + 作品库一个文件」两样东西，删除时两样都要处理。
fn step_a_work_is_created_updated_and_deleted_with_its_database() {
    let store = TempStore::new("work");
    let work = store.create_work("  剑与回响  ", " 作者 ").unwrap();
    assert_eq!(work.work_title, "剑与回响");
    assert_eq!(work.author_name, "作者");
    assert_eq!(work.work_status, WorkStatus::Drafting);
    assert_eq!(work.work_origin, WorkOrigin::Original);

    // 作品库在创建作品时就建好并迁移过。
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
    assert_eq!(back.work_status, WorkStatus::Active);
    assert_eq!(back.work_tags, ["玄幻", "群像"]);
    assert!(back.updated_at >= work.updated_at);

    // 删除：全局库里的行软删，作品库文件真删。
    store.delete_work(work.id).unwrap();
    assert_eq!(store.work(work.id).unwrap(), None);
    assert!(!path.exists());
    assert!(store.open_work(work.id).is_err());
}
/// 书架的筛选：按状态、按集合；设置与应用状态是两套同构的键值表。
fn step_works_are_filtered_by_status_and_collection() {
    let store = TempStore::new("filter");
    let a = store.create_work("A", "").unwrap();
    let b = store.create_work("B", "").unwrap();
    let mut done = b.clone();
    done.work_status = WorkStatus::Completed;
    store.update_work(&done).unwrap();
    let done = store.work(b.id).unwrap().unwrap();
    let collection = store.create_collection("玄幻").unwrap();
    store.add_to_collection(collection.id, a.id).unwrap();
    store.add_to_collection(collection.id, a.id).unwrap();

    assert_eq!(store.works().unwrap().len(), 2);
    assert_eq!(store.works_filtered(Some(WorkStatus::Completed), None).unwrap(), [done]);
    assert_eq!(
        store.works_filtered(None, Some(collection.id)).unwrap(),
        std::slice::from_ref(&a)
    );
    assert!(
        store
            .works_filtered(Some(WorkStatus::Archived), None)
            .unwrap()
            .is_empty()
    );
    assert_eq!(store.collections_of(a.id).unwrap(), [collection.id]);

    store.rename_collection(collection.id, "奇幻").unwrap();
    assert_eq!(store.collections().unwrap()[0].collection_name, "奇幻");
    store.remove_from_collection(collection.id, a.id).unwrap();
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
}
/// 槽位的回退链是这里的关键：没绑的槽位跟随主对话，停用的槽位也算没绑。
fn step_providers_models_and_slots_round_trip() {
    let store = TempStore::new("provider");
    let provider = store
        .create_provider("DeepSeek", Protocol::OpenAi, "https://api.deepseek.com/v1", "sk-1")
        .unwrap();
    assert_eq!(provider.provider_name, "DeepSeek");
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

    assert_eq!(store.resolve_slot(Slot::Chat).unwrap(), None);
    store.set_slot(Slot::Chat, Some(chat.id), true).unwrap();
    store.set_slot(Slot::Review, Some(reasoner.id), true).unwrap();
    assert_eq!(store.resolve_slot(Slot::Chat).unwrap().unwrap().id, chat.id);
    assert_eq!(store.resolve_slot(Slot::Review).unwrap().unwrap().id, reasoner.id);
    // 没有绑定的槽位跟随主对话。
    assert_eq!(store.resolve_slot(Slot::Writer).unwrap().unwrap().id, chat.id);
    // 停用的槽位不再解析到模型。
    store.set_slot(Slot::Review, Some(reasoner.id), false).unwrap();
    assert_eq!(store.resolve_slot(Slot::Review).unwrap().unwrap().id, chat.id);
    assert_eq!(store.slots().unwrap().len(), Slot::ALL.len());

    // 删模型要解绑槽位，删供应商要连模型一起软删。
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
}
/// 智能体的两层覆盖：作品级的同名条目盖住全局条目。
fn step_agents_overlay_work_scope_on_global_scope() {
    let store = TempStore::new("agent");
    let mut global = Agent {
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
    global = store.create_agent(&global).unwrap();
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

    let for_work = store.agents(Some(work.id)).unwrap();
    assert_eq!(for_work.len(), 2, "{for_work:?}");
    let main = for_work.iter().find(|agent| agent.agent_name == "主笔").unwrap();
    assert_eq!(main.id, override_work.id);
    assert_eq!(main.system_prompt, "作品提示");
    assert_eq!(main.tool_allowlist, ["chapters"]);
    assert!(for_work.iter().any(|agent| agent.id == custom.id));

    let global_only = store.agents(None).unwrap();
    assert_eq!(global_only.len(), 2);
    assert!(global_only.iter().any(|agent| agent.id == global.id));

    // 内置人格不可删，只能禁用。
    assert!(store.delete_agent(global.id).is_err());
    store
        .update_agent(&Agent {
            is_enabled: false,
            ..override_work.clone()
        })
        .unwrap();
    let disabled = store.agents(Some(work.id)).unwrap();
    assert!(
        !disabled
            .iter()
            .find(|agent| agent.id == override_work.id)
            .unwrap()
            .is_enabled
    );
    // 作品级的覆盖项不是内置项，可以删除；删除后全局的「主笔」重新生效。
    store.delete_agent(override_work.id).unwrap();
    let for_work = store.agents(Some(work.id)).unwrap();
    assert!(for_work.iter().any(|agent| agent.id == global.id));
    store.delete_agent(custom.id).unwrap();
}
/// 可空列，NULL 不参与唯一性判定，所以删除时要用 `IS` 匹配。
fn step_tool_permissions_are_replaced_per_tool_action_and_scope() {
    let store = TempStore::new("permission");
    let global = ToolPermission {
        tool_name: "chapters".to_owned(),
        tool_action: "*".to_owned(),
        permission_decision: Permission::Allow,
        permission_scope: PermissionScope::Global,
        permission_scope_id: None,
    };
    store.set_tool_permission(&global).unwrap();
    store
        .set_tool_permission(&ToolPermission {
            permission_decision: Permission::Deny,
            ..global.clone()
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
    assert_eq!(rules.len(), 2, "{rules:?}");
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
/// 用量按功能汇总，时间早于起点的记录不算。
fn step_usage_is_summarized_by_feature() {
    let store = TempStore::new("usage");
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
    assert_eq!(summary.requests, 3);
    assert_eq!(summary.total.input_tokens, 30);
    assert_eq!(summary.total.output_tokens, 15);
    assert_eq!(summary.by_feature.len(), 2);
    let chat = summary
        .by_feature
        .iter()
        .find(|(usage_feature, _, _)| *usage_feature == Feature::Chat)
        .unwrap();
    assert_eq!(chat.1, 2);
}
/// 库结构、约束与迁移：表清单、审计列、外键级联、唯一约束、迁移原子性与幂等。
#[test]
fn schema_constraints_and_migrations_hold() {
    step_both_schemas_create_every_table_with_audit_columns();
    step_foreign_keys_cascade_and_call_names_stay_unique();
    step_migrations_are_atomic_ordered_and_idempotent();
}

/// 作品与书架集合：建库、改名、软删、筛选、集合与键值表。
#[test]
fn works_collections_and_settings_flow() {
    step_a_work_is_created_updated_and_deleted_with_its_database();
    step_works_are_filtered_by_status_and_collection();
}

/// 供应商、模型、用途槽位与用量汇总。
#[test]
fn providers_models_slots_and_usage_flow() {
    step_providers_models_and_slots_round_trip();
    step_usage_is_summarized_by_feature();
}

/// 智能体两层覆盖与工具权限替换语义。
#[test]
fn agents_and_permissions_flow() {
    step_agents_overlay_work_scope_on_global_scope();
    step_tool_permissions_are_replaced_per_tool_action_and_scope();
}
