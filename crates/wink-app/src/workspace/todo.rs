//! 创作待办：三列看板（待办 / 进行中 / 已完成），可以直接改状态。

use cpui::Ui;
use wink_core::model::{Task, TaskSource, TaskStatus};

use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};

use super::Workspace;

/// 左侧导航里的待办速览：还没做完的有几条。
pub(super) fn todo_list(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let tasks = workspace.db.tasks().unwrap_or_default();
    let open = tasks.iter().filter(|task| task.task_status != TaskStatus::Done).count();
    ui.row()
        .w_fill()
        .gap(6)
        .items_center()
        .px(4)
        .py(3)
        .rounded_md()
        .hover(|s| s.bg(theme.surface))
        .children(|ui| {
            ui.text(format!("未完成 {open} 条")).text_sm();
        });
}

/// 待办看板的主区。
pub(super) fn todo_detail(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui.title("创作待办");
    ui.text("想写但还没写的，都放这儿。点一下状态就能挪到下一列。")
        .muted()
        .text_sm();

    // 新建一条。
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text_input(&mut workspace.new_task)
            .placeholder("要做什么？")
            .w_fill();
        let empty = workspace.new_task.trim().is_empty();
        let spec = ButtonSpec::new("添加").look(ButtonLook::Outline).disabled(empty);
        if button(ui, "task-add", spec)
            && workspace
                .db
                .create_task(workspace.new_task.trim(), TaskSource::Manual)
                .is_ok()
        {
            workspace.new_task.clear();
            workspace.reload();
        }
    });

    let tasks = workspace.db.tasks().unwrap_or_default();
    if tasks.is_empty() {
        ui.empty("还没有待办").description("上面写一句要做什么，添加进来。");
        return;
    }

    ui.row().w_fill().gap(12).items_stretch().children(|ui| {
        for status in TaskStatus::ALL {
            let column: Vec<Task> = tasks
                .iter()
                .filter(|task| task.task_status == status)
                .cloned()
                .collect();
            ui.column()
                .w_fill()
                .gap(6)
                .p(10)
                .bg(theme.muted)
                .rounded_lg()
                .children(|ui| {
                    ui.row().w_fill().gap(6).items_center().children(|ui| {
                        ui.text(status.label()).font_bold();
                        ui.badge(column.len().to_string());
                    });
                    for task in &column {
                        todo_row(workspace, task, ui);
                    }
                });
        }
    });
}

/// 一条待办：标题、来源、状态按钮与删除。
fn todo_row(workspace: &mut Workspace, task: &Task, ui: &mut Ui<'_>) {
    let mut moved = None;
    let mut removed = false;
    ui.card().gap(4).children(|ui| {
        ui.text(&task.task_title).text_sm();
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            if !task.task_source.label().is_empty() {
                ui.badge(task.task_source.label());
            }
            ui.spacer();
            // 只给「下一步」和「退回」两个动作：一排箭头会让人以为要一路点下去。
            if let Some((label, next)) = next_step(task.task_status) {
                let spec = ButtonSpec::new(label).look(ButtonLook::Ghost).size(ButtonSize::Small);
                if button(ui, ("task-next", task.id), spec) {
                    moved = Some(next);
                }
            }
            if let Some((label, back)) = step_back(task.task_status) {
                let spec = ButtonSpec::new(label).look(ButtonLook::Ghost).size(ButtonSize::Small);
                if button(ui, ("task-back", task.id), spec) {
                    moved = Some(back);
                }
            }
            if button(
                ui,
                ("task-delete", task.id),
                ButtonSpec::new("删除")
                    .icon(cpui::IconName::Trash)
                    .look(ButtonLook::Ghost)
                    .icon_only()
                    .size(ButtonSize::Small),
            ) {
                removed = true;
            }
        });
    });
    if let Some(status) = moved {
        let _ = workspace.db.set_task_status(task.id, status);
        workspace.reload();
    }
    if removed {
        workspace.pending_delete = Some(crate::DeleteAction::Task(task.id));
    }
}

/// 往前推一步的动作名与目标状态：待办 → 开始，进行中 → 完成，已关闭没有下一步。
fn next_step(status: TaskStatus) -> Option<(&'static str, TaskStatus)> {
    match status {
        TaskStatus::Todo => Some(("开始", TaskStatus::Doing)),
        TaskStatus::Doing => Some(("完成", TaskStatus::Done)),
        TaskStatus::Done => None,
    }
}

/// 往后退一步的动作名与目标状态：进行中可以退回，已关闭可以重开。
fn step_back(status: TaskStatus) -> Option<(&'static str, TaskStatus)> {
    match status {
        TaskStatus::Todo => None,
        TaskStatus::Doing => Some(("退回", TaskStatus::Todo)),
        TaskStatus::Done => Some(("重开", TaskStatus::Doing)),
    }
}
