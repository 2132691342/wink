//! 外观与存储：浅色、深色、跟随系统，以及数据目录。

use cpui::{Appearance, IconName, Ui};

use crate::Wink;
use crate::button::{ButtonLook, ButtonSpec, button};

pub(super) fn appearance(app: &mut Wink, ui: &mut Ui<'_>) {
    ui.title("外观与存储");
    ui.heading("外观");
    let looks = [
        (Appearance::System, "跟随系统"),
        (Appearance::Light, "浅色"),
        (Appearance::Dark, "深色"),
    ];
    let mut look = app.appearance;
    if ui.select(&mut look, &looks).w(200).changed() {
        app.appearance = look;
        ui.set_appearance(look);
    }

    ui.heading("存储");
    ui.text(format!("数据目录：{}", app.paths.root().display()))
        .text_sm()
        .selectable();
    ui.text("全局库与每部作品的库都在这里；备份可以直接复制整个目录。")
        .muted()
        .text_sm();
    if button(
        ui,
        "open-data-dir",
        ButtonSpec::new("打开数据目录")
            .look(ButtonLook::Outline)
            .icon(IconName::FolderOpen),
    ) {
        let _ = open::that(app.paths.root());
    }
    ui.separator();
    ui.heading("关于");
    ui.text(format!(
        "wink {} · GPL-3.0-or-later · 开源免费，没有会员，没有登录。",
        env!("CARGO_PKG_VERSION")
    ))
    .muted();
    ui.text("界面由 CPUI 绘制（Apache-2.0）。").muted().text_sm();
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
