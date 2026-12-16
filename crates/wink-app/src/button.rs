//! 按钮：默认、悬停、按下、禁用、加载五种状态，悬停放大、按下缩小。
//! 界面里所有按钮都走 [`button`]：状态变化带缓动；没有显式提示时用按钮文字作悬停提示。
//! 按钮画在自己的画布上（比按钮大一圈），缩放不影响布局；Tab 聚焦，Enter 或空格触发。

use std::hash::Hash;
use std::time::Duration;

use cpui::{
    Color, ColorStop, Font, GradientShape, IconName, Key, LineCap, Motion, Painter, Path, Rect, Response, Sizing,
    StrokeStyle, Theme, Ui, Widget,
};

/// 画布比按钮每边多出的像素：放大后不顶到邻居，也不被裁掉。
const BLEED: f32 = 6.0;

/// 悬停时放大到原来的多少倍。
const HOVER_SCALE: f32 = 1.06;

/// 按下时缩小到原来的多少倍。
const PRESS_SCALE: f32 = 0.94;

/// 加载时缩小到原来的多少倍：一眼看得出它在忙。
const LOADING_SCALE: f32 = 0.96;

/// 状态过渡：时长（秒）与曲线，带一点回弹感。
fn transition() -> Motion {
    Motion::new(0.18).cubic_bezier(0.2, 0.0, 0.2, 1.0)
}

/// 加载指示转一圈的时长（秒）。
const SPIN_SECONDS: f32 = 0.9;

/// 按钮的样式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonLook {
    /// 主操作：强调色底。
    #[default]
    Primary,
    /// 次要操作：描边、底色与面板一致。
    Outline,
    /// 没有背景，悬停时出现底色。
    Ghost,
    /// 危险操作：红色底。
    Danger,
}

/// 按钮的大小。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonSize {
    /// 小号：工具栏、列表行内。
    #[default]
    Small,
    /// 中号：表单与对话框。
    Medium,
}

impl ButtonSize {
    /// 按钮高度。
    fn height(self, theme: &Theme) -> f32 {
        match self {
            ButtonSize::Small => theme.control_height_sm + 4.0,
            ButtonSize::Medium => theme.control_height + 2.0,
        }
    }

    /// 文字大小。
    fn font_size(self, theme: &Theme) -> f32 {
        match self {
            ButtonSize::Small => theme.font_size_sm + 1.0,
            ButtonSize::Medium => theme.font_size,
        }
    }

    /// 左右内边距。
    fn padding(self, theme: &Theme) -> f32 {
        match self {
            ButtonSize::Small => theme.spacing * 1.5,
            ButtonSize::Medium => theme.spacing * 2.0,
        }
    }
}

/// 一个按钮的全部设置。
#[derive(Debug, Clone)]
pub struct ButtonSpec<'a> {
    /// 按钮文字；只显示图标时作为无障碍名称与提示。
    pub button_text: &'a str,
    /// 文字前的图标。
    pub button_icon: Option<IconName>,
    /// 样式。
    pub button_look: ButtonLook,
    /// 大小。
    pub button_size: ButtonSize,
    /// 只显示图标。
    pub icon_only: bool,
    /// 禁用：变淡，不响应。
    pub button_disabled: bool,
    /// 加载：显示转圈，不响应。
    pub button_loading: bool,
    /// 悬停提示；`None` 时用按钮文字。
    pub tooltip_text: Option<&'a str>,
    /// 撑满可用宽度。
    pub fill_width: bool,
}

