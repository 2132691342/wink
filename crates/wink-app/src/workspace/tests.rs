//! 工作区状态长链路：打开、自动保存、切章保存、版本与字数、对话结果、快捷动作与工作流。

use crate::runner::{Job, JobResult, JobTag};
use crate::workspace::Workspace;
use crate::workspace::state::AUTOSAVE_IDLE_MS;
use wink_agent::actions::ActionKind;
use wink_core::ai::{MessageKind, ModelCaps, Protocol};
use wink_core::chat::ChatMessage;
use wink_core::model::ChapterKind;
use wink_core::workflow::WorkflowRunStatus;
use wink_store::{Paths, Store};

struct Fixture(Option<Store>, std::path::PathBuf);

impl std::ops::Deref for Fixture {
    type Target = Store;
    fn deref(&self) -> &Store {
        self.0.as_ref().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.0 = None;
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

fn fixture() -> Fixture {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("wink-workspace-test-{}-{serial}", std::process::id()));
    Fixture(Some(Store::open(Paths::new(&root)).unwrap()), root)
}

fn open_workspace(fixture: &Fixture, seeded: bool) -> (Workspace, Vec<wink_core::Id>) {
    let work = fixture.create_work("测试", "").unwrap();
    let db = fixture.open_work(work.id).unwrap();
    let mut chapters = Vec::new();
    if seeded {
        let volume = db.create_chapter(None, ChapterKind::Volume, "第一卷", None).unwrap();
        let first = db
            .create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
            .unwrap();
        let second = db
            .create_chapter(Some(volume.id), ChapterKind::Chapter, "异变", None)
            .unwrap();
        chapters.extend([volume.id, first.id, second.id]);
    } else {
        let chapter = db.create_chapter(None, ChapterKind::Chapter, "开端", None).unwrap();
        chapters.push(chapter.id);
    }
    let work = fixture.work(work.id).unwrap().unwrap();
    (Workspace::new(work, db, fixture).unwrap(), chapters)
}

fn bind_model(fixture: &Fixture, workspace: &mut Workspace) -> wink_core::Id {
    let provider = fixture
        .create_provider("P", Protocol::OpenAi, "https://x", "k")
        .unwrap();
    let model = fixture
        .upsert_model(provider.id, "m", "m", ModelCaps::default())
        .unwrap();
    workspace.chat_model = Some(model.id);
    model.id
}

#[test]
fn workspace_flows_cover_autosave_chat_actions_and_workflow() {
    // 打开时选中第一章，卷默认展开。
    let main_fixture = fixture();
    let (mut workspace, seeds) = open_workspace(&main_fixture, true);
    assert_eq!(workspace.current.as_ref().map(|c| c.id), Some(seeds[1]));
    assert_eq!(workspace.draft, "");
    assert!(workspace.expanded_volumes.contains(&seeds[0]));

    // 自动保存：敲字后不立即写，停手够久写一次；没有新改动不重复写。
    workspace.draft = "第一段".to_owned();
    workspace.note_edit();
    assert!(!workspace.poll_autosave());
    assert_eq!(workspace.db.chapter(seeds[1]).unwrap().unwrap().chapter_content, "");
    workspace.autosave_pending = Some(wink_core::now_ms() - AUTOSAVE_IDLE_MS - 1);
    assert!(workspace.poll_autosave());
    assert_eq!(
        workspace.db.chapter(seeds[1]).unwrap().unwrap().chapter_content,
        "第一段"
    );
    assert!(!workspace.poll_autosave());

    // 切章前先保存草稿；保存刷新字数，第二次改动留快照，内容没变不重复写。
    workspace.draft = "没保存的一段".to_owned();
    workspace.open_chapter(seeds[2]);
    assert_eq!(workspace.draft, "");
    assert_eq!(
        workspace.db.chapter(seeds[1]).unwrap().unwrap().chapter_content,
        "没保存的一段"
    );
    workspace.draft = "一二三四五".to_owned();
    assert!(workspace.save_chapter(&main_fixture));
    assert_eq!(
        (
            workspace.work.word_count,
            workspace.current.as_ref().unwrap().word_count
        ),
        (11, 5)
    );
    assert!(!workspace.save_chapter(&main_fixture));
    assert_eq!(workspace.db.revisions(seeds[2]).unwrap().len(), 0);
    workspace.draft = "一二三四五六".to_owned();
    assert!(workspace.save_chapter(&main_fixture));
    assert_eq!(workspace.db.revisions(seeds[2]).unwrap().len(), 1);

    // 发送消息：空白不发；没有模型不发；发送后存用户消息并返回任务，沿用会话。
    assert!(workspace.send("  ".to_owned()).is_none());
    assert!(workspace.send("写一段".to_owned()).is_none());
    let model_id = bind_model(&main_fixture, &mut workspace);
    let job = workspace.send("写一段".to_owned()).expect("应返回任务");
    assert!(matches!(job, Job::Chat { session, model, .. } if Some(session) == workspace.session && model == model_id));
    assert_eq!(
        (workspace.messages.len(), workspace.messages[0].message_content.as_str()),
        (1, "写一段")
    );
    let session = workspace.session.unwrap();
    workspace.on_job_result(JobResult::Delta {
        session,
        text: "你好".to_owned(),
        reasoning: "想".to_owned(),
    });
    assert_eq!(
        (workspace.streaming.as_str(), workspace.reasoning.as_str()),
        ("你好", "想")
    );
    workspace.on_job_result(JobResult::ToolStep {
        session,
        tool: "chapter_list".to_owned(),
        summary: "列出章节树".to_owned(),
        ok: None,
    });
    workspace.on_job_result(JobResult::ToolStep {
        session,
        tool: "chapter_list".to_owned(),
        summary: String::new(),
        ok: Some(true),
    });
    assert_eq!(
        workspace.steps,
        [("chapter_list".to_owned(), "列出章节树".to_owned(), Some(true))]
    );
    workspace.on_job_result(JobResult::Chat {
        session,
        messages: vec![
            ChatMessage::assistant("写好了。"),
            ChatMessage::tool("c1", "chapter_list", "章节列表"),
        ],
        reply: "写好了。".to_owned(),
        usage: wink_core::chat::Usage {
            input_tokens: 1,
            output_tokens: 2,
            ..Default::default()
        },
        tools: vec!["chapter_list".to_owned()],
    });
    assert!(workspace.streaming.is_empty() && workspace.steps.is_empty());
    let last_two = &workspace.messages[workspace.messages.len() - 2..];
    assert_eq!(last_two[0].message_content, "写好了。");
    assert_eq!(last_two[1].message_kind, MessageKind::ToolResult);
    workspace.streaming = "半句".to_owned();
    workspace.steps.push(("t".to_owned(), String::new(), None));
    workspace.on_job_failed(JobTag::Session(session), "网络错误");
    assert!(workspace.streaming.is_empty() && workspace.steps.is_empty());

    // 快捷动作：无模型不发起；有模型返回任务，结果暂存到界面。
    let action_fixture = fixture();
    let (mut workspace, seeds) = open_workspace(&action_fixture, false);
    workspace.draft = "他走了。".to_owned();
    assert!(workspace.act(ActionKind::Polish, None).is_none());
    bind_model(&action_fixture, &mut workspace);
    let job = workspace
        .act(ActionKind::Humanize, Some("他走了。".to_owned()))
        .unwrap();
    assert!(matches!(job, Job::Action { chapter, kind: ActionKind::Humanize, .. } if chapter == seeds[0]));
    workspace.on_job_result(JobResult::Action {
        chapter: seeds[0],
        kind: ActionKind::Humanize,
        original: "他走了。".to_owned(),
        text: "他走了，头也不回。".to_owned(),
        traces: Some((2, 0)),
    });
    let action = workspace.action_result.clone().unwrap();
    assert_eq!(
        (action.action_kind, action.result_text.as_str(), action.trace_counts),
        (ActionKind::Humanize, "他走了，头也不回。", Some((2, 0)))
    );

    // 工作流：默认节点、重排、运行任务、进度/完成/失败结果落地。
    let workflow_fixture = fixture();
    let (mut workspace, _) = open_workspace(&workflow_fixture, false);
    let workflow_id = workspace.create_workflow("整本书流水线").expect("应建好工作流");
    assert_eq!(
        (
            workspace.workflow,
            workspace.workflow_nodes.len(),
            workspace.workflows.len()
        ),
        (Some(workflow_id), 5, 1)
    );
    let last = workspace.workflow_nodes.last().unwrap().id;
    workspace.move_workflow_node(last, -1);
    assert_eq!(workspace.workflow_nodes[3].id, last);
    assert!(workspace.run_workflow(workflow_id).is_none());
    let model_id = bind_model(&workflow_fixture, &mut workspace);
    let job = workspace.run_workflow(workflow_id).expect("有模型时应返回任务");
    assert!(matches!(job, Job::Workflow { workflow, model, .. } if workflow == workflow_id && model == model_id));
    workspace.on_job_result(JobResult::WorkflowProgress {
        workflow: workflow_id,
        done: 2,
        total: 5,
        step_text: "已写出第 1 章".to_owned(),
    });
    assert_eq!(workspace.workflow_progress, Some((2, 5, "已写出第 1 章".to_owned())));
    workspace.on_job_result(JobResult::WorkflowDone {
        workflow: workflow_id,
        run_status: WorkflowRunStatus::Completed,
        run_summary: "完成".to_owned(),
        chapters_written: 2,
    });
    assert!(workspace.workflow_progress.is_none());
    let (note, error) = workspace.workflow_note.clone().unwrap();
    assert!(note.contains("写出 2 章") && !error);
    workspace.workflow_progress = Some((1, 5, "写作中".to_owned()));
    workspace.on_job_failed(JobTag::Workflow(workflow_id), "模型调用失败");
    assert!(workspace.workflow_progress.is_none());
}
