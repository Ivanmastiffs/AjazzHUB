//! AJAZZ HUB visual identity: palette, typography, spacing and widget style.
//!
//! Graphite surfaces with one accent, the red of the official AJAZZ mark,
//! used only for selection, active states and the primary action. Everything that
//! draws uses [`Palette`] so that every page looks like the same product.

use crate::brand;
use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, Style, TextStyle, Theme, Visuals,
};
use std::sync::Arc;

/// Semibold font family, used for titles and emphasised values.
pub const SEMIBOLD: &str = "semibold";

/// Colours of one theme.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Main content background.
    pub canvas: Color32,
    /// Home screen background; the same as the canvas, so every page shares
    /// the home screen's background (user request, 2026-12-11).
    pub stage: Color32,
    /// Sidebar and status bar.
    pub chrome: Color32,
    /// Cards and grouped content.
    pub surface: Color32,
    /// Inputs and secondary buttons.
    pub raised: Color32,
    pub hover: Color32,
    /// Hairline borders and separators.
    pub border: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    /// Text drawn on top of the accent colour.
    pub on_accent: Color32,
    /// Accent tint for selected rows and tabs.
    pub accent_soft: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
}

const fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub const DARK: Palette = Palette {
    canvas: rgb(0x0C0D0F),
    stage: rgb(0x0C0D0F),
    chrome: rgb(0x111214),
    surface: rgb(0x1D1F23),
    raised: rgb(0x26292E),
    hover: rgb(0x2F3238),
    border: rgb(0x2A2D32),
    text: rgb(0xE9EAEC),
    text_secondary: rgb(0xA0A4AB),
    text_muted: rgb(0x6E737B),
    accent: brand::RED,
    on_accent: rgb(0xFFFFFF),
    accent_soft: Color32::from_rgba_premultiplied(0x25, 0x09, 0x0A, 0x29),
    success: rgb(0x5CB98A),
    warning: rgb(0xE3B341),
    error: rgb(0xE5615A),
};

pub const LIGHT: Palette = Palette {
    canvas: rgb(0xEDEFF2),
    stage: rgb(0xEDEFF2),
    chrome: rgb(0xECEEF1),
    surface: rgb(0xFFFFFF),
    // A step darker than the canvas and the sidebar, so a selection, a tag
    // or a switch drawn on them shows (on the white cards as well).
    raised: rgb(0xE2E5EA),
    hover: rgb(0xD8DCE2),
    border: rgb(0xDDE0E5),
    text: rgb(0x1B1D21),
    text_secondary: rgb(0x585D66),
    text_muted: rgb(0x8A8F98),
    accent: rgb(0xD42F35),
    on_accent: rgb(0xFFFFFF),
    accent_soft: Color32::from_rgba_premultiplied(0x1C, 0x06, 0x07, 0x22),
    success: rgb(0x2E9A63),
    warning: rgb(0xB7800E),
    error: rgb(0xC83D36),
};

/// The dark theme for OLED screens: the same surfaces one step from true
/// black (background, sidebar and status bar pure black, so those pixels
/// stay off), the same text, accent and states as [`DARK`].
pub const OLED: Palette = Palette {
    canvas: rgb(0x000000),
    stage: rgb(0x000000),
    chrome: rgb(0x000000),
    surface: rgb(0x0E0F11),
    raised: rgb(0x181A1D),
    hover: rgb(0x212328),
    border: rgb(0x1E2024),
    ..DARK
};

/// Whether the dark theme is drawn as [`OLED`].
static OLED_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Draws the dark theme as [`OLED`] or as [`DARK`].
pub fn set_oled(ctx: &egui::Context, on: bool) {
    OLED_ON.store(on, std::sync::atomic::Ordering::Relaxed);
    let mut dark = style(dark_palette(), true);
    dark.animation_time = ctx.style_of(Theme::Dark).animation_time;
    ctx.set_style_of(Theme::Dark, dark);
}

fn dark_palette() -> &'static Palette {
    if OLED_ON.load(std::sync::atomic::Ordering::Relaxed) {
        &OLED
    } else {
        &DARK
    }
}

/// Palette of the theme the UI is drawn with.
pub fn palette(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        dark_palette()
    } else {
        &LIGHT
    }
}