impl<'a> ButtonSpec<'a> {
    /// 以文字构造一个主样式的小号按钮。
    pub fn new(button_text: &'a str) -> ButtonSpec<'a> {
        ButtonSpec {
            button_text,
            button_icon: None,
            button_look: ButtonLook::Primary,
            button_size: ButtonSize::Small,
            icon_only: false,
            button_disabled: false,
            button_loading: false,
            tooltip_text: None,
            fill_width: false,
        }
    }

    /// 设置图标。
    pub fn icon(mut self, icon: IconName) -> Self {
        self.button_icon = Some(icon);
        self
    }

    /// 设置样式。
    pub fn look(mut self, button_look: ButtonLook) -> Self {
        self.button_look = button_look;
        self
    }

    /// 设置大小。
    pub fn size(mut self, button_size: ButtonSize) -> Self {
        self.button_size = button_size;
        self
    }

    /// 只显示图标。
    pub fn icon_only(mut self) -> Self {
        self.icon_only = true;
        self
    }

    /// 禁用。
    pub fn disabled(mut self, button_disabled: bool) -> Self {
        self.button_disabled = button_disabled;
        self
    }

    /// 加载中。
    pub fn loading(mut self, button_loading: bool) -> Self {
        self.button_loading = button_loading;
        self
    }

    /// 设置悬停提示。
    pub fn tooltip(mut self, tooltip_text: &'a str) -> Self {
        self.tooltip_text = Some(tooltip_text);
        self
    }

    /// 撑满可用宽度。
    pub fn fill_width(mut self) -> Self {
        self.fill_width = true;
        self
    }
}

/// 按钮当前的尺寸与状态，供绘制使用。
struct ButtonMetrics {
    /// 按钮主体（不含出血边）的高。
    body_height: f32,
    /// 文字大小。
    font_size: f32,
    /// 文字行的行高。
    line_height: f32,
    /// 图标的边长。
    icon_size: f32,
    /// 图标与文字的间距。
    gap: f32,
    /// 悬停程度，0–1。
    hover: f32,
    /// 按下程度，0–1。
    pressed: f32,
    /// 是否显示文字。
    show_text: bool,
}

/// 按钮本体的矩形：水平占满画布，垂直居中。
fn body_rect(canvas_width: f32, canvas_height: f32, metrics: &ButtonMetrics) -> Rect {
    Rect::new(
        0.0,
        (canvas_height - metrics.body_height) / 2.0,
        canvas_width,
        metrics.body_height,
    )
}

/// 水平方向实际能用的缩放：放大后不超出画布。
fn fit_scale_x(body_width: f32, scale: f32) -> f32 {
    scale.min(1.0 + 2.0 * BLEED / body_width.max(1.0))
}

/// 画一个按钮；返回这一帧它是否被点击（鼠标点击，或聚焦时按 Enter / 空格）。
///
/// `button_key` 在同一个父容器里要唯一：动画状态按它保存。
pub fn button(ui: &mut Ui<'_>, button_key: impl Hash, spec: ButtonSpec<'_>) -> bool {
    button_response(ui, button_key, spec).0
}

/// 画一个按钮，返回点击结果与控件的 [`Response`]：下拉菜单之类的弹出层要挂在它上面。
pub fn button_response(ui: &mut Ui<'_>, button_key: impl Hash, spec: ButtonSpec<'_>) -> (bool, Response) {
    let live = !spec.button_disabled && !spec.button_loading;
    let tooltip_text = spec.tooltip_text.unwrap_or(spec.button_text);
    // 控件自己持有文字与提示：调用方的字符串只在这一帧有效。
    let owned = OwnedSpec {
        button_text: spec.button_text.to_owned(),
        tooltip_text: spec.tooltip_text.map(str::to_owned),
        spec: ButtonSpec {
            button_text: "",
            tooltip_text: None,
            ..spec
        },
    };
    let response = ui
        .add(ActionButton {
            button_key,
            spec: owned,
        })
        .disabled(!live)
        .my(-BLEED)
        .tooltip(tooltip_text)
        .response();
    let keyboard = ui.key_pressed_on(&response, Key::Enter) || ui.key_pressed_on(&response, Key::Space);
    (live && (response.clicked() || keyboard), response)
}

/// 一个按钮控件：画在画布上，状态过渡由 [`button`] 的 `button_key` 标识。
struct ActionButton<K> {
    /// 动画状态的标识。
    button_key: K,
    /// 按钮的设置。
    spec: OwnedSpec,
}

/// 按钮控件持有的设置：文字与提示自带一份，其余借用不到任何东西。
struct OwnedSpec {
    /// 按钮文字。
    button_text: String,
    /// 悬停提示。
    tooltip_text: Option<String>,
    /// 其余设置（文字与提示为空，绘制时用上面的）。
    spec: ButtonSpec<'static>,
}

impl<K: Hash> Widget for ActionButton<K> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let ActionButton {
            button_key,
            spec: owned,
        } = self;
        let spec = ButtonSpec {
            button_text: owned.button_text.as_str(),
            tooltip_text: owned.tooltip_text.as_deref(),
            ..owned.spec
        };
        let theme = ui.theme();
        let live = !spec.button_disabled && !spec.button_loading;
        let font_size = spec.button_size.font_size(&theme);
        let icon_size = font_size + 3.0;
        let gap = theme.spacing * 0.75;
        let show_text = !spec.icon_only || spec.button_icon.is_none() && !spec.button_loading;
        let has_icon = spec.button_loading || spec.button_icon.is_some();
        let fonts = ui.font_system();
        let text_width = if show_text {
            fonts.measure(Font::ui(font_size), spec.button_text)
        } else {
            0.0
        };
        let line_metrics = fonts.metrics(Font::ui(font_size));
        let icon_width = if has_icon { icon_size } else { 0.0 };
        let content_width = if text_width > 0.0 && icon_width > 0.0 {
            text_width + gap + icon_width
        } else {
            text_width + icon_width
        };
        let body_height = spec.button_size.height(&theme);
        let body_width = if spec.icon_only {
            body_height
        } else {
            content_width + spec.button_size.padding(&theme) * 2.0
        };

