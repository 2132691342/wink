//! 供应商与模型：添加供应商、拉取与登记模型。

use cpui::{IconName, Style, Ui};

use wink_core::Id;
use wink_core::ai::{ModelCaps, Protocol};

use crate::Wink;
use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};
use crate::ui_kit;

use super::{PRESETS, Settings};

/// 某个供应商的模型列表。
pub(super) fn models_of(settings: &Settings, provider_id: Id) -> Vec<(Id, String)> {
    settings
        .models
        .iter()
        .filter(|model| model.provider_id == provider_id)
        .map(|model| (model.id, model.model_name.clone()))
        .collect()
}

/// 供应商与模型设置页。
pub(super) fn providers(app: &mut Wink, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui_kit::section_heading(ui, "添加供应商", "选预设会自动填好协议与接口地址");
    ui_kit::panel(ui, |ui| {
        let presets: Vec<(usize, String)> = PRESETS
            .iter()
            .enumerate()
            .map(|(index, (name, _, _))| (index, (*name).to_owned()))
            .collect();
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            ui.text("预设").muted().text_sm();
            let mut chosen = ui.local("provider-preset", || 0usize);
            if ui.select(&mut chosen, &presets).w(220).changed() {
                ui.local_mut("provider-preset", || 0usize, |saved| *saved = chosen);
                let (_, protocol, url) = PRESETS[chosen];
                app.settings.provider_name = PRESETS[chosen].0.to_owned();
                app.settings.provider_protocol = protocol;
                app.settings.provider_url = url.to_owned();
            }
            ui.spacer();
            let ready = super::provider_form_ready(
                &app.settings.provider_name,
                &app.settings.provider_url,
                &app.settings.provider_key,
            );
            let mut spec = ButtonSpec::new("添加供应商")
                .icon(IconName::Plus)
                .size(ButtonSize::Medium)
                .disabled(!ready);
            if !ready {
                spec = spec.tooltip("填写名称、http(s) 接口地址与 API Key 后可添加");
            }
            if button(ui, "provider-add", spec) {
                match app.store.create_provider(
                    &app.settings.provider_name,
                    app.settings.provider_protocol,
                    &app.settings.provider_url,
                    &app.settings.provider_key,
                ) {
                    Ok(_) => {
                        app.settings.provider_name.clear();
                        app.settings.provider_url.clear();
                        app.settings.provider_key.clear();
                        app.settings.reload(&app.store);
                        app.notify("供应商已添加，点「拉取模型」登记模型", false);
                    }
                    Err(error) => app.notify(format!("添加失败：{error}"), true),
                }
            }
        });
        ui.form().children(|ui| {
            ui.field("名称")
                .children(|ui| ui.text_input(&mut app.settings.provider_name).response());
            ui.field("协议").children(|ui| {
                let options: Vec<(Protocol, &str)> = Protocol::ALL.into_iter().map(|p| (p, p.label())).collect();
                ui.select(&mut app.settings.provider_protocol, &options)
                    .w_fill()
                    .response()
            });
            ui.field("接口地址").children(|ui| {
                ui.text_input(&mut app.settings.provider_url)
                    .placeholder("https://api.openai.com/v1")
                    .response()
            });
            ui.field("API Key").children(|ui| {
                ui.text_input(&mut app.settings.provider_key)
                    .password()
                    .revealable()
                    .response()
            });
        });
    });

    ui_kit::section_heading(ui, "已配置的供应商", &format!("共 {} 个", app.settings.providers.len()));
    if app.settings.providers.is_empty() {
        ui_kit::empty_state(
            ui,
            IconName::Server,
            "还没有供应商",
            "选一个预设，填入密钥后添加，再拉取模型。",
            |_| {},
        );
        return;
    }

    let mut changed = false;
    for index in 0..app.settings.providers.len() {
        let provider = app.settings.providers[index].clone();
        let models = models_of(&app.settings, provider.id);
        let fetching = app.settings.fetching == Some(provider.id);
        ui_kit::panel(ui, |ui| {
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui_kit::icon_tile(ui, IconName::Server, 38.0, true);
                ui.column().gap(2).layout_priority(1.0).children(|ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        ui.text(&provider.provider_name).font_bold();
                        ui.badge(provider.provider_protocol.label()).tone(cpui::Tone::Accent);
                        if !provider.is_enabled {
                            ui.badge("已停用").tone(cpui::Tone::Warning);
                        }
                    });
                    ui.text(format!(
                        "{} · 密钥 {}",
                        provider.provider_base_url,
                        mask(&provider.provider_api_key)
                    ))
                    .muted()
                    .text_sm()
                    .truncate();
                });
                ui.spacer();
                let mut enabled = provider.is_enabled;
                if ui.switch(&mut enabled, "启用").changed() {
                    app.settings.providers[index].is_enabled = enabled;
                    changed = true;
                }
                let spec = ButtonSpec::new("拉取模型")
                    .look(ButtonLook::Outline)
                    .icon(IconName::Refresh)
                    .loading(fetching)
                    .disabled(fetching);
                if button(ui, ("provider-fetch", provider.id), spec) {
                    app.settings.fetching = Some(provider.id);
                    fetch_models(app, provider.id);
                }
                if button(
                    ui,
                    ("provider-delete", provider.id),
                    ButtonSpec::new("删除").icon(IconName::Trash).look(ButtonLook::Danger),
                ) {
                    if let Err(error) = app.store.delete_provider(provider.id) {
                        app.notify(format!("删除失败：{error}"), true);
                    } else {
                        app.settings.reload(&app.store);
                    }
                }
            });
            ui.container(
                Style::row()
                    .w_fill()
                    .p(10)
                    .gap(8)
                    .items_center()
                    .bg(theme.background)
                    .rounded(10),
            )
            .children(|ui| {
                ui.icon(IconName::Cpu).size(14).text_color(theme.accent);
                ui.text(format!("{} 个模型", models.len())).text_sm().font_bold();
                if models.is_empty() {
                    ui.text("点「拉取模型」，或在下面手动登记一个。").muted().text_sm();
                } else {
                    ui.flow().gap(4).layout_priority(1.0).children(|ui| {
                        for (_, name) in models.iter().take(12) {
                            ui.badge(name);
                        }
                        if models.len() > 12 {
                            ui.text(format!("+{}", models.len() - 12)).muted().text_sm();
                        }
                    });
                }
            });
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text_input(&mut app.settings.manual_model)
                    .placeholder("手动登记模型名，如 deepseek-chat")
                    .w_fill();
                let empty = app.settings.manual_model.trim().is_empty();
                if button(
                    ui,
                    ("model-register", provider.id),
                    ButtonSpec::new("登记").look(ButtonLook::Outline).disabled(empty),
                ) {
                    let name = app.settings.manual_model.trim().to_owned();
                    let caps = guess_caps(&name);
                    match app.store.upsert_model(provider.id, &name, &name, caps) {
                        Ok(_) => {
                            app.settings.manual_model.clear();
                            app.settings.reload(&app.store);
                        }
                        Err(error) => app.notify(format!("登记失败：{error}"), true),
                    }
                }
            });
        });
    }
    if changed {
        for provider in &app.settings.providers {
            let _ = app.store.update_provider(provider);
        }
    }
    if !app.settings.fetch_note.is_empty() {
        ui.alert(&app.settings.fetch_note).tone(cpui::Tone::Neutral);
    }
}

