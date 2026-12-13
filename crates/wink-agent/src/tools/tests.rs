//! 工具的集成测试：每个工具的参数、返回与审批摘要。

use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
use wink_core::ai::{ReferenceKind, Skill, SkillReference};
use wink_core::model::{ChangeSource, Chapter, ChapterKind};
use wink_store::{Paths, Store, WorkDb};

use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, all, execute, find};

struct Fixture {
    store: Store,
    db: WorkDb,
    root: std::path::PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn fixture() -> Fixture {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let serial = COUNTER.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("wink-tools-test-{}-{serial}", std::process::id()));
    let store = Store::open(Paths::new(&root)).unwrap();
    let work = store.create_work("测试", "").unwrap();
    let db = store.open_work(work.id).unwrap();
    Fixture { store, db, root }
}

impl Fixture {
    fn ctx(&self) -> ToolContext<'_> {
        ToolContext {
            store: &self.store,
            work: &self.db,
            session_id: Some(1),
            allow_web: false,
        }
    }

    fn call(&self, tool_name: &str, args: Value) -> ToolResult<Value> {
        let text = execute(tool_name, &args, &self.ctx())?;
        Ok(serde_json::from_str(&text).expect("工具返回 JSON"))
    }
}

fn seed(fixture: &Fixture) -> (Chapter, Chapter) {
    let volume = fixture
        .db
        .create_chapter(None, ChapterKind::Volume, "第一卷", None)
        .unwrap();
    let a = fixture
        .db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
        .unwrap();
    let b = fixture
        .db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "异变", None)
        .unwrap();
    (a, b)
}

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

#[test]
fn every_tool_has_a_unique_name_and_a_summary() {
    let tools = all();
    let mut tool_names: Vec<&str> = tools.iter().map(ToolDef::tool_name).collect();
    tool_names.sort_unstable();
    let unique = tool_names.len();
    tool_names.dedup();
    assert_eq!(tool_names.len(), unique, "工具名重复");
    for def in &tools {
        assert!(!def.spec.tool_description.is_empty());
        assert_eq!(def.spec.tool_parameters["type"], "object");
        assert!(!def.describe(&json!({})).is_empty());
        assert!(find(def.tool_name()).is_some());
    }
    assert!(find("no_such_tool").is_none());
}

#[test]
fn only_writes_and_deletes_need_approval_by_default() {
    for def in all() {
        match def.tool_name() {
            "chapter_delete" | "chapter_restore" | "character_delete" | "entity_delete" | "relation_delete"
            | "foreshadow_delete" | "document_delete" => {
                assert_eq!(def.effect, Effect::Destructive, "{}", def.tool_name())
            }
            "chapter_create" | "chapter_update" | "outline_set" | "beat_upsert" | "character_upsert"
            | "entity_upsert" | "relation_upsert" | "foreshadow_upsert" | "document_upsert" | "story_state_add"
            | "memory_add" | "task_create" | "task_update" | "tip_create" => {
                assert_eq!(def.effect, Effect::Write, "{}", def.tool_name())
            }
            _ => assert_eq!(def.effect, Effect::Read, "{}", def.tool_name()),
        }
    }
}

#[test]
fn chapters_are_listed_created_read_and_paged() {
    let fixture = fixture();
    let volume = fixture
        .call(
            "chapter_create",
            json!({ "chapter_title": "第一卷", "chapter_kind": "volume" }),
        )
        .unwrap();
    let chapter = fixture
        .call(
            "chapter_create",
            json!({ "chapter_title": "开端", "parent_id": volume["chapter_id"] }),
        )
        .unwrap();
    let chapter_id = chapter["chapter_id"].as_i64().unwrap();
    fixture
        .call(
            "chapter_update",
            json!({ "chapter_id": chapter_id, "chapter_outline": "主角下山", "chapter_content": "一二三四五六七八九十" }),
        )
        .unwrap();

    let list = fixture.call("chapter_list", json!({})).unwrap();
    assert_eq!(list["chapters"].as_array().unwrap().len(), 2);
    assert_eq!(list["chapters"][1]["has_outline"], true);

    let full = fixture
        .call("chapter_get", json!({ "chapter_id": chapter_id }))
        .unwrap();
    assert_eq!(full["chapter_content"], "一二三四五六七八九十");
    assert_eq!(full["chapter_outline"], "主角下山");
    assert_eq!(full["content_truncated"], false);

    let page = fixture
        .call(
            "chapter_get",
            json!({ "chapter_id": chapter_id, "read_offset": 2, "read_limit": 3 }),
        )
        .unwrap();
    assert_eq!(page["chapter_content"], "三四五");
    assert_eq!(page["content_total_chars"], 10);
    assert_eq!(page["content_truncated"], true);

    let head = fixture
        .call(
            "chapter_get",
            json!({ "chapter_id": chapter_id, "without_content": true }),
        )
        .unwrap();
    assert_eq!(head["chapter_content"], "");
    let beyond = fixture
        .call("chapter_get", json!({ "chapter_id": chapter_id, "read_offset": 99 }))
        .unwrap();
    assert_eq!(beyond["chapter_content"], "");
}

