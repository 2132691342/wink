//! 外观与存储：浅色、深色、跟随系统，以及数据目录。

use cpui::{Appearance, IconName, Style, Ui};

use crate::Wink;
use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};
use crate::ui_kit;

/// 外观与存储设置页。
pub(super) fn appearance(app: &mut Wink, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui_kit::section_heading(ui, "界面外观", "浅色、深色或跟随系统");
    ui_kit::panel(ui, |ui| {
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            ui_kit::icon_tile(ui, IconName::Palette, 38.0, true);
            ui.column().gap(2).layout_priority(1.0).children(|ui| {
                ui.text("主题").font_bold();
                ui.text("靛蓝主色，浅色与深色两套配色。").muted().text_sm();
            });
            ui.spacer();
            let looks = [
                (Appearance::System, "跟随系统"),
                (Appearance::Light, "浅色"),
                (Appearance::Dark, "深色"),
            ];
            let mut look = app.appearance;
            if ui.select(&mut look, &looks).w(180).changed() {
                app.appearance = look;
                ui.set_appearance(look);
            }
        });
    });

    ui_kit::section_heading(ui, "数据与备份", "复制整个目录即可备份");
    ui_kit::panel(ui, |ui| {
        ui.container(
            Style::row()
                .w_fill()
                .p(12)
                .gap(10)
                .items_center()
                .bg(theme.background)
                .rounded(10),
        )
        .children(|ui| {
            ui.icon(IconName::FolderOpen).size(18).text_color(theme.accent);
            ui.column().gap(2).layout_priority(1.0).children(|ui| {
                ui.text("数据目录").muted().text_sm();
                ui.text(format!("{}", app.paths.root().display()))
                    .text_sm()
                    .mono()
                    .selectable();
            });
            if button(
                ui,
                "open-data-dir",
                ButtonSpec::new("打开数据目录")
                    .look(ButtonLook::Outline)
                    .icon(IconName::ExternalLink)
                    .size(ButtonSize::Medium),
            ) {
                let _ = open::that(app.paths.root());
            }
        });
        ui.text("全局库 wink.sqlite、每部作品一个 works/<id>.sqlite，还有 media/ 与 backups/。")
            .muted()
            .text_sm();
    });

    ui_kit::section_heading(ui, "关于", "");
    ui_kit::panel(ui, |ui| {
        ui.row().w_fill().gap(14).items_center().children(|ui| {
            ui_kit::logo(ui, 48.0);
            ui.column().gap(3).children(|ui| {
                ui.row().gap(8).items_center().children(|ui| {
                    ui.text("wink").font_bold().text_size(18);
                    ui.badge(format!("v{}", env!("CARGO_PKG_VERSION")))
                        .tone(cpui::Tone::Accent);
                });
                ui.text("开源免费的 AI 小说工作台 · GPL-3.0-or-later").muted().text_sm();
                ui.text("没有会员，没有登录，密钥只存在这台电脑上。").muted().text_sm();
            });
        });
        ui.separator();
        ui.text("界面由 CPUI 绘制（Apache-2.0）。").muted().text_sm();
    });
}

/// 打开一个路径或网址（用系统的默认程序）。
mod open {
    /// 用系统默认程序打开。
    pub fn that(path: &std::path::Path) -> std::io::Result<()> {
        #[cfg(windows)]
        {
            std::process::Command::new("explorer").arg(path).spawn().map(|_| ())
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open").arg(path).spawn().map(|_| ())
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            std::process::Command::new("xdg-open").arg(path).spawn().map(|_| ())
        }
    }
}
