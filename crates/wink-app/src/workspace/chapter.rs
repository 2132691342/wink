//! 章节树：导航栏、卷与章的展开、新建与删除。

use cpui::{IconName, Ui};

use wink_core::Id;
use wink_core::model::{Chapter, ChapterKind, ChapterStatus};

use crate::button::{ButtonLook, ButtonSpec, button};

use super::Workspace;
use super::character::character_list;
use super::document::document_list;
use super::foreshadow::foreshadow_list;
use super::outline::beats_list;
use super::skill::skill_list;
use super::state::Nav;
use super::todo::todo_list;
use super::world::entity_list;

pub(super) fn nav_bar(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui.column().fill().bg(theme.muted).children(|ui| {
        ui.column().p(10).gap(2).children(|ui| {
            ui.text(&workspace.work.work_title).font_bold().truncate();
            ui.text(format!(
                "{} 字 · {} 章",
                crate::text::format_words(workspace.work.word_count as usize),
                workspace
                    .chapters
                    .iter()
                    .filter(|c| c.chapter_kind != ChapterKind::Volume)
                    .count()
            ))
            .muted()
            .text_sm();
        });
        ui.row().px(8).gap(2).flex_wrap().children(|ui| {
            for nav in Nav::ALL {
                let selected = workspace.nav == nav;
                let look = if selected {
                    ButtonLook::Primary
                } else {
                    ButtonLook::Ghost
                };
                if button(
                    ui,
                    ("nav", nav.label()),
                    ButtonSpec::new(nav.label()).icon(nav.icon()).look(look),
                ) {
                    workspace.nav = nav;
                }
            }
        });
        ui.separator();
        ui.scroll().fill().p(8).gap(6).children(|ui| match workspace.nav {
            Nav::Chapters => chapter_tree(workspace, ui),
            Nav::Characters => character_list(workspace, ui),
            Nav::World => entity_list(workspace, ui),
            Nav::Foreshadowing => foreshadow_list(workspace, ui),
            Nav::Outline => beats_list(workspace, ui),
            Nav::Documents => document_list(workspace, ui),
            Nav::Skills => skill_list(workspace, ui),
            Nav::Todo => todo_list(workspace, ui),
        });
    });
}

