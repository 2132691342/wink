//! 小说工作区：章节树、编辑器、人物、设定、伏笔、大纲、文档、AI 面板。
//!
//! 布局从左到右：导航、主区（当前导航项的内容）、AI 面板（对话）。

mod ai_panel;
mod chapter;
mod character;
mod document;
mod editor;
mod export;
mod foreshadow;
mod history;
mod outline;
mod skill;
mod state;
mod todo;
mod world;

use cpui::Ui;

use crate::Wink;

use ai_panel::ai_panel;
use chapter::nav_bar;
use editor::main_area;
use export::export_dialog;
use history::history_dialog;
pub use state::{Nav, Workspace};

#[cfg(test)]
mod tests;

/// 画出工作区：导航、主区、AI 面板。
///
/// 工作区在绘制期间从 `Wink` 里取出来（`App::ui` 每帧都要完整地借用 `Wink`），
/// 画完再放回去。
pub fn show(app: &mut Wink, ui: &mut Ui<'_>) {
    let Some(mut workspace) = app.workspace.take() else {
        return;
    };
    let mut nav_width = workspace.nav_width;
    let mut ai_width = workspace.ai_width;
    let show_ai = workspace.show_ai;
    ui.row().fill().items_stretch().children(|ui| {
        ui.resizable(&mut nav_width)
            .min(180.0)
            .max(420.0)
            .first(|ui| nav_bar(&mut workspace, ui))
            .second(|ui| {
                if show_ai {
                    ui.resizable(&mut ai_width)
                        .size_second()
                        .min(280.0)
                        .max(640.0)
                        .min_rest(360.0)
                        .first(|ui| main_area(&mut workspace, ui))
                        .second(|ui| ai_panel(&mut workspace, ui));
                } else {
                    main_area(&mut workspace, ui);
                }
            });
    });
    workspace.nav_width = nav_width;
    workspace.ai_width = ai_width;
    workspace.show_ai = show_ai;
    export_dialog(&mut workspace, ui);
    history_dialog(&mut workspace, ui);
    if workspace.want_save {
        workspace.want_save = false;
        if workspace.save_chapter(&app.store) {
            workspace.reload();
        }
    }
    app.workspace = Some(workspace);
}
