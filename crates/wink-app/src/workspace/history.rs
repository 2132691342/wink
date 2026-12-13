//! 版本历史：列出当前章节的历次正文，点开能预览，回滚会先留一份当前内容。

use cpui::Ui;
use wink_core::model::ChangeSource;

use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};

use super::Workspace;

/// 版本历史对话框。
pub(super) fn history_dialog(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let Some(chapter) = workspace.current.clone() else {
        ui.dialog("history").title("版本历史").children(|ui| {
            ui.text("没有打开章节。先在左边选一章。").muted();
        });
        return;
    };
    let revisions = workspace.db.revisions(chapter.id).unwrap_or_default();
    let mut restore = None;
    ui.dialog("history").title("版本历史").children(|ui| {
        if revisions.is_empty() {
            ui.text("还没有历史版本。改完正文保存一次，这里就会有记录。").muted();
            return;
        }
        ui.text(format!(
            "{} 份历史版本，最新的在上面。回滚会先留一份现在的正文。",
            revisions.len()
        ))
        .muted()
        .text_sm();
        for revision in &revisions {
            let words = wink_core::text::stats(&revision.revision_content).words();
            let selected = workspace.history_preview == Some(revision.id);
            ui.card().gap(4).children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.badge(revision.change_source.label())
                        .tone(source_tone(revision.change_source));
                    ui.text(&revision.revision_title).font_bold().truncate();
                    ui.spacer();
                    ui.text(format!("{words} 字")).muted().text_sm().tabular_nums(true);
                    ui.text(format_time(revision.created_at)).muted().text_sm();
                });
                ui.row().w_fill().gap(6).children(|ui| {
                    let label = if selected { "收起正文" } else { "预览正文" };
                    let spec = ButtonSpec::new(label).look(ButtonLook::Ghost).size(ButtonSize::Small);
                    if button(ui, ("history-preview", revision.id), spec) {
                        workspace.history_preview = if selected { None } else { Some(revision.id) };
                    }
                    if button(
                        ui,
                        ("history-restore", revision.id),
                        ButtonSpec::new("回滚到这一版")
                            .look(ButtonLook::Outline)
                            .size(ButtonSize::Small),
                    ) {
                        restore = Some(revision.id);
                    }
                });
                if selected {
                    ui.scroll()
                        .w_fill()
                        .max_h(240)
                        .bg(theme.muted)
                        .rounded_md()
                        .p(8)
                        .children(|ui| {
                            ui.text(&revision.revision_content).text_sm().selectable();
                        });
                }
            });
        }
    });

    if let Some(revision_id) = restore {
        match workspace.db.restore_revision(chapter.id, revision_id) {
            Ok(restored) => {
                workspace.draft = restored.chapter_content.clone();
                workspace.saved_content = restored.chapter_content.clone();
                workspace.history_preview = None;
                workspace.reload();
                workspace.history_note = Some("已回滚到选中的版本".to_owned());
            }
            Err(error) => workspace.history_note = Some(format!("回滚失败：{error}")),
        }
        ui.close_dialog("history");
    }
    if let Some(note) = workspace.history_note.clone() {
        ui.alert(&note).tone(cpui::Tone::Success);
    }
}

/// 版本的来源标签配色。
fn source_tone(source: ChangeSource) -> cpui::Tone {
    match source {
        ChangeSource::Manual => cpui::Tone::Neutral,
        ChangeSource::Ai => cpui::Tone::Accent,
        ChangeSource::Rollback => cpui::Tone::Warning,
        ChangeSource::Humanize => cpui::Tone::Success,
        ChangeSource::Workflow => cpui::Tone::Success,
        ChangeSource::Import => cpui::Tone::Neutral,
    }
}

/// Unix 毫秒转成「2026-01-02 15:04」。
///
/// 用的是「天 → 年月日」的整数算法（Hinnant 的 `civil_from_days`）：不引第三方日期库，
/// 也不会有时区偏移带来的差一天。
fn format_time(millis: i64) -> String {
    let seconds = millis.div_euclid(1000);
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (hour, minute) = (rest / 3600, (rest % 3600) / 60);

    // 天数转成公历年月日：把天数挪到以 0000-03-01 为起点的纪元。
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_formatted_as_local_dates() {
        assert_eq!(format_time(0), "1970-01-01 00:00");
        // 2026-01-02 03:04（UTC）。
        assert_eq!(format_time(1_767_323_040_000), "2026-01-02 03:04");
    }

    #[test]
    fn negative_times_stay_before_the_epoch() {
        assert_eq!(format_time(-1000), "1969-12-31 23:59");
    }
}
