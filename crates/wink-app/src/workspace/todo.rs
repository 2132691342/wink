//! 创作待办：三列看板（待办 / 进行中 / 已完成），可以直接改状态。

use cpui::{IconName, Style, Ui};
use wink_core::model::{Task, TaskSource, TaskStatus};

use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};
use crate::theme::{accent_tint, card_shadow};
use crate::ui_kit;

use super::Workspace;
use super::detail_kit::detail_header;

/// 左侧导航里的待办速览：还没做完的有几条。
pub(super) fn todo_list(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let tasks = workspace.db.tasks().unwrap_or_default();
    let open = tasks.iter().filter(|task| task.task_status != TaskStatus::Done).count();
    ui.column()
        .w_fill()
        .p(10)
        .gap(6)
        .bg(theme.background)
        .rounded(10)
        .children(|ui| {
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                ui.icon(IconName::SquareCheck).size(14).text_color(theme.accent);
                ui.text(format!("未完成 {open} 条")).text_sm().font_bold();
            });
            ui.text(format!("共 {} 条待办", tasks.len())).muted().text_sm();
        });
}

/// 待办看板的主区。
pub(super) fn todo_detail(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui.column().fill().p(20).gap(14).children(|ui| {
        detail_header(
            ui,
            IconName::SquareCheck,
            "创作待办",
            "想写但还没写的都放这儿，点一下状态就能挪到下一列。",
            |_| {},
        );
        ui.container(
            Style::row()
                .w_fill()
                .p(10)
                .gap(8)
                .items_center()
                .bg(theme.surface)
                .border(1, theme.border)
                .rounded(12),
        )
        .children(|ui| {
            let input = ui
                .text_input(&mut workspace.new_task)
                .placeholder("要做什么？比如：把第三章的钩子改狠一点")
                .w_fill();
            let submitted = input.submitted();
            let empty = workspace.new_task.trim().is_empty();
            let spec = ButtonSpec::new("添加")
                .icon(IconName::Plus)
                .look(ButtonLook::Outline)
                .disabled(empty);
            if (button(ui, "task-add", spec) || submitted)
                && !empty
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
            ui_kit::empty_state(
                ui,
                IconName::SquareCheck,
                "还没有待办",
                "上面写一句要做什么，添加进来。",
                |_| {},
            );
            return;
        }

        ui.row().w_fill().gap(12).items_stretch().children(|ui| {
            for status in TaskStatus::ALL {
                let column: Vec<Task> = tasks
                    .iter()
                    .filter(|task| task.task_status == status)
                    .cloned()
                    .collect();
                ui.container(
                    Style::column()
                        .w_fill()
                        .gap(8)
                        .p(12)
                        .bg(theme.background)
                        .border(1, theme.border)
                        .rounded(14),
                )
                .children(|ui| {
                    ui.row().w_fill().gap(6).items_center().children(|ui| {
                        let (tone, label) = status_header(status);
                        ui.badge(label).tone(tone);
                        ui.spacer();
                        ui.spacer();
                        ui.text(column.len().to_string()).muted().text_sm().tabular_nums(true);
                    });
                    for task in &column {
                        todo_row(workspace, task, ui);
                    }
                    if column.is_empty() {
                        ui.text("空").muted().text_sm().mx(2);
                    }
                });
            }
        });
    });
    let _ = accent_tint(&theme);
}

/// 列头的徽标配色与短标签。
fn status_header(status: TaskStatus) -> (cpui::Tone, &'static str) {
    match status {
        TaskStatus::Todo => (cpui::Tone::Neutral, "待办"),
        TaskStatus::Doing => (cpui::Tone::Accent, "进行中"),
        TaskStatus::Done => (cpui::Tone::Success, "已完成"),
    }
}

/// 一条待办：标题、来源、状态按钮与删除。
fn todo_row(workspace: &mut Workspace, task: &Task, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let mut moved = None;
    let mut removed = false;
    ui.container(
        Style::column()
            .w_fill()
            .p(10)
            .gap(6)
            .bg(theme.surface)
            .border(1, theme.border)
            .rounded(10)
            .shadow(6, 1, card_shadow(&theme)),
    )
    .children(|ui| {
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
