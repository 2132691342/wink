//! 技能：从 Git 仓库或本地目录导入技能包，以及内置技能列表。

use cpui::{IconName, Style, Ui};

use wink_agent::builtin;

use crate::Wink;
use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};
use crate::theme::card_shadow;
use crate::ui_kit;

/// 技能导入与内置技能设置页。
pub(super) fn skills(app: &mut Wink, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui_kit::section_heading(ui, "从 Git 仓库或本地目录导入", "SKILL.md 加 references/ 附件");
    ui_kit::panel(ui, |ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text_input(&mut app.settings.skill_repo)
                .placeholder("https://github.com/owner/name")
                .icon(IconName::GitBranch)
                .w_fill();
            ui.text_input(&mut app.settings.skill_subdir)
                .placeholder("子目录（可空）")
                .w(180);
        });
        ui.row().w_fill().gap(8).children(|ui| {
            ui.spacer();
            if button(
                ui,
                "skill-import-dir",
                ButtonSpec::new("从本地目录导入")
                    .icon(IconName::FolderOpen)
                    .look(ButtonLook::Outline)
                    .size(ButtonSize::Medium),
            ) {
                ui.show_file_dialog("skill-dir", cpui::FileDialog::open_folder().title("选择技能包目录"));
            }
            let empty = app.settings.skill_repo.trim().is_empty();
            let importing = crate::runner::is_running(crate::runner::JobTag::Files);
            if button(
                ui,
                "skill-import-git",
                ButtonSpec::new("导入")
                    .icon(IconName::Download)
                    .size(ButtonSize::Medium)
                    .loading(importing)
                    .disabled(empty || importing),
            ) && let Some(work) = app.workspace.as_ref().map(|workspace| workspace.work.id)
            {
                // 拉仓库要走网络，丢给后台，别让设置页卡住。
                let repo = app.settings.skill_repo.trim().to_owned();
                let subdir = app.settings.skill_subdir.trim().to_owned();
                app.start(crate::runner::Job::ImportSkillGit { work, repo, subdir });
            }
        });
        if app.workspace.is_none() {
            ui.text("先打开一部作品，技能会安装到当前作品里。").muted().text_sm();
        }
    });
    if let Some(paths) = ui.file_dialog_result("skill-dir").map(<[std::path::PathBuf]>::to_vec)
        && let Some(path) = paths.first()
        && let Some(work) = app.workspace.as_ref().map(|workspace| workspace.work.id)
    {
        app.start(crate::runner::Job::ImportSkillDir {
            work,
            path: path.clone(),
        });
    }

    ui_kit::section_heading(ui, "内置技能", "随每部作品自动安装");
    for def in builtin::skills() {
        let pack = wink_agent::skills::parse(def.skill_source, "builtin");
        let Ok(pack) = pack else { continue };
        ui.container(
            Style::row()
                .w_fill()
                .p(14)
                .gap(12)
                .items_center()
                .bg(theme.surface)
                .border(1, theme.border)
                .rounded(14)
                .shadow(8, 2, card_shadow(&theme)),
        )
        .children(|ui| {
            ui_kit::icon_tile(ui, IconName::Sparkle, 36.0, true);
            ui.column().gap(2).layout_priority(1.0).children(|ui| {
                ui.row().gap(8).items_center().children(|ui| {
                    ui.text(&pack.pack.skill_meta.skill_name).font_bold();
                    ui.badge(&pack.pack.skill_meta.skill_category).tone(cpui::Tone::Accent);
                });
                ui.text(&pack.pack.skill_meta.when_to_use).muted().text_sm().truncate();
            });
            ui.spacer();
            ui.badge(format!("{} 份附件", def.references.len()));
        });
    }
}
