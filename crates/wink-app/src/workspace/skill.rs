//! 技能：左侧的技能列表与主区的技能正文。

use cpui::{IconName, Style, Ui};

use crate::ui_kit;

use super::Workspace;
use super::detail_kit::detail_header;

/// 技能列表。
pub(super) fn skill_list(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    if workspace.skills.is_empty() {
        ui.column().w_fill().gap(6).px(4).py(12).children(|ui| {
            ui.text("还没有技能").font_bold().text_sm();
            ui.text("去「设置 → 技能」导入技能包，或让 AI 帮你写一个。")
                .muted()
                .text_sm();
        });
        return;
    }
    let mut selected = workspace.skill;
    for skill in &workspace.skills {
        ui.key(skill.id, |ui| {
            let mut pick = workspace.skill;
            if ui
                .sidebar_item(&mut pick, Some(skill.id), &skill.skill_name)
                .icon(IconName::Sparkle)
                .clicked()
            {
                selected = Some(skill.id);
            }
        });
    }
    workspace.skill = selected;
}

/// 技能正文与附件详情。
pub(super) fn skill_detail(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let Some(skill) = workspace
        .skill
        .and_then(|id| workspace.skills.iter().find(|s| s.id == id))
        .cloned()
    else {
        ui_kit::empty_state(
            ui,
            IconName::Sparkle,
            "没有选中技能",
            "在左侧选一个技能查看它的规则。",
            |_| {},
        );
        return;
    };
    let theme = ui.theme();
    ui.scroll().fill().p(20).gap(14).children(|ui| {
        detail_header(
            ui,
            IconName::Sparkle,
            &skill.skill_name,
            &format!(
                "调用名 {} · 版本 {} · {}",
                skill.call_name,
                skill.skill_version,
                if skill.is_builtin { "内置" } else { "导入" }
            ),
            |_| {},
        );
        if !skill.when_to_use.is_empty() {
            ui.alert(&skill.when_to_use).tone(cpui::Tone::Accent);
        }
        ui.container(
            Style::column()
                .w_fill()
                .p(18)
                .gap(10)
                .bg(theme.surface)
                .border(1, theme.border)
                .rounded(14),
        )
        .children(|ui| {
            ui.text(&skill.skill_body).selectable();
        });
        for reference in &skill.skill_references {
            ui.container(
                Style::column()
                    .w_fill()
                    .p(16)
                    .gap(8)
                    .bg(theme.surface)
                    .border(1, theme.border)
                    .rounded(14),
            )
            .children(|ui| {
                ui.row().gap(8).items_center().children(|ui| {
                    ui.icon(IconName::Paperclip).size(14).text_color(theme.accent);
                    ui.text(&reference.reference_path).font_bold().text_sm();
                });
                ui.text(&reference.reference_content).text_sm().selectable();
            });
        }
    });
}
