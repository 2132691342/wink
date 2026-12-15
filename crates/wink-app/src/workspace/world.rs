//! 设定：物品、势力、地点等实体的列表与详情。

use cpui::{IconName, Ui};

use wink_core::model::EntityKind;

use crate::button::{ButtonLook, ButtonSpec, button};
use crate::ui_kit;

use super::Workspace;
use super::detail_kit::{detail_header, detail_section};

/// 实体列表。
pub(super) fn entity_list(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let kinds: Vec<(EntityKind, &str)> = EntityKind::ALL
        .into_iter()
        .filter(|k| *k != EntityKind::Character)
        .map(|k| (k, k.label()))
        .collect();
    ui.select(&mut workspace.entity_kind, &kinds).w_fill();
    if button(
        ui,
        "entity-create",
        ButtonSpec::new("新建设定")
            .look(ButtonLook::Outline)
            .icon(IconName::Plus)
            .fill_width(),
    ) {
        match workspace.db.create_entity(workspace.entity_kind, "新设定") {
            Ok(entity) => {
                workspace.reload();
                workspace.entity = Some(entity.id);
            }
            Err(error) => workspace.save_error = Some(format!("新建设定失败：{error}")),
        }
    }
    let mut selected = workspace.entity;
    let mut removed = None;
    for entity in workspace
        .entities
        .iter()
        .filter(|entity| entity.entity_kind == workspace.entity_kind)
    {
        ui.key(entity.id, |ui| {
            ui.row().w_fill().gap(4).items_center().children(|ui| {
                let mut pick = workspace.entity;
                if ui
                    .sidebar_item(&mut pick, Some(entity.id), &entity.entity_name)
                    .icon(IconName::Tag)
                    .clicked()
                {
                    selected = Some(entity.id);
                }
                if button(
                    ui,
                    "entity-delete",
                    ButtonSpec::new("删除设定")
                        .icon(IconName::Trash)
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .tooltip("删除设定"),
                ) {
                    removed = Some(entity.id);
                }
            });
        });
    }
    if workspace
        .entities
        .iter()
        .filter(|entity| entity.entity_kind == workspace.entity_kind)
        .count()
        == 0
    {
        ui.text("这个分类下还没有设定。").muted().text_sm().mx(4);
    }
    if let Some(id) = removed {
        workspace.pending_delete = Some(crate::DeleteAction::Entity(id));
    }
    workspace.entity = selected;
}

/// 实体详情。
pub(super) fn entity_detail(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let Some(index) = workspace
        .entity
        .and_then(|id| workspace.entities.iter().position(|e| e.id == id))
    else {
        ui_kit::empty_state(
            ui,
            IconName::Globe,
            "没有选中设定",
            "在左侧选一项，或者新建一个。",
            |_| {},
        );
        return;
    };
    let mut entity = workspace.entities[index].clone();
    let mut changed = false;
    let mut tags = entity.entity_tags.join(", ");
    ui.scroll().fill().p(20).gap(14).children(|ui| {
        detail_header(
            ui,
            IconName::Tag,
            &entity.entity_name,
            &format!("{} · {}", entity.entity_kind.label(), entity.entity_summary),
            |_| {},
        );
        detail_section(ui, "设定内容", "名称、摘要与详细设定", |ui| {
            ui.form().children(|ui| {
                ui.field("名称")
                    .children(|ui| changed |= ui.text_input(&mut entity.entity_name).response().changed());
                ui.field("一句话摘要")
                    .children(|ui| changed |= ui.text_input(&mut entity.entity_summary).response().changed());
                ui.field("标签（逗号分隔）")
                    .children(|ui| changed |= ui.text_input(&mut tags).response().changed());
                ui.field("详细设定")
                    .children(|ui| changed |= ui.textarea(&mut entity.entity_detail).max_rows(12).response().changed());
            });
        });
    });
    if changed {
        entity.entity_tags = wink_core::split_list(&tags);
        let _ = workspace.db.update_entity(&entity);
        workspace.reload();
    }
}