        // 悬停与按下来自上一帧的命中结果：本帧的命中结果要等画完才知道。
        let (was_hovered, was_pressed) = ui.local((&button_key, "state"), || (false, false));
        let hover = ui.animate_with(
            (&button_key, "hover"),
            if live && was_hovered { 1.0 } else { 0.0 },
            transition(),
        );
        let pressed = ui.animate_with(
            (&button_key, "press"),
            if live && was_pressed { 1.0 } else { 0.0 },
            transition(),
        );
        let metrics = ButtonMetrics {
            body_height,
            font_size,
            line_height: line_metrics.ascent + line_metrics.descent,
            icon_size,
            gap,
            hover,
            pressed,
            show_text,
        };
        let width: Sizing = if spec.fill_width {
            Sizing::FILL
        } else {
            body_width.into()
        };
        let elapsed = ui.elapsed();
        let mut canvas = ui
            .canvas(width, body_height + BLEED * 2.0)
            .keys(&[Key::Enter, Key::Space])
            .aria_role(cpui::accesskit::Role::Button)
            .aria_label(spec.button_text);
        if !live {
            // 禁用与加载时让指针穿过去，底下的内容照常可点。
            canvas = canvas.pointer_events_none();
        }
        let response = canvas.paint(|painter| paint(painter, &spec, &theme, &metrics, content_width, elapsed));
        let state = (response.hovered(), response.pressed());
        if state != (was_hovered, was_pressed) {
            // 状态刚变：立刻再画一帧，过渡才会开始。
            ui.request_repaint();
        }
        ui.local_mut((&button_key, "state"), || (false, false), |saved| *saved = state);
        if spec.button_loading {
            // 转圈要一直重画。
            ui.request_repaint();
        }
        response
    }
}