/// The «Animazioni» setting, read by every animation in the app.
static ANIMATIONS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Hover and switch fades of both themes, in seconds.
const STYLE_ANIMATION: f32 = 0.12;

/// Turns every animation on or off, egui's own included.
pub fn set_animations(ctx: &egui::Context, on: bool) {
    ANIMATIONS.store(on, std::sync::atomic::Ordering::Relaxed);
    ctx.all_styles_mut(|s| s.animation_time = if on { STYLE_ANIMATION } else { 0.0 });
}

pub fn animations() -> bool {
    ANIMATIONS.load(std::sync::atomic::Ordering::Relaxed)
}

/// An animation's duration, or zero when animations are off.
pub fn anim(seconds: f32) -> f32 {
    if animations() { seconds } else { 0.0 }
}

/// Fonts and styles for both themes. Call once at start-up.
pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_style_of(Theme::Dark, style(dark_palette(), true));
    ctx.set_style_of(Theme::Light, style(&LIGHT, false));
}

/// Segoe UI (regular and semibold) from the Windows font folder, the
/// system typeface of Windows. The fonts are read, not shipped; without
/// them egui's built-in font is used.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:\\Windows".into())
        .join("Fonts");
    let regular = std::fs::read(dir.join("segoeui.ttf")).ok();
    let semibold = std::fs::read(dir.join("seguisb.ttf")).ok();

    if let Some(bytes) = regular {
        fonts
            .font_data
            .insert("segoe".into(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".into());
    }
    // Symbols Segoe UI lacks (egui's colour picker has a clipboard), in
    // their monochrome form, before egui's own fallbacks.
    if let Ok(bytes) = std::fs::read(dir.join("seguisym.ttf")) {
        fonts
            .font_data
            .insert("segoe-symbol".into(), Arc::new(FontData::from_owned(bytes)));
        let family = fonts.families.entry(FontFamily::Proportional).or_default();
        let at = family
            .iter()
            .position(|f| f == "segoe")
            .map_or(0, |i| i + 1);
        family.insert(at, "segoe-symbol".into());
    }
    let mut semibold_family = Vec::new();
    if let Some(bytes) = semibold {
        fonts.font_data.insert(
            "segoe-semibold".into(),
            Arc::new(FontData::from_owned(bytes)),
        );
        semibold_family.push("segoe-semibold".to_owned());
    }
    // Fallbacks (symbols, arrows) after the semibold face.
    semibold_family.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), semibold_family);
    // The lighting page of the GoXLR Mini has the typeface of GoXLR Utility.
    let league = include_bytes!("../assets/goxlr/LeagueMono-NarrowRegular.ttf");
    fonts
        .font_data
        .insert(LEAGUE.into(), Arc::new(FontData::from_static(league)));
    let mut league_family = vec![LEAGUE.to_owned()];
    league_family.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts
        .families
        .insert(FontFamily::Name(LEAGUE.into()), league_family);
    ctx.set_fonts(fonts);
}

const LEAGUE: &str = "league-mono";

pub fn league(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(LEAGUE.into()))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Named text styles of the type scale.
pub fn title_style() -> TextStyle {
    TextStyle::Name("title".into())
}

pub fn subtitle_style() -> TextStyle {
    TextStyle::Name("subtitle".into())
}

