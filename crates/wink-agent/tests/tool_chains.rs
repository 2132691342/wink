//! 内容生产长链路：章节工具链，以及工作流的章纲 → 写作 → 审核/自动修订。

mod support;

use support::{Fixture, Scripted, reply};

use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

use wink_agent::tools::{Effect, ToolContext, ToolDef, ToolError, ToolResult, all, execute};
use wink_agent::workflow::{WorkflowEvent, run_with_model};
use wink_core::ai::{ModelCaps, Protocol};
use wink_core::model::{ChangeSource, ChapterKind, ChapterStatus};
use wink_core::workflow::{WorkflowNodeKind, WorkflowRunStatus};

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

/// 章节工具链：建卷建章、改正文留快照、分页读、回滚、参数校验与删卷级联。
#[test]
fn chapter_tools_keep_revision_history_and_validate_arguments() {
    // 注册表自洽：名称唯一、有说明、默认效果按领域分。
    let tools = all();
    let mut names: Vec<&str> = tools.iter().map(ToolDef::tool_name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), tools.len());
    for def in &tools {
        assert!(!def.tool_spec.tool_description.is_empty(), "{}", def.tool_name());
        assert_eq!(def.tool_spec.tool_parameters["type"], "object");
        let expected = match def.tool_name() {
            "chapter_delete" | "chapter_restore" | "character_delete" | "entity_delete" | "relation_delete"
            | "foreshadow_delete" | "document_delete" => Effect::Destructive,
            "chapter_create" | "chapter_update" | "outline_set" | "beat_upsert" | "character_upsert"
            | "entity_upsert" | "relation_upsert" | "foreshadow_upsert" | "document_upsert" | "story_state_add"
            | "memory_add" | "task_create" | "task_update" | "tip_create" => Effect::Write,
            _ => Effect::Read,
        };
        assert_eq!(def.tool_effect, expected, "{}", def.tool_name());
    }

    let fixture = Fixture::empty();
    let volume = call_tool(
        &fixture,
        "chapter_create",
        json!({ "chapter_title": "第一卷", "chapter_kind": "volume" }),
    )
    .unwrap();
    let volume_id = volume["chapter_id"].as_i64().unwrap();
    let chapter = call_tool(
        &fixture,
        "chapter_create",
        json!({ "chapter_title": "开端", "parent_id": volume_id }),
    )
    .unwrap();
    let chapter_id = chapter["chapter_id"].as_i64().unwrap();
    let mut row = fixture.db.chapter(chapter_id).unwrap().unwrap();
    row.chapter_content = "旧正文".to_owned();
    fixture.db.update_chapter(&row).unwrap();

    let updated = call_tool(
        &fixture,
        "chapter_update",
        json!({ "chapter_id": chapter_id, "chapter_content": "一二三四五六七八九十", "chapter_tension": 7 }),
    )
    .unwrap();
    assert_eq!(updated["changed"], json!(["chapter_content", "chapter_tension"]));
    assert_eq!(
        (updated["word_count"].as_i64(), updated["work_word_count"].as_i64()),
        (Some(10), Some(10))
    );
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

    // 参数与结构校验：空改动、不存在、非法状态、父子关系。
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
    let error = call_tool(
        &fixture,
        "chapter_create",
        json!({ "chapter_title": "套娃", "chapter_kind": "volume", "parent_id": chapter_id }),
    )
    .unwrap_err();
    assert!(matches!(error, ToolError::Invalid(reason) if reason.contains("卷不能")));

    // 删卷级联删章。
    call_tool(&fixture, "chapter_delete", json!({ "chapter_id": volume_id })).unwrap();
    assert!(fixture.db.chapter(chapter_id).unwrap().is_none());
}

fn fixture_with_model() -> (Fixture, i64) {
    let fixture = Fixture::new();
    let provider = fixture
        .store
        .create_provider("workflow", Protocol::OpenAi, "https://example.invalid/v1", "sk-test")
        .unwrap();
    let model = fixture
        .store
        .upsert_model(provider.id, "test-model", "测试模型", ModelCaps::default())
        .unwrap();
    (fixture, model.id)
}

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
        let mut node = fixture.db.create_workflow_node(workflow.id, kind).unwrap();
        node.node_content = content.to_owned();
        fixture.db.update_workflow_node(&node).unwrap();
    }
    workflow.id
}

