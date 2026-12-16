//! 用量：近 30 天的请求数与 token 分布。

use cpui::{IconName, Style, Ui};

use crate::Wink;
use crate::text::format_words;
use crate::theme::card_shadow;
use crate::ui_kit;

/// 用量统计设置页。
pub(super) fn usage(app: &mut Wink, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let summary = &app.settings.usage;
    ui.grid(190).gap(12).children(|ui| {
        ui_kit::stat_tile(
            ui,
            IconName::Send,
            &summary.usage_requests.to_string(),
            "近 30 天请求数",
        );
        ui_kit::stat_tile(
            ui,
            IconName::Download,
            &format_words(summary.usage_total.input_tokens as usize),
            "输入 token",
        );
        ui_kit::stat_tile(
            ui,
            IconName::Upload,
            &format_words(summary.usage_total.output_tokens as usize),
            "输出 token",
        );
        ui_kit::stat_tile(
            ui,
            IconName::Database,
            &format_words(summary.usage_total.cache_read_tokens as usize),
            "缓存读取",
        );
    });
    if summary.usage_by_feature.is_empty() {
        ui_kit::empty_state(
            ui,
            IconName::Table,
            "还没有用量记录",
            "和 AI 对话之后，这里会按功能统计。",
            |_| {},
        );
        return;
    }
    ui_kit::section_heading(ui, "按功能分布", "token 占比");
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
        for (feature, requests, usage) in &summary.usage_by_feature {
            let share = (usage.total() as f64 / total(summary) as f64).clamp(0.0, 1.0);
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text(feature.label()).w(96).text_sm();
                ui.progress(share).w_fill();
                ui.text(format!(
                    "{requests} 次 · {} token",
                    format_words(usage.total() as usize)
                ))
                .muted()
                .text_sm()
                .w(220)
                .text_align(cpui::Align::End);
            });
        }
    });
}

/// 总 token 数，至少为 1，避免除零。
fn total(summary: &wink_store::global::UsageSummary) -> i64 {
    summary.usage_total.total().max(1)
}
