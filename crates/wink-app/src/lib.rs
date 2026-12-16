//! wink 桌面程序。界面用 [CPUI](https://cpui.io)（即时模式、CPU 渲染）绘制，每一帧都由 `Wink::ui` 声明一遍。
//! 分工：书架、工作区、设置、后台任务、带五态的按钮、文字排版。

mod button;
mod library;
mod onboarding;
mod runner;
mod settings;
mod shots;
mod text;
mod theme;
mod ui_kit;
mod workspace;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use cpui::{App, AppControl, Appearance, Options, Theme, Ui, Window};

use wink_agent::ApprovalRequest;
use wink_core::model::Work;
use wink_store::{Paths, Store};

use button::{ButtonLook, ButtonSize, ButtonSpec, button};
use library::Library;
use runner::{Job, JobResult};
use settings::{PRESETS, Settings};
use workspace::Workspace;

/// 界面语言：简体中文优先。
pub const LANGUAGE: &str = "zh-CN";

/// 书架里的一个作品及其状态。
#[derive(Clone)]
pub struct WorkEntry {
    /// 作品。
    pub work: Work,
    /// 它所属的集合。
    pub collections: Vec<wink_core::Id>,
}

/// 打开作品失败。
#[derive(Debug)]
pub enum OpenError {
    /// 存储层错误。
    Store(wink_store::Error),
    /// 智能体层的错误（内置内容安装失败）。
    Agent(wink_agent::Error),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Store(error) => write!(f, "{error}"),
            OpenError::Agent(error) => write!(f, "{error}"),
        }
    }
}

impl From<wink_store::Error> for OpenError {
    fn from(error: wink_store::Error) -> OpenError {
        OpenError::Store(error)
    }
}

impl From<wink_agent::Error> for OpenError {
    fn from(error: wink_agent::Error) -> OpenError {
        OpenError::Agent(error)
    }
}

/// 应用的顶层状态。
pub struct Wink {
    /// 存储目录。
    pub paths: Paths,
    /// 全局库。
    pub store: Store,
    /// 书架。
    pub library: Library,
    /// 当前打开的作品工作区。
    pub workspace: Option<Workspace>,
    /// 设置。
    pub settings: Settings,
    /// 后台任务的接收端。
    pub jobs: Receiver<JobResult>,
    /// 后台任务的结果里带回的唤醒器，由 `update` 使用。
    pub waker: Option<cpui::Waker>,
    /// 最近一条提示消息：状态里留着，同时用来弹一次 toast。
    pub notice: Option<Notice>,
    /// 这条提示还没弹过 toast。
    pub notice_unread: bool,
    /// 正在显示的审批卡片：请求与应答通道。
    pub approval: Option<(ApprovalRequest, std::sync::mpsc::Sender<wink_agent::ApprovalDecision>)>,
    /// 是否显示设置。
    pub show_settings: bool,
    /// 界面外观。
    pub appearance: Appearance,
    /// 启动时无法初始化的原因。
    pub fatal: Option<String>,
    /// 引导走到第几步。
    pub onboarding_step: onboarding::Step,
    /// 引导里选的供应商预设。
    pub onboarding_preset: usize,
    /// 引导里填的服务商名字。
    pub onboarding_provider_name: String,
    /// 引导里选的协议。
    pub onboarding_protocol: wink_core::ai::Protocol,
    /// 引导里填的接口地址。
    pub onboarding_url: String,
    /// 引导里填的密钥。
    pub onboarding_key: String,
    /// 引导里选的主对话模型。
    pub onboarding_model: wink_core::Id,
    /// 引导对话框是否打开。
    pub onboarding_open: bool,
    /// 等用户确认的删除：说清楚删什么、删了会怎样。
    pub confirm_delete: Option<DeleteRequest>,
    /// 正在后台导入 TXT：导入按钮转圈。
    pub importing: bool,
}

/// 一次待确认的删除。
#[derive(Debug, Clone)]
pub struct DeleteRequest {
    /// 对话框标题，如「删除作品《剑与回响》？」。
    pub confirm_title: String,
    /// 说明删了会怎样。
    pub confirm_description: String,
    /// 确认后执行的动作。
    pub confirm_action: DeleteAction,
}

