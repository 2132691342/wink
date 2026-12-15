//! 主题与配色：以靛蓝为主色的浅色、深色两套主题，以及品牌渐变与辅助色。

use cpui::{Color, Gradient, Theme};

/// 主色：靛蓝。
pub const COLOR_ACCENT: u32 = 0x6366f1;

/// 主色悬停：浅靛蓝。
pub const COLOR_ACCENT_SOFT: u32 = 0x818cf8;

/// 主色浅底：淡紫蓝。
pub const COLOR_ACCENT_TINT: u32 = 0xe0e7ff;

/// 画布底色：接近白的冷灰。
pub const COLOR_CANVAS: u32 = 0xf8fafc;

/// 正文墨色：深板岩蓝。
pub const COLOR_INK: u32 = 0x1e293b;

/// 品牌渐变：主色到浅靛蓝，135 度斜向。
pub fn brand_gradient() -> Gradient {
    Gradient::linear(135.0, Color::hex(COLOR_ACCENT), Color::hex(COLOR_ACCENT_SOFT))
}

/// 浅色主题：白卡片、冷灰画布、靛蓝强调。
pub fn light_theme() -> Theme {
    let accent = Color::hex(COLOR_ACCENT);
    let hover = Color::hex(COLOR_ACCENT_SOFT);
    Theme {
        accent,
        accent_hover: hover,
        accent_active: Color::hex(0x4f46e5),
        accent_foreground: Color::hex(0xffffff),
        ring: accent.alpha(0.30),
        selection: accent.alpha(0.20),
        background: Color::hex(COLOR_CANVAS),
        foreground: Color::hex(COLOR_INK),
        surface: Color::hex(0xffffff),
        muted: Color::hex(COLOR_ACCENT_TINT).mix(Color::hex(COLOR_CANVAS), 0.55),
        muted_foreground: Color::hex(0x64748b),
        border: Color::hex(0xe2e8f0),
        border_strong: Color::hex(0xcbd5e1),
        secondary: Color::hex(0xeef2ff),
        secondary_foreground: Color::hex(COLOR_INK),
        tooltip: Color::hex(COLOR_INK),
        tooltip_foreground: Color::hex(COLOR_CANVAS),
        radius: 8.0,
        radius_lg: 14.0,
        motion: 0.18,
        ..Theme::light()
    }
}

/// 深色主题：深蓝底、浅靛蓝强调。
pub fn dark_theme() -> Theme {
    let accent = Color::hex(COLOR_ACCENT_SOFT);
    Theme {
        background: Color::hex(0x0f172a),
        foreground: Color::hex(0xf1f5f9),
        surface: Color::hex(0x1e293b),
        muted: Color::hex(0x334155),
        muted_foreground: Color::hex(0x94a3b8),
        border: Color::hex(0x334155),
        border_strong: Color::hex(0x475569),
        accent,
        accent_hover: Color::hex(0xa5b4fc),
        accent_active: Color::hex(COLOR_ACCENT),
        accent_foreground: Color::hex(0x0f172a),
        secondary: Color::hex(0x283548),
        secondary_foreground: Color::hex(0xf1f5f9),
        ring: accent.alpha(0.40),
        selection: accent.alpha(0.30),
        tooltip: Color::hex(0xf1f5f9),
        tooltip_foreground: Color::hex(0x0f172a),
        radius: 8.0,
        radius_lg: 14.0,
        motion: 0.18,
        ..Theme::dark()
    }
}

/// 强调色的浅底：浅色主题用淡紫蓝，深色主题用半透明强调色。
pub fn accent_tint(theme: &Theme) -> Color {
    if theme.is_dark() {
        theme.accent.alpha(0.16)
    } else {
        Color::hex(COLOR_ACCENT_TINT)
    }
}

/// 卡片阴影：浅色主题轻柔，深色主题加深。
pub fn card_shadow(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0x000000).alpha(0.32)
    } else {
        Color::hex(0x1e293b).alpha(0.06)
    }
}

/// 书籍封面的配色：按书名哈希从几组靛蓝系配色里挑一组，同一本书每次颜色一致。
pub fn cover_colors(title: &str) -> (Color, Color) {
    let mut hash: u32 = 2166136261;
    for byte in title.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(16777619);
    }
    let palettes = [
        (0x6366f1, 0x818cf8),
        (0x4f46e5, 0x7c3aed),
        (0x2563eb, 0x60a5fa),
        (0x0d9488, 0x34d399),
        (0xdb2777, 0xf472b6),
        (0xd97706, 0xfbbf24),
    ];
    let (from, to) = palettes[(hash as usize) % palettes.len()];
    (Color::hex(from), Color::hex(to))
}
