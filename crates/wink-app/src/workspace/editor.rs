//! 主区：按导航分区切换内容；章节编辑器的工具栏、正文与章节属性。

use cpui::{IconName, Ui};

use wink_agent::actions::{ActionKind, Strength};
use wink_core::model::ChapterStatus;

use crate::button::{ButtonLook, ButtonSpec, button};
use crate::runner::Job;
use crate::text;

use super::Workspace;
use super::character::character_detail;
use super::document::document_detail;
use super::foreshadow::foreshadow_detail;
use super::outline::outline_detail;
use super::skill::skill_detail;
use super::state::Nav;
use super::todo::todo_detail;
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
            Nav::Todo => todo_detail(workspace, ui),
        });
}

fn editor(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let Some(chapter) = workspace.current.clone() else {
        let theme = ui.theme();
        ui.column().fill().center().gap(8).children(|ui| {
            ui.icon(IconName::Bookmark).size(36).text_color(theme.muted_foreground);
            ui.heading("还没有打开章节");
            ui.text("在左侧选一章，或者新建一章。").muted();
        });
        return;
    };

    // 工具栏
    let theme = ui.theme();
    let mut act: Option<ActionKind> = None;
    let mut selected_text: Option<String> = None;
    let mut chronicle = false;
    let busy = workspace.busy();
    let acting = workspace.acting();
    let dirty = workspace.dirty();
    ui.row()
        .w_fill()
        .px(12)
        .py(6)
        .gap(6)
        .items_center()
        .bordered()
        .children(|ui| {
            // 保存是同步的，但正文大时也要给一点反馈：保存期间按钮转圈。
            let saving = workspace.want_save;
            let spec = ButtonSpec::new("保存")
                .icon(IconName::Save)
                .loading(saving)
                .disabled(!dirty || saving);
            if button(ui, "chapter-save", spec) {
                workspace.want_save = true;
            }
            // 「已保存 / 未保存」只占一个字宽，别让它换行把工具栏挤乱。
            let state = if dirty { "●" } else { "" };
            if !state.is_empty() {
                ui.text(state).text_sm().text_color(theme.accent);
            }
            ui.vertical_separator();
            for kind in ActionKind::ALL {
                // 动作跑着的时候，别的动作按钮转圈：一眼看得出是它在忙。
                let spec = ButtonSpec::new(kind.label())
                    .look(ButtonLook::Outline)
                    .loading(acting)
                    .disabled(busy);
                if button(ui, ("action", kind.label()), spec) {
                    act = Some(kind);
                }
            }
            ui.spacer();
            ui.text(format!("{} 字", text::stats(&workspace.draft).words()))
                .muted()
                .text_sm()
                .tabular_nums(true);
            let spec = ButtonSpec::new("定稿并提取事实")
                .icon(IconName::Check)
                .look(ButtonLook::Ghost)
                .loading(acting)
                .disabled(busy || dirty);
            if button(ui, "chapter-finalize", spec) {
                chronicle = true;
            }
            let meta = if workspace.show_meta {
                "收起属性"
            } else {
                "章节属性"
            };
            if button(
                ui,
                "chapter-meta",
                ButtonSpec::new(meta).icon(IconName::PanelRight).look(ButtonLook::Ghost),
            ) {
                workspace.show_meta = !workspace.show_meta;
            }
            let ai = if workspace.show_ai { "隐藏 AI" } else { "AI 面板" };
            if button(
                ui,
                "chapter-ai",
                ButtonSpec::new(ai).icon(IconName::Sparkle).look(ButtonLook::Ghost),
            ) {
                workspace.show_ai = !workspace.show_ai;
            }
            if button(
                ui,
                "work-export",
                ButtonSpec::new("导出").icon(IconName::Download).look(ButtonLook::Ghost),
            ) {
                ui.open_dialog("export");
            }
            if button(
                ui,
                "chapter-history",
                ButtonSpec::new("历史版本")
                    .icon(IconName::History)
                    .look(ButtonLook::Ghost),
            ) {
                ui.open_dialog("history");
            }
        });

    // 快捷动作的结果
    if let Some(action) = workspace.action_result.clone() {
        let (kind, original, result, traces) = (
            action.action_kind,
            action.original_text,
            action.result_text,
            action.trace_counts,
        );
        ui.column().px(12).py(8).gap(6).bg(theme.muted).children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.badge(format!("{}结果", kind.label())).tone(cpui::Tone::Accent);
                if let Some((before, after)) = traces {
                    ui.text(format!("AI 痕迹 {before} → {after}")).muted().text_sm();
                }
                ui.spacer();
                if button(ui, "action-replace", ButtonSpec::new("替换正文")) {
                    let _ = workspace.db.add_revision(
                        chapter.id,
                        &chapter.chapter_title,
                        &workspace.draft,
                        wink_core::model::ChangeSource::Ai,
                    );
                    workspace.draft = result.clone();
                    workspace.action_result = None;
                }
                if button(
                    ui,
                    "action-append",
                    ButtonSpec::new("追加到末尾").look(ButtonLook::Outline),
                ) {
                    workspace.draft.push('\n');
                    workspace.draft.push_str(&result);
                    workspace.action_result = None;
                }
                if button(ui, "action-copy", ButtonSpec::new("复制").look(ButtonLook::Ghost)) {
                    ui.copy_text(&result);
                }
                if button(ui, "action-discard", ButtonSpec::new("丢弃").look(ButtonLook::Danger)) {
                    workspace.action_result = None;
                }
            });
            ui.scroll().w_fill().max_h(200).children(|ui| {
                ui.text(&result).selectable();
            });
            ui.text(format!("原文：{}", text::excerpt(&original, 60)))
                .muted()
                .text_sm();
        });
    }

    // 正文与属性
    let show_meta = workspace.show_meta;
    ui.row().fill().items_stretch().children(|ui| {
        ui.column().fill().px(28).py(20).children(|ui| {
            let mut title = chapter.chapter_title.clone();
            if ui.text_input(&mut title).unframed().large().w_fill().changed()
                && let Some(current) = &mut workspace.current
            {
                current.chapter_title = title.clone();
                let _ = workspace.db.update_chapter(current);
            }
            let input = ui.textarea(&mut workspace.draft).h_fill().w_fill().response();
            if let Some(selection) = ui.text_selection(&input) {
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
        if show_meta {
            ui.column().w(300).p(12).gap(8).bordered().children(|ui| {
                ui.heading("章节属性");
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
                        let _ = workspace.db.update_chapter(current);
                    }
                });
                ui.field("张力（0–10）").children(|ui| {
                    let mut tension = chapter.chapter_tension;
                    if ui.slider(&mut tension, 0..=10).step(1).changed()
                        && let Some(current) = &mut workspace.current
                    {
                        current.chapter_tension = tension;
                        let _ = workspace.db.update_chapter(current);
                    }
                });
                ui.field("情绪").children(|ui| {
                    let mut emotion = chapter.chapter_emotion.clone();
                    if ui.text_input(&mut emotion).changed()
                        && let Some(current) = &mut workspace.current
                    {
                        current.chapter_emotion = emotion;
                        let _ = workspace.db.update_chapter(current);
                    }
                });
                ui.field("章纲").children(|ui| {
                    let mut outline = chapter.chapter_outline.clone();
                    if ui.textarea(&mut outline).max_rows(6).changed()
                        && let Some(current) = &mut workspace.current
                    {
                        current.chapter_outline = outline;
                        let _ = workspace.db.update_chapter(current);
                    }
                });
                ui.field("细纲").children(|ui| {
                    let mut brief = chapter.chapter_brief.clone();
                    if ui.textarea(&mut brief).max_rows(6).changed()
                        && let Some(current) = &mut workspace.current
                    {
                        current.chapter_brief = brief;
                        let _ = workspace.db.update_chapter(current);
                    }
                });
                ui.field("本章事件").children(|ui| {
                    let mut events = chapter.chapter_events.clone();
                    if ui.textarea(&mut events).max_rows(6).changed()
                        && let Some(current) = &mut workspace.current
                    {
                        current.chapter_events = events;
                        let _ = workspace.db.update_chapter(current);
                    }
                });
                ui.field("快捷动作的要求").children(|ui| {
                    ui.text_input(&mut workspace.action_note)
                        .placeholder("如：更口语")
                        .response()
                });
                ui.field("消痕强度").children(|ui| {
                    let options: Vec<(Strength, &str)> = Strength::ALL.into_iter().map(|s| (s, s.label())).collect();
                    ui.select(&mut workspace.strength, &options).w_fill().response()
                });
                ui.separator();
                let stats = text::stats(&workspace.draft);
                ui.text(format!("中文字符 {}", stats.cjk)).muted().text_sm();
                ui.text(format!("拉丁词 {}", stats.latin_words)).muted().text_sm();
                ui.text(format!("标点 {}", stats.punctuation)).muted().text_sm();
                ui.text(format!("段落 {}", stats.paragraphs)).muted().text_sm();
                ui.text(format!("约 {} 分钟读完", stats.reading_minutes()))
                    .muted()
                    .text_sm();
                let spec = ButtonSpec::new("自动排版")
                    .look(ButtonLook::Outline)
                    .icon(IconName::Format)
                    .fill_width();
                if button(ui, "chapter-typeset", spec) {
                    workspace.draft =
                        wink_core::text::typeset(&workspace.draft, &wink_core::text::TypesetOptions::web());
                }
            });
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
            let _ = workspace.db.update_chapter(current);
        }
        if let Some(model) = workspace.model {
            crate::runner::start(Job::Chronicle {
                work: workspace.work.id,
                chapter: chapter.id,
                model,
            });
        }
        workspace.reload();
    }
}
