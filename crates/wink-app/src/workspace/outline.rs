//! 大纲与节拍：全书大纲、时间线节拍。

use cpui::{IconName, Ui};

use wink_core::Id;
use wink_core::model::ChapterKind;

use crate::button::{ButtonLook, ButtonSpec, button};
use crate::text;
use crate::ui_kit;

use super::Workspace;
use super::detail_kit::{detail_header, detail_section, entity_card};

/// 时间线节拍列表。
pub(super) fn beats_list(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    if button(
        ui,
        "beat-create",
        ButtonSpec::new("新建节拍")
            .look(ButtonLook::Outline)
            .icon(IconName::Plus)
            .fill_width(),
    ) && let Ok(beat) = workspace.db.create_beat("新时点", "")
    {
        workspace.reload();
        if let Some(fresh) = workspace.beats.iter_mut().find(|b| b.id == beat.id) {
            fresh.sort_order = beat.sort_order;
        }
    }
    if workspace.beats.is_empty() {
        ui.text("还没有节拍。").muted().text_sm().mx(4);
        return;
    }
    for beat in &workspace.beats {
        entity_card(
            ui,
            &beat.beat_timepoint,
            &text::excerpt(&beat.beat_goal, 40),
            None,
            |_| {},
        );
    }
}

/// 全书大纲详情。
pub(super) fn outline_detail(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let mut changed = false;
    let mut add_beat = false;
    let beats = workspace.beats.clone();
    ui.scroll().fill().p(20).gap(14).children(|ui| {
        detail_header(
            ui,
            IconName::ListTree,
            "全书大纲",
            "核心前提、主线目标、冲突、赌注与结局兑现",
            |_| {},
        );
        detail_section(ui, "故事骨架", "写清楚这部书要讲什么", |ui| {
            ui.form().children(|ui| {
                ui.field("核心前提").children(|ui| {
                    changed |= ui
                        .textarea(&mut workspace.outline.outline_premise)
                        .max_rows(3)
                        .response()
                        .changed()
                });
                ui.field("主线目标").children(|ui| {
                    changed |= ui
                        .textarea(&mut workspace.outline.outline_goal)
                        .max_rows(3)
                        .response()
                        .changed()
                });
                ui.field("核心冲突").children(|ui| {
                    changed |= ui
                        .textarea(&mut workspace.outline.outline_conflict)
                        .max_rows(3)
                        .response()
                        .changed()
                });
                ui.field("赌注").children(|ui| {
                    changed |= ui
                        .textarea(&mut workspace.outline.outline_stakes)
                        .max_rows(3)
                        .response()
                        .changed()
                });
                ui.field("结局兑现").children(|ui| {
                    changed |= ui
                        .textarea(&mut workspace.outline.outline_payoff)
                        .max_rows(3)
                        .response()
                        .changed()
                });
                ui.field("备注").children(|ui| {
                    changed |= ui
                        .textarea(&mut workspace.outline.remark)
                        .max_rows(4)
                        .response()
                        .changed()
                });
            });
        });
        if changed {
            let _ = workspace.db.save_outline(&workspace.outline);
        }
        detail_section(ui, "时间线节拍", "按时间顺序列出关键节点", |ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(format!("共 {} 个节拍", beats.len())).muted().text_sm();
                ui.spacer();
                if button(
                    ui,
                    "beat-add",
                    ButtonSpec::new("添加节拍")
                        .look(ButtonLook::Outline)
                        .icon(IconName::Plus),
                ) {
                    add_beat = true;
                }
            });
            let chapter_options: Vec<(Option<Id>, String)> = std::iter::once((None, "（未关联）".to_owned()))
                .chain(
                    workspace
                        .chapters
                        .iter()
                        .filter(|c| c.chapter_kind != ChapterKind::Volume)
                        .map(|c| (Some(c.id), c.chapter_title.clone())),
                )
                .collect();
            for index in 0..workspace.beats.len() {
                let mut beat = workspace.beats[index].clone();
                let mut beat_changed = false;
                ui.container(
                    cpui::Style::column()
                        .w_fill()
                        .p(12)
                        .gap(8)
                        .bg(ui.theme().background)
                        .border(1, ui.theme().border)
                        .rounded(12),
                )
                .children(|ui| {
                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.text("时点").muted().text_sm();
                        beat_changed |= ui.text_input(&mut beat.beat_timepoint).w_fill().response().changed();
                        ui.text("章数").muted().text_sm();
                        beat_changed |= ui
                            .number_input(&mut beat.estimated_chapters, 0..=999)
                            .w(80)
                            .response()
                            .changed();
                    });
                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.text("目标").muted().text_sm();
                        beat_changed |= ui.text_input(&mut beat.beat_goal).w_fill().response().changed();
                    });
                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.text("障碍").muted().text_sm();
                        beat_changed |= ui.text_input(&mut beat.beat_obstacle).w_fill().response().changed();
                    });
                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.text("结果").muted().text_sm();
                        beat_changed |= ui.text_input(&mut beat.beat_result).w_fill().response().changed();
                    });
                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.text("章节").muted().text_sm();
                        beat_changed |= ui
                            .select(&mut beat.chapter_id, &chapter_options)
                            .w_fill()
                            .response()
                            .changed();
                        if button(ui, "beat-delete", ButtonSpec::new("删除").look(ButtonLook::Danger)) {
                            workspace.pending_delete = Some(crate::DeleteAction::Beat(beat.id));
                        }
                    });
                });
                if beat_changed {
                    let _ = workspace.db.update_beat(&beat);
                    workspace.beats[index] = beat;
                }
            }
        });
    });
    if add_beat {
        let _ = workspace.db.create_beat("新时点", "");
        workspace.reload();
    }
    let _ = ui_kit::logo_bitmap;
}
