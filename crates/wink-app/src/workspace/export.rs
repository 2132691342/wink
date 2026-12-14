//! 导出：选范围与格式，把作品写成纯文本或 Markdown 文件。

use cpui::{IconName, Ui};
use wink_core::text::{HeadingAlign, NumberStyle};
use wink_store::work::ExportFormat;

use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};

use super::Workspace;

/// 导出对话框：格式、编号写法、标题对齐与导出范围。
pub(super) fn export_dialog(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    ui.dialog("export").title("导出作品").children(|ui| {
        ui.text("导出的是这部作品当前的内容，文件存到哪里由你决定。")
            .muted()
            .text_sm();

        let formats = [
            (ExportFormat::Text, "纯文本（.txt）"),
            (ExportFormat::Markdown, "Markdown（.md）"),
        ];
        ui.field("格式").children(|ui| {
            ui.select(&mut workspace.export_format, &formats).w_fill();
        });

        let styles = [
            (NumberStyle::Chinese, "中文数字：第十二章"),
            (NumberStyle::Arabic, "阿拉伯数字：第12章"),
            (NumberStyle::None, "不编号：直接用标题"),
        ];
        ui.field("章节编号").children(|ui| {
            ui.select(&mut workspace.export_number_style, &styles).w_fill();
        });

        if workspace.export_format == ExportFormat::Text {
            let aligns = [(HeadingAlign::Center, "居中"), (HeadingAlign::Left, "顶格")];
            ui.field("标题对齐").children(|ui| {
                ui.select(&mut workspace.export_heading_align, &aligns).w_fill();
            });
        }

        ui.separator();
        ui.text("导出内容").text_sm().font_bold();
        ui.row().w_fill().gap(8).flex_wrap().children(|ui| {
            ui.switch(&mut workspace.export_include_body, "正文");
            ui.switch(&mut workspace.export_include_outline, "章纲");
            ui.switch(&mut workspace.export_include_documents, "设定文档");
            ui.switch(&mut workspace.export_include_story_outline, "全书大纲");
        });

        ui.separator();
        ui.row().w_fill().gap(8).justify_end().children(|ui| {
            if button(
                ui,
                "export-cancel",
                ButtonSpec::new("取消")
                    .look(ButtonLook::Outline)
                    .size(ButtonSize::Medium),
            ) {
                ui.close_dialog("export");
            }
            let spec = ButtonSpec::new("选择位置并导出")
                .icon(IconName::Download)
                .size(ButtonSize::Medium);
            if button(ui, "export-confirm", spec) {
                let file_name = format!("{}.{}", workspace.work.work_title, workspace.export_format.extension());
                ui.show_file_dialog(
                    "export-file",
                    cpui::FileDialog::save_file()
                        .title("导出到")
                        .file_name(&file_name)
                        .filter(workspace.export_format.label(), &[workspace.export_format.extension()]),
                );
                ui.close_dialog("export");
            }
        });
    });

    // 用户选好位置后写文件：整本书的排版与写盘丢给后台，别让界面卡住。
    if let Some([path]) = ui.file_dialog_result("export-file")
        && let Some(job) = workspace.export_job(path.to_path_buf())
    {
        crate::runner::start(job);
        workspace.export_note = Some(("正在导出…".to_owned(), false));
    }
    if let Some(note) = workspace.export_note.clone() {
        let tone = if note.1 {
            cpui::Tone::Danger
        } else {
            cpui::Tone::Success
        };
        ui.alert(&note.0).tone(tone);
        // 提示看过就清掉：下次打开导出框不该还挂着上一次的结果。
        if button(
            ui,
            "export-note-dismiss",
            ButtonSpec::new("知道了").look(ButtonLook::Ghost),
        ) {
            workspace.export_note = None;
        }
    }
}
