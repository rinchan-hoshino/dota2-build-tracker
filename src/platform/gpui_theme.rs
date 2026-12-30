//! Forged Bronze Theater (Mode 2) & Obsidian Iron (Mode 1) GPUI visual design system.
//!
//! Aligns pixel-for-pixel with `DIVERGE_DESIGN_V2.md` §4.2:
//! - Architectural crisp corners (0-2px), 3-layer bronze outer frame with 45-degree chamfered
//!   corner armor plates & rivets, central diamond boss divider, `─── ◆ Section ◆ ───` eyebrow.
//! - Zero Emoji anywhere: every glyph is crisp inline vector SVG rendered via `gpui::svg().data(...)`.
//! - Single unified interactive primitive (`forged_interactive`) guaranteeing `PointingHand`,
//!   metallic hover highlight, active press depth, and mouse-up-inside-bounds trigger semantics.

use gpui::{
    div, hsla, px, rgb, rgba, svg, AnyElement, ClickEvent, CursorStyle, Div, ElementId, Hsla,
    InteractiveElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Svg, Window, App,
};

use crate::core::model::{AppMode, OpacityPreset};
use crate::core::ui_nav::{HoverTone, Rgba8};

/// Dual-font stack constants — single exact DirectWrite family names (DirectWrite resolves
/// CJK/Korean/Japanese/Cyrillic glyph fallbacks automatically via `GetSystemFontFallback`;
/// comma-separated CSS font lists fail `IDWriteFontSet::GetMatchingFonts`).
pub const FONT_SERIF: &str = "Georgia";
pub const FONT_SANS: &str = "Segoe UI";

/// Forged Bronze Theater & Obsidian Iron color palette (pre-scaled by `OpacityPreset`).
#[derive(Debug, Clone, Copy)]
pub struct ForgedPalette {
    pub bg_base: Hsla,
    pub bg_elevated: Hsla,
    pub bg_recessed: Hsla,
    pub bg_topbar: Hsla,
    pub bg_card: Hsla,
    pub bg_card_hover: Hsla,
    pub bg_well: Hsla,
    pub bg_popover: Hsla,

    pub bronze_outer: Hsla,
    pub bronze_inner: Hsla,
    pub bronze_hairline: Hsla,
    pub iron_trench: Hsla,

    pub gold_bright: Hsla,
    pub gold_plate_bg: Hsla,
    pub gold_plate_border: Hsla,
    pub gold_soft_fill: Hsla,

    pub text_ivory: Hsla,
    pub text_warm: Hsla,
    pub text_muted: Hsla,
    pub text_dim: Hsla,

    pub purple_arcane: Hsla,
    pub purple_antique_bg: Hsla,
    pub purple_antique_border: Hsla,

    pub aghanim_blue_bg: Hsla,
    pub aghanim_blue_border: Hsla,

    pub radiant_green: Hsla,
    pub radiant_bg: Hsla,
    pub dire_red: Hsla,
    pub dire_bg: Hsla,

    pub cyan_option: Hsla,
    pub danger_bg: Hsla,
    pub danger_border: Hsla,
    pub danger_text: Hsla,
}

fn hex_alpha(hex: u32, alpha: f32) -> Hsla {
    let mut c: Hsla = rgb(hex).into();
    c.a = alpha.clamp(0.0, 1.0);
    c
}

/// Convert single-source `Rgba8` color into GPUI `Hsla` with identical RGB + alpha channels.
#[inline]
pub fn rgba8_to_hsla(c: Rgba8) -> Hsla {
    let hex = ((c.r as u32) << 16) | ((c.g as u32) << 8) | (c.b as u32);
    hex_alpha(hex, c.a)
}

