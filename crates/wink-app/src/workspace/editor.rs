//! 主区：按导航分区切换内容；章节编辑器的工具栏、正文与章节属性。

use cpui::{IconName, Style, Ui};

use wink_agent::actions::{ActionKind, Strength};
use wink_core::model::ChapterStatus;

use crate::button::{ButtonLook, ButtonSpec, button, button_response};
use crate::runner::Job;
use crate::text;
use crate::theme::{accent_tint, card_shadow};
use crate::ui_kit;

use super::Workspace;
use super::character::character_detail;
use super::document::document_detail;
use super::foreshadow::foreshadow_detail;
use super::outline::outline_detail;
use super::skill::skill_detail;
use super::state::Nav;
use super::todo::todo_detail;
use super::workflow::workflow_detail;
use super::world::entity_detail;

/// 主区：当前导航项的内容。
pub(super) fn main_area(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui.column()
        .fill()
        .bg(theme.background)
        .children(|ui| match workspace.nav {
            Nav::Chapters => editor(workspace, ui),
            Nav::Characters => character_detail(workspace, ui),
            Nav::World => entity_detail(workspace, ui),
            Nav::Foreshadowing => foreshadow_detail(workspace, ui),
            Nav::Outline => outline_detail(workspace, ui),
            Nav::Documents => document_detail(workspace, ui),
            Nav::Skills => skill_detail(workspace, ui),
            Nav::Workflow => workflow_detail(workspace, ui),
            Nav::Todo => todo_detail(workspace, ui),
        });
}

