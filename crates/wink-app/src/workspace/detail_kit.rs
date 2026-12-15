//! 详情页的通用骨架：页头、分节卡片与实体卡片。

use cpui::{IconName, Style, Ui};

use crate::theme::{card_shadow, cover_colors};
use crate::ui_kit;

/// 详情页页头：图标块、标题、副标题与右侧操作区。
pub fn detail_header<R>(
    ui: &mut Ui<'_>,
    icon: IconName,
    title: &str,
    subtitle: &str,
    actions: impl FnOnce(&mut Ui<'_>) -> R,
) -> R {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .w_fill()
            .p(16)
            .gap(14)
            .items_center()
            .bg(theme.surface)
            .border(1, theme.border)
            .rounded(14)
            .shadow(10, 2, card_shadow(&theme)),
    )
    .children(|ui| {
        ui_kit::icon_tile(ui, icon, 44.0, true);
        ui.column().gap(3).layout_priority(1.0).children(|ui| {
            ui.text(title).font_bold().text_size(18).truncate().layout_priority(1.0);
            if !subtitle.is_empty() {
                ui.text(subtitle).muted().text_sm().truncate();
            }
        });
        ui.spacer();
        actions(ui)
    })
}

/// 分节卡片：标题、可选说明与内容。
pub fn detail_section<R>(ui: &mut Ui<'_>, title: &str, hint: &str, body: impl FnOnce(&mut Ui<'_>) -> R) -> R {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .p(16)
            .gap(12)
            .bg(theme.surface)
            .border(1, theme.border)
            .rounded(14)
            .shadow(8, 2, card_shadow(&theme)),
    )
    .children(|ui| {
        ui_kit::section_heading(ui, title, hint);
        body(ui)
    })
}

/// 实体或人物卡片：左侧色条与标题、副标题，右侧操作区。
pub fn entity_card<R>(
    ui: &mut Ui<'_>,
    title: &str,
    subtitle: &str,
    badge: Option<(&str, cpui::Tone)>,
    actions: impl FnOnce(&mut Ui<'_>) -> R,
) -> R {
    let theme = ui.theme();
    let (from, _) = cover_colors(title);
    ui.container(
        Style::row()
            .w_fill()
            .p(12)
            .gap(10)
            .items_center()
            .bg(theme.surface)
            .border(1, theme.border)
            .rounded(12),
    )
    .children(|ui| {
        ui.container(Style::default().w(4).h(34).rounded(2).bg(from));
        ui.column().gap(2).layout_priority(1.0).children(|ui| {
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                ui.text(title).font_bold().truncate().layout_priority(1.0);
                if let Some((label, tone)) = badge {
                    ui.badge(label).tone(tone);
                }
            });
            if !subtitle.is_empty() {
                ui.text(subtitle).muted().text_sm().truncate();
            }
        });
        ui.spacer();
        actions(ui)
    })
}
