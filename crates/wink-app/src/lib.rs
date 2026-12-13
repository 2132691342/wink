//! wink 桌面程序。界面用 [CPUI](https://cpui.io)（即时模式、CPU 渲染）绘制，每一帧都由 `Wink::ui` 声明一遍。
//! 分工：书架、工作区、设置、后台任务、带五态的按钮、文字排版。

mod button;
mod library;
mod onboarding;
mod runner;
mod settings;
mod shots;
mod text;
mod workspace;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use cpui::{App, AppControl, Appearance, Color, Options, Theme, Ui, Window};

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
}

/// 顶栏上的一条提示。
#[derive(Debug, Clone)]
pub struct Notice {
    /// 文字。
    pub text: String,
    /// 是否是错误。
    pub error: bool,
}

impl Wink {
    /// 在 `root` 打开（或创建）全部存储，返回应用状态。
    ///
    /// # Errors
    ///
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
        })
    }

    /// 打开一个临时目录里的应用（测试与截图用）。
    ///
    /// # Errors
    ///
    /// 见 [`Wink::open`]。
    pub fn open_temporary() -> Result<Wink, OpenError> {
        let root = std::env::temp_dir().join(format!("wink-app-{}", wink_core::now_ms()));
        Wink::open(root)
    }

    /// 打开作品 `work_id` 的工作区。
    ///
    /// # Errors
    ///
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
            text: text.into(),
            error,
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
        let theme = ui.theme();
        ui.column().fill().children(|ui| {
            ui.row()
                .w_fill()
                .px(12)
                .py(6)
                .gap(8)
                .items_center()
                .bg(theme.muted)
                .children(|ui| {
                    ui.icon(cpui::IconName::PenTool);
                    ui.text("wink").font_bold();
                    ui.text("AI 小说工作台").muted().text_sm();
                    ui.spacer();
                    if self.workspace.is_some()
                        && button(ui, "back-to-library", ButtonSpec::new("书架").look(ButtonLook::Ghost))
                    {
                        self.close_work();
                    }
                    let label = if self.show_settings { "返回" } else { "设置" };
                    if button(ui, "toggle-settings", ButtonSpec::new(label).look(ButtonLook::Ghost)) {
                        self.show_settings = !self.show_settings;
                    }
                });
            // 提示不再占顶栏：新的一条弹成 toast，几秒后自己消失。
            if let Some(notice) = self.notice.clone().filter(|_| std::mem::take(&mut self.notice_unread)) {
                let toast = ui.toast(notice.text);
                if notice.error {
                    toast.danger();
                } else {
                    toast.success();
                }
            }
            if self.show_settings {
                Settings::show(self, ui);
            } else if self.workspace.is_some() {
                workspace::show(self, ui);
            } else {
                Library::show(self, ui);
            }
        });
        // 第一次打开：弹一次引导；用户跳过或完成后就不再打扰。
        if self.onboarding_open {
            onboarding::show(self, ui);
        } else if self.workspace.is_none() && onboarding::pending(&self.store) {
            self.onboarding_open = true;
            ui.open_dialog("onboarding");
        }
        Self::approval_card(self, ui);
        if let Some(fatal) = self.fatal.clone() {
            ui.dialog("fatal").title("无法启动").children(|ui| {
                ui.text(fatal);
                if button(ui, "fatal-quit", ButtonSpec::new("退出").size(ButtonSize::Medium)) {
                    ui.quit();
                }
            });
        }
    }

    /// 待审批的工具调用。
    fn approval_card(app: &mut Wink, ui: &mut Ui<'_>) {
        let Some((request, _)) = app.approval.clone() else {
            return;
        };
        ui.dialog("approval").title("AI 请求执行操作").children(|ui| {
            ui.text(format!("{}：{}", request.effect.label(), request.summary));
            ui.text(format!("工具 {}", request.tool_name)).muted().text_sm();
            let arguments = serde_json::to_string_pretty(&request.arguments).unwrap_or_default();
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
                    }
                }
            });
        });
    }

    /// 界面主题：靛蓝主色的浅色与深色。
    pub fn themes() -> (Theme, Theme) {
        let accent = Color::hex(0x6366f1);
        let hover = Color::hex(0x818cf8);
        let light = Theme {
            accent,
            accent_hover: hover,
            accent_active: Color::hex(0x4f46e5),
            accent_foreground: Color::hex(0xffffff),
            ring: accent.alpha(0.30),
            selection: accent.alpha(0.20),
            background: Color::hex(0xf8fafc),
            foreground: Color::hex(0x1e293b),
            surface: Color::hex(0xffffff),
            muted: Color::hex(0xe0e7ff).mix(Color::hex(0xf8fafc), 0.45),
            muted_foreground: Color::hex(0x64748b),
            border: Color::hex(0xe2e8f0),
            border_strong: Color::hex(0xcbd5e1),
            tooltip: Color::hex(0x1e293b),
            tooltip_foreground: Color::hex(0xf8fafc),
            radius: 8.0,
            radius_lg: 12.0,
            motion: 0.16,
            ..Theme::light()
        };
        let dark = Theme {
            background: Color::hex(0x0f172a),
            foreground: Color::hex(0xf1f5f9),
            surface: Color::hex(0x1e293b),
            muted: Color::hex(0x334155),
            muted_foreground: Color::hex(0x94a3b8),
            border: Color::hex(0x334155),
            border_strong: Color::hex(0x475569),
            accent: hover,
            accent_hover: Color::hex(0xa5b4fc),
            accent_active: accent,
            accent_foreground: Color::hex(0x0f172a),
            ring: hover.alpha(0.40),
            selection: hover.alpha(0.30),
            tooltip: Color::hex(0xf1f5f9),
            tooltip_foreground: Color::hex(0x0f172a),
            ..Theme::dark()
        };
        (light, dark)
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
        if let Some(workspace) = &mut self.workspace {
            workspace.poll(&app.waker());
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
///
/// # Panics
///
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_use_the_indigo_palette() {
        let (light, dark) = Wink::themes();
        assert_eq!(light.accent, Color::hex(0x6366f1));
        assert_eq!(light.accent_hover, Color::hex(0x818cf8));
        assert_eq!(light.background, Color::hex(0xf8fafc));
        assert_eq!(light.foreground, Color::hex(0x1e293b));
        assert_eq!(dark.accent, Color::hex(0x818cf8));
        assert_eq!(dark.background, Color::hex(0x0f172a));
        assert_eq!(dark.foreground, Color::hex(0xf1f5f9));
        assert!(light.muted != dark.muted, "两种主题的次要底色不同");
    }
}
