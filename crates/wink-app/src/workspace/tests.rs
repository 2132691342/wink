//! 工作区状态测试：打开、自动保存、切章保存、会话结果与快捷动作。

use crate::runner::{Job, JobResult, JobTag};
use crate::workspace::history;
use crate::workspace::state::AUTOSAVE_IDLE_MS;
use crate::workspace::{Nav, Workspace};
use wink_agent::actions::ActionKind;
use wink_core::ai::{MessageKind, SessionMode};
use wink_core::chat::ChatMessage;
use wink_core::model::ChapterKind;
use wink_store::{Paths, Store};

struct Fixture {
    store: Store,
    root: std::path::PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn fixture() -> Fixture {
    // 每个测试一个自己的目录：同一进程里的测试并行跑，共用目录会互相抢库。
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("wink-workspace-test-{}-{serial}", std::process::id()));
    let store = Store::open(Paths::new(&root)).unwrap();
    Fixture { store, root }
}

fn step_a_new_workspace_opens_the_first_chapter() {
    let fixture = fixture();
    let work = fixture.store.create_work("测试", "").unwrap();
    let db = fixture.store.open_work(work.id).unwrap();
    let volume = db.create_chapter(None, ChapterKind::Volume, "第一卷", None).unwrap();
    let chapter = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
        .unwrap();
    let work = fixture.store.work(work.id).unwrap().unwrap();
    let workspace = Workspace::new(work, db, &fixture.store).unwrap();
    assert_eq!(workspace.current.as_ref().map(|c| c.id), Some(chapter.id));
    assert_eq!(workspace.draft, "");
    assert!(!workspace.dirty());
    assert!(workspace.expanded_volumes.contains(&volume.id));
    assert_eq!(workspace.chat_model, None);
}
fn step_autosave_waits_for_the_typing_to_settle() {
    let fixture = fixture();
    let work = fixture.store.create_work("测试", "").unwrap();
    let db = fixture.store.open_work(work.id).unwrap();
    let chapter = db.create_chapter(None, ChapterKind::Chapter, "开端", None).unwrap();
    let work = fixture.store.work(work.id).unwrap().unwrap();
    let mut workspace = Workspace::new(work, db, &fixture.store).unwrap();

    // 刚敲完：还不该写库，否则每敲一个字都要落一次盘。
    workspace.draft = "第一段".to_owned();
    workspace.note_edit();
    assert!(!workspace.poll_autosave(), "刚改完不存");
    assert_eq!(
        workspace.db.chapter(chapter.id).unwrap().unwrap().chapter_content,
        "",
        "库里还是空的"
    );

    // 把改动时间往前推，模拟停手够久。
    workspace.autosave_pending = Some(wink_core::now_ms() - AUTOSAVE_IDLE_MS - 1);
    assert!(workspace.poll_autosave(), "停手够久就存");
    assert_eq!(
        workspace.db.chapter(chapter.id).unwrap().unwrap().chapter_content,
        "第一段"
    );
    assert!(!workspace.dirty());
    assert!(workspace.autosave_pending.is_none());
    // 没有新改动时不会反复写。
    assert!(!workspace.poll_autosave());
}
fn step_switching_chapters_saves_the_draft_first() {
    let fixture = fixture();
    let work = fixture.store.create_work("测试", "").unwrap();
    let db = fixture.store.open_work(work.id).unwrap();
    let volume = db.create_chapter(None, ChapterKind::Volume, "第一卷", None).unwrap();
    let first = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
        .unwrap();
    let second = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "异变", None)
        .unwrap();
    let work = fixture.store.work(work.id).unwrap().unwrap();
    let mut workspace = Workspace::new(work, db, &fixture.store).unwrap();

    // 在第一章写点东西但不点保存，然后直接切到第二章。
    workspace.draft = "没保存的一段".to_owned();
    assert!(workspace.dirty());
    workspace.open_chapter(second.id);
    assert_eq!(workspace.draft, "", "切过去看到的是第二章自己的正文");

    // 第一章的改动必须已经落盘，否则这段稿子就凭空没了。
    let saved = workspace.db.chapter(first.id).unwrap().unwrap();
    assert_eq!(saved.chapter_content, "没保存的一段", "切章前自动保存");
    assert_eq!(workspace.db.chapter(second.id).unwrap().unwrap().chapter_content, "");
}
fn step_saving_writes_the_draft_once_and_refreshes_the_word_count() {
    let fixture = fixture();
    let work = fixture.store.create_work("测试", "").unwrap();
    let db = fixture.store.open_work(work.id).unwrap();
    let chapter = db.create_chapter(None, ChapterKind::Chapter, "开端", None).unwrap();
    let work = fixture.store.work(work.id).unwrap().unwrap();
    let mut workspace = Workspace::new(work, db, &fixture.store).unwrap();
    workspace.draft = "一二三四五".to_owned();
    assert!(workspace.dirty());
    assert!(workspace.save_chapter(&fixture.store));
    assert!(!workspace.dirty());
    assert_eq!(workspace.work.word_count, 5);
    assert_eq!(workspace.current.as_ref().unwrap().word_count, 5);
    // 内容没变时不重复写。
    assert!(!workspace.save_chapter(&fixture.store));
    assert_eq!(fixture.store.work(workspace.work.id).unwrap().unwrap().word_count, 5);
    assert_eq!(
        workspace.db.revisions(chapter.id).unwrap().len(),
        0,
        "第一次写正文不留快照"
    );
    workspace.draft = "一二三四五六".to_owned();
    assert!(workspace.save_chapter(&fixture.store));
    assert_eq!(workspace.db.revisions(chapter.id).unwrap().len(), 1);
}
fn step_sending_stores_the_user_message_and_returns_a_job() {
    let fixture = fixture();
    let work = fixture.store.create_work("测试", "").unwrap();
    let db = fixture.store.open_work(work.id).unwrap();
    let work = fixture.store.work(work.id).unwrap().unwrap();
    let mut workspace = Workspace::new(work, db, &fixture.store).unwrap();
    let provider = fixture
        .store
        .create_provider("P", wink_core::ai::Protocol::OpenAi, "https://x", "k")
        .unwrap();
    let model = fixture
        .store
        .upsert_model(provider.id, "m", "m", wink_core::ai::ModelCaps::default())
        .unwrap();
    workspace.chat_model = Some(model.id);

    assert!(workspace.send("  ".to_owned()).is_none());
    let job = workspace.send("写一段".to_owned()).expect("应返回任务");
    assert!(
        matches!(job, Job::Chat { session, model: id, .. } if session == workspace.session.unwrap() && id == model.id)
    );
    assert_eq!(workspace.messages.len(), 1);
    assert_eq!(workspace.messages[0].message_role, "user");
    assert_eq!(workspace.messages[0].message_content, "写一段");
    // 同一个会话里再发一条，沿用会话。
    let session = workspace.session;
    assert!(workspace.send("再来".to_owned()).is_some());
    assert_eq!(workspace.session, session);
    assert_eq!(workspace.messages.len(), 2);

    // 没有绑定模型时什么都不发。
    let empty = fixture.store.create_work("空", "").unwrap();
    let empty_db = fixture.store.open_work(empty.id).unwrap();
    let empty_work = fixture.store.work(empty.id).unwrap().unwrap();
    let mut fresh = Workspace::new(empty_work, empty_db, &fixture.store).unwrap();
    assert!(fresh.send("写一段".to_owned()).is_none());
    assert!(fresh.messages.is_empty());
}
fn step_job_results_are_applied_to_the_session() {
    let fixture = fixture();
    let work = fixture.store.create_work("测试", "").unwrap();
    let db = fixture.store.open_work(work.id).unwrap();
    let work = fixture.store.work(work.id).unwrap().unwrap();
    let mut workspace = Workspace::new(work, db, &fixture.store).unwrap();
    let session = workspace
        .db
        .create_session("对话", SessionMode::Chat, None, None)
        .unwrap();
    workspace.open_session(Some(session.id));

    workspace.on_job_result(JobResult::Delta {
        session: session.id,
        text: "你好".to_owned(),
        reasoning: "想".to_owned(),
    });
    assert_eq!(workspace.streaming, "你好");
    assert_eq!(workspace.reasoning, "想");
    workspace.on_job_result(JobResult::ToolStep {
        session: session.id,
        tool: "chapter_list".to_owned(),
        summary: "列出章节树".to_owned(),
        ok: None,
    });
    workspace.on_job_result(JobResult::ToolStep {
        session: session.id,
        tool: "chapter_list".to_owned(),
        summary: String::new(),
        ok: Some(true),
    });
    assert_eq!(
        workspace.steps,
        [("chapter_list".to_owned(), "列出章节树".to_owned(), Some(true))]
    );

    let reply = ChatMessage::assistant("写好了。");
    let tool = ChatMessage::tool("c1", "chapter_list", "章节列表");
    workspace.on_job_result(JobResult::Chat {
        session: session.id,
        messages: vec![reply, tool],
        reply: "写好了。".to_owned(),
        usage: wink_core::chat::Usage {
            input_tokens: 1,
            output_tokens: 2,
            ..Default::default()
        },
        tools: vec!["chapter_list".to_owned()],
    });
    assert!(workspace.streaming.is_empty());
    assert!(workspace.steps.is_empty());
    assert_eq!(workspace.messages.len(), 2);
    assert_eq!(workspace.messages[0].message_content, "写好了。");
    assert_eq!(workspace.messages[0].token_usage.unwrap().output_tokens, 2);
    assert_eq!(workspace.messages[1].message_kind, MessageKind::ToolResult);

    // 任务失败：清掉流式状态，别让半句回复留在界面上。
    workspace.streaming = "半句".to_owned();
    workspace.steps.push(("t".to_owned(), String::new(), None));
    workspace.on_job_failed(JobTag::Session(1), "网络错误");
    assert!(workspace.streaming.is_empty());
    assert!(workspace.steps.is_empty());
}
fn step_action_results_are_held_until_applied() {
    let fixture = fixture();
    let work = fixture.store.create_work("测试", "").unwrap();
    let db = fixture.store.open_work(work.id).unwrap();
    let chapter = db.create_chapter(None, ChapterKind::Chapter, "开端", None).unwrap();
    let work = fixture.store.work(work.id).unwrap().unwrap();
    let mut workspace = Workspace::new(work, db, &fixture.store).unwrap();
    workspace.draft = "他走了。".to_owned();
    assert!(workspace.act(ActionKind::Polish, None).is_none(), "没有模型时不发起");
    workspace.chat_model = Some(1);
    let job = workspace
        .act(ActionKind::Humanize, Some("他走了。".to_owned()))
        .unwrap();
    assert!(matches!(job, Job::Action { chapter: id, kind: ActionKind::Humanize, .. } if id == chapter.id));
    workspace.on_job_result(JobResult::Action {
        chapter: chapter.id,
        kind: ActionKind::Humanize,
        original: "他走了。".to_owned(),
        text: "他走了，头也不回。".to_owned(),
        traces: Some((2, 0)),
    });
    let action = workspace.action_result.clone().unwrap();
    assert_eq!(action.action_kind, ActionKind::Humanize);
    assert_eq!(action.result_text, "他走了，头也不回。");
    assert_eq!(action.trace_counts, Some((2, 0)));
}
fn step_navigation_and_time_formatting_are_defined() {
    for nav in Nav::ALL {
        assert!(!nav.label().is_empty());
        let _ = nav.icon();
    }
    assert_eq!(Nav::ALL.len(), 9);

    assert_eq!(history::format_time(0), "1970-01-01 00:00");
    // 2026-01-02 03:04（UTC）。
    assert_eq!(history::format_time(1_767_323_040_000), "2026-01-02 03:04");
    assert_eq!(history::format_time(-1000), "1969-12-31 23:59");
}
/// 工作区全链路：打开、自动保存、切章保存、快照与字数、发送消息、任务结果、快捷动作、工作流与导航。
#[test]
fn workspace_flows_cover_autosave_chat_actions_and_workflow() {
    step_a_new_workspace_opens_the_first_chapter();
    step_autosave_waits_for_the_typing_to_settle();
    step_switching_chapters_saves_the_draft_first();
    step_saving_writes_the_draft_once_and_refreshes_the_word_count();
    step_sending_stores_the_user_message_and_returns_a_job();
    step_job_results_are_applied_to_the_session();
    step_action_results_are_held_until_applied();
    step_workflow_state_flows_from_creation_to_job_result();
    step_navigation_and_time_formatting_are_defined();
}

