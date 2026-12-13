//! 用量：近 30 天的请求数与 token 分布。

use cpui::Ui;

use crate::Wink;
use crate::text::format_words;

pub(super) fn usage(app: &mut Wink, ui: &mut Ui<'_>) {
    ui.title("用量");
    let summary = &app.settings.usage;
    ui.grid(180).gap(12).children(|ui| {
        ui.card().children(|ui| {
            ui.text("近 30 天请求数").muted().text_sm();
            ui.title(summary.requests);
        });
        ui.card().children(|ui| {
            ui.text("输入 token").muted().text_sm();
            ui.title(format_words(summary.total.input_tokens as usize));
        });
        ui.card().children(|ui| {
            ui.text("输出 token").muted().text_sm();
            ui.title(format_words(summary.total.output_tokens as usize));
        });
        ui.card().children(|ui| {
            ui.text("缓存读取").muted().text_sm();
            ui.title(format_words(summary.total.cache_read_tokens as usize));
        });
    });
    if summary.by_feature.is_empty() {
        ui.empty("还没有用量记录")
            .description("和 AI 对话之后，这里会按功能统计。");
        return;
    }
    ui.heading("按功能分布");
    let total = summary.total.total().max(1);
    for (feature, requests, usage) in &summary.by_feature {
        let share = (usage.total() as f64 / total as f64).clamp(0.0, 1.0);
        ui.row().w_fill().gap(12).items_center().children(|ui| {
            ui.text(feature.label()).w(96);
            ui.progress(share).w_fill();
            ui.text(format!(
                "{requests} 次 · {} token",
                format_words(usage.total() as usize)
            ))
            .muted()
            .text_sm()
            .w(220);
        });
    }
}
