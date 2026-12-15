//! 通用界面组件：品牌标识、卡片、页头、统计块、导航行、空状态与封面。
//!
//! 组件只负责外观，不持有状态；需要交互的组件返回点击结果，由调用方更新状态。

use std::sync::OnceLock;

use cpui::{Align, Bitmap, Color, IconName, Rect, Style, Ui};

use crate::theme::{accent_tint, card_shadow, cover_colors};

/// 品牌标识图片：嵌入的 `assets/wink.png`，只解码一次。
pub fn logo_bitmap() -> Option<&'static Bitmap> {
    static LOGO: OnceLock<Option<Bitmap>> = OnceLock::new();
    LOGO.get_or_init(|| Bitmap::from_png(include_bytes!("../../../assets/wink.png")).ok())
        .as_ref()
}

/// 画出品牌标识；图片无法解码时退化成靛蓝圆角方块。
pub fn logo(ui: &mut Ui<'_>, size: f32) {
    let theme = ui.theme();
    if let Some(bitmap) = logo_bitmap() {
        ui.image(bitmap).size(size, size);
    } else {
        let accent = theme.accent;
        ui.canvas(size, size).paint(move |p| {
            p.rounded(Rect::new(0.0, 0.0, size, size), size * 0.24, accent);
        });
    }
}

/// 一个带边框和柔和阴影的卡片容器。
pub fn panel<R>(ui: &mut Ui<'_>, f: impl FnOnce(&mut Ui<'_>) -> R) -> R {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .p(16)
            .gap(12)
            .bg(theme.surface)
            .border(1, theme.border)
            .rounded(14)
            .shadow(10, 2, card_shadow(&theme)),
    )
    .children(f)
}

/// 页头：大标题、副标题与右侧操作区。
pub fn page_header<R>(ui: &mut Ui<'_>, title: &str, subtitle: &str, actions: impl FnOnce(&mut Ui<'_>) -> R) -> R {
    let theme = ui.theme();
    ui.row().w_fill().gap(16).items_center().children(|ui| {
        ui.column().gap(4).layout_priority(1.0).children(|ui| {
            ui.row().gap(8).items_center().children(|ui| {
                ui.container(Style::default().w(4).h(24).rounded(2).bg(theme.accent));
                ui.title(title);
            });
            if !subtitle.is_empty() {
                ui.text(subtitle).muted().text_sm();
            }
        });
        ui.spacer();
        actions(ui)
    })
}

/// 区块标题：左侧短色条、标题，右侧可选说明。
pub fn section_heading(ui: &mut Ui<'_>, title: &str, hint: &str) {
    let theme = ui.theme();
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.container(Style::default().w(3).h(14).rounded(2).bg(theme.accent));
        ui.text(title).font_bold();
        if !hint.is_empty() {
            ui.text(hint).muted().text_sm();
        }
    });
}

/// 图标方块：淡色圆角底上放一个图标。
pub fn icon_tile(ui: &mut Ui<'_>, icon: IconName, size: f32, tinted: bool) {
    let theme = ui.theme();
    let background = if tinted { accent_tint(&theme) } else { theme.muted };
    let foreground = if tinted { theme.accent } else { theme.muted_foreground };
    ui.container(
        Style::default()
            .size(size, size)
            .center()
            .rounded(size * 0.28)
            .bg(background),
    )
    .children(|ui| {
        ui.icon(icon).size(size * 0.5).text_color(foreground);
    });
}

/// 统计块：图标、数值、说明。
pub fn stat_tile(ui: &mut Ui<'_>, icon: IconName, value: &str, label: &str) {
    let theme = ui.theme();
    ui.container(
        Style::row()
            .w_fill()
            .p(14)
            .gap(12)
            .items_center()
            .bg(theme.surface)
            .border(1, theme.border)
            .rounded(14)
            .shadow(8, 2, card_shadow(&theme)),
    )
    .children(|ui| {
        icon_tile(ui, icon, 40.0, true);
        ui.column().gap(2).children(|ui| {
            ui.text(value).font_bold().text_size(20);
            ui.text(label).muted().text_sm();
        });
    });
}