/// 密钥只显示头尾各四位。
pub(super) fn mask(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 8 {
        return "••••".to_owned();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}••••{tail}")
}

/// 按模型名猜它的能力（拉取模型列表时用）。
pub fn guess_caps(model_name: &str) -> ModelCaps {
    let lower = model_name.to_lowercase();
    let embedding =
        lower.contains("embed") || lower.contains("rerank") || lower.contains("whisper") || lower.contains("tts");
    let reasoning = ["reason", "thinking", "o1", "o3", "o4", "r1", "qwq"]
        .iter()
        .any(|needle| lower.contains(needle));
    ModelCaps {
        supports_tools: !embedding,
        supports_streaming: !embedding,
        supports_vision: lower.contains("vision") || lower.contains("4o") || lower.contains("gemini"),
        supports_reasoning: reasoning,
    }
}

/// 在后台线程上拉取供应商的模型列表。
pub(super) fn fetch_models(_app: &mut Wink, provider_id: Id) {
    crate::runner::start(crate::runner::Job::FetchModels { provider: provider_id });
}

/// 拉取模型列表的结果：登记到本地并提示。
pub fn on_models(app: &mut Wink, provider: Id, names: Vec<String>, error: Option<String>) {
    app.settings.fetching = None;
    match error {
        Some(error) => {
            app.settings.fetch_note = format!("拉取失败：{error}");
            app.notify(format!("拉取模型失败：{error}"), true);
        }
        None => {
            let mut added = 0;
            for name in &names {
                if app.store.upsert_model(provider, name, name, guess_caps(name)).is_ok() {
                    added += 1;
                }
            }
            app.settings.reload(&app.store);
            app.settings.fetch_note = format!("拉取到 {} 个模型，已登记 {added} 个。", names.len());
            app.notify(format!("已登记 {added} 个模型"), false);
        }
    }
}