fn style(p: &Palette, dark: bool) -> Style {
    // Type scale: title 24, heading 18, subtitle 15, body 14, caption 12.
    let text_styles = [
        (title_style(), semibold(24.0)),
        (TextStyle::Heading, semibold(18.0)),
        (subtitle_style(), semibold(15.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    let mut style = Style {
        text_styles,
        ..Style::default()
    };

    let s = &mut style.spacing;
    s.item_spacing = egui::vec2(8.0, 8.0);
    s.button_padding = egui::vec2(12.0, 5.0);
    s.interact_size = egui::vec2(32.0, 30.0);
    s.window_margin = Margin::same(16);
    s.menu_margin = Margin::same(6);
    s.slider_width = 180.0;
    s.combo_width = 180.0;
    s.icon_spacing = 6.0;

    style.animation_time = STYLE_ANIMATION;
    style.visuals = visuals(p, dark);
    style
}

fn visuals(p: &Palette, dark: bool) -> Visuals {
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let radius = CornerRadius::same(6);
    // Every button shows the hand on hover (custom widgets do the same).
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);

    v.override_text_color = None;
    v.weak_text_color = Some(p.text_secondary);
    v.hyperlink_color = p.accent;
    v.faint_bg_color = p.raised;
    // Fields sit just under the surface: on OLED one step above black.
    let oled = p.canvas == OLED.canvas;
    v.extreme_bg_color = match (dark, oled) {
        (true, true) => rgb(0x08090A),
        (true, false) => rgb(0x121316),
        _ => rgb(0xFFFFFF),
    };
    v.text_edit_bg_color = Some(v.extreme_bg_color);
    v.panel_fill = p.canvas;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    let shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 90 } else { 30 }),
    };
    v.window_shadow = shadow;
    v.popup_shadow = shadow;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.error;
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;

    v.selection.bg_fill = p.accent_soft;
    v.selection.stroke = Stroke::new(1.0, p.accent);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = radius;

    w.inactive.bg_fill = p.raised;
    w.inactive.weak_bg_fill = p.raised;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, p.text);
    w.inactive.corner_radius = radius;
    w.inactive.expansion = 0.0;

    w.hovered.bg_fill = p.hover;
    w.hovered.weak_bg_fill = p.hover;
    w.hovered.bg_stroke = Stroke::new(1.0, p.border);
    w.hovered.fg_stroke = Stroke::new(1.5, p.text);
    w.hovered.corner_radius = radius;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = p.hover;
    w.active.weak_bg_fill = p.hover;
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.5, p.text);
    w.active.corner_radius = radius;
    w.active.expansion = 0.0;

    w.open.bg_fill = p.raised;
    w.open.weak_bg_fill = p.raised;
    w.open.bg_stroke = Stroke::new(1.0, p.border);
    w.open.fg_stroke = Stroke::new(1.0, p.text);
    w.open.corner_radius = radius;
    v
}

/// Screen the UI was designed on, in Windows logical pixels (2880×1800 at
/// 200 %). On a larger screen the whole UI is zoomed by the same ratio, so
/// it keeps the proportions it has there.
const DESIGN_SCREEN: egui::Vec2 = egui::vec2(1440.0, 900.0);

/// Zooms the UI to the monitor it is on and makes the window at least
/// `window` points (and no smaller than `min`), within the monitor. Call
/// every frame until it returns true: the monitor size is known from the
/// first frame on.
pub fn fit_to_monitor(ctx: &egui::Context, window: egui::Vec2, min: egui::Vec2) -> bool {
    let (monitor, window_now) = ctx.input(|i| {
        (
            i.viewport().monitor_size,
            i.viewport().inner_rect.map(|r| r.size()),
        )
    });
    let Some(monitor) = monitor else {
        return false;
    };
    // Points depend on the zoom already set (it is saved with the window
    // state): back to logical pixels first.
    let old = ctx.zoom_factor();
    let logical = monitor * old;
    let zoom = zoom_for(logical);
    ctx.set_zoom_factor(zoom);
    // Sizes below are in points after the new zoom.
    let screen = logical / zoom;
    let min = min.min(screen * 0.9);
    let wanted = window.min(screen * 0.9);
    ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(min));
    let too_small = window_now.is_none_or(|size| {
        let points = size * old / zoom;
        points.x < wanted.x * 0.85 || points.y < wanted.y * 0.85
    });
    if too_small {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(wanted));
    }
    true
}

/// The zoom that gives a screen of `logical` pixels the proportions of
/// [`DESIGN_SCREEN`], in steps of 0.05.
fn zoom_for(logical: egui::Vec2) -> f32 {
    let ratio = (logical.x / DESIGN_SCREEN.x).min(logical.y / DESIGN_SCREEN.y);
    ((ratio * 20.0).floor() / 20.0).clamp(1.0, 3.0)
}

/// [`zoom_for`] the primary monitor, known before any window opens: for a
/// fixed-size window that must be created at its final size. Call it before
/// the window toolkit starts, while the process is not yet DPI aware, so
/// Windows reports the screen in logical pixels.
pub fn primary_screen_zoom() -> f32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    // SAFETY: plain query, no pointers.
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    if w <= 0 || h <= 0 {
        return 1.0;
    }
    zoom_for(egui::vec2(w as f32, h as f32))
}