#[test]
fn creating_a_chapter_checks_its_parent() {
    let fixture = fixture();
    let error = fixture
        .call("chapter_create", json!({ "chapter_title": "无卷之章" }))
        .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("parent_id")));
    let volume = fixture
        .call(
            "chapter_create",
            json!({ "chapter_title": "卷", "chapter_kind": "volume" }),
        )
        .unwrap();
    let chapter = fixture
        .call(
            "chapter_create",
            json!({ "chapter_title": "章", "parent_id": volume["chapter_id"] }),
        )
        .unwrap();
    let error = fixture
        .call(
            "chapter_create",
            json!({ "chapter_title": "套娃", "chapter_kind": "volume", "parent_id": chapter["chapter_id"] }),
        )
        .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("卷不能")));
    let error = fixture
        .call("chapter_create", json!({ "chapter_title": "x", "parent_id": 999 }))
        .unwrap_err();
    assert!(matches!(error, ToolError::NotFound(_)));
}

#[test]
fn updating_content_keeps_a_revision_and_refreshes_the_word_count() {
    let fixture = fixture();
    let (a, _) = seed(&fixture);
    fixture
        .db
        .update_chapter(&Chapter {
            chapter_content: "旧正文".to_owned(),
            ..a.clone()
        })
        .unwrap();

    let result = fixture
        .call(
            "chapter_update",
            json!({ "chapter_id": a.id, "chapter_content": "新的正文，更长一些。", "chapter_status": "done", "chapter_tension": 7 }),
        )
        .unwrap();
    assert_eq!(
        result["changed"],
        json!(["chapter_content", "chapter_status", "chapter_tension"])
    );
    assert_eq!(result["word_count"], 8);
    assert_eq!(result["work_word_count"], 8);

    let revisions = fixture
        .call("chapter_revisions", json!({ "chapter_id": a.id }))
        .unwrap();
    assert_eq!(revisions["revisions"].as_array().unwrap().len(), 1);
    assert_eq!(revisions["revisions"][0]["change_source"], "ai");
    let work = fixture.store.work(fixture.db.work_id()).unwrap().unwrap();
    assert_eq!(work.word_count, 8);

    // 内容没变时不留快照。
    fixture
        .call(
            "chapter_update",
            json!({ "chapter_id": a.id, "chapter_content": "新的正文，更长一些。", "chapter_emotion": "紧张" }),
        )
        .unwrap();
    assert_eq!(
        fixture
            .call("chapter_revisions", json!({ "chapter_id": a.id }))
            .unwrap()["revisions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        fixture.call("chapter_get", json!({ "chapter_id": a.id })).unwrap()["chapter_emotion"],
        "紧张"
    );
    // 只有内容一个字段且没有变化时，没有可写入的内容。
    assert!(
        fixture
            .call(
                "chapter_update",
                json!({ "chapter_id": a.id, "chapter_content": "新的正文，更长一些。" })
            )
            .is_err()
    );

    let restored = fixture
        .call(
            "chapter_restore",
            json!({ "chapter_id": a.id, "revision_id": revisions["revisions"][0]["revision_id"] }),
        )
        .unwrap();
    assert_eq!(restored["word_count"], 3);
    assert_eq!(
        fixture.call("chapter_get", json!({ "chapter_id": a.id })).unwrap()["chapter_content"],
        "旧正文"
    );
}

#[test]
fn restore_rejects_a_revision_of_another_chapter() {
    let fixture = fixture();
    let (a, b) = seed(&fixture);
    let revision = fixture
        .db
        .add_revision(a.id, "开端", "旧", ChangeSource::Manual)
        .unwrap();
    let error = fixture
        .call(
            "chapter_restore",
            json!({ "chapter_id": b.id, "revision_id": revision }),
        )
        .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("不属于")));
}