impl ForgedPalette {
    pub fn for_mode(mode: AppMode, opacity: OpacityPreset, click_through: bool) -> Self {
        let profile = opacity.surface_alphas(click_through);
        let a = profile.bg_alpha;
        let card_a = profile.card_alpha;
        let well_a = profile.well_alpha;
        match mode {
            AppMode::Midway => Self {
                bg_base: hex_alpha(0x130E1C, a),
                bg_elevated: hex_alpha(0x1B1428, card_a),
                bg_recessed: hex_alpha(0x0E0A16, well_a),
                bg_topbar: hex_alpha(0x181124, card_a),
                bg_card: hex_alpha(0x1D162B, card_a),
                bg_card_hover: hex_alpha(0x261D37, card_a),
                bg_well: hex_alpha(0x120D1B, well_a),
                bg_popover: hex_alpha(0x171122, 0.98),

                bronze_outer: hex_alpha(0x8F7144, 0.95),
                bronze_inner: hex_alpha(0xA9874D, 0.62),
                bronze_hairline: hex_alpha(0x7D633E, 0.55),
                iron_trench: hex_alpha(0x08060C, 0.98),

                gold_bright: hex_alpha(0xF3C35A, 1.0),
                gold_plate_bg: hex_alpha(0x4A3822, 0.96),
                gold_plate_border: hex_alpha(0xD8AF60, 0.95),
                gold_soft_fill: hex_alpha(0xF3C35A, 0.14),

                text_ivory: hex_alpha(0xF5E7C6, 1.0),
                text_warm: hex_alpha(0xEAE3D5, 1.0),
                text_muted: hex_alpha(0x9C94A8, 1.0),
                text_dim: hex_alpha(0x6E667A, 1.0),

                purple_arcane: hex_alpha(0xD977F8, 1.0),
                purple_antique_bg: hex_alpha(0x28173A, 0.94),
                purple_antique_border: hex_alpha(0x8F5CC8, 0.88),

                aghanim_blue_bg: hex_alpha(0x152744, 0.96),
                aghanim_blue_border: hex_alpha(0x4E8DF5, 0.95),

                radiant_green: hex_alpha(0x52D68A, 1.0),
                radiant_bg: hex_alpha(0x142A20, 0.92),
                dire_red: hex_alpha(0xE06C5A, 1.0),
                dire_bg: hex_alpha(0x2D1618, 0.92),

                cyan_option: hex_alpha(0x68CCD4, 1.0),
                danger_bg: hex_alpha(0x3E1818, 0.96),
                danger_border: hex_alpha(0xD6534C, 0.95),
                danger_text: hex_alpha(0xFFFFFF, 1.0),
            },
            AppMode::DraftBp => Self {
                bg_base: hex_alpha(0x0F1318, a),
                bg_elevated: hex_alpha(0x161C23, card_a),
                bg_recessed: hex_alpha(0x0B0E12, well_a),
                bg_topbar: hex_alpha(0x13181F, card_a),
                bg_card: hex_alpha(0x181F27, card_a),
                bg_card_hover: hex_alpha(0x212B36, card_a),
                bg_well: hex_alpha(0x0E1216, well_a),
                bg_popover: hex_alpha(0x141A21, 0.98),

                bronze_outer: hex_alpha(0x8F7144, 0.95),
                bronze_inner: hex_alpha(0xA9874D, 0.58),
                bronze_hairline: hex_alpha(0x6E5838, 0.50),
                iron_trench: hex_alpha(0x07090C, 0.98),

                gold_bright: hex_alpha(0xF3C35A, 1.0),
                gold_plate_bg: hex_alpha(0x463520, 0.96),
                gold_plate_border: hex_alpha(0xD8AF60, 0.95),
                gold_soft_fill: hex_alpha(0xF3C35A, 0.14),

                text_ivory: hex_alpha(0xF5E7C6, 1.0),
                text_warm: hex_alpha(0xE8E2D6, 1.0),
                text_muted: hex_alpha(0x8E9AA6, 1.0),
                text_dim: hex_alpha(0x616D78, 1.0),

                purple_arcane: hex_alpha(0xD977F8, 1.0),
                purple_antique_bg: hex_alpha(0x241936, 0.94),
                purple_antique_border: hex_alpha(0x8F5CC8, 0.88),

                aghanim_blue_bg: hex_alpha(0x152744, 0.96),
                aghanim_blue_border: hex_alpha(0x4E8DF5, 0.95),

                radiant_green: hex_alpha(0x52D68A, 1.0),
                radiant_bg: hex_alpha(0x122920, 0.92),
                dire_red: hex_alpha(0xE06C5A, 1.0),
                dire_bg: hex_alpha(0x2E1617, 0.92),

                cyan_option: hex_alpha(0x68CCD4, 1.0),
                danger_bg: hex_alpha(0x3E1818, 0.96),
                danger_border: hex_alpha(0xD6534C, 0.95),
                danger_text: hex_alpha(0xFFFFFF, 1.0),
            },
        }
    }
}

/// Pure inline SVG icon library (ZERO Emoji).
/// All SVGs use `currentColor` (except gold coin highlights when tinted) so `.text_color(...)`
/// styles them cleanly in GPUI.
pub mod icons {
    pub const COIN_STACK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><ellipse cx="8" cy="11.5" rx="5.5" ry="2.5" fill="currentColor" opacity="0.55"/><ellipse cx="8" cy="8.2" rx="5.5" ry="2.5" fill="currentColor" opacity="0.82"/><ellipse cx="8" cy="4.8" rx="5.5" ry="2.5" fill="currentColor"/></svg>"##;

    pub const DIAMOND_BOSS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none"><path d="M6 1L11 6L6 11L1 6L6 1Z" fill="currentColor"/><path d="M6 3L9 6L6 9L3 6L6 3Z" fill="#FFF3CF" opacity="0.55"/></svg>"##;