/// 画出按钮的主体：阴影、底色、边框、图标、文字或加载指示。
fn paint(
    painter: &mut Painter<'_>,
    spec: &ButtonSpec<'_>,
    theme: &Theme,
    metrics: &ButtonMetrics,
    content_width: f32,
    elapsed: Duration,
) {
    let (canvas_width, canvas_height) = painter.size();
    if canvas_width <= 0.0 || canvas_height <= 0.0 {
        return;
    }
    let button_disabled = spec.button_disabled && !spec.button_loading;
    let scale_y = scale_of(metrics.hover, metrics.pressed, spec.button_loading);
    let scale_x = fit_scale_x(canvas_width, scale_y);
    let (fill, border, foreground) = colors_of(spec, theme, metrics.hover, metrics.pressed, button_disabled);
    let body = body_rect(canvas_width, canvas_height, metrics);
    let (center_x, center_y) = (body.x + body.w / 2.0, body.y + body.h / 2.0);
    let rect = Rect::new(
        center_x - body.w * scale_x / 2.0,
        center_y - body.h * scale_y / 2.0,
        body.w * scale_x,
        body.h * scale_y,
    );
    let radius = theme.radius * scale_x.min(scale_y);
    // 悬停时抬起：阴影出现；按下时贴回去：阴影消失。
    let lift = (metrics.hover - metrics.pressed).max(0.0);
    if lift > 0.0 && !button_disabled {
        let shadow = Rect::new(rect.x, rect.y + 2.5 * lift, rect.w, rect.h);
        painter.rounded(shadow, radius, theme.shadow.alpha(theme.shadow.a * 3.0 * lift));
    }
    // 主操作与危险操作在悬停/按下时用渐变，颜色变化更明显。
    let gradient = !button_disabled && matches!(spec.button_look, ButtonLook::Primary | ButtonLook::Danger);
    if gradient {
        let (top, bottom) = if spec.button_look == ButtonLook::Primary {
            (
                fill.mix(Color::hex(0xffffff), 0.08 + 0.06 * metrics.hover),
                fill.mix(Color::hex(0x000000), 0.08 + 0.10 * metrics.pressed),
            )
        } else {
            (
                fill.mix(Color::hex(0xffffff), 0.06 + 0.05 * metrics.hover),
                fill.mix(Color::hex(0x000000), 0.08 + 0.10 * metrics.pressed),
            )
        };
        painter.fill_gradient(
            rect,
            radius,
            GradientShape::Linear(180.0),
            &[ColorStop::new(top, 0.0), ColorStop::new(bottom, 1.0)],
        );
    } else {
        painter.rounded(rect, radius, fill);
    }
    // 悬停时加一圈柔和的强调色描边，一眼看得出可点。
    if metrics.hover > 0.0 && !button_disabled && !spec.button_loading {
        let ring_color = match spec.button_look {
            ButtonLook::Primary | ButtonLook::Danger => Color::hex(0xffffff).alpha(0.28 * metrics.hover),
            _ => theme.accent.alpha(0.55 * metrics.hover),
        };
        let mut outline = Path::new();
        outline.rounded_rect(rect.inset(-1.0, -1.0), radius + 1.0);
        painter.stroke_path(&outline, StrokeStyle::new(1.5), ring_color);
    }
    if let Some(border) = border {
        let mut outline = Path::new();
        outline.rounded_rect(rect.inset(0.5, 0.5), (radius - 0.5).max(0.0));
        painter.stroke_path(&outline, StrokeStyle::new(1.0), border);
    }
    let ring = painter.response().focus_ring();
    if ring > 0.0 {
        let mut outline = Path::new();
        outline.rounded_rect(rect.inset(-1.5, -1.5), radius + 1.5);
        painter.stroke_path(&outline, StrokeStyle::new(3.0), theme.ring.alpha(theme.ring.a * ring));
    }
    let font = Font::ui(metrics.font_size * scale_x);
    let side = metrics.icon_size * scale_x;
    let mut x = center_x - content_width * scale_x / 2.0;
    if spec.button_loading {
        paint_spinner(
            painter,
            Rect::new(x, center_y - side / 2.0, side, side),
            foreground,
            elapsed,
        );
        x += side + metrics.gap * scale_x;
    } else if let Some(icon) = spec.button_icon {
        painter.icon(icon, Rect::new(x, center_y - side / 2.0, side, side), foreground);
        x += side + metrics.gap * scale_x;
    }
    if metrics.show_text {
        painter.text(
            font,
            (x, center_y - metrics.line_height * scale_x / 2.0),
            spec.button_text,
            foreground,
        );
    }
}

/// 当前缩放：默认 1，悬停放大，按下缩小，加载时略小。
fn scale_of(hover: f32, pressed: f32, button_loading: bool) -> f32 {
    let base = if button_loading { LOADING_SCALE } else { 1.0 };
    base + (HOVER_SCALE - 1.0) * hover + (PRESS_SCALE - HOVER_SCALE) * pressed
}

/// 当前的颜色：底色、边框、文字。
fn colors_of(
    spec: &ButtonSpec<'_>,
    theme: &Theme,
    hover: f32,
    pressed: f32,
    button_disabled: bool,
) -> (Color, Option<Color>, Color) {
    let (rest, over, down, foreground, border) = match spec.button_look {
        ButtonLook::Primary => (
            theme.accent,
            theme.accent_hover,
            theme.accent_active,
            theme.accent_foreground,
            None,
        ),
        ButtonLook::Danger => (
            theme.danger,
            theme.danger_hover,
            theme.danger_active,
            theme.danger_foreground,
            None,
        ),
        ButtonLook::Outline => {
            let (rest, over, down) = (theme.surface, theme.muted, theme.muted.mix(theme.foreground, 0.08));
            (rest, over, down, theme.foreground, Some(theme.border_strong))
        }
        ButtonLook::Ghost => {
            let (rest, over, down) = (
                theme.muted.alpha(0.0),
                theme.muted,
                theme.muted.mix(theme.foreground, 0.08),
            );
            (rest, over, down, theme.foreground, None)
        }
    };
    let fill = rest.mix(over, hover).mix(down, pressed);
    let fill = if spec.button_loading {
        fill.mix(theme.muted, 0.35)
    } else {
        fill
    };
    let alpha = if button_disabled { theme.disabled_opacity } else { 1.0 };
    let fade = |color: Color| color.alpha(color.a * alpha);
    (fade(fill), border.map(fade), fade(foreground))
}