#[test]
fn an_update_without_fields_is_rejected() {
    let fixture = fixture();
    let (a, _) = seed(&fixture);
    let error = fixture
        .call("chapter_update", json!({ "chapter_id": a.id }))
        .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("没有要修改")));
    let error = fixture
        .call("chapter_update", json!({ "chapter_id": 404, "chapter_title": "x" }))
        .unwrap_err();
    assert!(matches!(error, ToolError::NotFound(_)));
    let error = fixture
        .call(
            "chapter_update",
            json!({ "chapter_id": a.id, "chapter_status": "published" }),
        )
        .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("published")));
}

#[test]
fn deleting_a_volume_deletes_its_chapters() {
    let fixture = fixture();
    let (a, _) = seed(&fixture);
    let volume = fixture.db.chapter(a.parent_id.unwrap()).unwrap().unwrap();
    fixture
        .call("chapter_delete", json!({ "chapter_id": volume.id }))
        .unwrap();
    assert!(fixture.db.chapter(a.id).unwrap().is_none());
    assert_eq!(
        fixture.call("chapter_list", json!({})).unwrap()["chapters"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn outline_and_beats_round_trip() {
    let fixture = fixture();
    let empty = fixture.call("outline_get", json!({})).unwrap();
    assert_eq!(empty["outline"]["outline_premise"], "");
    fixture
        .call(
            "outline_set",
            json!({ "outline_premise": "前提", "outline_goal": "目标" }),
        )
        .unwrap();
    let outline = fixture.call("outline_get", json!({})).unwrap();
    assert_eq!(outline["outline"]["outline_premise"], "前提");
    assert_eq!(outline["outline"]["outline_goal"], "目标");

    let beat = fixture
        .call(
            "beat_upsert",
            json!({ "beat_timepoint": "第 3 年冬", "beat_goal": "失去导师" }),
        )
        .unwrap();
    let beat_id = beat["beat_id"].as_i64().unwrap();
    fixture
        .call(
            "beat_upsert",
            json!({ "beat_id": beat_id, "beat_timepoint": "第 3 年冬", "beat_result": "留下遗物", "estimated_chapters": 3 }),
        )
        .unwrap();
    let beats = fixture.call("outline_get", json!({})).unwrap();
    assert_eq!(beats["beats"].as_array().unwrap().len(), 1);
    assert_eq!(beats["beats"][0]["beat_result"], "留下遗物");
    assert_eq!(beats["beats"][0]["estimated_chapters"], 3);
    let error = fixture
        .call("beat_upsert", json!({ "beat_id": 404, "beat_timepoint": "x" }))
        .unwrap_err();
    assert!(matches!(error, ToolError::NotFound(_)));
}

#[test]
fn characters_are_created_updated_and_deleted() {
    let fixture = fixture();
    let created = fixture
        .call(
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
    let profile = fixture
        .call("character_get", json!({ "character_id": character_id }))
        .unwrap();
    assert_eq!(profile["character_motive"], "查明父亲下落");
    assert_eq!(profile["character_aliases"], json!(["渊哥", "林公子"]));
    assert_eq!(profile["character_behavior_tags"][0]["trigger_context"], "被追问身世时");

    fixture
        .call(
            "character_upsert",
            json!({ "character_id": character_id, "character_name": "林渊", "character_fields": { "current_location": "临渊城" } }),
        )
        .unwrap();
    let list = fixture.call("character_list", json!({})).unwrap();
    assert_eq!(list["characters"][0]["current_location"], "临渊城");

    let error = fixture
        .call(
            "character_upsert",
            json!({ "character_id": character_id, "character_name": "林渊", "character_fields": { "height": "180" } }),
        )
        .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("height")));
    let error = fixture
        .call(
            "character_upsert",
            json!({ "character_id": character_id, "character_name": "林渊", "character_fields": { "character_behavior_tags": 7 } }),
        )
        .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("character_behavior_tags")));

    fixture
        .call("character_delete", json!({ "character_id": character_id }))
        .unwrap();
    assert!(
        fixture
            .call("character_get", json!({ "character_id": character_id }))
            .is_err()
    );
}

