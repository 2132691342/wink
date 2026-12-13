//! 首次运行引导：三步把 wink 用起来——选供应商、填密钥、绑定主对话。
//!
//! 每一步都能跳过；完成与否记在全局库的 `onboarding.done` 设置项里。

use cpui::{IconName, Ui};
use wink_core::ai::Slot;

use crate::Wink;
use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};

use crate::settings::PRESETS;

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

/// 引导对话框。
///
/// `open` 为真时每帧都画出来：用户关掉它（点 X 或跳过）就把 `open` 清掉。
pub fn show(app: &mut Wink, ui: &mut Ui<'_>) {
    let step = app.onboarding_step;
    ui.open_dialog("onboarding");
    ui.dialog("onboarding").title("欢迎使用 wink").children(|ui| {
        ui.text("wink 是开源免费的 AI 小说工作台：没有会员，没有登录，密钥只存在你这台电脑上。")
            .muted()
            .text_sm();
        ui.separator();

        match step {
            Step::Provider => provider_step(app, ui),
            Step::Key => key_step(app, ui),
            Step::Model => model_step(app, ui),
        }

        ui.separator();
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            // 进度提示：三步里走到第几步。
            let index = Step::ALL.iter().position(|item| *item == step).unwrap_or(0) + 1;
            ui.text(format!("第 {index} 步，共 {} 步", Step::ALL.len()))
                .muted()
                .text_sm();
            ui.spacer();
            if button(
                ui,
                "onboarding-skip",
                ButtonSpec::new("跳过").look(ButtonLook::Ghost).size(ButtonSize::Medium),
            ) {
                finish(&app.store);
                app.onboarding_open = false;
                ui.close_dialog("onboarding");
            }
            if let Some(next) = step.next() {
                let spec = ButtonSpec::new("下一步").size(ButtonSize::Medium);
                if button(ui, "onboarding-next", spec) {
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
                    ui.close_dialog("onboarding");
                    app.notify("准备好了。先建一部作品，AI 会帮你写。", false);
                }
            }
        });
    });
    // 用户直接关掉对话框：当作跳过，别每次启动都弹。
    if ui.dialog_dismissed("onboarding") {
        app.onboarding_open = false;
        finish(&app.store);
    }
}

/// 第一步：选供应商预设。
fn provider_step(app: &mut Wink, ui: &mut Ui<'_>) {
    ui.heading(Step::Provider.title());
    ui.text("选一个你已经有账号的服务商。").muted().text_sm();
    let presets: Vec<(usize, String)> = PRESETS
        .iter()
        .enumerate()
        .map(|(index, (name, _, _))| (index, (*name).to_owned()))
        .collect();
    ui.field("服务商").children(|ui| {
        if ui.select(&mut app.onboarding_preset, &presets).w_fill().changed() {
            let (_, protocol, url) = PRESETS[app.onboarding_preset];
            app.onboarding_provider_name = PRESETS[app.onboarding_preset].0.to_owned();
            app.onboarding_protocol = protocol;
            app.onboarding_url = url.to_owned();
        }
    });
    ui.text(format!("接口地址：{}", app.onboarding_url)).muted().text_sm();
}

/// 第二步：填 API Key。
fn key_step(app: &mut Wink, ui: &mut Ui<'_>) {
    ui.heading(Step::Key.title());
    ui.text("密钥只保存在这台电脑上，不会发给任何人。").muted().text_sm();
    ui.field("API Key").children(|ui| {
        ui.text_input(&mut app.onboarding_key)
            .password()
            .revealable()
            .w_fill()
            .response()
    });
    ui.separator();
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text("没有密钥？").muted().text_sm();
        if button(
            ui,
            "onboarding-add-provider",
            ButtonSpec::new("先添加这个服务商")
                .look(ButtonLook::Outline)
                .size(ButtonSize::Small),
        ) {
            add_provider(app);
        }
    });
}

/// 第三步：绑定主对话模型。
fn model_step(app: &mut Wink, ui: &mut Ui<'_>) {
    ui.heading(Step::Model.title());
    let providers = &app.settings.providers;
    if providers.is_empty() {
        ui.text("还没有服务商。先回到第二步添加一个。").muted();
        return;
    }
    let provider = &providers[0];
    let models: Vec<(wink_core::Id, String)> = app
        .settings
        .models
        .iter()
        .filter(|model| model.provider_id == provider.id)
        .map(|model| (model.id, model.model_name.clone()))
        .collect();
    if models.is_empty() {
        ui.text(format!(
            "「{}」还没有登记模型。点下面的按钮拉取一次。",
            provider.provider_name
        ))
        .muted();
        if button(
            ui,
            "onboarding-fetch-models",
            ButtonSpec::new("拉取模型列表")
                .look(ButtonLook::Outline)
                .size(ButtonSize::Small),
        ) {
            app.settings.fetching = Some(provider.id);
            crate::runner::start(crate::runner::Job::FetchModels { provider: provider.id });
        }
        return;
    }
    ui.field("主对话用哪个模型")
        .children(|ui| ui.select(&mut app.onboarding_model, &models).w_fill().response());
    ui.text("以后可以在「设置 → 用途槽位」里改。").muted().text_sm();
}

/// 把引导里填的供应商写进全局库。
fn add_provider(app: &mut Wink) {
    let name = app.onboarding_provider_name.trim().to_owned();
    if name.is_empty() {
        return;
    }
    match app
        .store
        .create_provider(&name, app.onboarding_protocol, &app.onboarding_url, &app.onboarding_key)
    {
        Ok(provider) => {
            app.settings.reload(&app.store);
            app.onboarding_key.clear();
            app.notify(format!("已添加服务商「{name}」，接着拉取模型"), false);
            let _ = provider;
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
