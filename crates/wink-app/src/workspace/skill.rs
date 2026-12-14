//! 技能：左侧的技能列表与主区的技能正文。

use cpui::{IconName, Ui};

use super::Workspace;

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
            let mut pick = Some(skill.id);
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

pub(super) fn skill_detail(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let Some(skill) = workspace
        .skill
        .and_then(|id| workspace.skills.iter().find(|s| s.id == id))
        .cloned()
    else {
        ui.empty("没有选中技能").description("在左侧选一个技能查看它的规则。");
        return;
    };
    ui.scroll().fill().p(20).gap(10).children(|ui| {
        ui.title(&skill.skill_name);
        ui.text(&skill.when_to_use).muted();
        ui.text(format!(
            "调用名 {} · 版本 {} · {}",
            skill.call_name,
            skill.skill_version,
            if skill.is_builtin { "内置" } else { "导入" }
        ))
        .muted()
        .text_sm();
        ui.separator();
        ui.text(&skill.skill_body).selectable();
        for reference in &skill.skill_references {
            ui.separator();
            ui.heading(&reference.reference_path);
            ui.text(&reference.reference_content).selectable();
        }
    });
}
