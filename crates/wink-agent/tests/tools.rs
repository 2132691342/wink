//! 模型可调用的工具：注册表自洽、章节工具全链路、资料库与杂项工具、技能按需加载、参数校验与审批摘要。

mod support;

use support::{Fixture, Scripted, reply};

use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

use wink_agent::tools::{Effect, ToolContext, ToolDef, ToolError, ToolResult, all, execute, find, skill_tools};
use wink_agent::workflow::{WorkflowEvent, run_with_model};
use wink_core::ai::{ModelCaps, Protocol, ReferenceKind, Skill, SkillReference};
use wink_core::model::{ChangeSource, ChapterKind, ChapterStatus};
use wink_core::workflow::{WorkflowNodeKind, WorkflowRunStatus};

/// 调用一个工具，返回解析好的 JSON。
fn call_tool(fixture: &Fixture, tool_name: &str, args: Value) -> ToolResult<Value> {
    let ctx = ToolContext {
        global_store: &fixture.store,
        work_db: &fixture.db,
        session_id: Some(1),
        allow_web: false,
    };
    let text = execute(tool_name, &args, &ctx)?;
    Ok(serde_json::from_str(&text).expect("工具返回 JSON"))
}

/// 一个技能。
fn sample_skill() -> Skill {
    Skill {
        id: 0,
        call_name: "chapter-writing".to_owned(),
        skill_name: "章节写作".to_owned(),
        when_to_use: "写正文时".to_owned(),
        skill_description: "规则".to_owned(),
        skill_category: "结构".to_owned(),
        skill_body: "承接上一章的钩子。".to_owned(),
        skill_references: vec![SkillReference {
            id: 0,
            skill_id: 0,
            reference_path: "density.md".to_owned(),
            reference_kind: ReferenceKind::Markdown,
            reference_content: "300 字一个爽点".to_owned(),
            reference_size: 0,
        }],
        is_enabled: true,
        is_builtin: true,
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

/// 工具全链路：注册表自洽、章节工具、大纲与资料库、杂项工具、技能按需加载、参数校验与审批摘要。
#[test]
fn tool_chains_round_trip_and_validate_arguments() {
    // 注册表自洽：名字唯一、都有说明、默认效果按领域分。
    let tools = all();
    let mut tool_names: Vec<&str> = tools.iter().map(ToolDef::tool_name).collect();
    tool_names.sort_unstable();
    let unique = tool_names.len();
    tool_names.dedup();
    assert_eq!(tool_names.len(), unique, "工具名重复");
    for def in &tools {
        assert!(!def.tool_spec.tool_description.is_empty(), "{}", def.tool_name());
        assert_eq!(def.tool_spec.tool_parameters["type"], "object");
        assert!(!def.describe(&json!({})).is_empty());
        assert!(find(def.tool_name()).is_some());
    }
    assert!(find("no_such_tool").is_none());
    for def in all() {
        match def.tool_name() {
            "chapter_delete" | "chapter_restore" | "character_delete" | "entity_delete" | "relation_delete"
            | "foreshadow_delete" | "document_delete" => {
                assert_eq!(def.tool_effect, Effect::Destructive, "{}", def.tool_name())
            }
            "chapter_create" | "chapter_update" | "outline_set" | "beat_upsert" | "character_upsert"
            | "entity_upsert" | "relation_upsert" | "foreshadow_upsert" | "document_upsert" | "story_state_add"
            | "memory_add" | "task_create" | "task_update" | "tip_create" => {
                assert_eq!(def.tool_effect, Effect::Write, "{}", def.tool_name())
            }
            _ => assert_eq!(def.tool_effect, Effect::Read, "{}", def.tool_name()),
        }
    }

    // 章节工具全链路：建卷建章、改正文留快照、分页读、回滚、删卷级联、父子校验。
    let fixture = Fixture::empty();
    let volume = call_tool(
        &fixture,
        "chapter_create",
        json!({ "chapter_title": "第一卷", "chapter_kind": "volume" }),
    )
    .unwrap();
    let chapter = call_tool(
        &fixture,
        "chapter_create",
        json!({ "chapter_title": "开端", "parent_id": volume["chapter_id"] }),
    )
    .unwrap();
    let chapter_id = chapter["chapter_id"].as_i64().unwrap();
    assert_eq!(
        call_tool(&fixture, "chapter_list", json!({})).unwrap()["chapters"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let mut chapter_row = fixture.db.chapter(chapter_id).unwrap().unwrap();
    chapter_row.chapter_content = "旧正文".to_owned();
    fixture.db.update_chapter(&chapter_row).unwrap();

    let result = call_tool(
        &fixture,
        "chapter_update",
        json!({ "chapter_id": chapter_id, "chapter_content": "一二三四五六七八九十", "chapter_tension": 7 }),
    )
    .unwrap();
    assert_eq!(result["changed"], json!(["chapter_content", "chapter_tension"]));
    assert_eq!(result["word_count"], 10);
    assert_eq!(result["work_word_count"], 10);
    let revisions = call_tool(&fixture, "chapter_revisions", json!({ "chapter_id": chapter_id })).unwrap();
    assert_eq!(revisions["revisions"].as_array().unwrap().len(), 1);
    assert_eq!(revisions["revisions"][0]["change_source"], "ai");

    let page = call_tool(
        &fixture,
        "chapter_get",
        json!({ "chapter_id": chapter_id, "read_offset": 2, "read_limit": 3 }),
    )
    .unwrap();
    assert_eq!(page["chapter_content"], "三四五");
    assert_eq!(page["content_total_chars"], 10);
    assert_eq!(page["content_truncated"], true);

    // 回滚：还原旧正文并再留一份快照。
    let restored = call_tool(
        &fixture,
        "chapter_restore",
        json!({ "chapter_id": chapter_id, "revision_id": revisions["revisions"][0]["revision_id"] }),
    )
    .unwrap();
    assert_eq!(restored["word_count"], 3);
    let after = call_tool(&fixture, "chapter_revisions", json!({ "chapter_id": chapter_id })).unwrap();
    assert_eq!(after["revisions"].as_array().unwrap().len(), 2);
    assert_eq!(after["revisions"][0]["change_source"], "rollback");

    // 参数校验：没有要改的字段、章节不存在、状态名不对。
    let error = call_tool(&fixture, "chapter_update", json!({ "chapter_id": chapter_id })).unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("没有要修改")));
    let error = call_tool(
        &fixture,
        "chapter_update",
        json!({ "chapter_id": 404, "chapter_title": "x" }),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::NotFound(_)));
    let error = call_tool(
        &fixture,
        "chapter_update",
        json!({ "chapter_id": chapter_id, "chapter_status": "published" }),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("published")));

    // 删卷连带删章。
    call_tool(
        &fixture,
        "chapter_delete",
        json!({ "chapter_id": volume["chapter_id"] }),
    )
    .unwrap();
    assert!(fixture.db.chapter(chapter_id).unwrap().is_none());

    // 父子关系：章必须挂卷，卷不能套在章里。
    let fixture = Fixture::new();
    let error = call_tool(&fixture, "chapter_create", json!({ "chapter_title": "无卷之章" })).unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("parent_id")));
    let volume = call_tool(
        &fixture,
        "chapter_create",
        json!({ "chapter_title": "卷", "chapter_kind": "volume" }),
    )
    .unwrap();
    let chapter = call_tool(
        &fixture,
        "chapter_create",
        json!({ "chapter_title": "章", "parent_id": volume["chapter_id"] }),
    )
    .unwrap();
    let error = call_tool(
        &fixture,
        "chapter_create",
        json!({ "chapter_title": "套娃", "chapter_kind": "volume", "parent_id": chapter["chapter_id"] }),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("卷不能")));

    // 大纲与节拍。
    let fixture = Fixture::new();
    call_tool(
        &fixture,
        "outline_set",
        json!({ "outline_premise": "前提", "outline_goal": "目标" }),
    )
    .unwrap();
    let outline = call_tool(&fixture, "outline_get", json!({})).unwrap();
    assert_eq!(outline["outline"]["outline_premise"], "前提");
    let beat = call_tool(
        &fixture,
        "beat_upsert",
        json!({ "beat_timepoint": "第 3 年冬", "beat_goal": "失去导师" }),
    )
    .unwrap();
    let beat_id = beat["beat_id"].as_i64().unwrap();
    call_tool(
        &fixture,
        "beat_upsert",
        json!({ "beat_id": beat_id, "beat_timepoint": "第 3 年冬", "beat_result": "留下遗物", "estimated_chapters": 3 }),
    )
    .unwrap();
    let beats = call_tool(&fixture, "outline_get", json!({})).unwrap();
    assert_eq!(beats["beats"][0]["beat_result"], "留下遗物");
    assert_eq!(beats["beats"][0]["estimated_chapters"], 3);
    assert!(matches!(
        call_tool(
            &fixture,
            "beat_upsert",
            json!({ "beat_id": 404, "beat_timepoint": "x" })
        ),
        Err(ToolError::NotFound(_))
    ));

    // 人物档案：未知字段与类型不对的字段拒绝。
    let created = call_tool(
        &fixture,
        "character_upsert",
        json!({
            "character_name": "林渊",
            "character_fields": {
                "character_role": "主角",
                "character_motive": "查明父亲下落",
                "character_aliases": ["渊哥", "林公子"],
                "character_behavior_tags": [{ "behavior_tag": "沉默", "trigger_context": "被追问身世时" }]
            }
        }),
    )
    .unwrap();
    let character_id = created["character_id"].as_i64().unwrap();
    let profile = call_tool(&fixture, "character_get", json!({ "character_id": character_id })).unwrap();
    assert_eq!(profile["character_motive"], "查明父亲下落");
    assert_eq!(profile["character_behavior_tags"][0]["trigger_context"], "被追问身世时");
    let error = call_tool(
        &fixture,
        "character_upsert",
        json!({ "character_id": character_id, "character_name": "林渊", "character_fields": { "height": "180" } }),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("height")));

    // 实体与关系：跨表查名、指向不存在实体被拒、删除后关系清理。
    let sword = call_tool(
        &fixture,
        "entity_upsert",
        json!({ "entity_name": "断剑", "entity_kind": "item", "entity_fields": { "entity_summary": "家传", "entity_tags": "武器,遗物" } }),
    )
    .unwrap();
    let city = call_tool(
        &fixture,
        "entity_upsert",
        json!({ "entity_name": "临渊城", "entity_kind": "location" }),
    )
    .unwrap();
    assert_eq!(
        call_tool(&fixture, "entity_list", json!({ "entity_kind": "item" })).unwrap()["entities"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        call_tool(&fixture, "entity_get", json!({ "entity_id": sword["entity_id"] })).unwrap()["entity_tags"],
        json!(["武器", "遗物"])
    );
    assert!(
        call_tool(
            &fixture,
            "entity_upsert",
            json!({ "entity_name": "x", "entity_kind": "character" })
        )
        .is_err()
    );
    let relation = call_tool(
        &fixture,
        "relation_upsert",
        json!({
            "source_kind": "character",
            "source_id": character_id,
            "target_kind": "item",
            "target_id": sword["entity_id"],
            "relation_name": "持有",
            "relation_proof": "第一章提到他佩着断剑",
            "relation_evidence": "第一章第三段"
        }),
    )
    .unwrap();
    let relations = call_tool(
        &fixture,
        "relation_list",
        json!({ "entity_kind": "character", "entity_id": character_id }),
    )
    .unwrap();
    assert_eq!(relations["relations"][0]["source"]["entity_name"], "林渊");
    assert_eq!(relations["relations"][0]["target"]["entity_name"], "断剑");
    let error = call_tool(
        &fixture,
        "relation_upsert",
        json!({
            "source_kind": "character",
            "source_id": character_id,
            "target_kind": "location",
            "target_id": 999,
            "relation_name": "居住"
        }),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::NotFound(_)));
    call_tool(
        &fixture,
        "relation_delete",
        json!({ "relation_id": relation["relation_id"] }),
    )
    .unwrap();
    assert_eq!(
        call_tool(&fixture, "relation_list", json!({})).unwrap()["relations"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    call_tool(&fixture, "entity_delete", json!({ "entity_id": city["entity_id"] })).unwrap();
    assert!(call_tool(&fixture, "entity_get", json!({ "entity_id": city["entity_id"] })).is_err());

    // 伏笔账本：按状态查、按状态改，枚举非法拒绝。
    let planted = call_tool(
        &fixture,
        "foreshadow_upsert",
        json!({ "foreshadow_title": "玉佩", "foreshadow_setup": "会发光", "foreshadow_status": "planted" }),
    )
    .unwrap();
    call_tool(
        &fixture,
        "foreshadow_upsert",
        json!({ "foreshadow_title": "老仆", "foreshadow_setup": "会武" }),
    )
    .unwrap();
    let pending = call_tool(&fixture, "foreshadow_list", json!({ "foreshadow_status": "pending" })).unwrap();
    assert_eq!(pending["foreshadowings"][0]["foreshadow_title"], "老仆");
    call_tool(
        &fixture,
        "foreshadow_upsert",
        json!({
            "foreshadow_id": planted["foreshadow_id"],
            "foreshadow_title": "玉佩",
            "foreshadow_status": "paid",
            "foreshadow_payoff": "钥匙"
        }),
    )
    .unwrap();
    assert_eq!(
        call_tool(&fixture, "foreshadow_list", json!({ "foreshadow_status": "paid" })).unwrap()["foreshadowings"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(
        call_tool(
            &fixture,
            "foreshadow_upsert",
            json!({ "foreshadow_title": "x", "foreshadow_status": "maybe" })
        )
        .is_err()
    );

    // 设定文档树：建文件夹、建文档、改、删文件夹连带删子项。
    let folder = call_tool(
        &fixture,
        "document_upsert",
        json!({ "document_title": "世界观", "is_folder": true }),
    )
    .unwrap();
    let doc = call_tool(
        &fixture,
        "document_upsert",
        json!({ "document_title": "力量体系", "document_content": "# 体系\n\n九品。", "parent_id": folder["document_id"] }),
    )
    .unwrap();
    assert_eq!(
        call_tool(&fixture, "document_get", json!({ "document_id": doc["document_id"] })).unwrap()["document_content"],
        "# 体系\n\n九品。"
    );
    call_tool(
        &fixture,
        "document_upsert",
        json!({ "document_id": doc["document_id"], "document_title": "力量体系（修订）", "document_content": "八品。" }),
    )
    .unwrap();
    assert_eq!(
        call_tool(&fixture, "document_get", json!({ "document_id": doc["document_id"] })).unwrap()["document_title"],
        "力量体系（修订）"
    );
    call_tool(
        &fixture,
        "document_delete",
        json!({ "document_id": folder["document_id"] }),
    )
    .unwrap();
    assert_eq!(
        call_tool(&fixture, "document_list", json!({})).unwrap()["documents"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // 故事状态、记忆、待办、灵感。
    let added = call_tool(
        &fixture,
        "story_state_add",
        json!({ "state_summary": "林渊得到断剑", "state_payload": { "new_facts": ["断剑在林渊手里"] } }),
    )
    .unwrap();
    assert!(added["state_id"].as_i64().is_some());
    let states = call_tool(&fixture, "story_state", json!({})).unwrap();
    assert_eq!(
        states["story_states"][0]["state_payload"]["new_facts"][0],
        "断剑在林渊手里"
    );
    assert!(
        call_tool(
            &fixture,
            "story_state_add",
            json!({ "state_summary": "x", "state_payload": 7 })
        )
        .is_err()
    );
    let memory = call_tool(
        &fixture,
        "memory_add",
        json!({ "memory_content": "短句为主", "memory_kind": "style", "memory_priority": "core" }),
    )
    .unwrap();
    assert_eq!(memory["stored"], true);
    let again = call_tool(&fixture, "memory_add", json!({ "memory_content": "短句为主" })).unwrap();
    assert_eq!(again["stored"], false, "重复内容不存");
    assert_eq!(
        call_tool(&fixture, "memory_list", json!({})).unwrap()["memories"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(
        call_tool(
            &fixture,
            "memory_add",
            json!({ "memory_content": "x", "memory_kind": "mood" })
        )
        .is_err()
    );
    let task = call_tool(&fixture, "task_create", json!({ "task_title": "补完大纲" })).unwrap();
    call_tool(
        &fixture,
        "task_update",
        json!({ "task_id": task["task_id"], "task_status": "done" }),
    )
    .unwrap();
    assert_eq!(
        call_tool(&fixture, "task_list", json!({})).unwrap()["tasks"][0]["task_status"],
        "done"
    );
    call_tool(&fixture, "tip_create", json!({ "tip_content": "雨夜追车" })).unwrap();
    assert_eq!(fixture.db.tips().unwrap().len(), 1);

    // 技能按需加载：列表只给调用名与附件数，正文与附件单独取；停用与撤销的技能不给工具。
    let fixture = Fixture::new();
    fixture.db.install_skill(&sample_skill(), true).unwrap();
    let list = call_tool(&fixture, "skill_list", json!({})).unwrap();
    assert_eq!(list["skills"][0]["call_name"], "chapter-writing");
    assert_eq!(list["skills"][0]["reference_count"], 1);
    let loaded = call_tool(&fixture, "skill_chapter-writing", json!({})).unwrap();
    assert_eq!(loaded["skill_body"], "承接上一章的钩子。");
    assert_eq!(loaded["reference_paths"], json!(["density.md"]));
    let reference = call_tool(
        &fixture,
        "skill_reference_get",
        json!({ "call_name": "chapter-writing", "reference_path": "density.md" }),
    )
    .unwrap();
    assert_eq!(reference["reference_content"], "300 字一个爽点");
    assert!(
        call_tool(
            &fixture,
            "skill_reference_get",
            json!({ "call_name": "chapter-writing", "reference_path": "nope.md" })
        )
        .is_err()
    );
    assert!(call_tool(&fixture, "skill_reference_list", json!({ "call_name": "missing" })).is_err());
    assert!(call_tool(&fixture, "skill_missing", json!({})).is_err());
    let mut disabled = sample_skill();
    disabled.call_name = "off".to_owned();
    disabled.is_enabled = false;
    let mut revoked = sample_skill();
    revoked.call_name = "gone".to_owned();
    revoked.is_revoked = true;
    let tools = skill_tools(&[sample_skill(), disabled.clone(), revoked]);
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].tool_name(), "skill_chapter-writing");
    assert_eq!(tools[0].tool_effect, Effect::Read);

    let fixture = Fixture::new();
    let mut off = sample_skill();
    off.is_enabled = false;
    let (installed, _) = fixture.db.install_skill(&off, true).unwrap();
    let error = call_tool(&fixture, "skill_chapter-writing", json!({})).unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("停用")));
    fixture.db.set_skill_state(installed.id, true, false).unwrap();
    assert!(call_tool(&fixture, "skill_chapter-writing", json!({})).is_ok());

    // 参数校验、联网限制与审批摘要。
    let fixture = Fixture::new();
    let ctx = ToolContext {
        global_store: &fixture.store,
        work_db: &fixture.db,
        session_id: Some(1),
        allow_web: false,
    };
    assert!(matches!(execute("nope", &json!({}), &ctx), Err(ToolError::NotFound(_))));
    assert!(
        matches!(call_tool(&fixture, "chapter_get", json!({})), Err(ToolError::Invalid(reason)) if reason.contains("chapter_id"))
    );
    assert!(matches!(
        call_tool(&fixture, "web_fetch", json!({ "page_url": "https://example.com" })),
        Err(ToolError::Denied)
    ));
    let ctx = ToolContext {
        global_store: &fixture.store,
        work_db: &fixture.db,
        session_id: Some(1),
        allow_web: true,
    };
    let error = execute("web_fetch", &json!({ "page_url": "file:///etc/passwd" }), &ctx).unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("http")));
    let text = wink_agent::tools::web::html_to_text(
        "<html><head><style>p{color:red}</style><script>var x = '<b>';</script></head>\
         <body><h1>标题</h1><p>第一段 <b>加粗</b>。</p><p>第二段</p></body></html>",
    );
    assert_eq!(text, "标题 第一段 加粗 。 第二段");
    let update = find("chapter_update").unwrap();
    assert_eq!(
        update.describe(
            &json!({ "chapter_id": 7, "chapter_title": "开端", "chapter_content": "正文", "chapter_tension": 3 })
        ),
        "修改章节 7 的 标题、正文、张力"
    );
    let create = find("chapter_create").unwrap();
    assert_eq!(
        create.describe(&json!({ "chapter_title": "第一卷", "chapter_kind": "volume" })),
        "新建卷《第一卷》"
    );
    let long = find("memory_add").unwrap();
    let summary = long.describe(&json!({ "memory_content": "很".repeat(100) }));
    assert_eq!(summary.chars().count(), "记一条记忆：".chars().count() + 41);
}

/// 建一个带模型的作品库，返回（fixture，模型标识）。
fn fixture_with_model(label: &str) -> (Fixture, i64) {
    let fixture = Fixture::new();
    let provider = fixture
        .store
        .create_provider(label, Protocol::OpenAi, "https://example.invalid/v1", "sk-test")
        .unwrap();
    let model = fixture
        .store
        .upsert_model(provider.id, "test-model", "测试模型", ModelCaps::default())
        .unwrap();
    (fixture, model.id)
}

/// 默认工作流：人物、设定、细节、规范、限制、章纲、写作、审核各一个节点。
fn build_workflow(fixture: &Fixture) -> i64 {
    let workflow = fixture.db.create_workflow("整本书流水线", "").unwrap();
    for (kind, content) in [
        (WorkflowNodeKind::Character, "主角话少"),
        (WorkflowNodeKind::Setting, "力量体系有代价"),
        (WorkflowNodeKind::Detail, "青石镇在北方"),
        (WorkflowNodeKind::Rule, "不写破折号"),
        (WorkflowNodeKind::Constraint, "第三人称有限视角"),
        (WorkflowNodeKind::Outline, "前三章出现核心冲突"),
        (WorkflowNodeKind::Write, "多用短句"),
        (WorkflowNodeKind::Review, "核对人物信息边界"),
    ] {
        let node = fixture.db.create_workflow_node(workflow.id, kind).unwrap();
        let mut node = node;
        node.node_content = content.to_owned();
        fixture.db.update_workflow_node(&node).unwrap();
    }
    workflow.id
}

/// 工作流全链路：素材注入 → 章纲 → 建章 → 逐章写作 → 审核通过/自动修订 → 失败与取消 → 无写作节点。
#[test]
fn workflow_runs_cover_full_chain_fixes_and_failures() {
    // 1. 完整链路。
    let (fixture, model_id) = fixture_with_model("workflow-full");
    fixture.db.create_character("林渊").unwrap();
    fixture.db.create_rule("不写破折号", "正文中不使用「——」").unwrap();
    let mut document = fixture.db.create_document(None, false, "力量体系").unwrap();
    document.document_content = "九品制。".to_owned();
    fixture.db.update_document(&document).unwrap();
    let workflow_id = build_workflow(&fixture);
    let mut workflow = fixture.db.workflow(workflow_id).unwrap().unwrap();
    workflow.target_chapter_count = 2;
    fixture.db.update_workflow(&workflow).unwrap();

    let model = Scripted::new(vec![
        reply(
            r#"[{"chapter_title":"第一章 下山","chapter_outline":"林渊离开青石镇","chapter_emotion":"紧张","chapter_tension":6},
                {"chapter_title":"第二章 夜雨","chapter_outline":"临渊城连下三天雨","chapter_tension":8}]"#,
        ),
        reply("第一章 下山\n\n林渊背着断剑走出山门。"),
        reply("雨夜里，临渊城的告示贴满了长街。"),
        reply(r#"{"verdict":"pass","issues":""}"#),
        reply(r#"{"verdict":"pass","issues":""}"#),
    ]);
    let mut events = Vec::new();
    let outcome = run_with_model(
        &fixture.store,
        fixture.db.work_id(),
        workflow_id,
        model_id,
        "test-model",
        &model,
        &AtomicBool::new(false),
        &mut |event| events.push(event),
    )
    .unwrap();
    assert_eq!(outcome.run_status, WorkflowRunStatus::Completed);
    assert_eq!(outcome.chapters_written, 2);

    // 系统提示带上全部素材；写作与审核请求带上下文与上一章结尾。
    let requests = model.requests();
    assert_eq!(requests.len(), 5);
    let system = requests[0].system_prompt.clone().unwrap();
    for expected in [
        "林渊",
        "九品制",
        "青石镇在北方",
        "不写破折号",
        "第三人称有限视角",
        "主角话少",
    ] {
        assert!(system.contains(expected), "系统提示缺少素材 {expected}");
    }
    assert!(requests[0].chat_messages[0].message_content.contains("规划接下来 2 章"));
    assert!(requests[1].chat_messages[0].message_content.contains("林渊离开青石镇"));
    assert!(requests[1].chat_messages[0].message_content.contains("约 2000 字"));
    assert!(
        requests[2].chat_messages[0]
            .message_content
            .contains("林渊背着断剑走出山门")
    );
    assert!(requests[3].chat_messages[0].message_content.contains("请审核"));
    assert_eq!(requests[3].sampling_temperature, Some(0.2));

    // 章节落库：原有的一章不动，新章追加在后面，带标题、章纲、正文、定稿状态与 workflow 署名。
    let chapters: Vec<_> = fixture
        .db
        .chapters()
        .unwrap()
        .into_iter()
        .filter(|chapter| chapter.chapter_kind == ChapterKind::Chapter)
        .collect();
    assert_eq!(chapters.len(), 3, "原有的一章加新写的两章");
    assert_eq!(chapters[0].chapter_title, "开端");
    let first = &chapters[1];
    assert_eq!(first.chapter_title, "第一章 下山");
    assert_eq!(first.chapter_outline, "林渊离开青石镇");
    assert_eq!(first.chapter_content, "林渊背着断剑走出山门。");
    assert_eq!(first.chapter_status, ChapterStatus::Done);
    assert_eq!(first.updated_by, "workflow");
    assert_eq!(first.chapter_tension, 6);
    let second = &chapters[2];
    assert_eq!(second.chapter_title, "第二章 夜雨");
    assert_eq!(second.chapter_content, "雨夜里，临渊城的告示贴满了长街。");
    assert_eq!(second.chapter_tension, 8);

    // 进度事件递增，运行记录写明每一步，用量按「工作流」记 5 条。
    assert!(
        events
            .iter()
            .any(|event| matches!(event, WorkflowEvent::Progress { done: 1, total: 5, .. }))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, WorkflowEvent::Progress { done: 5, total: 5, .. }))
    );
    let run = fixture.db.workflow_run(outcome.run_id).unwrap().unwrap();
    assert_eq!(run.run_status, WorkflowRunStatus::Completed);
    assert!(run.run_summary.contains("章纲规划完成"));
    assert!(run.run_summary.contains("已写出第 2 章"));
    assert!(run.run_summary.contains("审核第 1 章《第一章 下山》：通过"));
    assert!(run.finished_at.is_some());
    let usage = fixture.store.usage_since(0).unwrap();
    assert!(
        usage
            .usage_by_feature
            .iter()
            .any(|(feature, requests, _)| { *feature == wink_core::ai::Feature::Workflow && *requests == 5 })
    );

    // 2. 审核发现问题且开启自动修订：正文被改写，旧正文留 workflow 来源的快照。
    let (fixture, model_id) = fixture_with_model("workflow-fix");
    let workflow = fixture.db.create_workflow("修订流水线", "").unwrap();
    let mut workflow = workflow;
    workflow.target_chapter_count = 1;
    fixture.db.update_workflow(&workflow).unwrap();
    fixture
        .db
        .create_workflow_node(workflow.id, WorkflowNodeKind::Write)
        .unwrap();
    fixture
        .db
        .create_workflow_node(workflow.id, WorkflowNodeKind::Review)
        .unwrap();
    let model = Scripted::new(vec![
        reply("初稿正文。"),
        reply(r#"{"verdict":"revise","issues":"时间线冲突"}"#),
        reply("修订后的正文。"),
    ]);
    let outcome = run_with_model(
        &fixture.store,
        fixture.db.work_id(),
        workflow.id,
        model_id,
        "test-model",
        &model,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(outcome.chapters_written, 1);
    assert!(outcome.run_summary.contains("已自动修订"));
    let chapter = fixture
        .db
        .chapters()
        .unwrap()
        .into_iter()
        .find(|chapter| chapter.chapter_title == "第1章")
        .unwrap();
    assert_eq!(chapter.chapter_content, "修订后的正文。");
    assert_eq!(chapter.chapter_status, ChapterStatus::Done);
    let revisions = fixture.db.revisions(chapter.id).unwrap();
    assert_eq!(revisions.len(), 1);
    assert_eq!(revisions[0].revision_content, "初稿正文。");
    assert_eq!(revisions[0].change_source, ChangeSource::Workflow);

    // 3. 模型失败：运行记录标为失败并回传错误；取消：返回已取消状态，不写正文。
    let (fixture, model_id) = fixture_with_model("workflow-fail");
    let workflow = fixture.db.create_workflow("直接写", "").unwrap();
    let mut workflow = workflow;
    workflow.target_chapter_count = 1;
    fixture.db.update_workflow(&workflow).unwrap();
    fixture
        .db
        .create_workflow_node(workflow.id, WorkflowNodeKind::Write)
        .unwrap();
    let model = Scripted::new(vec![reply("不会用到")]).failing_after(0);
    let error = run_with_model(
        &fixture.store,
        fixture.db.work_id(),
        workflow.id,
        model_id,
        "test-model",
        &model,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap_err();
    assert!(error.to_string().contains("模拟的供应商故障"), "{error}");
    let runs = fixture.db.workflow_runs(workflow.id, 8).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].run_status, WorkflowRunStatus::Failed);
    assert!(runs[0].run_summary.contains("运行失败"));

    let model = Scripted::new(vec![reply("不会用到")]);
    let cancel = AtomicBool::new(true);
    let outcome = run_with_model(
        &fixture.store,
        fixture.db.work_id(),
        workflow.id,
        model_id,
        "test-model",
        &model,
        &cancel,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(outcome.run_status, WorkflowRunStatus::Cancelled);
    assert_eq!(outcome.chapters_written, 0);
    assert!(model.requests().is_empty());

    // 4. 没有写作节点时只收集素材并结束，不建章、不调模型。
    let (fixture, model_id) = fixture_with_model("workflow-material");
    let workflow = fixture.db.create_workflow("只要素材", "").unwrap();
    fixture
        .db
        .create_workflow_node(workflow.id, WorkflowNodeKind::Character)
        .unwrap();
    let model = Scripted::new(vec![]);
    let outcome = run_with_model(
        &fixture.store,
        fixture.db.work_id(),
        workflow.id,
        model_id,
        "test-model",
        &model,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(outcome.run_status, WorkflowRunStatus::Completed);
    assert_eq!(outcome.chapters_written, 0);
    assert!(outcome.run_summary.contains("没有启用的正文写作节点"));
    assert!(model.requests().is_empty());
}