/// 确认之后要删的东西。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteAction {
    /// 删除作品。
    Work(wink_core::Id),
    /// 删除章节。
    Chapter(wink_core::Id),
    /// 删除人物。
    Character(wink_core::Id),
    /// 删除设定实体。
    Entity(wink_core::Id),
    /// 删除文档。
    Document(wink_core::Id),
    /// 删除待办。
    Task(wink_core::Id),
    /// 删除伏笔。
    Foreshadowing(wink_core::Id),
    /// 删除集合。
    Collection(wink_core::Id),
    /// 删除时间线节拍。
    Beat(wink_core::Id),
    /// 删除自动化工作流。
    Workflow(wink_core::Id),
}

impl DeleteAction {
    /// 这个东西叫什么：用在确认框的标题里。
    fn noun(self) -> &'static str {
        match self {
            DeleteAction::Work(_) => "作品",
            DeleteAction::Chapter(_) => "章节",
            DeleteAction::Character(_) => "人物",
            DeleteAction::Entity(_) => "设定",
            DeleteAction::Document(_) => "文档",
            DeleteAction::Task(_) => "待办",
            DeleteAction::Foreshadowing(_) => "伏笔",
            DeleteAction::Collection(_) => "集合",
            DeleteAction::Beat(_) => "节拍",
            DeleteAction::Workflow(_) => "工作流",
        }
    }
}

impl DeleteRequest {
    /// 按删除对象生成一个确认请求。`extra_note` 是补充说明，如「这一卷里还有 3 章」。
    pub fn for_action(action: DeleteAction, extra_note: Option<String>) -> DeleteRequest {
        let noun = action.noun();
        let mut confirm_description = match action {
            DeleteAction::Work(_) => "作品库文件会一起删掉，正文、人物、设定与历史版本都找不回来。".to_owned(),
            DeleteAction::Collection(_) => "集合只删除分组，里面的作品不会受影响。".to_owned(),
            _ => format!("删掉的{noun}不会再出现在列表里。"),
        };
        if let Some(note) = extra_note {
            confirm_description.push('\n');
            confirm_description.push_str(&note);
        }
        DeleteRequest {
            confirm_title: format!("删除这个{noun}？"),
            confirm_description,
            confirm_action: action,
        }
    }
}

/// 顶栏上的一条提示。
#[derive(Debug, Clone)]
pub struct Notice {
    /// 提示文字。
    pub notice_text: String,
    /// 是否是错误。
    pub notice_error: bool,
}

impl Wink {
    /// 在 `root` 打开（或创建）全部存储，返回应用状态。
    /// # Errors
    /// 存储目录或数据库无法创建。
    pub fn open(root: PathBuf) -> Result<Wink, OpenError> {
        let paths = Paths::new(root);
        runner::set_root(paths.root().to_path_buf());
        let store = Store::open(paths.clone())?;
        wink_agent::builtin::install_agents(&store)?;
        let library = Library::load(&store)?;
        let settings = Settings::load(&store)?;
        let (sender, jobs) = std::sync::mpsc::channel();
        runner::set_sender(sender);
        Ok(Wink {
            paths,
            store,
            library,
            workspace: None,
            settings,
            jobs,
            waker: None,
            notice: None,
            notice_unread: false,
            approval: None,
            show_settings: false,
            appearance: Appearance::System,
            fatal: None,
            onboarding_step: onboarding::Step::Provider,
            onboarding_preset: 0,
            onboarding_provider_name: PRESETS.first().map_or("", |(name, _, _)| *name).to_owned(),
            onboarding_protocol: PRESETS
                .first()
                .map_or(wink_core::ai::Protocol::OpenAi, |(_, protocol, _)| *protocol),
            onboarding_url: PRESETS.first().map_or("", |(_, _, url)| *url).to_owned(),
            onboarding_key: String::new(),
            onboarding_model: 0,
            onboarding_open: false,
            confirm_delete: None,
            importing: false,
        })
    }

    /// 打开一个临时目录里的应用（测试与截图用）。
    /// # Errors
    /// 见 [`Wink::open`]。
    pub fn open_temporary() -> Result<Wink, OpenError> {
        let root = std::env::temp_dir().join(format!("wink-app-{}", wink_core::now_ms()));
        Wink::open(root)
    }

