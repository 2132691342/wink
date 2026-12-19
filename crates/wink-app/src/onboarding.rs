//! 首次运行引导：全屏欢迎向导，三步把 wink 用起来——选供应商、填密钥、绑定主对话。
//!
//! 每一步都能跳过；完成与否记在全局库的 `onboarding.done` 设置项里。

use cpui::{Color, IconName, Style, Ui};
use wink_core::ai::Slot;

use crate::Wink;
use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};
use crate::settings::{PRESETS, provider_form_ready};
use crate::theme::{accent_tint, brand_gradient};

/// 设置项的键：引导是否已经完成。
pub const DONE_KEY: &str = "onboarding.done";

/// 引导的三个步骤。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// 选一个供应商预设。
    Provider,
    /// 填 API Key。
    Key,
    /// 绑定主对话用的模型。
    Model,
}

impl Step {
    /// 全部步骤，顺序即引导顺序。
    pub const ALL: [Step; 3] = [Step::Provider, Step::Key, Step::Model];

    /// 当前步骤的标题。
    pub fn title(self) -> &'static str {
        match self {
            Step::Provider => "选择你的 AI 服务商",
            Step::Key => "填入 API Key",
            Step::Model => "挑一个主对话模型",
        }
    }

    /// 当前步骤的一句话说明。
    pub fn subtitle(self) -> &'static str {
        match self {
            Step::Provider => "选一个你已经有账号的服务商，wink 会填好接口地址与协议。",
            Step::Key => "密钥只保存在这台电脑上，不会发给任何人，也不会出现在日志里。",
            Step::Model => "拉取一次模型列表，挑一个常用的当主对话模型，以后随时能改。",
        }
    }

    /// 步骤编号，从 0 开始。
    pub fn index(self) -> usize {
        Step::ALL.iter().position(|item| *item == self).unwrap_or(0)
    }

    /// 下一步。
    pub fn next(self) -> Option<Step> {
        match self {
            Step::Provider => Some(Step::Key),
            Step::Key => Some(Step::Model),
            Step::Model => None,
        }
    }
}

/// 引导还没有完成（还没做完，或者做了一半）。
pub fn pending(store: &wink_store::Store) -> bool {
    store.setting(DONE_KEY).ok().flatten().as_deref() != Some("1")
}

/// 标记引导已完成。
pub fn finish(store: &wink_store::Store) {
    let _ = store.set_setting(DONE_KEY, "1");
}

/// 引导向导：整窗布局，左侧品牌栏，右侧步骤卡片。
///
/// `open` 为真时每帧都画出来：用户关掉它（点跳过或完成后）就把 `open` 清掉。
pub fn show(app: &mut Wink, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui.column()
        .fill()
        .p(24)
        .justify_center()
        .items_center()
        .bg(theme.background)
        .children(|ui| {
            ui.container(
                Style::row()
                    .w(980)
                    .max_w(980)
                    .min_h(560)
                    .items_stretch()
                    .bg(theme.surface)
                    .border(1, theme.border)
                    .rounded(18)
                    .shadow(24, 8, crate::theme::card_shadow(&theme)),
            )
            .children(|ui| {
                brand_side(ui);
                step_side(app, ui);
            });
        });
}

/// 左侧品牌栏：渐变底、标识、产品名与三条卖点。
fn brand_side(ui: &mut Ui<'_>) {
    ui.container(
        Style::column()
            .w(280)
            .p(28)
            .gap(14)
            .bg_gradient(brand_gradient())
            .rounded(14),
    )
    .text_color(Color::hex(0xffffff))
    .children(|ui| {
        ui.row().gap(10).items_center().children(|ui| {
            ui.container(
                Style::default()
                    .size(44, 44)
                    .center()
                    .rounded(12)
                    .bg(Color::hex(0xffffff).alpha(0.18)),
            )
            .children(|ui| {
                ui.icon(IconName::PenTool).size(22).text_color(Color::hex(0xffffff));
            });
            ui.text("wink")
                .font_bold()
                .text_size(24)
                .text_color(Color::hex(0xffffff));
        });
        ui.text("开源免费的 AI 小说工作台")
            .font_bold()
            .text_color(Color::hex(0xffffff));
        ui.text("没有会员，没有登录，密钥只存在你自己的电脑上。")
            .text_sm()
            .text_color(Color::hex(0xffffff).alpha(0.85));
        ui.spacer();
        for (icon, text) in [
            (IconName::Bookmark, "章节树、正文编辑与自动保存"),
            (IconName::Sparkle, "AI 能直接读写你这部作品"),
            (IconName::Shield, "只读放行，写入与删除先问你"),
        ] {
            ui.row().gap(10).items_center().children(|ui| {
                ui.container(
                    Style::default()
                        .size(28, 28)
                        .center()
                        .rounded(8)
                        .bg(Color::hex(0xffffff).alpha(0.16)),
                )
                .children(|ui| {
                    ui.icon(icon).size(15).text_color(Color::hex(0xffffff));
                });
                ui.text(text).text_sm().text_color(Color::hex(0xffffff).alpha(0.92));
            });
        }
    });
}