/// 工作流：新建默认节点、重排、运行任务与进度/完成结果落地。
fn step_workflow_state_flows_from_creation_to_job_result() {
    let fixture = fixture();
    let work = fixture.store.create_work("测试", "").unwrap();
    let db = fixture.store.open_work(work.id).unwrap();
    let work = fixture.store.work(work.id).unwrap().unwrap();
    let mut workspace = Workspace::new(work, db, &fixture.store).unwrap();

    let workflow_id = workspace.create_workflow("整本书流水线").expect("应建好工作流");
    assert_eq!(workspace.workflow, Some(workflow_id));
    assert_eq!(workspace.workflow_nodes.len(), 5, "默认带人物、设定、章纲、写作、审核");
    assert_eq!(workspace.workflows.len(), 1);

    // 节点重排：把最后一个节点上移一位。
    let last = workspace.workflow_nodes.last().unwrap().id;
    workspace.move_workflow_node(last, -1);
    assert_eq!(workspace.workflow_nodes[3].id, last);

    // 没有模型时不能发起运行。
    assert!(workspace.run_workflow(workflow_id).is_none());
    let provider = fixture
        .store
        .create_provider("P", wink_core::ai::Protocol::OpenAi, "https://x", "k")
        .unwrap();
    let model = fixture
        .store
        .upsert_model(provider.id, "m", "m", wink_core::ai::ModelCaps::default())
        .unwrap();
    workspace.chat_model = Some(model.id);
    let job = workspace.run_workflow(workflow_id).expect("有模型时应返回任务");
    assert!(matches!(job, Job::Workflow { workflow, model: id, .. } if workflow == workflow_id && id == model.id));

    // 进度与完成结果落地。
    workspace.on_job_result(JobResult::WorkflowProgress {
        workflow: workflow_id,
        done: 2,
        total: 5,
        step_text: "已写出第 1 章".to_owned(),
    });
    assert_eq!(workspace.workflow_progress, Some((2, 5, "已写出第 1 章".to_owned())));
    workspace.on_job_result(JobResult::WorkflowDone {
        workflow: workflow_id,
        run_status: wink_core::workflow::WorkflowRunStatus::Completed,
        run_summary: "完成".to_owned(),
        chapters_written: 2,
    });
    assert!(workspace.workflow_progress.is_none());
    let (note, error) = workspace.workflow_note.clone().unwrap();
    assert!(note.contains("写出 2 章"), "{note}");
    assert!(!error);

    // 失败：清掉进度并给出错误提示。
    workspace.workflow_progress = Some((1, 5, "写作中".to_owned()));
    workspace.on_job_failed(JobTag::Workflow(workflow_id), "模型调用失败");
    assert!(workspace.workflow_progress.is_none());
}
