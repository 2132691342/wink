//! 章节树：导航栏、卷与章的展开、新建与删除。

use cpui::{Color, IconName, Style, Ui};

use wink_core::Id;
use wink_core::model::{Chapter, ChapterKind, ChapterStatus};

use crate::button::{ButtonLook, ButtonSpec, button};
use crate::theme::accent_tint;
use crate::ui_kit;

use super::Workspace;
use super::character::character_list;
use super::document::document_list;
use super::foreshadow::foreshadow_list;
use super::outline::beats_list;
use super::skill::skill_list;
use super::state::Nav;
use super::todo::todo_list;
use super::workflow::workflow_list;
use super::world::entity_list;

/// 工作区左侧导航栏与章节树。
pub(super) fn nav_bar(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui.column()
        .fill()
        .bg(theme.surface)
        .border(1, theme.border)
        .children(|ui| {
            work_header(workspace, ui);
            ui.column().px(10).py(8).gap(2).children(|ui| {
                for nav in Nav::ALL {
                    let selected = workspace.nav == nav;
                    if ui_kit::nav_row(
                        ui,
                        ("nav", nav.label()),
                        nav.icon(),
                        nav.label(),
                        selected,
                        nav_badge(workspace, nav),
                    ) {
                        workspace.nav = nav;
                    }
                }
            });
            ui.separator();
            ui.column().px(10).pt(4).pb(2).children(|ui| {
                ui.sidebar_label(nav_panel_title(workspace.nav));
            });
            ui.scroll()
                .fill()
                .px(10)
                .pb(10)
                .gap(6)
                .children(|ui| match workspace.nav {
                    Nav::Chapters => chapter_tree(workspace, ui),
                    Nav::Characters => character_list(workspace, ui),
                    Nav::World => entity_list(workspace, ui),
                    Nav::Foreshadowing => foreshadow_list(workspace, ui),
                    Nav::Outline => beats_list(workspace, ui),
                    Nav::Documents => document_list(workspace, ui),
                    Nav::Skills => skill_list(workspace, ui),
                    Nav::Workflow => workflow_list(workspace, ui),
                    Nav::Todo => todo_list(workspace, ui),
                });
        });
}

/// 侧栏顶部的作品信息卡：小封面、书名、字数章数与状态。
fn work_header(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let chapter_count = workspace
        .chapters
        .iter()
        .filter(|chapter| chapter.chapter_kind != ChapterKind::Volume)
        .count();
    ui.container(
        Style::column()
            .w_fill()
            .p(12)
            .gap(10)
            .bg(theme.background)
            .border(1, theme.border)
            .rounded(12),
    )
    .children(|ui| {
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            ui_kit::book_cover(ui, &workspace.work.work_title, 44.0, 60.0);
            ui.column().w_fill().gap(3).layout_priority(1.0).children(|ui| {
                ui.text(&workspace.work.work_title)
                    .font_bold()
                    .truncate()
                    .layout_priority(1.0);
                ui.text(format!(
                    "{} 字 · {} 章",
                    crate::text::format_words(workspace.work.word_count as usize),
                    chapter_count
                ))
                .muted()
                .text_sm();
                ui.badge(workspace.work.work_status.label())
                    .tone(workspace_status_tone(workspace));
            });
        });
    });
}

/// 作品状态的徽标配色。
fn workspace_status_tone(workspace: &Workspace) -> cpui::Tone {
    match workspace.work.work_status {
        wink_core::model::WorkStatus::Active => cpui::Tone::Success,
        wink_core::model::WorkStatus::Completed => cpui::Tone::Accent,
        wink_core::model::WorkStatus::Abandoned => cpui::Tone::Warning,
        _ => cpui::Tone::Neutral,
    }
}