/// 右侧步骤区：进度、标题、当前步骤内容与底部按钮。
fn step_side(app: &mut Wink, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let step = app.onboarding_step;
    ui.column().w_fill().p(24).gap(14).children(|ui| {
        step_progress(ui, step);
        ui.column().gap(4).children(|ui| {
            ui.heading(step.title());
            ui.text(step.subtitle()).muted().text_sm();
        });
        ui.container(
            Style::column()
                .w_fill()
                .p(16)
                .gap(12)
                .bg(theme.background)
                .border(1, theme.border)
                .rounded(12),
        )
        .children(|ui| match step {
            Step::Provider => provider_step(app, ui),
            Step::Key => key_step(app, ui),
            Step::Model => model_step(app, ui),
        });
        ui.spacer();
        ui.separator();
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let index = step.index() + 1;
            ui.text(format!("第 {index} 步，共 {} 步", Step::ALL.len()))
                .muted()
                .text_sm();
            ui.spacer();
            if button(
                ui,
                "onboarding-skip",
                ButtonSpec::new("跳过引导")
                    .look(ButtonLook::Ghost)
                    .size(ButtonSize::Medium),
            ) {
                finish(&app.store);
                app.onboarding_open = false;
            }
            if let Some(previous) = previous_step(step)
                && button(
                    ui,
                    "onboarding-back",
                    ButtonSpec::new("上一步")
                        .look(ButtonLook::Outline)
                        .size(ButtonSize::Medium),
                )
            {
                app.onboarding_step = previous;
            }
            if let Some(next) = step.next() {
                let spec = ButtonSpec::new("下一步")
                    .size(ButtonSize::Medium)
                    .icon(IconName::ArrowRight);
                if button(ui, "onboarding-next", spec) {
                    save_provider_if_ready(app, step);
                    app.onboarding_step = next;
                }
            } else {
                let spec = ButtonSpec::new("开始写作")
                    .icon(IconName::Check)
                    .size(ButtonSize::Medium);
                if button(ui, "onboarding-finish", spec) {
                    if app.onboarding_model > 0 {
                        bind_chat_model(app, app.onboarding_model);
                    }
                    finish(&app.store);
                    app.onboarding_open = false;
                    app.notify("准备好了。先建一部作品，AI 会帮你写。", false);
                }
            }
        });
    });
}

/// 上一步；第一步没有。
fn previous_step(step: Step) -> Option<Step> {
    match step {
        Step::Provider => None,
        Step::Key => Some(Step::Provider),
        Step::Model => Some(Step::Key),
    }
}

/// 顶部三步进度条：已完成是实心勾，当前是强调色，未来是浅灰。
fn step_progress(ui: &mut Ui<'_>, current: Step) {
    let theme = ui.theme();
    let index = current.index();
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        for (position, step) in Step::ALL.iter().enumerate() {
            let done = position < index;
            let active = position == index;
            let background = if done || active { theme.accent } else { theme.muted };
            let foreground = if done || active {
                theme.accent_foreground
            } else {
                theme.muted_foreground
            };
            ui.container(Style::row().gap(8).items_center()).children(|ui| {
                ui.container(Style::default().size(24, 24).center().rounded(12).bg(background))
                    .children(|ui| {
                        if done {
                            ui.icon(IconName::Check).size(13).text_color(foreground);
                        } else {
                            ui.text(format!("{}", position + 1))
                                .text_sm()
                                .font_bold()
                                .text_color(foreground);
                        }
                    });
                ui.text(step_label(*step))
                    .text_sm()
                    .text_color(if active {
                        theme.foreground
                    } else {
                        theme.muted_foreground
                    })
                    .font_weight(if active {
                        cpui::FontWeight::SEMIBOLD
                    } else {
                        cpui::FontWeight::NORMAL
                    });
            });
            if position + 1 < Step::ALL.len() {
                ui.container(Style::default().w_fill().h(2).rounded(1).bg(if done {
                    theme.accent
                } else {
                    theme.border
                }));
            }
        }
    });
}

