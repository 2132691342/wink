//! 设置：供应商与模型、用途槽位、智能体、技能、工具权限、用量、外观与存储。
//!
//! 全部是 BYOK：密钥只存在本机的全局库里。供应商配置好后点「拉取模型」，再把模型绑定到各个用途槽位。

mod agents;
mod appearance;
mod permissions;
mod providers;
mod skills;
mod slots;
mod usage;

use cpui::{IconName, Style, Ui};

use wink_core::ai::{Agent, Protocol, ToolPermission};
use wink_core::{Id, now_ms};

use crate::Wink;
use crate::ui_kit;

use agents::agents;
use appearance::appearance;
use permissions::permissions;
pub use providers::on_models;
use providers::providers;
use skills::skills;
use slots::slots;
use usage::usage;

/// 设置页的分区。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// 供应商与模型。
    Providers,
    /// 用途槽位。
    Slots,
    /// 智能体。
    Agents,
    /// 技能。
    Skills,
    /// 工具权限。
    Permissions,
    /// 用量。
    Usage,
    /// 外观与存储。
    Appearance,
}

impl Section {
    /// 全部分区，顺序即侧栏顺序。
    pub const ALL: [Section; 7] = [
        Section::Providers,
        Section::Slots,
        Section::Agents,
        Section::Skills,
        Section::Permissions,
        Section::Usage,
        Section::Appearance,
    ];

    /// 名称。
    pub fn label(self) -> &'static str {
        match self {
            Section::Providers => "供应商与模型",
            Section::Slots => "用途槽位",
            Section::Agents => "智能体",
            Section::Skills => "技能",
            Section::Permissions => "工具权限",
            Section::Usage => "用量",
            Section::Appearance => "外观与存储",
        }
    }

    /// 一句话说明，显示在页头下方。
    pub fn hint(self) -> &'static str {
        match self {
            Section::Providers => "填入你自己的 API Key，密钥只保存在这台电脑上。",
            Section::Slots => "保存各用途的模型绑定；当前主对话与记忆整理生效，未绑定或停用的槽位跟随主对话。",
            Section::Agents => "智能体负责与你对话并调度工具，内置的可以禁用但不能删除。",
            Section::Skills => "把写作方法沉淀成 SKILL.md 技能包，按需加载正文与附件。",
            Section::Permissions => "AI 动手之前先过这一关：只读放行，写入与删除先问你。",
            Section::Usage => "近 30 天的请求数与 token 分布。",
            Section::Appearance => "浅色、深色、跟随系统，以及数据目录与版本信息。",
        }
    }

    /// 图标。
    fn icon(self) -> IconName {
        match self {
            Section::Providers => IconName::Server,
            Section::Slots => IconName::Layers,
            Section::Agents => IconName::Users,
            Section::Skills => IconName::Sparkle,
            Section::Permissions => IconName::Shield,
            Section::Usage => IconName::Table,
            Section::Appearance => IconName::Palette,
        }
    }
}

/// 供应商表单是否填完整：名称、http(s) 接口地址与 API Key 都不能为空。
pub fn provider_form_ready(provider_name: &str, provider_url: &str, provider_key: &str) -> bool {
    let url = provider_url.trim();
    !provider_name.trim().is_empty()
        && !provider_key.trim().is_empty()
        && (url.starts_with("http://") || url.starts_with("https://"))
}

/// 常用供应商的预设：名称、协议、接口地址。
pub const PRESETS: &[(&str, Protocol, &str)] = &[
    ("DeepSeek", Protocol::OpenAi, "https://api.deepseek.com/v1"),
    ("OpenAI", Protocol::OpenAi, "https://api.openai.com/v1"),
    ("Anthropic", Protocol::Anthropic, "https://api.anthropic.com"),
    (
        "Google Gemini",
        Protocol::Gemini,
        "https://generativelanguage.googleapis.com/v1beta",
    ),
    (
        "通义千问",
        Protocol::OpenAi,
        "https://dashscope.aliyuncs.com/compatible-mode/v1",
    ),
    ("月之暗面", Protocol::OpenAi, "https://api.moonshot.cn/v1"),
    ("智谱", Protocol::OpenAi, "https://open.bigmodel.cn/api/paas/v4"),
    (
        "豆包（火山引擎）",
        Protocol::OpenAi,
        "https://ark.cn-beijing.volces.com/api/v3",
    ),
    ("xAI", Protocol::OpenAi, "https://api.x.ai/v1"),
    ("自定义 OpenAI 兼容", Protocol::OpenAi, ""),
];