/// 画一个转圈的加载指示。
fn paint_spinner(painter: &mut Painter<'_>, rect: Rect, color: Color, elapsed: Duration) {
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    let radius = (rect.w / 2.0 - 1.5).max(1.0);
    let angle = (elapsed.as_secs_f32() / SPIN_SECONDS).fract() * std::f32::consts::TAU;
    let mut arc = Path::new();
    arc.arc((cx, cy), radius, angle, angle + std::f32::consts::PI * 1.35);
    painter.stroke_path(&arc, StrokeStyle::new(2.0).cap(LineCap::Round), color);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics() -> ButtonMetrics {
        ButtonMetrics {
            body_height: 28.0,
            font_size: 13.0,
            line_height: 18.0,
            icon_size: 16.0,
            gap: 6.0,
            hover: 0.0,
            pressed: 0.0,
            show_text: true,
        }
    }

    /// 五种状态：悬停放大、按下缩小、加载略小，每种外观有自己的配色，缩放不出画布。
    #[test]
    fn the_five_button_states_hold_their_contract() {
        // 缩放：过渡的中间值落在两端之间。
        assert_eq!(scale_of(0.0, 0.0, false), 1.0);
        assert!(scale_of(1.0, 0.0, false) > 1.0, "悬停放大");
        assert!(scale_of(1.0, 1.0, false) < 1.0, "按下缩小");
        assert!(scale_of(1.0, 1.0, false) < scale_of(0.0, 0.0, false));
        assert!(scale_of(0.0, 0.0, true) < 1.0, "加载时略小");
        let half = scale_of(0.5, 0.0, false);
        assert!(half > 1.0 && half < scale_of(1.0, 0.0, false), "过渡中间值落在两端之间");

        // 放大的按钮不能超出画布：窄按钮放满，宽按钮只放到画布允许的程度。
        for width in [28.0, 96.0, 400.0] {
            let scale_x = fit_scale_x(width, HOVER_SCALE);
            assert!(width * scale_x <= width + 2.0 * BLEED, "宽 {width} 放大后超出画布");
        }
        assert_eq!(fit_scale_x(96.0, HOVER_SCALE), HOVER_SCALE);
        assert!(fit_scale_x(400.0, HOVER_SCALE) < HOVER_SCALE);
        assert_eq!(fit_scale_x(400.0, PRESS_SCALE), PRESS_SCALE);

        // 每种外观的配色：悬停、按下、禁用都看得出来。
        let theme = Theme::light();
        let spec = ButtonSpec::new("保存");
        let rest = colors_of(&spec, &theme, 0.0, 0.0, false);
        let over = colors_of(&spec, &theme, 1.0, 0.0, false);
        let down = colors_of(&spec, &theme, 1.0, 1.0, false);
        let off = colors_of(&spec, &theme, 0.0, 0.0, true);
        assert_ne!(rest.0, over.0, "悬停换色");
        assert_ne!(over.0, down.0, "按下换色");
        assert!(off.0.a < rest.0.a, "禁用变淡");
        assert!(off.2.a < rest.2.a, "禁用时文字变淡");

        // 描边按钮有边框，幽灵按钮没有；幽灵按钮悬停时才出现底色。
        let outline = ButtonSpec::new("取消").look(ButtonLook::Outline);
        let ghost = ButtonSpec::new("取消").look(ButtonLook::Ghost);
        assert!(colors_of(&outline, &theme, 0.0, 0.0, false).1.is_some());
        assert!(colors_of(&ghost, &theme, 0.0, 0.0, false).1.is_none());
        assert_eq!(
            colors_of(&ghost, &theme, 0.0, 0.0, false).0.a,
            0.0,
            "幽灵按钮默认没有底色"
        );
        assert!(colors_of(&ghost, &theme, 1.0, 0.0, false).0.a > 0.0, "悬停时出现底色");

        // 按钮正文居中放在画布里，四周留出放大用的余量。
        assert_eq!(
            body_rect(96.0, 28.0 + BLEED * 2.0, &metrics()),
            Rect::new(0.0, BLEED, 96.0, 28.0)
        );
    }
}
