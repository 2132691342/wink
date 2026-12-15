//! 技能：从 Git 仓库或本地目录导入技能包，以及内置技能列表。

use cpui::Ui;

use wink_agent::builtin;

use crate::Wink;
use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};

pub(super) fn skills(app: &mut Wink, ui: &mut Ui<'_>) {
    ui.title("技能");
    ui.text(
        "技能（AgentSkill）把写作方法沉淀成可调用的规则：SKILL.md 加 references/ 附件。内置技能随每部作品自动安装。",
    )
    .muted();
    ui.card().gap(8).children(|ui| {
        ui.heading("从 Git 仓库导入");
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text_input(&mut app.settings.skill_repo)
                .placeholder("https://github.com/owner/name")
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

    ui.heading("内置技能");
    for def in builtin::skills() {
        let pack = wink_agent::skills::parse(def.skill_source, "builtin");
        let Ok(pack) = pack else { continue };
        ui.card().gap(4).children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(&pack.pack.skill_meta.skill_name).font_bold();
                ui.badge(&pack.pack.skill_meta.skill_category);
                ui.spacer();
                ui.text(format!("{} 份附件", def.references.len())).muted().text_sm();
            });
            ui.text(&pack.pack.skill_meta.when_to_use).muted().text_sm();
        });
    }
}
