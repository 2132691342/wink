//! 智能体：内置人格的启用与提示词查看。

use cpui::Ui;

use wink_agent::builtin;

use crate::Wink;
use crate::button::{ButtonLook, ButtonSpec, button};

pub(super) fn agents(app: &mut Wink, ui: &mut Ui<'_>) {
    ui.title("智能体");
    ui.text("智能体负责与你对话并调度工具。内置的可以禁用，不能删除。")
        .muted();

    ui.heading("智能体");
    for index in 0..app.settings.agents.len() {
        let agent = app.settings.agents[index].clone();
        ui.key(agent.id, |ui| {
            ui.card().gap(4).children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(&agent.agent_name).font_bold();
                    ui.badge(agent.agent_role.label());
                    if agent.is_builtin {
                        ui.badge("内置").tone(cpui::Tone::Accent);
                    }
                    ui.spacer();
                    let mut enabled = agent.is_enabled;
                    if ui.switch(&mut enabled, "启用").changed() {
                        app.settings.agents[index].is_enabled = enabled;
                        let _ = app.store.update_agent(&agent);
                    }
                    if button(
                        ui,
                        ("agent-prompt", agent.id),
                        ButtonSpec::new("查看提示词").look(ButtonLook::Ghost),
                    ) {
                        app.settings.agent = if app.settings.agent == Some(agent.id) {
                            None
                        } else {
                            Some(agent.id)
                        };
                    }
                });
                if !agent.agent_description.is_empty() {
                    ui.text(&agent.agent_description).muted().text_sm();
                }
                if app.settings.agent == Some(agent.id) {
                    ui.scroll()
                        .w_fill()
                        .max_h(280)
                        .bg_muted()
                        .rounded_md()
                        .p(10)
                        .children(|ui| {
                            ui.text(&agent.system_prompt).text_sm().selectable();
                        });
                }
            });
        });
    }

    ui.text(format!("内置 {} 个人格。", builtin::personas().len()))
        .muted()
        .text_sm();
}