/// 设置页的状态。
pub struct Settings {
    /// 当前分区。
    pub settings_section: Section,
    /// 全部供应商。
    pub providers: Vec<wink_core::ai::Provider>,
    /// 全部模型。
    pub models: Vec<wink_core::ai::Model>,
    /// 全部槽位配置。
    pub slots: Vec<wink_core::ai::SlotBinding>,
    /// 全部智能体。
    pub agents: Vec<Agent>,
    /// 全部工具权限规则。
    pub permissions: Vec<ToolPermission>,
    /// 新供应商的名字。
    pub provider_name: String,
    /// 新供应商的协议。
    pub provider_protocol: Protocol,
    /// 新供应商的地址。
    pub provider_url: String,
    /// 新供应商的密钥。
    pub provider_key: String,
    /// 手动登记的模型名。
    pub manual_model: String,
    /// 正在拉取模型的供应商。
    pub fetching: Option<Id>,
    /// 最近一次拉取模型的结果。
    pub fetch_note: String,
    /// 正在查看的智能体。
    pub agent: Option<Id>,
    /// 技能导入的仓库地址。
    pub skill_repo: String,
    /// 技能导入的子目录。
    pub skill_subdir: String,
    /// 最近 30 天的用量。
    pub usage: wink_store::global::UsageSummary,
    /// 是否允许联网抓取网页。
    pub web: bool,
}

impl Settings {
    /// 读出全部设置。
    /// # Errors
    /// 读取全局库失败。
    pub fn load(store: &wink_store::Store) -> Result<Settings, wink_store::Error> {
        let mut settings = Settings::empty();
        settings.reload(store);
        Ok(settings)
    }

    /// 空的设置（存储打不开时使用）；表单默认带出第一个预设，打开就能添加。
    pub fn empty() -> Settings {
        let (provider_name, provider_protocol, provider_url) = PRESETS.first().map_or(
            (String::new(), Protocol::OpenAi, String::new()),
            |(name, protocol, url)| ((*name).to_owned(), *protocol, (*url).to_owned()),
        );
        Settings {
            settings_section: Section::Providers,
            providers: Vec::new(),
            models: Vec::new(),
            slots: Vec::new(),
            agents: Vec::new(),
            permissions: Vec::new(),
            provider_name,
            provider_protocol,
            provider_url,
            provider_key: String::new(),
            manual_model: String::new(),
            fetching: None,
            fetch_note: String::new(),
            agent: None,
            skill_repo: String::new(),
            skill_subdir: String::new(),
            usage: wink_store::global::UsageSummary::default(),
            web: false,
        }
    }

    /// 重新读出全部设置。
    pub fn reload(&mut self, store: &wink_store::Store) {
        self.providers = store.providers().unwrap_or_default();
        self.models = store.models().unwrap_or_default();
        self.slots = store.slots().unwrap_or_default();
        self.agents = store.agents(None).unwrap_or_default();
        self.permissions = store.tool_permissions().unwrap_or_default();
        self.web = store.setting("web.enabled").unwrap_or_default().as_deref() == Some("1");
        let month = 30 * 24 * 60 * 60 * 1000;
        self.usage = store.usage_since(now_ms() - month).unwrap_or_default();
    }

    /// 画出设置页：左侧分区栏，右侧带页头的滚动内容。
    pub fn show(app: &mut Wink, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        ui.row().fill().items_stretch().bg(theme.background).children(|ui| {
            ui.column()
                .w(220)
                .p(14)
                .gap(4)
                .bg(theme.surface)
                .border(1, theme.border)
                .children(|ui| {
                    ui.sidebar_label("设置");
                    for section_item in Section::ALL {
                        if ui_kit::nav_row(
                            ui,
                            ("settings-section", section_item.label()),
                            section_item.icon(),
                            section_item.label(),
                            app.settings.settings_section == section_item,
                            None,
                        ) {
                            app.settings.settings_section = section_item;
                            app.settings.reload(&app.store);
                        }
                    }
                    ui.spacer();
                    ui.container(Style::column().w_fill().p(10).gap(4).bg(theme.background).rounded(10))
                        .children(|ui| {
                            ui.text(format!("wink {}", env!("CARGO_PKG_VERSION")))
                                .font_bold()
                                .text_sm();
                            ui.text("开源免费 · 无会员 · 无登录").muted().text_sm();
                        });
                });
            ui.column().fill().children(|ui| {
                ui.container(
                    Style::column()
                        .w_fill()
                        .px(24)
                        .py(18)
                        .gap(4)
                        .bg(theme.surface)
                        .border(1, theme.border),
                )
                .children(|ui| {
                    ui_kit::page_header(
                        ui,
                        app.settings.settings_section.label(),
                        app.settings.settings_section.hint(),
                        |_| {},
                    );
                });
                ui.scroll()
                    .fill()
                    .px(24)
                    .py(18)
                    .gap(14)
                    .children(|ui| match app.settings.settings_section {
                        Section::Providers => providers(app, ui),
                        Section::Slots => slots(app, ui),
                        Section::Agents => agents(app, ui),
                        Section::Skills => skills(app, ui),
                        Section::Permissions => permissions(app, ui),
                        Section::Usage => usage(app, ui),
                        Section::Appearance => appearance(app, ui),
                    });
            });
        });
    }
}
