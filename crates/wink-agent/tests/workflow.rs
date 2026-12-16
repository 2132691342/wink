//! 自动化工作流：完整链路（素材注入、章纲、写作、审核）、自动修订、失败与取消、无写作节点。

mod support;

use support::{Fixture, Scripted, reply};

use std::sync::atomic::AtomicBool;

use wink_agent::workflow::{WorkflowEvent, run_with_model};
use wink_core::ai::{ModelCaps, Protocol};
use wink_core::model::{ChangeSource, ChapterKind, ChapterStatus};
use wink_core::workflow::{WorkflowNodeKind, WorkflowRunStatus};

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
            .by_feature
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