/// 导航项右侧的计数徽标：章节数、人物数、待办数等。
fn nav_badge(workspace: &Workspace, nav: Nav) -> Option<String> {
    match nav {
        Nav::Chapters => {
            let count = workspace
                .chapters
                .iter()
                .filter(|chapter| chapter.chapter_kind != ChapterKind::Volume)
                .count();
            (count > 0).then(|| count.to_string())
        }
        Nav::Characters => (!workspace.characters.is_empty()).then(|| workspace.characters.len().to_string()),
        Nav::World => (!workspace.entities.is_empty()).then(|| workspace.entities.len().to_string()),
        Nav::Foreshadowing => {
            let open = workspace
                .foreshadowings
                .iter()
                .filter(|item| {
                    !matches!(
                        item.foreshadow_status,
                        wink_core::model::ForeshadowStatus::Paid | wink_core::model::ForeshadowStatus::Dropped
                    )
                })
                .count();
            (open > 0).then(|| open.to_string())
        }
        Nav::Outline => (!workspace.beats.is_empty()).then(|| workspace.beats.len().to_string()),
        Nav::Documents => (!workspace.documents.is_empty()).then(|| workspace.documents.len().to_string()),
        Nav::Skills => (!workspace.skills.is_empty()).then(|| workspace.skills.len().to_string()),
        Nav::Workflow => (!workspace.workflows.is_empty()).then(|| workspace.workflows.len().to_string()),
        Nav::Todo => {
            let open = workspace
                .db
                .tasks()
                .unwrap_or_default()
                .iter()
                .filter(|task| task.task_status != wink_core::model::TaskStatus::Done)
                .count();
            (open > 0).then(|| open.to_string())
        }
    }
}

/// 侧栏列表区的小标题。
fn nav_panel_title(nav: Nav) -> &'static str {
    match nav {
        Nav::Chapters => "章节目录",
        Nav::Characters => "人物列表",
        Nav::World => "设定列表",
        Nav::Foreshadowing => "伏笔列表",
        Nav::Outline => "时间线节拍",
        Nav::Documents => "设定文档",
        Nav::Skills => "技能列表",
        Nav::Workflow => "自动化工作流",
        Nav::Todo => "待办速览",
    }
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
        let input = ui
            .text_input(&mut workspace.new_chapter)
            .placeholder("新章节标题")
            .w_fill();
        if input.submitted() && !workspace.new_chapter.trim().is_empty() {
            create = Some(workspace.new_chapter.trim().to_owned());
        }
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
        ui.column()
            .w_fill()
            .gap(6)
            .p(12)
            .bg(theme.background)
            .rounded(10)
            .children(|ui| {
                ui.text("还没有章节").font_bold().text_sm();
                ui.text("在上面写个标题，回车就建好第一章。").muted().text_sm();
            });
        return;
    }

    for volume in &volumes {
        let open_now = workspace.expanded_volumes.contains(&volume.id);
        ui.key(volume.id, |ui| {
            let row = ui
                .row()
                .w_fill()
                .gap(4)
                .items_center()
                .px(6)
                .py(5)
                .rounded(8)
                .hover(move |s| s.bg(theme.muted));
            let (_, response) = row.children_with_response(|ui| {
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
                        workspace.expanded_volumes.remove(&volume.id);
                    } else {
                        workspace.expanded_volumes.insert(volume.id);
                    }
                }
                ui.text(&volume.chapter_title)
                    .font_bold()
                    .text_sm()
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
            let _ = response;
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
                    workspace.expanded_volumes.insert(volume.id);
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
        workspace.pending_delete = Some(crate::DeleteAction::Chapter(id));
        if is_volume && child_count > 0 {
            workspace.delete_note = Some(format!("这一卷里还有 {child_count} 章，会一起删掉。"));
        }
    }
    if let Some(id) = open {
        // open_chapter 会先把当前草稿落盘，再切到新章节。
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
        let background = if selected {
            accent_tint(&theme)
        } else {
            Color::hex(0).alpha(0.0)
        };
        let row = ui
            .row()
            .w_fill()
            .gap(6)
            .items_center()
            .pl(14)
            .pr(4)
            .py(6)
            .rounded(8)
            .bg(background)
            .hover(move |s| s.bg(if selected { accent_tint(&theme) } else { theme.muted }));
        let (_, response) = row.children_with_response(|ui| {
            let (icon, color) = match chapter.chapter_status {
                ChapterStatus::Done => (IconName::Check, theme.success),
                ChapterStatus::Draft => (IconName::Edit, theme.accent),
                ChapterStatus::Outline => (IconName::List, theme.muted_foreground),
            };
            ui.icon(icon).size(14).text_color(color);
            ui.text(&chapter.chapter_title)
                .text_sm()
                .text_color(if selected { theme.accent } else { theme.foreground })
                .font_weight(if selected {
                    cpui::FontWeight::SEMIBOLD
                } else {
                    cpui::FontWeight::NORMAL
                })
                .truncate()
                .layout_priority(1.0);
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
        if response.hovered() {
            ui.set_cursor(cpui::CursorIcon::Pointer);
        }
        if response.clicked() {
            *open = Some(chapter.id);
        }
    });
}