/// 工作流全链路：素材注入 → 章纲 → 逐章写作 → 审核通过/自动修订 → 失败、取消与无写作节点。
#[test]
fn workflow_runs_outline_write_review_and_auto_fix_flow() {
    // 1. 两章完整链路：审核通过。
    let (fixture, model_id) = fixture_with_model();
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
    assert_eq!(
        (outcome.run_status, outcome.chapters_written),
        (WorkflowRunStatus::Completed, 2)
    );

    // 系统提示带全部素材、去掉技能索引，并声明直接生成模式。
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
    assert!(system.contains("自动化工作流的直接生成调用") && system.contains("不能调用工具"));
    assert!(!system.contains("# 技能（AgentSkill）"));
    assert!(
        requests[1]
            .system_prompt
            .as_deref()
            .is_some_and(|prompt| prompt.contains("不能加载技能"))
    );
    assert!(requests[0].chat_messages[0].message_content.contains("规划接下来 2 章"));
    assert!(requests[1].chat_messages[0].message_content.contains("林渊离开青石镇"));
    assert!(
        requests[2].chat_messages[0]
            .message_content
            .contains("林渊背着断剑走出山门")
    );
    assert!(requests[3].chat_messages[0].message_content.contains("请审核"));
    assert_eq!(requests[3].sampling_temperature, Some(0.2));

    let chapters: Vec<_> = fixture
        .db
        .chapters()
        .unwrap()
        .into_iter()
        .filter(|chapter| chapter.chapter_kind == ChapterKind::Chapter)
        .collect();
    assert_eq!(chapters.len(), 3, "原有一章加新写两章");
    assert_eq!(chapters[1].chapter_title, "第一章 下山");
    assert_eq!(chapters[1].chapter_outline, "林渊离开青石镇");
    assert_eq!(chapters[1].chapter_content, "林渊背着断剑走出山门。");
    assert_eq!(
        (chapters[1].chapter_status, chapters[1].chapter_tension),
        (ChapterStatus::Done, 6)
    );
    assert_eq!(chapters[1].updated_by, "workflow");
    assert_eq!(chapters[2].chapter_content, "雨夜里，临渊城的告示贴满了长街。");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, WorkflowEvent::Progress { done: 5, total: 5, .. }))
    );
    let run = fixture.db.workflow_run(outcome.run_id).unwrap().unwrap();
    assert_eq!(run.run_status, WorkflowRunStatus::Completed);
    assert!(run.run_summary.contains("章纲规划完成") && run.run_summary.contains("审核第 1 章《第一章 下山》：通过"));
    let usage = fixture.store.usage_since(0).unwrap();
    assert!(
        usage
            .usage_by_feature
            .iter()
            .any(|(feature, requests, _)| *feature == wink_core::ai::Feature::Workflow && *requests == 5)
    );

    // 2. 审核发现问题且开启自动修订：改写正文、留 workflow 快照并定稿。
    let (fixture, model_id) = fixture_with_model();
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
    assert!(outcome.run_summary.contains("已自动修订"));
    let chapter = fixture
        .db
        .chapters()
        .unwrap()
        .into_iter()
        .find(|chapter| chapter.chapter_title == "第1章")
        .unwrap();
    assert_eq!(
        (chapter.chapter_content.as_str(), chapter.chapter_status),
        ("修订后的正文。", ChapterStatus::Done)
    );
    let revisions = fixture.db.revisions(chapter.id).unwrap();
    assert_eq!(
        (revisions.len(), revisions[0].change_source),
        (1, ChangeSource::Workflow)
    );
    assert_eq!(revisions[0].revision_content, "初稿正文。");

    // 3. 失败落库为 Failed；取消不调模型、不写正文；无写作节点只收集素材。
    let (fixture, model_id) = fixture_with_model();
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
    assert!(error.to_string().contains("模拟的供应商故障"));
    let runs = fixture.db.workflow_runs(workflow.id, 8).unwrap();
    assert_eq!((runs.len(), runs[0].run_status), (1, WorkflowRunStatus::Failed));
    assert!(runs[0].run_summary.contains("运行失败"));

    let model = Scripted::new(vec![reply("不会用到")]);
    let outcome = run_with_model(
        &fixture.store,
        fixture.db.work_id(),
        workflow.id,
        model_id,
        "test-model",
        &model,
        &AtomicBool::new(true),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(
        (outcome.run_status, outcome.chapters_written),
        (WorkflowRunStatus::Cancelled, 0)
    );
    assert!(model.requests().is_empty());

    let (fixture, model_id) = fixture_with_model();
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
    assert_eq!(
        (outcome.run_status, outcome.chapters_written),
        (WorkflowRunStatus::Completed, 0)
    );
    assert!(outcome.run_summary.contains("没有启用的正文写作节点"));
    assert!(model.requests().is_empty());
}