#[test]
fn entities_and_relations_round_trip() {
    let fixture = fixture();
    let hero = fixture
        .call("character_upsert", json!({ "character_name": "林渊" }))
        .unwrap();
    let sword = fixture
        .call(
            "entity_upsert",
            json!({ "entity_name": "断剑", "entity_kind": "item", "entity_fields": { "entity_summary": "家传", "entity_tags": "武器,遗物" } }),
        )
        .unwrap();
    let city = fixture
        .call(
            "entity_upsert",
            json!({ "entity_name": "临渊城", "entity_kind": "location" }),
        )
        .unwrap();
    assert_eq!(
        fixture.call("entity_list", json!({ "entity_kind": "item" })).unwrap()["entities"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        fixture
            .call("entity_get", json!({ "entity_id": sword["entity_id"] }))
            .unwrap()["entity_tags"],
        json!(["武器", "遗物"])
    );
    assert!(
        fixture
            .call(
                "entity_upsert",
                json!({ "entity_name": "x", "entity_kind": "character" })
            )
            .is_err()
    );
    assert!(
        fixture
            .call("entity_upsert", json!({ "entity_name": "x", "entity_kind": "vehicle" }))
            .is_err()
    );

    let relation = fixture
        .call(
            "relation_upsert",
            json!({
                "source_kind": "character",
                "source_id": hero["character_id"],
                "target_kind": "item",
                "target_id": sword["entity_id"],
                "relation_name": "持有",
                "relation_proof": "第一章提到他佩着断剑",
                "relation_evidence": "第一章第三段",
            }),
        )
        .unwrap();
    let relations = fixture
        .call(
            "relation_list",
            json!({ "entity_kind": "character", "entity_id": hero["character_id"] }),
        )
        .unwrap();
    assert_eq!(relations["relations"][0]["source"]["entity_name"], "林渊");
    assert_eq!(relations["relations"][0]["target"]["entity_name"], "断剑");
    assert_eq!(relations["relations"][0]["relation_proof"], "第一章提到他佩着断剑");

    // 指向不存在的实体时拒绝。
    let error = fixture
        .call(
            "relation_upsert",
            json!({
                "source_kind": "character",
                "source_id": hero["character_id"],
                "target_kind": "location",
                "target_id": 999,
                "relation_name": "居住"
            }),
        )
        .unwrap_err();
    assert!(matches!(error, ToolError::NotFound(_)));
    assert!(
        fixture
            .call("relation_list", json!({ "entity_kind": "character" }))
            .is_err()
    );

    fixture
        .call("relation_delete", json!({ "relation_id": relation["relation_id"] }))
        .unwrap();
    assert_eq!(
        fixture.call("relation_list", json!({})).unwrap()["relations"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    fixture
        .call("entity_delete", json!({ "entity_id": city["entity_id"] }))
        .unwrap();
    assert!(
        fixture
            .call("entity_get", json!({ "entity_id": city["entity_id"] }))
            .is_err()
    );
}

#[test]
fn foreshadowings_are_kept_as_a_ledger() {
    let fixture = fixture();
    let planted = fixture
        .call(
            "foreshadow_upsert",
            json!({ "foreshadow_title": "玉佩", "foreshadow_setup": "会发光", "foreshadow_status": "planted" }),
        )
        .unwrap();
    fixture
        .call(
            "foreshadow_upsert",
            json!({ "foreshadow_title": "老仆", "foreshadow_setup": "会武" }),
        )
        .unwrap();
    let all = fixture.call("foreshadow_list", json!({})).unwrap();
    assert_eq!(all["foreshadowings"].as_array().unwrap().len(), 2);
    let pending = fixture
        .call("foreshadow_list", json!({ "foreshadow_status": "pending" }))
        .unwrap();
    assert_eq!(pending["foreshadowings"][0]["foreshadow_title"], "老仆");
    let planted_only = fixture
        .call("foreshadow_list", json!({ "foreshadow_status": "planted" }))
        .unwrap();
    assert_eq!(planted_only["foreshadowings"][0]["foreshadow_title"], "玉佩");

    fixture
        .call(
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
        fixture
            .call("foreshadow_list", json!({ "foreshadow_status": "paid" }))
            .unwrap()["foreshadowings"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(
        fixture
            .call(
                "foreshadow_upsert",
                json!({ "foreshadow_title": "x", "foreshadow_status": "maybe" })
            )
            .is_err()
    );
}

#[test]
fn documents_round_trip() {
    let fixture = fixture();
    let folder = fixture
        .call(
            "document_upsert",
            json!({ "document_title": "世界观", "is_folder": true }),
        )
        .unwrap();
    let doc = fixture
        .call(
            "document_upsert",
            json!({ "document_title": "力量体系", "document_content": "# 体系\n\n九品。", "parent_id": folder["document_id"] }),
        )
        .unwrap();
    let list = fixture.call("document_list", json!({})).unwrap();
    assert_eq!(list["documents"].as_array().unwrap().len(), 2);
    assert_eq!(
        fixture
            .call("document_get", json!({ "document_id": doc["document_id"] }))
            .unwrap()["document_content"],
        "# 体系\n\n九品。"
    );
    fixture
        .call(
            "document_upsert",
            json!({ "document_id": doc["document_id"], "document_title": "力量体系（修订）", "document_content": "八品。" }),
        )
        .unwrap();
    assert_eq!(
        fixture
            .call("document_get", json!({ "document_id": doc["document_id"] }))
            .unwrap()["document_title"],
        "力量体系（修订）"
    );
    fixture
        .call("document_delete", json!({ "document_id": folder["document_id"] }))
        .unwrap();
    assert_eq!(
        fixture.call("document_list", json!({})).unwrap()["documents"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn story_state_rules_memories_tasks_and_tips_round_trip() {
    let fixture = fixture();
    let added = fixture
        .call(
            "story_state_add",
            json!({ "state_summary": "林渊得到断剑", "state_payload": { "new_facts": ["断剑在林渊手里"] } }),
        )
        .unwrap();
    assert!(added["state_id"].as_i64().is_some());
    let states = fixture.call("story_state", json!({})).unwrap();
    assert_eq!(
        states["story_states"][0]["state_payload"]["new_facts"][0],
        "断剑在林渊手里"
    );
    assert!(
        fixture
            .call("story_state_add", json!({ "state_summary": "x", "state_payload": 7 }))
            .is_err()
    );

    assert_eq!(
        fixture.call("rule_list", json!({})).unwrap()["rules"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    let memory = fixture
        .call(
            "memory_add",
            json!({ "memory_content": "短句为主", "memory_kind": "style", "memory_priority": "core" }),
        )
        .unwrap();
    assert_eq!(memory["stored"], true);
    let again = fixture
        .call("memory_add", json!({ "memory_content": "短句为主" }))
        .unwrap();
    assert_eq!(again["stored"], false);
    assert_eq!(
        fixture.call("memory_list", json!({})).unwrap()["memories"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(
        fixture
            .call("memory_add", json!({ "memory_content": "x", "memory_kind": "mood" }))
            .is_err()
    );

    let task = fixture
        .call("task_create", json!({ "task_title": "补完大纲" }))
        .unwrap();
    fixture
        .call(
            "task_update",
            json!({ "task_id": task["task_id"], "task_status": "done" }),
        )
        .unwrap();
    assert_eq!(
        fixture.call("task_list", json!({})).unwrap()["tasks"][0]["task_status"],
        "done"
    );
    assert!(
        fixture
            .call(
                "task_update",
                json!({ "task_id": task["task_id"], "task_status": "later" })
            )
            .is_err()
    );

    fixture
        .call("tip_create", json!({ "tip_content": "雨夜追车" }))
        .unwrap();
    assert_eq!(fixture.db.tips().unwrap().len(), 1);
}

#[test]
fn skills_are_listed_loaded_and_read_on_demand() {
    let fixture = fixture();
    fixture.db.install_skill(&sample_skill(), true).unwrap();
    let list = fixture.call("skill_list", json!({})).unwrap();
    assert_eq!(list["skills"][0]["call_name"], "chapter-writing");
    assert_eq!(list["skills"][0]["reference_count"], 1);

    let loaded = fixture.call("skill_chapter-writing", json!({})).unwrap();
    assert_eq!(loaded["skill_body"], "承接上一章的钩子。");
    assert_eq!(loaded["reference_paths"], json!(["density.md"]));

    let references = fixture
        .call("skill_reference_list", json!({ "call_name": "chapter-writing" }))
        .unwrap();
    assert_eq!(references["references"][0]["reference_path"], "density.md");
    let reference = fixture
        .call(
            "skill_reference_get",
            json!({ "call_name": "chapter-writing", "reference_path": "density.md" }),
        )
        .unwrap();
    assert_eq!(reference["reference_content"], "300 字一个爽点");
    assert!(
        fixture
            .call(
                "skill_reference_get",
                json!({ "call_name": "chapter-writing", "reference_path": "nope.md" })
            )
            .is_err()
    );
    assert!(
        fixture
            .call("skill_reference_list", json!({ "call_name": "missing" }))
            .is_err()
    );
    assert!(fixture.call("skill_missing", json!({})).is_err());
}

#[test]
fn skill_tools_are_named_after_the_call_name_and_skip_disabled_skills() {
    let mut disabled = sample_skill();
    disabled.call_name = "off".to_owned();
    disabled.is_enabled = false;
    let mut revoked = sample_skill();
    revoked.call_name = "gone".to_owned();
    revoked.is_revoked = true;
    let tools = super::skill_tools(&[sample_skill(), disabled, revoked]);
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].tool_name(), "skill_chapter-writing");
    assert!(tools[0].spec.tool_description.contains("写正文时"));
    assert_eq!(tools[0].effect, Effect::Read);
}

#[test]
fn a_disabled_skill_cannot_be_loaded() {
    let fixture = fixture();
    let mut skill = sample_skill();
    skill.is_enabled = false;
    let (installed, _) = fixture.db.install_skill(&skill, true).unwrap();
    let error = fixture.call("skill_chapter-writing", json!({})).unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("停用")));
    fixture.db.set_skill_state(installed.id, true, false).unwrap();
    assert!(fixture.call("skill_chapter-writing", json!({})).is_ok());
}

#[test]
fn unknown_tools_and_missing_arguments_are_reported() {
    let fixture = fixture();
    assert!(matches!(
        execute("nope", &json!({}), &fixture.ctx()),
        Err(ToolError::NotFound(_))
    ));
    assert!(
        matches!(fixture.call("chapter_get", json!({})), Err(ToolError::Invalid(reason)) if reason.contains("chapter_id"))
    );
    assert!(matches!(
        fixture.call("chapter_get", json!({ "chapter_id": "3" })),
        Err(ToolError::Invalid(_))
    ));
}

#[test]
fn web_fetch_is_refused_when_disabled_or_not_http() {
    let fixture = fixture();
    assert!(matches!(
        fixture.call("web_fetch", json!({ "page_url": "https://example.com" })),
        Err(ToolError::Denied)
    ));
    let mut ctx = fixture.ctx();
    ctx.allow_web = true;
    let error = execute("web_fetch", &json!({ "page_url": "file:///etc/passwd" }), &ctx).unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("http")));
}

#[test]
fn html_becomes_plain_text() {
    let text = super::web::html_to_text(
        "<html><head><style>p{color:red}</style><script>var x = '<b>';</script></head>\
         <body><h1>标题</h1><p>第一段 <b>加粗</b>。</p><p>第二段</p></body></html>",
    );
    assert_eq!(text, "标题 第一段 加粗 。 第二段");
}

#[test]
fn summaries_name_the_target_and_the_fields() {
    let update = find("chapter_update").unwrap();
    let summary = update.describe(
        &json!({ "chapter_id": 7, "chapter_title": "开端", "chapter_content": "正文", "chapter_tension": 3 }),
    );
    assert_eq!(summary, "修改章节 7 的 标题、正文、张力");
    let create = find("chapter_create").unwrap();
    assert_eq!(
        create.describe(&json!({ "chapter_title": "第一卷", "chapter_kind": "volume" })),
        "新建卷《第一卷》"
    );
    assert_eq!(create.describe(&json!({ "chapter_title": "开端" })), "新建章《开端》");
    let long = find("memory_add").unwrap();
    let summary = long.describe(&json!({ "memory_content": "很".repeat(100) }));
    assert_eq!(summary.chars().count(), "记一条记忆：".chars().count() + 41);
}
