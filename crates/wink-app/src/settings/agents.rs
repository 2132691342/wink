//! 智能体：内置人格的启用与提示词查看。

use cpui::{IconName, Style, Ui};

use wink_agent::builtin;

use crate::Wink;
use crate::button::{ButtonLook, ButtonSpec, button};
use crate::theme::card_shadow;
use crate::ui_kit;

/// 智能体设置页：启用与提示词查看。
pub(super) fn agents(app: &mut Wink, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui_kit::section_heading(ui, "内置人格", &format!("共 {} 个", app.settings.agents.len()));
    for index in 0..app.settings.agents.len() {
        let agent = app.settings.agents[index].clone();
        let expanded = app.settings.agent == Some(agent.id);
        ui.key(agent.id, |ui| {
            ui.container(
                Style::column()
                    .w_fill()
                    .p(14)
                    .gap(8)
                    .bg(theme.surface)
                    .border(1, theme.border)
                    .rounded(14)
                    .shadow(8, 2, card_shadow(&theme)),
            )
            .children(|ui| {
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    ui_kit::icon_tile(ui, IconName::User, 36.0, agent.is_enabled);
                    ui.column().gap(2).layout_priority(1.0).children(|ui| {
                        ui.row().gap(6).items_center().children(|ui| {
                            ui.text(&agent.agent_name).font_bold();
                            ui.badge(agent.agent_role.label()).tone(cpui::Tone::Accent);
                            if agent.is_builtin {
                                ui.badge("内置");
                            }
                        });
                        if !agent.agent_description.is_empty() {
                            ui.text(&agent.agent_description).muted().text_sm().truncate();
                        }
                    });
                    ui.spacer();
                    let mut enabled = agent.is_enabled;
                    if ui.switch(&mut enabled, "启用").changed() {
                        app.settings.agents[index].is_enabled = enabled;
                        let mut updated = agent.clone();
                        updated.is_enabled = enabled;
                        let _ = app.store.update_agent(&updated);
                    }
                    if button(
                        ui,
                        ("agent-prompt", agent.id),
                        ButtonSpec::new(if expanded { "收起提示词" } else { "查看提示词" })
                            .icon(if expanded {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                            .look(ButtonLook::Ghost),
                    ) {
                        app.settings.agent = if expanded { None } else { Some(agent.id) };
                    }
                });
                if expanded {
                    ui.container(
                        Style::column()
                            .w_fill()
                            .max_h(300)
                            .p(12)
                            .bg(theme.background)
                            .rounded(10),
                    )
                    .children(|ui| {
                        ui.scroll().w_fill().max_h(280).children(|ui| {
                            ui.text(&agent.system_prompt).text_sm().selectable();
                        });
                    });
                }
            });
        });
    }
    ui.text(format!(
        "内置 {} 个人格，全部随程序自带，不联网拉取。",
        builtin::personas().len()
    ))
    .muted()
    .text_sm();
}