    /// 打开作品 `work_id` 的工作区。
    /// # Errors
    /// 作品库无法打开。
    pub fn open_work(&mut self, work_id: wink_core::Id) -> Result<(), OpenError> {
        let db = self.store.open_work(work_id)?;
        wink_agent::builtin::install_skills(&db)?;
        let work = self
            .store
            .work(work_id)?
            .ok_or_else(|| wink_store::Error::Data(format!("作品 {work_id} 不存在")))?;
        self.workspace = Some(Workspace::new(work, db, &self.store)?);
        self.show_settings = false;
        let _ = self.store.set_state("last_work", &work_id.to_string());
        Ok(())
    }

    /// 回到书架。
    pub fn close_work(&mut self) {
        if let Some(mut workspace) = self.workspace.take() {
            workspace.save_chapter(&self.store);
        }
        let _ = self.store.set_state("last_work", "");
        self.library.reload(&self.store);
    }

    /// 显示一条提示：状态里留着，下一帧弹成 toast。
    pub fn notify(&mut self, text: impl Into<String>, error: bool) {
        self.notice = Some(Notice {
            notice_text: text.into(),
            notice_error: error,
        });
        self.notice_unread = true;
    }

    /// 取出后台任务的结果并应用；返回是否有新结果。
    pub fn drain_jobs(&mut self) -> bool {
        let mut any = false;
        while let Ok(result) = self.jobs.try_recv() {
            any = true;
            self.apply(result);
        }
        any
    }

    fn apply(&mut self, result: JobResult) {
        match result {
            JobResult::Failed { job, error } => {
                if job == crate::runner::JobTag::Files {
                    self.importing = false;
                }
                if let Some(workspace) = &mut self.workspace {
                    workspace.on_job_failed(job, &error);
                }
                self.notify(error, true);
            }
            JobResult::Approval { request, answer } => {
                self.approval = Some((request, answer));
            }
            JobResult::Models { provider, names, error } => {
                settings::on_models(self, provider, names, error);
            }
            JobResult::Imported { summary } => {
                self.importing = false;
                let message = format!(
                    "已导入《{}》：{} 卷 {} 章，{} 字",
                    summary.work_title, summary.volumes, summary.chapters, summary.words
                );
                match self.open_work(summary.work) {
                    Ok(()) => {
                        self.library.reload(&self.store);
                        self.notify(message, false);
                    }
                    Err(error) => self.notify(format!("导入成功但打不开：{error}"), true),
                }
            }
            JobResult::SkillImported {
                skill_name,
                call_name,
                replaced,
            } => {
                let verb = if replaced { "已覆盖安装" } else { "已安装" };
                self.notify(format!("技能「{skill_name}」{verb}，调用名 {call_name}"), false);
                if let Some(workspace) = &mut self.workspace {
                    workspace.reload();
                }
            }
            JobResult::Exported { note, error } => {
                if let Some(workspace) = &mut self.workspace {
                    workspace.export_note = Some((note, error));
                }
            }
            JobResult::WorkflowDone { .. } => {
                if let Some(workspace) = &mut self.workspace {
                    let _ = self.store.refresh_word_count(workspace.work.id);
                }
                if let Some(workspace) = &mut self.workspace {
                    workspace.on_job_result(result);
                }
            }
            other => {
                if let Some(workspace) = &mut self.workspace {
                    workspace.on_job_result(other);
                }
            }
        }
    }

    /// 发起一个后台任务。
    pub fn start(&mut self, job: Job) {
        runner::start(job);
    }