fn editor(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let Some(chapter) = workspace.current.clone() else {
        ui_kit::empty_state(
            ui,
            IconName::Bookmark,
            "还没有打开章节",
            "在左侧选一章，或者输入标题新建一章。",
            |_| {},
        );
        return;
    };

    let theme = ui.theme();
    let mut act: Option<ActionKind> = None;
    let mut selected_text: Option<String> = None;
    let mut chronicle = false;
    let busy = workspace.busy();
    let acting = workspace.acting();
    let dirty = workspace.dirty();
    // 没绑模型时 AI 相关的按钮点了也没有用，干脆禁用并在悬停提示里说清楚原因。
    let has_model = workspace.chat_model.is_some();
    let no_model_hint = "先在设置里绑定一个模型";

    // 顶部工具栏：左侧保存与快捷动作，右侧字数、定稿与面板开关。
    ui.container(
        Style::row()
            .w_fill()
            .px(16)
            .py(10)
            .gap(8)
            .items_center()
            .bg(theme.surface)
            .border(1, theme.border),
    )
    .children(|ui| {
        let saving = workspace.want_save;
        let save_spec = ButtonSpec::new("保存")
            .icon(IconName::Save)
            .loading(saving)
            .disabled(!dirty || saving);
        if button(ui, "chapter-save", save_spec) {
            workspace.want_save = true;
        }
        if dirty {
            ui.badge("未保存").tone(cpui::Tone::Warning);
        } else {
            ui.badge("已保存").tone(cpui::Tone::Neutral);
        }
        ui.vertical_separator();
        for kind in ActionKind::ALL {
            // 动作跑着的时候，别的动作按钮转圈：一眼看得出是它在忙。
            let spec = ButtonSpec::new(kind.label())
                .look(ButtonLook::Outline)
                .loading(acting)
                .disabled(busy || !has_model);
            let spec = if has_model { spec } else { spec.tooltip(no_model_hint) };
            if button(ui, ("action", kind.label()), spec) {
                act = Some(kind);
            }
        }
        ui.spacer();
        ui.row().gap(6).items_center().children(|ui| {
            ui.icon(IconName::PenTool).size(13).text_color(theme.muted_foreground);
            ui.text(format!("{} 字", text::stats(&workspace.draft).words()))
                .muted()
                .text_sm()
                .tabular_nums(true)
                .truncate();
        });
        let spec = ButtonSpec::new("定稿并提取事实")
            .icon(IconName::Check)
            .look(ButtonLook::Outline)
            .loading(acting)
            .disabled(busy || dirty || !has_model);
        let spec = if has_model {
            spec
        } else {
            spec.tooltip("定稿要调用模型提取事实，先绑定一个模型")
        };
        if button(ui, "chapter-finalize", spec) {
            chronicle = true;
        }
        let ai = if workspace.show_ai { "隐藏 AI" } else { "AI 面板" };
        if button(
            ui,
            "chapter-ai",
            ButtonSpec::new(ai).icon(IconName::Sparkle).look(ButtonLook::Ghost),
        ) {
            workspace.show_ai = !workspace.show_ai;
        }
        // 视图与导出类的低频操作收进「更多」，工具栏才不会在窄窗口里挤成一团。
        let (_, more) = button_response(
            ui,
            "chapter-more",
            ButtonSpec::new("更多")
                .icon(IconName::More)
                .look(ButtonLook::Ghost)
                .icon_only()
                .tooltip("章节属性、导出、历史版本"),
        );
        ui.dropdown_menu(&more).children(|ui| {
            let meta = if workspace.show_meta {
                "收起章节属性"
            } else {
                "显示章节属性"
            };
            if ui.menu_item(meta).icon(IconName::Sidebar).clicked() {
                workspace.show_meta = !workspace.show_meta;
            }
            if ui.menu_item("导出作品…").icon(IconName::Download).clicked() {
                ui.open_dialog("export");
            }
            if ui.menu_item("历史版本…").icon(IconName::History).clicked() {
                ui.open_dialog("history");
            }
        });
    });

    // 快捷动作的结果
    if let Some(action) = workspace.action_result.clone() {
        let (kind, original, result, traces) = (
            action.action_kind,
            action.original_text,
            action.result_text,
            action.trace_counts,
        );
        ui.container(
            Style::column()
                .w_fill()
                .px(16)
                .py(12)
                .gap(8)
                .bg(accent_tint(&theme))
                .border(1, theme.accent.alpha(0.25)),
        )
        .children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.badge(format!("{}结果", kind.label())).tone(cpui::Tone::Accent);
                if let Some((before, after)) = traces {
                    ui.text(format!("AI 痕迹 {before} → {after}")).muted().text_sm();
                }
                ui.spacer();
                if button(
                    ui,
                    "action-replace",
                    ButtonSpec::new("替换正文").icon(IconName::Replace),
                ) {
                    let _ = workspace.db.add_revision(
                        chapter.id,
                        &chapter.chapter_title,
                        &workspace.draft,
                        wink_core::model::ChangeSource::Ai,
                    );
                    workspace.draft = result.clone();
                    workspace.note_edit();
                    workspace.action_result = None;
                }
                if button(
                    ui,
                    "action-append",
                    ButtonSpec::new("追加到末尾").look(ButtonLook::Outline),
                ) {
                    workspace.draft.push('\n');
                    workspace.draft.push_str(&result);
                    workspace.note_edit();
                    workspace.action_result = None;
                }
                if button(
                    ui,
                    "action-copy",
                    ButtonSpec::new("复制").icon(IconName::Copy).look(ButtonLook::Ghost),
                ) {
                    ui.copy_text(&result);
                }
                if button(ui, "action-discard", ButtonSpec::new("丢弃").look(ButtonLook::Danger)) {
                    workspace.action_result = None;
                }
            });
            ui.container(Style::column().w_fill().max_h(200).p(10).bg(theme.surface).rounded(10))
                .children(|ui| {
                    ui.scroll().w_fill().max_h(180).children(|ui| {
                        ui.text(&result).selectable();
                    });
                });
            ui.text(format!("原文：{}", text::excerpt(&original, 60)))
                .muted()
                .text_sm();
        });
    }

    // 正文与属性
    let show_meta = workspace.show_meta;
    ui.row().fill().items_stretch().children(|ui| {
        ui.column().fill().p(20).children(|ui| {
            ui.container(
                Style::column()
                    .fill()
                    .px(36)
                    .py(28)
                    .gap(12)
                    .bg(theme.surface)
                    .border(1, theme.border)
                    .rounded(14)
                    .shadow(12, 3, card_shadow(&theme)),
            )
            .children(|ui| {
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    let mut title = chapter.chapter_title.clone();
                    if ui.text_input(&mut title).unframed().large().w_fill().changed()
                        && let Some(current) = &mut workspace.current
                    {
                        current.chapter_title = title.clone();
                        current.updated_by = wink_core::Actor::User.label().to_owned();
                        let _ = workspace.db.update_chapter(current);
                    }
                    ui.badge(chapter.chapter_status.label())
                        .tone(status_tone(chapter.chapter_status));
                });
                ui.separator();
                let body_input = ui
                    .textarea(&mut workspace.draft)
                    .unframed()
                    .h_fill()
                    .w_fill()
                    .response();
                if body_input.changed() {
                    // 改动先记下来，停手两秒后由 poll_autosave 落盘。
                    workspace.note_edit();
                }
                if let Some(selection) = ui.text_selection(&body_input) {
                    let selected = workspace.draft.get(selection.range()).unwrap_or("").to_owned();
                    if !selected.trim().is_empty() {
                        // 选中的文字用于快捷动作；Ctrl/⌘+J 直接扩写选中的那一段。
                        selected_text = Some(selected);
                        if ui.shortcut_pressed(cpui::Shortcut::command('j')) {
                            act = Some(ActionKind::Expand);
                        }
                    }
                }
            });
        });
        if show_meta {
            chapter_meta(workspace, ui, &chapter);
        }
    });

    if let Some(kind) = act
        && let Some(job) = workspace.act(kind, selected_text)
    {
        crate::runner::start(job);
    }
    if chronicle {
        if let Some(current) = &mut workspace.current {
            current.chapter_status = ChapterStatus::Done;
            current.updated_by = wink_core::Actor::User.label().to_owned();
            let _ = workspace.db.update_chapter(current);
        }
        if let Some(chat_model) = workspace.chat_model {
            crate::runner::start(Job::Chronicle {
                work: workspace.work.id,
                chapter: chapter.id,
                model: chat_model,
            });
        }
        workspace.reload();
    }
}