    pub const CLICK_THROUGH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M3 2.5L12.5 8L8.2 9.1L6.6 13.5L3 2.5Z" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><path d="M10.5 10.5L13.5 13.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>"##;

    pub const PIN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M6 2.5H10L9.5 6.5L12 8.5V10H8.7V13.8L8 14.5L7.3 13.8V10H4V8.5L6.5 6.5L6 2.5Z" fill="currentColor"/></svg>"##;

    pub const SETTINGS: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><circle cx="8" cy="8" r="2.3" stroke="currentColor" stroke-width="1.5"/><path d="M8 1.8V3.4M8 12.6V14.2M1.8 8H3.4M12.6 8H14.2M3.6 3.6L4.7 4.7M11.3 11.3L12.4 12.4M12.4 3.6L11.3 4.7M4.7 11.3L3.6 12.4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>"##;

    pub const COLLAPSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M3.5 8.5H12.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>"##;

    pub const EXPAND: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M4 6L8 10L12 6" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

    pub const CLOSE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M4.2 4.2L11.8 11.8M11.8 4.2L4.2 11.8" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>"##;

    pub const STAR_FILLED: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M8 1.6L9.9 5.5L14.2 6.1L11.1 9.1L11.8 13.4L8 11.4L4.2 13.4L4.9 9.1L1.8 6.1L6.1 5.5L8 1.6Z" fill="currentColor"/></svg>"##;

    pub const STAR_OUTLINE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M8 2.2L9.7 5.7L13.6 6.2L10.8 8.9L11.5 12.8L8 10.9L4.5 12.8L5.2 8.9L2.4 6.2L6.3 5.7L8 2.2Z" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round"/></svg>"##;

    pub const CHEVRON_DOWN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M4 6L8 10L12 6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

    pub const CHEVRON_UP: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M4 10L8 6L12 10" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

    pub const CHEVRON_RIGHT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M6 4L10 8L6 12" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

    pub const ARROW_LEFT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M10 3.5L5.5 8L10 12.5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

    pub const REFRESH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M12.8 7.5A4.8 4.8 0 1 1 11.4 4.1M11.4 2V4.5H8.9" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

    pub const COPY: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><rect x="5.5" y="5.5" width="7.5" height="8" rx="1" stroke="currentColor" stroke-width="1.4"/><path d="M3.5 10.5H3V3H10.5V3.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>"##;

    pub const CHECK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M3.2 8.4L6.5 11.7L12.8 4.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

    pub const EXTERNAL_LINK: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M9.5 3H13V6.5M13 3L7.5 8.5M11.5 9V12.5H3.5V4.5H7" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>"##;

    pub const SEARCH: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><circle cx="7.2" cy="7.2" r="4.3" stroke="currentColor" stroke-width="1.5"/><path d="M10.5 10.5L13.6 13.6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>"##;

    pub const BAN: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><circle cx="8" cy="8" r="5.3" stroke="currentColor" stroke-width="1.5"/><path d="M4.3 4.3L11.7 11.7" stroke="currentColor" stroke-width="1.5"/></svg>"##;

    pub const AUGMENT_GEAR: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><path d="M8 1.8L9.8 4.6L13.1 4.9L11.3 7.8L12.6 10.9L9.4 11.7L8 14.3L6.6 11.7L3.4 10.9L4.7 7.8L2.9 4.9L6.2 4.6L8 1.8Z" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><circle cx="8" cy="8" r="2.1" fill="currentColor"/></svg>"##;

    pub const CORNER_TL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14" fill="none"><path d="M0 14V5L5 0H14V2.2H6L2.2 6V14H0Z" fill="currentColor"/><circle cx="5.2" cy="5.2" r="1.4" fill="#F3C35A"/></svg>"##;

    pub const CORNER_TR: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14" fill="none"><path d="M14 14V5L9 0H0V2.2H8L11.8 6V14H14Z" fill="currentColor"/><circle cx="8.8" cy="5.2" r="1.4" fill="#F3C35A"/></svg>"##;

    pub const CORNER_BL: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14" fill="none"><path d="M0 0V9L5 14H14V11.8H6L2.2 8V0H0Z" fill="currentColor"/><circle cx="5.2" cy="8.8" r="1.4" fill="#F3C35A"/></svg>"##;

    pub const CORNER_BR: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14" fill="none"><path d="M14 0V9L9 14H0V11.8H8L11.8 8V0H14Z" fill="currentColor"/><circle cx="8.8" cy="8.8" r="1.4" fill="#F3C35A"/></svg>"##;
}

/// Render an inline vector SVG icon tinted with `color`.
pub fn svg_icon(bytes: &'static [u8], size_px: f32, color: Hsla) -> Svg {
    svg()
        .data(bytes)
        .w(px(size_px))
        .h(px(size_px))
        .text_color(color)
        .flex_shrink_0()
}