fn chapter_tree(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let mut open = None;
    let mut create = None;
    let mut delete = None;
    let volumes: Vec<Chapter> = workspace
        .chapters
        .iter()
        .filter(|c| c.chapter_kind == ChapterKind::Volume)
        .cloned()
        .collect();
    let loose: Vec<Chapter> = workspace
        .chapters
        .iter()
        .filter(|c| c.parent_id.is_none() && c.chapter_kind != ChapterKind::Volume)
        .cloned()
        .collect();
    let current = workspace.current.as_ref().map(|chapter| chapter.id);

    ui.row().w_fill().gap(6).children(|ui| {
        ui.text_input(&mut workspace.new_chapter)
            .placeholder("新章节标题")
            .w_fill();
        let empty = workspace.new_chapter.trim().is_empty();
        if button(
            ui,
            "chapter-add",
            ButtonSpec::new("添加").look(ButtonLook::Outline).disabled(empty),
        ) {
            create = Some(workspace.new_chapter.trim().to_owned());
        }
    });

    // 一棵空树：告诉新手从哪开始，而不是留一片空白。
    if workspace.chapters.is_empty() {
        ui.column().w_fill().gap(6).px(4).py(12).children(|ui| {
            ui.text("还没有章节").font_bold().text_sm();
            ui.text("在上面写个标题，回车就建好第一章。").muted().text_sm();
        });
        return;
    }

    for volume in &volumes {
        let open_now = workspace.expanded.contains(&volume.id);
        ui.key(volume.id, |ui| {
            ui.row()
                .w_fill()
                .gap(4)
                .items_center()
                .px(4)
                .py(3)
                .rounded_md()
                .hover(|s| s.bg(theme.surface))
                .children(|ui| {
                    let icon = if open_now {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    };
                    let label = if open_now { "收起" } else { "展开" };
                    if button(
                        ui,
                        "volume-toggle",
                        ButtonSpec::new(label)
                            .icon(icon)
                            .look(ButtonLook::Ghost)
                            .icon_only()
                            .tooltip(label),
                    ) {
                        if open_now {
                            workspace.expanded.remove(&volume.id);
                        } else {
                            workspace.expanded.insert(volume.id);
                        }
                    }
                    ui.text(&volume.chapter_title)
                        .font_bold()
                        .truncate()
                        .layout_priority(1.0);
                    let count = workspace
                        .chapters
                        .iter()
                        .filter(|c| c.parent_id == Some(volume.id))
                        .count();
                    ui.text(count.to_string()).muted().text_sm();
                    if button(
                        ui,
                        "volume-delete",
                        ButtonSpec::new("删除这一卷")
                            .icon(IconName::Trash)
                            .look(ButtonLook::Ghost)
                            .icon_only()
                            .tooltip("删除这一卷"),
                    ) {
                        delete = Some(volume.id);
                    }
                });
        });
        if open_now {
            for chapter in workspace.chapters.iter().filter(|c| c.parent_id == Some(volume.id)) {
                chapter_row(ui, chapter, current, &mut open, &mut delete);
            }
        }
    }
    for chapter in &loose {
        chapter_row(ui, chapter, current, &mut open, &mut delete);
    }
    if let Some(title) = create {
        // 卷为空时先垫一个默认卷，再把手上的标题建成章：
        // 新手输入「第一章」就该得到一章，而不是一个叫「第一章」的卷。
        let mut parent = volumes.last().map(|volume| volume.id);
        if parent.is_none() {
            match workspace.db.create_chapter(None, ChapterKind::Volume, "正文", None) {
                Ok(volume) => {
                    workspace.expanded.insert(volume.id);
                    parent = Some(volume.id);
                }
                Err(error) => {
                    workspace.save_error = Some(format!("新建卷失败：{error}"));
                    return;
                }
            }
        }
        match workspace.db.create_chapter(parent, ChapterKind::Chapter, &title, None) {
            Ok(chapter) => {
                workspace.new_chapter.clear();
                workspace.reload();
                workspace.open_chapter(chapter.id);
            }
            Err(error) => workspace.save_error = Some(format!("新建章节失败：{error}")),
        }
    }
    if let Some(id) = delete {
        // 删卷会连带删掉卷内全部章节，删之前必须问一声。
        let child_count = workspace.chapters.iter().filter(|c| c.parent_id == Some(id)).count();
        let is_volume = workspace
            .chapters
            .iter()
            .any(|c| c.id == id && c.chapter_kind == ChapterKind::Volume);
        if is_volume && child_count > 0 {
            workspace.pending_delete = Some(crate::DeleteAction::Chapter(id));
            workspace.delete_note = Some(format!("这一卷里还有 {child_count} 章，会一起删掉。"));
        } else {
            workspace.pending_delete = Some(crate::DeleteAction::Chapter(id));
        }
    }
    if let Some(id) = open {
        if workspace.dirty() {
            // 切换章节前先把未保存的正文落盘，否则编辑器的草稿会被新章节覆盖。
            workspace.want_save = true;
        }
        workspace.open_chapter(id);
    }
}

fn chapter_row(
    ui: &mut Ui<'_>,
    chapter: &Chapter,
    current: Option<Id>,
    open: &mut Option<Id>,
    delete: &mut Option<Id>,
) {
    let theme = ui.theme();
    let selected = current == Some(chapter.id);
    ui.key(chapter.id, |ui| {
        let background = if selected { theme.background } else { theme.muted };
        let row = ui
            .row()
            .w_fill()
            .gap(4)
            .items_center()
            .pl(24)
            .pr(4)
            .py(3)
            .rounded_md()
            .bg(background);
        let row = row.hover(|s| s.bg(theme.surface));
        let (_, response) = row.children_with_response(|ui| {
            let icon = match chapter.chapter_status {
                ChapterStatus::Done => IconName::Check,
                ChapterStatus::Draft => IconName::Edit,
                ChapterStatus::Outline => IconName::List,
            };
            ui.icon(icon).size(14).text_color(theme.muted_foreground);
            ui.text(&chapter.chapter_title).truncate().layout_priority(1.0);
            ui.text(chapter.word_count.to_string())
                .muted()
                .text_sm()
                .tabular_nums(true);
            if button(
                ui,
                "chapter-delete",
                ButtonSpec::new("删除章节")
                    .icon(IconName::Trash)
                    .look(ButtonLook::Ghost)
                    .icon_only()
                    .tooltip("删除章节"),
            ) {
                *delete = Some(chapter.id);
            }
        });
        if response.clicked() {
            *open = Some(chapter.id);
        }
    });
}