/// 进度条上的短标签。
fn step_label(step: Step) -> &'static str {
    match step {
        Step::Provider => "服务商",
        Step::Key => "密钥",
        Step::Model => "模型",
    }
}

/// 第一步：供应商预设卡片网格 + 自定义地址。
fn provider_step(app: &mut Wink, ui: &mut Ui<'_>) {
    ui.grid(150).gap(8).children(|ui| {
        for (index, (name, _, _)) in PRESETS.iter().enumerate() {
            let selected = app.onboarding_preset == index;
            let theme = ui.theme();
            let background = if selected { accent_tint(&theme) } else { theme.surface };
            let border = if selected { theme.accent } else { theme.border };
            let card = ui
                .column()
                .w_fill()
                .p(10)
                .gap(2)
                .bg(background)
                .border(1, border)
                .rounded(10)
                .hover(move |s| s.border(1, theme.accent))
                .active(move |s| s.bg(accent_tint(&theme)));
            let (_, response) = card.children_with_response(|ui| {
                ui.row().w_fill().gap(6).items_center().children(|ui| {
                    ui.text(*name).font_bold().text_sm().truncate();
                    ui.spacer();
                    if selected {
                        ui.icon(IconName::Check).size(14).text_color(theme.accent);
                    }
                });
                ui.text(PRESETS[index].1.label()).muted().text_sm();
            });
            if response.clicked() {
                if app.onboarding_preset != index {
                    // 换了服务商，之前填的密钥不再适用，避免把旧密钥带给新服务商。
                    app.onboarding_key.clear();
                }
                app.onboarding_preset = index;
                let (name, protocol, url) = PRESETS[index];
                app.onboarding_provider_name = name.to_owned();
                app.onboarding_protocol = protocol;
                app.onboarding_url = url.to_owned();
            }
        }
    });
    ui.field("接口地址").children(|ui| {
        ui.text_input(&mut app.onboarding_url)
            .placeholder("https://api.openai.com/v1")
            .w_fill()
            .response()
    });
    ui.text(format!("协议：{}", app.onboarding_protocol.label()))
        .muted()
        .text_sm();
}

/// 第二步：填 API Key；已添加过的供应商直接提示去下一步。
fn key_step(app: &mut Wink, ui: &mut Ui<'_>) {
    if provider_exists(app) {
        let name = app.onboarding_provider_name.clone();
        ui.alert(format!("服务商「{name}」已经配置好，可以直接进入下一步。"))
            .tone(cpui::Tone::Success);
        ui.text("以后想换密钥，到「设置 → 供应商与模型」里改。")
            .muted()
            .text_sm();
        return;
    }
    ui.field("API Key").children(|ui| {
        ui.text_input(&mut app.onboarding_key)
            .placeholder("sk-…")
            .password()
            .revealable()
            .w_fill()
            .response()
    });
    let muted = ui.theme().muted_foreground;
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.icon(IconName::Lock).size(14).text_color(muted);
        ui.text("密钥存在本机全局库里，界面只显示头尾各四位。")
            .muted()
            .text_sm();
    });
    let ready = provider_form_ready(&app.onboarding_provider_name, &app.onboarding_url, &app.onboarding_key);
    let mut spec = ButtonSpec::new("先保存这个服务商")
        .look(ButtonLook::Outline)
        .size(ButtonSize::Small)
        .disabled(!ready);
    if !ready {
        spec = spec.tooltip("填写名称、http(s) 接口地址与 API Key 后才能保存");
    }
    if button(ui, "onboarding-add-provider", spec) {
        add_provider(app);
    }
}