    /// 画出顶栏与主体。
    fn page(&mut self, ui: &mut Ui<'_>) {
        self.drain_jobs();
        // 第一次打开且引导尚未完成：先进入全屏引导，再画主界面。
        if !self.onboarding_open && self.workspace.is_none() && onboarding::pending(&self.store) {
            self.onboarding_open = true;
        }
        let theme = ui.theme();
        ui.column().fill().bg(theme.background).children(|ui| {
            ui.container(
                cpui::Style::row()
                    .w_fill()
                    .px(16)
                    .py(10)
                    .gap(10)
                    .items_center()
                    .bg(theme.surface)
                    .border(1, theme.border),
            )
            .children(|ui| {
                ui_kit::logo(ui, 26.0);
                ui.text("wink").font_bold().text_size(16);
                ui.badge("AI 小说工作台").tone(cpui::Tone::Accent);
                if let Some(workspace) = &self.workspace {
                    ui.vertical_separator();
                    ui.text(&workspace.work.work_title).muted().text_sm().truncate();
                }
                ui.spacer();
                if self.workspace.is_some()
                    && button(
                        ui,
                        "back-to-library",
                        ButtonSpec::new("书架")
                            .icon(cpui::IconName::Bookmark)
                            .look(ButtonLook::Ghost),
                    )
                {
                    self.close_work();
                }
                let label = if self.show_settings { "返回" } else { "设置" };
                let icon = if self.show_settings {
                    cpui::IconName::ArrowLeft
                } else {
                    cpui::IconName::Settings
                };
                if button(
                    ui,
                    "toggle-settings",
                    ButtonSpec::new(label).icon(icon).look(ButtonLook::Ghost),
                ) {
                    self.show_settings = !self.show_settings;
                }
            });
            // 提示不再占顶栏：新的一条弹成 toast，几秒后自己消失。
            if let Some(notice) = self.notice.clone().filter(|_| std::mem::take(&mut self.notice_unread)) {
                let toast = ui.toast(notice.notice_text);
                if notice.notice_error {
                    toast.danger();
                } else {
                    toast.success();
                }
            }
            if self.onboarding_open {
                onboarding::show(self, ui);
            } else if self.show_settings {
                Settings::show(self, ui);
            } else if self.workspace.is_some() {
                workspace::show(self, ui);
            } else {
                Library::show(self, ui);
            }
        });
        Self::approval_card(self, ui);
        Self::delete_confirm(self, ui);
        if let Some(fatal) = self.fatal.clone() {
            if !ui.is_dialog_open("fatal") {
                ui.open_dialog("fatal");
            }
            ui.dialog("fatal").title("无法启动").children(|ui| {
                ui.text(fatal);
                if button(ui, "fatal-quit", ButtonSpec::new("退出").size(ButtonSize::Medium)) {
                    ui.quit();
                }
            });
        }
    }