/// 侧栏导航行：选中态为淡靛蓝底 + 强调色文字，悬停态有浅色底，按下略有反馈。
pub fn nav_row(
    ui: &mut Ui<'_>,
    key: impl std::hash::Hash,
    icon: IconName,
    label: &str,
    selected: bool,
    badge: Option<String>,
) -> bool {
    let theme = ui.theme();
    let background = if selected {
        accent_tint(&theme)
    } else {
        Color::hex(0).alpha(0.0)
    };
    let foreground = if selected { theme.accent } else { theme.foreground };
    let hover = if selected { accent_tint(&theme) } else { theme.muted };
    ui.key(key, |ui| {
        let row = ui
            .row()
            .w_fill()
            .gap(10)
            .items_center()
            .px(10)
            .py(8)
            .rounded(10)
            .bg(background)
            .hover(move |s| s.bg(hover))
            .active(move |s| s.bg(hover.mix(theme.accent, 0.08)));
        let (_, response) = row.children_with_response(|ui| {
            ui.icon(icon).size(16).text_color(foreground);
            ui.text(label)
                .text_color(foreground)
                .font_weight(if selected {
                    cpui::FontWeight::SEMIBOLD
                } else {
                    cpui::FontWeight::NORMAL
                })
                .truncate()
                .layout_priority(1.0);
            if let Some(badge) = badge {
                ui.badge(badge).tone(if selected {
                    cpui::Tone::Accent
                } else {
                    cpui::Tone::Neutral
                });
            }
        });
        if response.hovered() {
            ui.set_cursor(cpui::CursorIcon::Pointer);
        }
        response.clicked()
    })
}

/// 空状态：淡色圆形图标、标题、说明与可选操作。
pub fn empty_state(ui: &mut Ui<'_>, icon: IconName, title: &str, description: &str, action: impl FnOnce(&mut Ui<'_>)) {
    let theme = ui.theme();
    ui.column().w_fill().center().gap(10).py(36).children(|ui| {
        ui.container(
            Style::default()
                .size(64, 64)
                .center()
                .rounded(32)
                .bg(accent_tint(&theme)),
        )
        .children(|ui| {
            ui.icon(icon).size(28).text_color(theme.accent);
        });
        ui.heading(title);
        ui.text(description).muted().text_sm().text_align(Align::Center);
        action(ui);
    });
}

/// 可点击的建议标签：悬停与按下有颜色变化，返回是否被点击。
pub fn suggestion_chip(ui: &mut Ui<'_>, key: impl std::hash::Hash, label: &str) -> bool {
    let theme = ui.theme();
    ui.key(key, |ui| {
        let chip = ui
            .row()
            .px(10)
            .py(6)
            .gap(6)
            .items_center()
            .rounded_full()
            .bg(theme.surface)
            .border(1, theme.border)
            .hover(move |s| s.bg(accent_tint(&theme)).border(1, theme.accent))
            .active(move |s| s.bg(accent_tint(&theme).mix(theme.accent, 0.12)));
        let (_, response) = chip.children_with_response(|ui| {
            ui.icon(IconName::Sparkle).size(12).text_color(theme.accent);
            ui.text(label).text_sm();
        });
        if response.hovered() {
            ui.set_cursor(cpui::CursorIcon::Pointer);
        }
        response.clicked()
    })
}

/// 封面：渐变底、装饰圆环与书名首字，像一本竖版小书。
pub fn book_cover(ui: &mut Ui<'_>, title: &str, width: f32, height: f32) {
    let (from, to) = cover_colors(title);
    let initial: String = title
        .chars()
        .find(|c| !c.is_whitespace())
        .map(String::from)
        .unwrap_or_default();
    ui.canvas(width, height).paint(move |p| {
        let rect = Rect::new(0.0, 0.0, width, height);
        p.fill_gradient(
            rect,
            10.0,
            cpui::GradientShape::Linear(160.0),
            &[cpui::ColorStop::new(from, 0.0), cpui::ColorStop::new(to, 1.0)],
        );
        let white = Color::hex(0xffffff);
        p.circle(
            (width * 0.85, height * 0.18),
            width * 0.32,
            width * 0.06,
            white.alpha(0.18),
        );
        p.circle(
            (width * 0.12, height * 0.88),
            width * 0.42,
            width * 0.04,
            white.alpha(0.12),
        );
        let font = cpui::Font::ui((height * 0.34).clamp(18.0, 44.0)).bold();
        let text_width = p.measure(font, &initial);
        p.text(
            font,
            ((width - text_width) / 2.0, height * 0.5 - height * 0.19),
            &initial,
            white,
        );
    });
}