/// Unified hover & press styling primitive honoring `ui.unified_hover_state`.
///
/// Uses GPUI's stateful `on_click` (fires on mouse-up ONLY when down+up occurred inside
/// the same hitbox; dragging outside cancels), `CursorStyle::PointingHand`, metallic hover
/// lift, and subtle 1px press depth (`active`).
pub fn forged_interactive(
    id: impl Into<ElementId>,
    tone: HoverTone,
    p: &ForgedPalette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (hover_bg, hover_border, active_bg) = match tone {
        HoverTone::Standard => (
            rgba(0x362A44E8).into(),
            p.gold_plate_border,
            rgba(0x281F34F2).into(),
        ),
        HoverTone::Active => (
            rgba(0x5B462AF5).into(),
            p.gold_bright,
            rgba(0x3E2F1BF5).into(),
        ),
        HoverTone::Danger => (
            p.danger_bg,
            p.danger_border,
            rgba(0x2B1010FA).into(),
        ),
        HoverTone::CardRow => (
            p.bg_card_hover,
            p.bronze_outer,
            p.bg_recessed,
        ),
        HoverTone::Accent => (
            rgba(0x243D69F5).into(),
            p.gold_bright,
            rgba(0x16294AF5).into(),
        ),
        HoverTone::Scrollbar => (
            p.gold_plate_border,
            p.gold_bright,
            p.gold_bright,
        ),
    };

    div()
        .id(id)
        .cursor(CursorStyle::PointingHand)
        .hover(move |s| s.bg(hover_bg).border_color(hover_border))
        .active(move |s| s.bg(active_bg).pt(px(1.0)))
        .on_click(on_click)
}

/// Circular 24x24 forged bronze top-bar medallion button.
pub fn bronze_medallion(
    id: impl Into<ElementId>,
    icon_bytes: &'static [u8],
    active: bool,
    danger: bool,
    p: &ForgedPalette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let tone = if danger {
        HoverTone::Danger
    } else if active {
        HoverTone::Active
    } else {
        HoverTone::Standard
    };
    let (bg, border, icon_col) = if active {
        (p.gold_plate_bg, p.gold_bright, p.gold_bright)
    } else {
        (p.bg_recessed, p.bronze_hairline, p.text_warm)
    };

    forged_interactive(id, tone, p, on_click)
        .w(px(24.0))
        .h(px(24.0))
        .rounded(px(12.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center()
        .child(svg_icon(icon_bytes, 12.0, icon_col))
}

/// Section eyebrow divider: `─── ◆ Title ◆ ───`.
pub fn section_eyebrow(title: impl Into<SharedString>, p: &ForgedPalette) -> Div {
    let line = || {
        div()
            .flex_1()
            .h(px(1.0))
            .bg(p.bronze_hairline)
    };
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(6.0))
        .my(px(4.0))
        .child(line())
        .child(svg_icon(icons::DIAMOND_BOSS, 7.0, p.gold_plate_border))
        .child(
            div()
                .text_size(px(11.0))
                .font_family(FONT_SERIF)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(p.text_ivory)
                .child(title.into()),
        )
        .child(svg_icon(icons::DIAMOND_BOSS, 7.0, p.gold_plate_border))
        .child(line())
}

/// Outer Forged Bronze 3-layer armor frame with 45-degree corner brackets & rivets.
pub fn forged_armor_shell(p: &ForgedPalette, content: AnyElement) -> Div {
    div()
        .relative()
        .size_full()
        .bg(p.iron_trench)
        .p(px(2.0))
        .border_2()
        .border_color(p.bronze_outer)
        .child(
            div()
                .relative()
                .size_full()
                .bg(p.bg_base)
                .border_1()
                .border_color(p.bronze_inner)
                .overflow_hidden()
                .child(content),
        )
        // Four forged bronze corner armor plates with rivets
        .child(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .child(svg_icon(icons::CORNER_TL, 12.0, p.bronze_outer)),
        )
        .child(
            div()
                .absolute()
                .top(px(0.0))
                .right(px(0.0))
                .child(svg_icon(icons::CORNER_TR, 12.0, p.bronze_outer)),
        )
        .child(
            div()
                .absolute()
                .bottom(px(0.0))
                .left(px(0.0))
                .child(svg_icon(icons::CORNER_BL, 12.0, p.bronze_outer)),
        )
        .child(
            div()
                .absolute()
                .bottom(px(0.0))
                .right(px(0.0))
                .child(svg_icon(icons::CORNER_BR, 12.0, p.bronze_outer)),
        )
}

/// Keep unused hsla import helper available for programmatic tinting.
#[inline]
pub fn tint_hsla(h: f32, s: f32, l: f32, a: f32) -> Hsla {
    hsla(h, s, l, a)
}