    /// 删除前的二次确认：说清楚删的是什么、能不能找回。数据层是软删除，删错了还能在库里
    /// 捞回来，但界面上不提供撤销，所以把话说在前面，别让人一键把整本书点没了。
    fn delete_confirm(app: &mut Wink, ui: &mut Ui<'_>) {
        let Some(request) = app.confirm_delete.clone() else {
            return;
        };
        if !ui.is_dialog_open("confirm-delete") {
            ui.open_dialog("confirm-delete");
        }
        let mut confirmed = false;
        ui.dialog("confirm-delete")
            .title(&request.confirm_title)
            .children(|ui| {
                ui.text(&request.confirm_description);
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if button(
                        ui,
                        "confirm-delete-cancel",
                        ButtonSpec::new("取消")
                            .look(ButtonLook::Outline)
                            .size(ButtonSize::Medium),
                    ) {
                        ui.close_dialog("confirm-delete");
                    }
                    if button(
                        ui,
                        "confirm-delete-ok",
                        ButtonSpec::new("删除")
                            .look(ButtonLook::Danger)
                            .size(ButtonSize::Medium),
                    ) {
                        confirmed = true;
                        ui.close_dialog("confirm-delete");
                    }
                });
            });
        if !confirmed {
            // 取消、Esc、点外面都走这里：什么都不做。
            if !ui.is_dialog_open("confirm-delete") || ui.dialog_dismissed("confirm-delete") {
                app.confirm_delete = None;
            }
            return;
        }
        app.confirm_delete = None;
        app.run_delete(request.confirm_action);
    }

    /// 执行一次已经确认过的删除。
    fn run_delete(&mut self, action: DeleteAction) {
        match action {
            DeleteAction::Work(id) => match self.store.delete_work(id) {
                Ok(()) => {
                    self.library.reload(&self.store);
                    self.notify("作品已删除", false);
                }
                Err(error) => self.notify(format!("删除失败：{error}"), true),
            },
            DeleteAction::Chapter(id) => {
                let Some(workspace) = &mut self.workspace else { return };
                match workspace.db.delete_chapter(id) {
                    Ok(()) => {
                        if workspace.current.as_ref().is_some_and(|c| c.id == id) {
                            workspace.current = None;
                            workspace.draft.clear();
                        }
                        workspace.reload();
                        self.notify("章节已删除", false);
                    }
                    Err(error) => self.notify(format!("删除失败：{error}"), true),
                }
            }
            DeleteAction::Character(id) => {
                let Some(workspace) = &mut self.workspace else { return };
                match workspace.db.delete_character(id) {
                    Ok(()) => {
                        if workspace.character == Some(id) {
                            workspace.character = None;
                        }
                        workspace.reload();
                        self.notify("人物已删除", false);
                    }
                    Err(error) => self.notify(format!("删除失败：{error}"), true),
                }
            }
            DeleteAction::Entity(id) => {
                let Some(workspace) = &mut self.workspace else { return };
                match workspace.db.delete_entity(id) {
                    Ok(()) => {
                        if workspace.entity == Some(id) {
                            workspace.entity = None;
                        }
                        workspace.reload();
                        self.notify("设定已删除", false);
                    }
                    Err(error) => self.notify(format!("删除失败：{error}"), true),
                }
            }
            DeleteAction::Document(id) => {
                let Some(workspace) = &mut self.workspace else { return };
                match workspace.db.delete_document(id) {
                    Ok(()) => {
                        if workspace.document == Some(id) {
                            workspace.document = None;
                        }
                        workspace.reload();
                        self.notify("文档已删除", false);
                    }
                    Err(error) => self.notify(format!("删除失败：{error}"), true),
                }
            }
            DeleteAction::Task(id) => {
                let Some(workspace) = &mut self.workspace else { return };
                match workspace.db.delete_task(id) {
                    Ok(()) => {
                        workspace.reload();
                        self.notify("待办已删除", false);
                    }
                    Err(error) => self.notify(format!("删除失败：{error}"), true),
                }
            }
            DeleteAction::Foreshadowing(id) => {
                let Some(workspace) = &mut self.workspace else { return };
                match workspace.db.delete_foreshadowing(id) {
                    Ok(()) => {
                        if workspace.foreshadowing == Some(id) {
                            workspace.foreshadowing = None;
                        }
                        workspace.reload();
                        self.notify("伏笔已删除", false);
                    }
                    Err(error) => self.notify(format!("删除失败：{error}"), true),
                }
            }
            DeleteAction::Collection(id) => match self.store.delete_collection(id) {
                Ok(()) => {
                    if self.library.filter_collection == Some(id) {
                        self.library.filter_collection = None;
                    }
                    self.library.reload(&self.store);
                    self.notify("集合已删除", false);
                }
                Err(error) => self.notify(format!("删除失败：{error}"), true),
            },
            DeleteAction::Beat(id) => {
                let Some(workspace) = &mut self.workspace else { return };
                match workspace.db.delete_beat(id) {
                    Ok(()) => {
                        workspace.reload();
                        self.notify("节拍已删除", false);
                    }
                    Err(error) => self.notify(format!("删除失败：{error}"), true),
                }
            }
            DeleteAction::Workflow(id) => {
                let Some(workspace) = &mut self.workspace else { return };
                match workspace.db.delete_workflow(id) {
                    Ok(()) => {
                        if workspace.workflow == Some(id) {
                            workspace.open_workflow(None);
                        }
                        workspace.reload();
                        self.notify("工作流已删除", false);
                    }
                    Err(error) => self.notify(format!("删除失败：{error}"), true),
                }
            }
        }
    }

    /// 待审批的工具调用。
    fn approval_card(app: &mut Wink, ui: &mut Ui<'_>) {
        let Some((request, _)) = app.approval.clone() else {
            return;
        };
        if !ui.is_dialog_open("approval") {
            ui.open_dialog("approval");
        }
        ui.dialog("approval").title("AI 请求执行操作").children(|ui| {
            ui.text(format!("{}：{}", request.tool_effect.label(), request.approval_summary));
            ui.text(format!("工具 {}", request.tool_name)).muted().text_sm();
            let arguments = serde_json::to_string_pretty(&request.tool_arguments).unwrap_or_default();
            ui.scroll()
                .w_fill()
                .max_h(220)
                .bg_muted()
                .rounded_md()
                .p(8)
                .children(|ui| {
                    ui.text(arguments).mono().text_sm().selectable();
                });
            ui.row().w_fill().gap(8).justify_end().flex_wrap().children(|ui| {
                let decisions = [
                    ("拒绝", wink_agent::ApprovalDecision::Deny),
                    ("仅这一次", wink_agent::ApprovalDecision::AllowOnce),
                    ("本会话都允许", wink_agent::ApprovalDecision::AllowSession),
                    ("本部作品都允许", wink_agent::ApprovalDecision::AllowWork),
                    ("始终允许", wink_agent::ApprovalDecision::AllowAlways),
                ];
                for (label, decision) in decisions {
                    let look = match decision {
                        wink_agent::ApprovalDecision::Deny => ButtonLook::Danger,
                        wink_agent::ApprovalDecision::AllowAlways => ButtonLook::Primary,
                        _ => ButtonLook::Outline,
                    };
                    if button(
                        ui,
                        ("approval", label),
                        ButtonSpec::new(label).look(look).size(ButtonSize::Medium),
                    ) && let Some((_, answer)) = app.approval.take()
                    {
                        let _ = answer.send(decision);
                        ui.close_dialog("approval");
                    }
                }
            });
        });
        // Esc 或点遮罩关掉对话框：按拒绝处理，别让后台线程一直等着。
        if ui.dialog_dismissed("approval")
            && let Some((_, answer)) = app.approval.take()
        {
            let _ = answer.send(wink_agent::ApprovalDecision::Deny);
        }
    }

    /// 界面主题：靛蓝主色的浅色与深色。
    pub fn themes() -> (Theme, Theme) {
        (theme::light_theme(), theme::dark_theme())
    }
}