/// 右侧章节属性面板：进度、张力、情绪、章纲与统计。
fn chapter_meta(workspace: &mut Workspace, ui: &mut Ui<'_>, chapter: &wink_core::model::Chapter) {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w(310)
            .p(16)
            .gap(10)
            .bg(theme.surface)
            .border(1, theme.border),
    )
    .children(|ui| {
        ui_kit::section_heading(ui, "章节属性", "");
        ui.field("进度").children(|ui| {
            let options: Vec<(ChapterStatus, &str)> =
                [ChapterStatus::Outline, ChapterStatus::Draft, ChapterStatus::Done]
                    .into_iter()
                    .map(|status| (status, status.label()))
                    .collect();
            let mut status = chapter.chapter_status;
            if ui.select(&mut status, &options).w_fill().changed()
                && let Some(current) = &mut workspace.current
            {
                current.chapter_status = status;
                current.updated_by = wink_core::Actor::User.label().to_owned();
                let _ = workspace.db.update_chapter(current);
            }
        });
        ui.field("张力（0–10）").children(|ui| {
            let mut tension = chapter.chapter_tension;
            if ui.slider(&mut tension, 0..=10).step(1).changed()
                && let Some(current) = &mut workspace.current
            {
                current.chapter_tension = tension;
                current.updated_by = wink_core::Actor::User.label().to_owned();
                let _ = workspace.db.update_chapter(current);
            }
        });
        ui.field("情绪").children(|ui| {
            let mut emotion = chapter.chapter_emotion.clone();
            if ui.text_input(&mut emotion).changed()
                && let Some(current) = &mut workspace.current
            {
                current.chapter_emotion = emotion;
                current.updated_by = wink_core::Actor::User.label().to_owned();
                let _ = workspace.db.update_chapter(current);
            }
        });
        ui.field("章纲").children(|ui| {
            let mut outline = chapter.chapter_outline.clone();
            if ui.textarea(&mut outline).max_rows(5).changed()
                && let Some(current) = &mut workspace.current
            {
                current.chapter_outline = outline;
                current.updated_by = wink_core::Actor::User.label().to_owned();
                let _ = workspace.db.update_chapter(current);
            }
        });
        ui.field("细纲").children(|ui| {
            let mut brief = chapter.chapter_brief.clone();
            if ui.textarea(&mut brief).max_rows(5).changed()
                && let Some(current) = &mut workspace.current
            {
                current.chapter_brief = brief;
                current.updated_by = wink_core::Actor::User.label().to_owned();
                let _ = workspace.db.update_chapter(current);
            }
        });
        ui.field("本章事件").children(|ui| {
            let mut events = chapter.chapter_events.clone();
            if ui.textarea(&mut events).max_rows(4).changed()
                && let Some(current) = &mut workspace.current
            {
                current.chapter_events = events;
                current.updated_by = wink_core::Actor::User.label().to_owned();
                let _ = workspace.db.update_chapter(current);
            }
        });
        ui.separator();
        ui_kit::section_heading(ui, "快捷动作", "");
        ui.field("要求").children(|ui| {
            ui.text_input(&mut workspace.action_note)
                .placeholder("如：更口语")
                .w_fill()
                .response()
        });
        ui.field("消痕强度").children(|ui| {
            let options: Vec<(Strength, &str)> = Strength::ALL.into_iter().map(|s| (s, s.label())).collect();
            ui.select(&mut workspace.strength, &options).w_fill().response()
        });
        ui.separator();
        let stats = text::stats(&workspace.draft);
        ui_kit::section_heading(ui, "字数统计", "");
        ui.container(Style::column().w_fill().p(10).gap(4).bg(theme.background).rounded(10))
            .children(|ui| {
                stat_line(ui, "中文字符", stats.cjk);
                stat_line(ui, "拉丁词", stats.latin_words);
                stat_line(ui, "标点", stats.punctuation);
                stat_line(ui, "段落", stats.paragraphs);
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text("预计阅读").muted().text_sm();
                    ui.spacer();
                    ui.text(format!("约 {} 分钟", stats.reading_minutes()))
                        .text_sm()
                        .tabular_nums(true);
                });
            });
        let spec = ButtonSpec::new("自动排版")
            .look(ButtonLook::Outline)
            .icon(IconName::Format)
            .fill_width();
        if button(ui, "chapter-typeset", spec) {
            workspace.draft = wink_core::text::typeset(&workspace.draft, &wink_core::text::TypesetOptions::web());
            workspace.note_edit();
        }
    });
}

/// 统计面板里的一行：名称与右对齐的数值。
fn stat_line(ui: &mut Ui<'_>, label: &str, value: usize) {
    ui.row().w_fill().items_center().children(|ui| {
        ui.text(label).muted().text_sm();
        ui.spacer();
        ui.text(value.to_string()).text_sm().tabular_nums(true);
    });
}

/// 章节状态徽标的配色。
fn status_tone(status: ChapterStatus) -> cpui::Tone {
    match status {
        ChapterStatus::Outline => cpui::Tone::Neutral,
        ChapterStatus::Draft => cpui::Tone::Warning,
        ChapterStatus::Done => cpui::Tone::Success,
    }
}
