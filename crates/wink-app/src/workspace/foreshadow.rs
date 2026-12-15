//! 伏笔：左侧的伏笔列表与主区的铺垫、兑现。

use cpui::{IconName, Ui};

use wink_core::Id;
use wink_core::model::ChapterKind;

use crate::button::{ButtonLook, ButtonSpec, button};
use crate::ui_kit;

use super::Workspace;
use super::detail_kit::{detail_header, detail_section};

/// 伏笔列表。
pub(super) fn foreshadow_list(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    if button(
        ui,
        "foreshadow-create",
        ButtonSpec::new("新建伏笔")
            .look(ButtonLook::Outline)
            .icon(IconName::Plus)
            .fill_width(),
    ) {
        match workspace.db.create_foreshadowing("新伏笔", "") {
            Ok(item) => {
                workspace.reload();
                workspace.foreshadowing = Some(item.id);
            }
            Err(error) => workspace.save_error = Some(format!("新建伏笔失败：{error}")),
        }
    }
    if workspace.foreshadowings.is_empty() {
        ui.text("还没有伏笔。").muted().text_sm().mx(4);
        return;
    }
    let mut selected = workspace.foreshadowing;
    let mut removed = None;
    for item in &workspace.foreshadowings {
        ui.key(item.id, |ui| {
            ui.row().w_fill().gap(4).items_center().children(|ui| {
                let mut pick = workspace.foreshadowing;
                if ui
                    .sidebar_item(&mut pick, Some(item.id), &item.foreshadow_title)
                    .icon(IconName::Pin)
                    .badge(item.foreshadow_status.label())
                    .clicked()
                {
                    selected = Some(item.id);
                }
                if button(
                    ui,
                    "foreshadow-delete",
                    ButtonSpec::new("删除伏笔")
                        .icon(IconName::Trash)
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .tooltip("删除伏笔"),
                ) {
                    removed = Some(item.id);
                }
            });
        });
    }
    if let Some(id) = removed {
        workspace.pending_delete = Some(crate::DeleteAction::Foreshadowing(id));
    }
    workspace.foreshadowing = selected;
}

/// 伏笔详情。
pub(super) fn foreshadow_detail(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let Some(index) = workspace
        .foreshadowing
        .and_then(|id| workspace.foreshadowings.iter().position(|f| f.id == id))
    else {
        ui_kit::empty_state(
            ui,
            IconName::Pin,
            "没有选中伏笔",
            "在左侧选一条，或者新建一条。",
            |_| {},
        );
        return;
    };
    let mut item = workspace.foreshadowings[index].clone();
    let mut changed = false;
    let chapter_options: Vec<(Option<Id>, String)> = std::iter::once((None, "（未指定）".to_owned()))
        .chain(
            workspace
                .chapters
                .iter()
                .filter(|c| c.chapter_kind != ChapterKind::Volume)
                .map(|c| (Some(c.id), c.chapter_title.clone())),
        )
        .collect();
    ui.scroll().fill().p(20).gap(14).children(|ui| {
        detail_header(
            ui,
            IconName::Pin,
            &item.foreshadow_title,
            &format!("状态：{}", item.foreshadow_status.label()),
            |_| {},
        );
        detail_section(ui, "伏笔账本", "铺垫与兑现", |ui| {
            ui.form().children(|ui| {
                ui.field("名称")
                    .children(|ui| changed |= ui.text_input(&mut item.foreshadow_title).response().changed());
                ui.field("状态").children(|ui| {
                    let options: Vec<(wink_core::model::ForeshadowStatus, &str)> =
                        wink_core::model::ForeshadowStatus::ALL
                            .into_iter()
                            .map(|s| (s, s.label()))
                            .collect();
                    changed |= ui
                        .select(&mut item.foreshadow_status, &options)
                        .w_fill()
                        .response()
                        .changed();
                });
                ui.field("铺垫内容")
                    .children(|ui| changed |= ui.textarea(&mut item.foreshadow_setup).max_rows(5).response().changed());
                ui.field("铺垫章节").children(|ui| {
                    changed |= ui
                        .select(&mut item.setup_chapter_id, &chapter_options)
                        .w_fill()
                        .response()
                        .changed()
                });
                ui.field("兑现内容").children(|ui| {
                    changed |= ui
                        .textarea(&mut item.foreshadow_payoff)
                        .max_rows(5)
                        .response()
                        .changed()
                });
                ui.field("兑现章节").children(|ui| {
                    changed |= ui
                        .select(&mut item.payoff_chapter_id, &chapter_options)
                        .w_fill()
                        .response()
                        .changed()
                });
                ui.field("备注")
                    .children(|ui| changed |= ui.textarea(&mut item.remark).max_rows(3).response().changed());
            });
        });
    });
    if changed {
        let _ = workspace.db.update_foreshadowing(&item);
        workspace.reload();
    }
}
