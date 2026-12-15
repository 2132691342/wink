//! 设定与素材文档：左侧的文档树与主区的文档正文。

use cpui::{IconName, Ui};

use crate::button::{ButtonLook, ButtonSpec, button};
use crate::ui_kit;

use super::Workspace;
use super::detail_kit::detail_header;

/// 文档列表。
pub(super) fn document_list(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    if button(
        ui,
        "document-create",
        ButtonSpec::new("新建文档")
            .look(ButtonLook::Outline)
            .icon(IconName::FilePlus)
            .fill_width(),
    ) {
        match workspace.db.create_document(None, false, "新文档") {
            Ok(document) => {
                workspace.reload();
                workspace.document = Some(document.id);
            }
            Err(error) => workspace.save_error = Some(format!("新建文档失败：{error}")),
        }
    }
    if workspace.documents.is_empty() {
        ui.text("还没有文档。").muted().text_sm().mx(4);
        return;
    }
    let mut selected = workspace.document;
    let mut removed = None;
    for document in &workspace.documents {
        ui.key(document.id, |ui| {
            ui.row().w_fill().gap(4).items_center().children(|ui| {
                let mut pick = workspace.document;
                let icon = if document.is_folder {
                    IconName::Folder
                } else {
                    IconName::FileText
                };
                if ui
                    .sidebar_item(&mut pick, Some(document.id), &document.document_title)
                    .icon(icon)
                    .clicked()
                {
                    selected = Some(document.id);
                }
                if button(
                    ui,
                    "document-delete",
                    ButtonSpec::new("删除文档")
                        .icon(IconName::Trash)
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .tooltip("删除文档"),
                ) {
                    removed = Some(document.id);
                }
            });
        });
    }
    if let Some(id) = removed {
        workspace.pending_delete = Some(crate::DeleteAction::Document(id));
        workspace.document = None;
        workspace.reload();
    }
    workspace.document = selected;
}

/// 文档正文详情。
pub(super) fn document_detail(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let Some(index) = workspace
        .document
        .and_then(|id| workspace.documents.iter().position(|d| d.id == id))
    else {
        ui_kit::empty_state(
            ui,
            IconName::FileText,
            "没有选中文档",
            "在左侧选一篇，或者新建一篇。",
            |_| {},
        );
        return;
    };
    let mut document = workspace.documents[index].clone();
    let mut changed = false;
    let theme = ui.theme();
    ui.column().fill().p(20).gap(12).children(|ui| {
        detail_header(ui, IconName::FileText, &document.document_title, "设定与素材", |_| {});
        ui.container(
            cpui::Style::column()
                .fill()
                .p(20)
                .gap(10)
                .bg(theme.surface)
                .border(1, theme.border)
                .rounded(14),
        )
        .children(|ui| {
            if ui
                .text_input(&mut document.document_title)
                .unframed()
                .large()
                .w_fill()
                .changed()
            {
                changed = true;
            }
            ui.separator();
            if ui.textarea(&mut document.document_content).h_fill().w_fill().changed() {
                changed = true;
            }
        });
    });
    if changed {
        let _ = workspace.db.update_document(&document);
        workspace.reload();
    }
}