/// 第三步：绑定主对话模型。
fn model_step(app: &mut Wink, ui: &mut Ui<'_>) {
    let provider = app
        .settings
        .providers
        .iter()
        .find(|provider| provider.provider_name == app.onboarding_provider_name)
        .or_else(|| app.settings.providers.first())
        .cloned();
    let Some(provider) = provider else {
        ui.alert("还没有服务商。回到上一步保存一个，再来绑定模型。").warning();
        return;
    };
    let models: Vec<(wink_core::Id, String)> = app
        .settings
        .models
        .iter()
        .filter(|model| model.provider_id == provider.id)
        .map(|model| (model.id, model.model_name.clone()))
        .collect();
    if models.is_empty() {
        let accent = ui.theme().accent;
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            ui.icon(IconName::Sparkle).size(18).text_color(accent);
            ui.column().gap(2).children(|ui| {
                ui.text(format!("「{}」还没有登记模型", provider.provider_name))
                    .font_bold();
                ui.text("点右边拉取一次；没有网络也可以在设置里手动登记模型名。")
                    .muted()
                    .text_sm();
            });
            ui.spacer();
            let fetching = app.settings.fetching == Some(provider.id);
            let spec = ButtonSpec::new("拉取模型列表")
                .look(ButtonLook::Outline)
                .loading(fetching)
                .disabled(fetching);
            if button(ui, "onboarding-fetch-models", spec) {
                app.settings.fetching = Some(provider.id);
                crate::runner::start(crate::runner::Job::FetchModels { provider: provider.id });
            }
        });
        return;
    }
    ui.field("主对话用哪个模型").children(|ui| {
        if ui.select(&mut app.onboarding_model, &models).w_fill().changed()
            && app.onboarding_model == 0
            && let Some((first, _)) = models.first()
        {
            app.onboarding_model = *first;
        }
    });
    if app.onboarding_model == 0
        && let Some((first, _)) = models.first()
    {
        app.onboarding_model = *first;
    }
    ui.text("以后可以在「设置 → 用途槽位」里给不同用途绑不同模型。")
        .muted()
        .text_sm();
}

/// 当前引导里选的服务商是否已经保存过。
fn provider_exists(app: &Wink) -> bool {
    app.settings
        .providers
        .iter()
        .any(|provider| provider.provider_name == app.onboarding_provider_name)
}

/// 在密钥步骤点了下一步：表单完整且该供应商尚未保存时，顺手替用户保存，少点一次。
fn save_provider_if_ready(app: &mut Wink, step: Step) {
    if step != Step::Key || provider_exists(app) {
        return;
    }
    if provider_form_ready(&app.onboarding_provider_name, &app.onboarding_url, &app.onboarding_key) {
        add_provider(app);
    }
}

/// 把引导里填的供应商写进全局库；表单不完整时只提示，不写半成品配置。
fn add_provider(app: &mut Wink) {
    let name = app.onboarding_provider_name.trim().to_owned();
    if !provider_form_ready(&name, &app.onboarding_url, &app.onboarding_key) {
        app.notify("请填写名称、http(s) 接口地址与 API Key 后再保存", true);
        return;
    }
    match app
        .store
        .create_provider(&name, app.onboarding_protocol, &app.onboarding_url, &app.onboarding_key)
    {
        Ok(_) => {
            app.settings.reload(&app.store);
            app.onboarding_key.clear();
            app.notify(format!("已添加服务商「{name}」，接着拉取模型"), false);
        }
        Err(error) => app.notify(format!("添加失败：{error}"), true),
    }
}

/// 引导里选中的模型绑定到主对话槽位。
pub fn bind_chat_model(app: &mut Wink, model_id: wink_core::Id) {
    if let Err(error) = app.store.set_slot(Slot::Chat, Some(model_id), true) {
        app.notify(format!("绑定失败：{error}"), true);
    }
}

/// 供界面判断是否该显示「还没配置模型」的提示。
pub fn needs_model(app: &Wink) -> bool {
    app.store.resolve_slot(Slot::Chat).ok().flatten().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 引导的密钥步骤：空表单不会写入半成品供应商；完整表单保存一次，重复点击不重复建。
    #[test]
    fn onboarding_saves_a_provider_only_when_the_form_is_complete() {
        let root = std::env::temp_dir().join(format!("wink-onboarding-test-{}", wink_core::now_ms()));
        let mut app = Wink::open(root.clone()).unwrap();
        app.onboarding_provider_name = "DeepSeek".to_owned();
        app.onboarding_url = "https://api.deepseek.com/v1".to_owned();
        app.onboarding_key = "   ".to_owned();

        save_provider_if_ready(&mut app, Step::Key);
        assert!(app.store.providers().unwrap().is_empty(), "空密钥不应创建供应商");

        add_provider(&mut app);
        assert!(app.store.providers().unwrap().is_empty(), "手动保存同样拒绝不完整表单");
        assert!(app.notice.as_ref().is_some_and(|notice| notice.notice_error));

        app.onboarding_key = "sk-test-key".to_owned();
        save_provider_if_ready(&mut app, Step::Key);
        let providers = app.store.providers().unwrap();
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].provider_name, "DeepSeek");

        app.onboarding_key = "sk-test-key".to_owned();
        save_provider_if_ready(&mut app, Step::Key);
        assert_eq!(app.store.providers().unwrap().len(), 1, "同名供应商不重复保存");

        drop(app);
        let _ = std::fs::remove_dir_all(root);
    }
}
