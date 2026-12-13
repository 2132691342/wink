//! 全局库：作品与集合、供应商与模型、智能体、工具权限、用量、设置。
//!
//! 全局库存的是「跨作品」的东西：书架本身、模型供应商、人格、权限规则。
//! 这里测的是这些数据怎么落库、怎么互相影响。

mod support;

use support::TempStore;

use wink_core::ai::{
    Agent, AgentRole, Feature, ModelCaps, Permission, PermissionScope, Protocol, Scope, Slot, ToolPermission,
    UsageRecord,
};
use wink_core::chat::Usage;
use wink_core::model::{WorkOrigin, WorkStatus};

/// 作品的一生：建库 → 改名改状态 → 软删 → 删库文件。
///
/// 作品是「全局库一行 + 作品库一个文件」两样东西，删除时两样都要处理。
#[test]
fn a_work_is_created_updated_and_deleted_with_its_database() {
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

/// 书架的筛选：按状态、按集合。
#[test]
fn works_are_filtered_by_status_and_collection() {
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
}

/// 供应商 → 模型 → 用途槽位：一条链走通。
///
/// 槽位的回退链是这里的关键：没绑的槽位跟随主对话，停用的槽位也算没绑。
#[test]
fn providers_models_and_slots_round_trip() {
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
#[test]
fn agents_overlay_work_scope_on_global_scope() {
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

/// 权限规则按「工具 + 动作 + 范围」定位，同键则替换。
///
/// 这里最要紧的是替换语义：复合主键里有可空列，NULL 不参与唯一性判定，
/// 所以删除时要用 `IS` 匹配。
#[test]
fn tool_permissions_are_replaced_per_tool_action_and_scope() {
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
#[test]
fn usage_is_summarized_by_feature() {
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

/// 设置与应用状态是两套同构的键值表。
#[test]
fn settings_and_state_are_keyed_strings() {
    let store = TempStore::new("setting");
    assert_eq!(store.setting("theme").unwrap(), None);
    store.set_setting("theme", "ink").unwrap();
    store.set_setting("theme", "paper").unwrap();
    assert_eq!(store.setting("theme").unwrap().as_deref(), Some("paper"));
    store.set_state("last_work", "7").unwrap();
    assert_eq!(store.state("last_work").unwrap().as_deref(), Some("7"));
    assert_eq!(store.state("missing").unwrap(), None);
}