impl App for Wink {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.page(ui);
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if self.waker.is_none() {
            self.waker = Some(app.waker());
            runner::set_waker(app.waker());
        }
        if self.drain_jobs() {
            app.waker().wake();
        }
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        if let Some(workspace) = &mut self.workspace {
            workspace.save_chapter(&self.store);
        }
        true
    }
}

/// 入口：带参数时执行对应的子命令，否则启动图形界面。
/// # Panics
/// 窗口无法创建时终止进程。
pub fn run() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--shot") => return shots::run(&args[1..]),
        Some("--version" | "-V") => {
            println!("wink {}", env!("CARGO_PKG_VERSION"));
            return std::process::ExitCode::SUCCESS;
        }
        Some("--help" | "-h") => {
            println!(
                "wink — AI 小说工作台\n\n用法：\n  wink                 启动图形界面\n  wink --shot <目录>    把各界面渲染成 PNG（不打开窗口）\n  wink --version       显示版本"
            );
            return std::process::ExitCode::SUCCESS;
        }
        Some("--wink") | None => {}
        Some(other) => {
            eprintln!("wink: 未知参数 {other}（用 --help 查看用法）");
            return std::process::ExitCode::from(2);
        }
    }
    let root = Paths::default_root();
    let (app, fatal) = match Wink::open(root) {
        Ok(mut app) => {
            if let Some(last) = app.store.state("last_work").ok().flatten()
                && let Ok(id) = last.parse::<wink_core::Id>()
            {
                let _ = app.open_work(id);
            }
            (app, None)
        }
        Err(error) => {
            let paths = Paths::new(Paths::default_root());
            let store = Store::in_memory(paths.clone()).unwrap_or_else(|_| unreachable!());
            let (sender, jobs) = std::sync::mpsc::channel();
            runner::set_sender(sender);
            let message = format!("无法打开存储目录 {}：{error}", paths.root().display());
            let app = Wink {
                paths,
                store,
                library: Library::empty(),
                workspace: None,
                settings: Settings::empty(),
                jobs,
                waker: None,
                notice: None,
                notice_unread: false,
                approval: None,
                show_settings: false,
                appearance: Appearance::System,
                fatal: Some(message),
                onboarding_step: onboarding::Step::Provider,
                onboarding_preset: 0,
                onboarding_provider_name: String::new(),
                onboarding_protocol: wink_core::ai::Protocol::OpenAi,
                onboarding_url: String::new(),
                onboarding_key: String::new(),
                onboarding_model: 0,
                onboarding_open: false,
                confirm_delete: None,
                importing: false,
            };
            (app, Some(()))
        }
    };
    let _ = fatal;
    let (light, dark) = Wink::themes();
    let options = Options::new("wink")
        .size(1280.0, 800.0)
        .min_size(900.0, 560.0)
        .centered()
        .appearance(app.appearance)
        .themes(light, dark)
        .locale(cpui::Locale::zh_cn())
        .app_id("dev.wink.app");
    match cpui::run(options, app) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("wink: 无法启动：{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
