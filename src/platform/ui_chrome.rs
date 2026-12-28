//! Shared Forged-Iron & Weathered-Bronze UI shell, theme tokens, and reusable primitives.
//! Single source of truth for BOTH Mode 1 (`ui.rs`) and Mode 2 (`midway_ui.rs`).
//! Zero duplicated palette constants, zero duplicated top-bar / collapsed-capsule / footer code.

use crate::core::i18n::{Language, LanguagePref};
use crate::core::model::{AppMode, OpacityPreset, SurfaceAlphaProfile};
use crate::core::ui_nav::{
    AboutModalLayout, CollapsedStripLayout, NavRect, ScrollbarDragState, ScrollbarGeometry,
    SettingsPopoverLayout, TopBarLayout, COLLAPSED_WINDOW_H, COLLAPSED_WINDOW_W, DRAFT_WINDOW_W,
};
use crate::core::updater::{UpdateState, CURRENT_VERSION};
use crate::platform::d2d::{
    draw_line, draw_text_simple, fill_chamfer_rect, fill_diamond, fill_rect, stroke_chamfer_rect,
    stroke_circle, stroke_rect, GraphicsEngine,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};

pub const EXPANDED_W: f32 = DRAFT_WINDOW_W;
pub const EXPANDED_H: f32 = 600.0;
pub const COLLAPSED_W: f32 = COLLAPSED_WINDOW_W;
pub const COLLAPSED_H: f32 = COLLAPSED_WINDOW_H;
pub const FOOTER_Y: f32 = 576.0;
pub const FOOTER_H: f32 = 24.0;

/// Single source of truth for all Fulcrum UI colors across Mode 1, Mode 2, and the floating `穿透` button.
pub mod theme {
    use crate::platform::d2d::rgba;
    use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

    // Surfaces
    pub const BG_OBSIDIAN: D2D1_COLOR_F = rgba(11, 13, 16, 0.98);
    pub const BG_SLATE_1: D2D1_COLOR_F = rgba(19, 22, 28, 1.0);
    pub const BG_SLATE_2: D2D1_COLOR_F = rgba(27, 31, 39, 1.0);
    pub const BG_SLATE_HOVER: D2D1_COLOR_F = rgba(36, 42, 54, 1.0);
    pub const BG_WELL: D2D1_COLOR_F = rgba(14, 17, 22, 1.0);
    pub const BG_BAN_WELL: D2D1_COLOR_F = rgba(15, 17, 21, 1.0);
    pub const BG_EMPTY_SLOT: D2D1_COLOR_F = rgba(15, 18, 24, 1.0);

    // Accents
    pub const BRONZE_GOLD: D2D1_COLOR_F = rgba(190, 156, 90, 1.0);
    pub const BRONZE_DIM: D2D1_COLOR_F = rgba(114, 93, 55, 1.0);
    pub const BRONZE_DARK: D2D1_COLOR_F = rgba(59, 49, 32, 1.0);
    pub const BRONZE_WELL: D2D1_COLOR_F = rgba(36, 30, 20, 0.96);

    pub const ANTIQUE_PURP: D2D1_COLOR_F = rgba(188, 126, 242, 1.0);
    pub const ANTIQUE_WELL: D2D1_COLOR_F = rgba(38, 22, 54, 0.96);

    pub const TEAL_ACCENT: D2D1_COLOR_F = rgba(58, 198, 176, 1.0);
    pub const TEAL_WELL: D2D1_COLOR_F = rgba(16, 38, 36, 0.96);

    pub const RADIANT: D2D1_COLOR_F = rgba(62, 142, 99, 1.0);
    pub const RADIANT_GLOW: D2D1_COLOR_F = rgba(62, 142, 99, 0.18);
    pub const RADIANT_WELL: D2D1_COLOR_F = rgba(18, 35, 27, 0.96);

    pub const DIRE: D2D1_COLOR_F = rgba(158, 50, 45, 1.0);
    pub const DIRE_GLOW: D2D1_COLOR_F = rgba(158, 50, 45, 0.20);
    pub const DIRE_WELL: D2D1_COLOR_F = rgba(36, 18, 19, 0.96);
    pub const DIRE_BORDER: D2D1_COLOR_F = rgba(110, 38, 35, 0.90);

    pub const WIN_POS: D2D1_COLOR_F = rgba(82, 178, 120, 1.0);
    pub const WIN_NEG: D2D1_COLOR_F = rgba(196, 85, 78, 1.0);
    pub const WARN_AMBER: D2D1_COLOR_F = rgba(224, 166, 82, 1.0);

    // Text
    pub const TEXT_IVORY: D2D1_COLOR_F = rgba(232, 226, 212, 1.0);
    pub const TEXT_ASH: D2D1_COLOR_F = rgba(158, 152, 140, 1.0);
    pub const TEXT_IRON: D2D1_COLOR_F = rgba(102, 99, 92, 1.0);
}

#[inline]
pub fn nav_to_d2d(r: NavRect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

#[inline]
pub fn with_alpha(mut c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    c.a = a.clamp(0.0, 1.0);
    c
}

#[inline]
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

#[inline]
pub fn hovered(r: D2D_RECT_F, pt: Option<(f32, f32)>) -> bool {
    match pt {
        Some((x, y)) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom,
        None => false,
    }
}

pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else if max_chars > 1 {
        let mut out: String = s.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    } else {
        s.chars().take(max_chars).collect()
    }
}

/// Draw the unified Forged-Iron window shell background + header band (`460 × 600` DIP).
pub fn draw_window_shell(dc: &ID2D1DeviceContext, gfx: &GraphicsEngine, alpha: SurfaceAlphaProfile) {
    let bg_obsidian = with_alpha(theme::BG_OBSIDIAN, alpha.bg_alpha);
    let bg_slate_1 = with_alpha(theme::BG_SLATE_1, alpha.card_alpha);

    let frame = rect(0.5, 0.5, EXPANDED_W - 1.0, EXPANDED_H - 1.0);
    fill_chamfer_rect(dc, gfx, frame, 8.0, bg_obsidian);
    fill_chamfer_rect(dc, gfx, rect(1.0, 1.0, EXPANDED_W - 2.0, 35.0), 8.0, bg_slate_1);
    fill_rect(dc, rect(1.0, 10.0, EXPANDED_W - 2.0, 26.0), bg_slate_1);
    fill_rect(dc, rect(9.0, 1.0, EXPANDED_W - 18.0, 1.8), theme::BRONZE_GOLD);
    draw_line(dc, 1.0, 36.0, EXPANDED_W - 1.0, 36.0, theme::BRONZE_DARK, 1.0);
}

/// Draw the crisp outer 1px forged-iron border after all interior content has been painted.
pub fn draw_window_shell_border(dc: &ID2D1DeviceContext, gfx: &GraphicsEngine) {
    let frame = rect(0.5, 0.5, EXPANDED_W - 1.0, EXPANDED_H - 1.0);
    stroke_chamfer_rect(dc, gfx, frame, 8.0, theme::BRONZE_DARK, 1.0);
}

/// Draw a styled monogram badge (`贝` / `BEX`) when a hero portrait is absent from the Dota 2 atlas
/// (e.g. Midway custom hero `npc_dota_hero_bex`), guaranteeing ZERO blank black boxes.
pub fn draw_hero_monogram(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    r: D2D_RECT_F,
    zh: &str,
    short: &str,
) {
    fill_rect(dc, r, theme::BRONZE_WELL);
    stroke_rect(dc, r, theme::BRONZE_GOLD, 1.0);
    let glyph: String = zh
        .chars()
        .next()
        .map(|c| c.to_string())
        .unwrap_or_else(|| short.chars().take(3).collect::<String>().to_ascii_uppercase());
    if let Ok(fmt) = gfx.create_text_format(
        (r.bottom - r.top) * 0.48,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) {
        draw_text_simple(dc, gfx, &glyph, &fmt, r, theme::BRONZE_GOLD);
    }
}

/// Draw a unified chamfered chip / toggle button.
#[allow(clippy::too_many_arguments)]
pub fn draw_chip(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    r: D2D_RECT_F,
    label: &str,
    active: bool,
    accent: D2D1_COLOR_F,
    accent_bg: D2D1_COLOR_F,
    alpha: SurfaceAlphaProfile,
    hover_pos: Option<(f32, f32)>,
    font_size: f32,
) {
    let is_hov = hovered(r, hover_pos);
    let bg = if is_hov {
        with_alpha(theme::BG_SLATE_HOVER, alpha.card_alpha)
    } else if active {
        with_alpha(accent_bg, alpha.well_alpha)
    } else {
        with_alpha(theme::BG_SLATE_2, alpha.card_alpha)
    };
    let bdr = if active { accent } else { theme::BRONZE_DARK };
    let fg = if active { accent } else { theme::TEXT_ASH };

    fill_chamfer_rect(dc, gfx, r, 2.5, bg);
    stroke_chamfer_rect(dc, gfx, r, 2.5, bdr, if active { 0.9 } else { 0.8 });
    let avail_w = (r.right - r.left - 4.0).max(8.0);
    let mut fit_sz = font_size;
    while fit_sz > 6.8 {
        if let Ok(fmt) = gfx.create_text_format(
            fit_sz,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        ) {
            let (tw, _) = gfx.measure_text(label, &fmt, 400.0);
            if tw <= avail_w || fit_sz <= 7.0 {
                draw_text_simple(dc, gfx, label, &fmt, r, fg);
                break;
            }
        } else {
            break;
        }
        fit_sz -= 0.5;
    }
}

/// Generic N-segment tab bar (`[BP | 迷乱]`, `[AP | CM]`, archetype tabs, `其他` 5-category bar).
/// Returns the exact bounding `D2D_RECT_F` of each segment in order.
#[allow(clippy::too_many_arguments)]
pub fn draw_segmented_bar(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    bounds: D2D_RECT_F,
    labels: &[&str],
    active_idx: usize,
    alpha: SurfaceAlphaProfile,
    hover_pos: Option<(f32, f32)>,
    font_size: f32,
) -> Vec<D2D_RECT_F> {
    let n = labels.len();
    if n == 0 {
        return Vec::new();
    }
    let w = (bounds.right - bounds.left).max(1.0);
    let h = (bounds.bottom - bounds.top).max(1.0);
    let seg_w = w / (n as f32);

    fill_chamfer_rect(
        dc,
        gfx,
        bounds,
        3.0,
        with_alpha(theme::BG_SLATE_2, alpha.card_alpha),
    );

    let fmt = gfx.create_text_format(
        font_size,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    );

    let mut rects = Vec::with_capacity(n);
    for (i, &lbl) in labels.iter().enumerate() {
        let sx = bounds.left + (i as f32) * seg_w;
        let sw = if i + 1 == n {
            bounds.right - sx
        } else {
            seg_w
        };
        let sr = rect(sx, bounds.top, sw, h);
        let is_act = i == active_idx;
        let is_hov = hovered(sr, hover_pos);

        if is_act {
            fill_rect(
                dc,
                rect(sr.left + 1.0, sr.top + 1.0, (sw - 2.0).max(1.0), (h - 2.0).max(1.0)),
                with_alpha(theme::BRONZE_WELL, alpha.well_alpha),
            );
        } else if is_hov {
            fill_rect(
                dc,
                rect(sr.left + 1.0, sr.top + 1.0, (sw - 2.0).max(1.0), (h - 2.0).max(1.0)),
                with_alpha(theme::BG_SLATE_HOVER, alpha.card_alpha),
            );
        }
        if i > 0 {
            draw_line(
                dc,
                sr.left,
                bounds.top + 2.0,
                sr.left,
                bounds.bottom - 2.0,
                theme::BRONZE_DARK,
                0.75,
            );
        }
        let fg = if is_act {
            theme::BRONZE_GOLD
        } else if is_hov {
            theme::TEXT_IVORY
        } else {
            theme::TEXT_ASH
        };
        let avail_w = (sw - 4.0).max(8.0);
        let mut fit_sz = font_size;
        while fit_sz > 6.8 {
            if let Ok(f) = gfx.create_text_format(
                fit_sz,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            ) {
                let (tw, _) = gfx.measure_text(lbl, &f, 400.0);
                if tw <= avail_w || fit_sz <= 7.0 {
                    draw_text_simple(dc, gfx, lbl, &f, sr, fg);
                    break;
                }
            } else {
                break;
            }
            fit_sz -= 0.5;
        }
        let _ = &fmt;
        rects.push(sr);
    }

    stroke_chamfer_rect(dc, gfx, bounds, 3.0, theme::BRONZE_GOLD, 0.9);
    rects
}

pub struct TopBarProps<'a> {
    pub app_mode: AppMode,
    pub lang: Language,
    pub status_label: &'a str,
    pub status_dot: D2D1_COLOR_F,
    pub status_fg: D2D1_COLOR_F,
    pub status_bg: D2D1_COLOR_F,
    pub status_bdr: D2D1_COLOR_F,
    pub update_state: &'a UpdateState,
    pub click_through: bool,
    pub pinned_topmost: bool,
    pub settings_open: bool,
    pub alpha: SurfaceAlphaProfile,
    pub hover_pos: Option<(f32, f32)>,
}

/// Draw a crisp Direct2D vector settings gear glyph centered inside `r` (`22×21` DIP).
fn draw_settings_gear_glyph(dc: &ID2D1DeviceContext, r: D2D_RECT_F, color: D2D1_COLOR_F) {
    let cx = (r.left + r.right) * 0.5;
    let cy = (r.top + r.bottom) * 0.5;
    // Outer ring + inner hub
    stroke_circle(dc, cx, cy, 4.1, color, 1.35);
    stroke_circle(dc, cx, cy, 1.5, color, 1.1);
    // 8 crisp gear teeth
    for k in 0..8 {
        let ang = (k as f32) * std::f32::consts::FRAC_PI_4;
        let (s, c) = ang.sin_cos();
        draw_line(
            dc,
            cx + c * 4.3,
            cy + s * 4.3,
            cx + c * 6.2,
            cy + s * 6.2,
            color,
            1.35,
        );
    }
}

/// Unified pixel-identical top header bar (`460 × 36` DIP) shared by Mode 1 and Mode 2.
pub fn render_top_bar(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    p: &TopBarProps<'_>,
) -> TopBarLayout {
    let update_badge = p.update_state.short_badge_label_i18n(p.lang);
    let top_bar = TopBarLayout::expanded_for_lang(p.app_mode, update_badge.is_some(), p.lang);

    // Brand icon (`18×18` at `x = 12, y = 9`) + `FULCRUM` wordmark (`x = 36`)
    gfx.draw_brand_icon(dc, 12.0, 9.0, 18.0, 18.0);
    if let Ok(f_brand) = gfx.create_text_format(
        12.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) {
        draw_text_simple(
            dc,
            gfx,
            "FULCRUM",
            &f_brand,
            rect(36.0, 1.0, 68.0, 34.0),
            theme::TEXT_IVORY,
        );
    }

    // Status / Update slot (`x = 108.0..214.0`)
    if let (Some(ref lbl), Some(ur)) = (&update_badge, top_bar.btn_update) {
        let upd_r = nav_to_d2d(ur);
        draw_chip(
            dc,
            gfx,
            upd_r,
            lbl,
            true,
            theme::BRONZE_GOLD,
            theme::BRONZE_WELL,
            p.alpha,
            p.hover_pos,
            9.5,
        );
    } else if let Some(sr) = top_bar.sync_rect {
        let sync_r = nav_to_d2d(sr);
        fill_chamfer_rect(
            dc,
            gfx,
            sync_r,
            3.0,
            with_alpha(p.status_bg, p.alpha.well_alpha),
        );
        stroke_chamfer_rect(dc, gfx, sync_r, 3.0, p.status_bdr, 0.8);
        fill_diamond(dc, gfx, sync_r.left + 9.0, sync_r.top + 10.0, 2.8, p.status_dot);
        if let Ok(f_sm) = gfx.create_text_format(
            9.8,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        ) {
            draw_text_simple(
                dc,
                gfx,
                p.status_label,
                &f_sm,
                rect(sync_r.left + 15.0, sync_r.top, sr.width() - 17.0, 20.0),
                p.status_fg,
            );
        }
    }

    // `[BP | 迷乱]` / `[BP | Midway]` segmented mode capsule
    if let Some(amr) = top_bar.btn_app_mode {
        let active_idx = match p.app_mode {
            AppMode::DraftBp => 0,
            AppMode::Midway => 1,
        };
        let mode_labels = [
            crate::core::i18n::tr(p.lang, crate::core::i18n::UiKey::ModeBp),
            crate::core::i18n::tr(p.lang, crate::core::i18n::UiKey::ModeMidway),
        ];
        let _ = draw_segmented_bar(
            dc,
            gfx,
            nav_to_d2d(amr),
            &mode_labels,
            active_idx,
            p.alpha,
            p.hover_pos,
            if p.lang.is_en() { 8.6 } else { 9.3 },
        );
    }

    // Right controls: `穿透`/`Pass`, `置顶`/`Pin`, `[⚙]`, `—`, `×`
    if let Some(ctr) = top_bar.btn_click_through {
        draw_chip(
            dc,
            gfx,
            nav_to_d2d(ctr),
            crate::core::i18n::tr(p.lang, crate::core::i18n::UiKey::ClickThrough),
            p.click_through,
            theme::BRONZE_GOLD,
            theme::BRONZE_WELL,
            p.alpha,
            p.hover_pos,
            if p.lang.is_en() { 8.4 } else { 9.3 },
        );
    }
    if let Some(pr) = top_bar.btn_pin {
        draw_chip(
            dc,
            gfx,
            nav_to_d2d(pr),
            crate::core::i18n::tr(p.lang, crate::core::i18n::UiKey::PinTop),
            p.pinned_topmost,
            theme::BRONZE_GOLD,
            theme::BRONZE_WELL,
            p.alpha,
            p.hover_pos,
            if p.lang.is_en() { 8.4 } else { 9.3 },
        );
    }
    if let Some(sr) = top_bar.btn_settings {
        let dr = nav_to_d2d(sr);
        let is_hov = hovered(dr, p.hover_pos);
        let bg = if is_hov {
            with_alpha(theme::BG_SLATE_HOVER, p.alpha.card_alpha)
        } else if p.settings_open {
            with_alpha(theme::BRONZE_WELL, p.alpha.well_alpha)
        } else {
            with_alpha(theme::BG_SLATE_2, p.alpha.card_alpha)
        };
        let bdr = if p.settings_open {
            theme::BRONZE_GOLD
        } else {
            theme::BRONZE_DARK
        };
        let fg = if p.settings_open || is_hov {
            theme::BRONZE_GOLD
        } else {
            theme::TEXT_ASH
        };
        fill_chamfer_rect(dc, gfx, dr, 2.5, bg);
        stroke_chamfer_rect(dc, gfx, dr, 2.5, bdr, if p.settings_open { 0.9 } else { 0.8 });
        draw_settings_gear_glyph(dc, dr, fg);
    }
    draw_chip(
        dc,
        gfx,
        nav_to_d2d(top_bar.btn_collapse),
        "—",
        false,
        theme::BRONZE_GOLD,
        theme::BRONZE_WELL,
        p.alpha,
        p.hover_pos,
        9.5,
    );
    if let Some(clr) = top_bar.btn_close {
        draw_chip(
            dc,
            gfx,
            nav_to_d2d(clr),
            "×",
            false,
            theme::DIRE,
            theme::DIRE_WELL,
            p.alpha,
            p.hover_pos,
            10.0,
        );
    }

    top_bar
}

/// Ultra-minimal `184 × 32` DIP collapsed strip shared by Mode 1 and Mode 2 (spec §7.2).
/// Left: `16×16` official `assets/icon.png` + `FULCRUM`.
/// Right: ONLY `[穿透]` (`x=98, w=36`) and `[展开]` (`x=138, w=38`). ZERO `×`, ZERO other controls!
pub fn render_collapsed_strip(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    lang: Language,
    click_through: bool,
    alpha: SurfaceAlphaProfile,
    hover_pos: Option<(f32, f32)>,
) -> TopBarLayout {
    let strip = CollapsedStripLayout::standard();
    let top_bar = TopBarLayout::collapsed();
    let bounds = rect(0.5, 0.5, COLLAPSED_W - 1.0, COLLAPSED_H - 1.0);
    fill_chamfer_rect(
        dc,
        gfx,
        bounds,
        4.0,
        with_alpha(theme::BG_OBSIDIAN, alpha.bg_alpha),
    );
    stroke_chamfer_rect(dc, gfx, bounds, 4.0, theme::BRONZE_GOLD, 1.0);

    // Brand icon (`16×16` at `x = 8, y = 8`) + `FULCRUM` wordmark
    gfx.draw_brand_icon(dc, 8.0, 8.0, 16.0, 16.0);
    if let Ok(f_brand) = gfx.create_text_format(
        10.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) {
        draw_text_simple(
            dc,
            gfx,
            "FULCRUM",
            &f_brand,
            rect(28.0, 0.0, 66.0, COLLAPSED_H),
            theme::TEXT_IVORY,
        );
    }

    // ONLY two buttons: `[穿透]` + `[展开]`
    draw_chip(
        dc,
        gfx,
        nav_to_d2d(strip.btn_click_through),
        crate::core::i18n::tr(lang, crate::core::i18n::UiKey::ClickThrough),
        click_through,
        theme::BRONZE_GOLD,
        theme::BRONZE_WELL,
        alpha,
        hover_pos,
        if lang.is_en() { 8.4 } else { 9.2 },
    );
    draw_chip(
        dc,
        gfx,
        nav_to_d2d(strip.btn_expand),
        crate::core::i18n::tr(lang, crate::core::i18n::UiKey::Expand),
        false,
        theme::BRONZE_GOLD,
        theme::BRONZE_WELL,
        alpha,
        hover_pos,
        if lang.is_en() { 8.4 } else { 9.2 },
    );

    top_bar
}

/// Mode 2 (Midway) compact combat collapsed strip (`280 DIP` wide × adaptive height).
#[allow(clippy::too_many_arguments)]
pub fn render_midway_collapsed_strip(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    lang: Language,
    hero_label: &str,
    arch_label: &str,
    guide_text: &str,
    click_through: bool,
    alpha: SurfaceAlphaProfile,
    hover_pos: Option<(f32, f32)>,
) -> TopBarLayout {
    let strip = CollapsedStripLayout::midway_with_guide(guide_text);
    if strip.guide_rect.is_none() {
        return render_collapsed_strip(dc, gfx, lang, click_through, alpha, hover_pos);
    }
    let top_bar = TopBarLayout::collapsed_with_strip(strip);

    let bounds = rect(0.5, 0.5, strip.width - 1.0, strip.height - 1.0);
    fill_chamfer_rect(
        dc,
        gfx,
        bounds,
        4.5,
        with_alpha(theme::BG_OBSIDIAN, alpha.bg_alpha),
    );
    draw_line(
        dc,
        6.0,
        COLLAPSED_H,
        strip.width - 6.0,
        COLLAPSED_H,
        theme::BRONZE_DARK,
        0.8,
    );
    stroke_chamfer_rect(dc, gfx, bounds, 4.5, theme::BRONZE_GOLD, 1.0);

    gfx.draw_brand_icon(dc, 8.0, 8.0, 16.0, 16.0);
    let title = truncate_chars(&format!("{hero_label} · {arch_label}"), 16);
    if let Ok(f_title) = gfx.create_text_format(
        10.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) {
        draw_text_simple(
            dc,
            gfx,
            &title,
            &f_title,
            rect(28.0, 0.0, 162.0, COLLAPSED_H),
            theme::TEXT_IVORY,
        );
    }

    draw_chip(
        dc,
        gfx,
        nav_to_d2d(strip.btn_click_through),
        crate::core::i18n::tr(lang, crate::core::i18n::UiKey::ClickThrough),
        click_through,
        theme::BRONZE_GOLD,
        theme::BRONZE_WELL,
        alpha,
        hover_pos,
        if lang.is_en() { 8.4 } else { 9.2 },
    );
    draw_chip(
        dc,
        gfx,
        nav_to_d2d(strip.btn_expand),
        crate::core::i18n::tr(lang, crate::core::i18n::UiKey::Expand),
        false,
        theme::BRONZE_GOLD,
        theme::BRONZE_WELL,
        alpha,
        hover_pos,
        if lang.is_en() { 8.4 } else { 9.2 },
    );

    if let Some(gr) = strip.guide_rect {
        let box_r = nav_to_d2d(gr);
        fill_chamfer_rect(
            dc,
            gfx,
            box_r,
            3.0,
            with_alpha(theme::BG_SLATE_1, alpha.card_alpha.min(0.92)),
        );
        fill_rect(
            dc,
            rect(box_r.left, box_r.top + 2.0, 2.0, (box_r.bottom - box_r.top - 4.0).max(4.0)),
            crate::platform::d2d::rgba(184, 151, 88, 1.0),
        );
        if let Ok(f_guide) = gfx.create_text_format(
            11.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            true,
        ) {
            let text_r = D2D_RECT_F {
                left: box_r.left + 8.0,
                top: box_r.top + 4.0,
                right: box_r.right - 6.0,
                bottom: box_r.bottom - 3.0,
            };
            draw_text_simple(
                dc,
                gfx,
                guide_text.trim(),
                &f_guide,
                text_r,
                crate::platform::d2d::rgba(216, 210, 197, 1.0),
            );
        }
    }

    top_bar
}

/// Shared in-app `[⚙]` Settings Popover (`248 × 356` DIP, anchored `x=200, y=40`), 100% shared by Mode 1 & Mode 2.
#[allow(clippy::too_many_arguments)]
pub fn render_settings_popover(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    lang: Language,
    lang_pref: LanguagePref,
    opacity_preset: OpacityPreset,
    combat_auto_collapse: bool,
    update_state: &UpdateState,
    alpha: SurfaceAlphaProfile,
    hover_pos: Option<(f32, f32)>,
) -> SettingsPopoverLayout {
    let pop = SettingsPopoverLayout::anchored();
    let b = nav_to_d2d(pop.bounds);

    fill_chamfer_rect(dc, gfx, b, 5.0, theme::BG_OBSIDIAN);
    stroke_chamfer_rect(dc, gfx, b, 5.0, theme::BRONZE_GOLD, 1.15);

    let Ok(f_lbl) = gfx.create_text_format(
        10.2,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return pop;
    };
    let Ok(f_right) = gfx.create_text_format(
        9.6,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return pop;
    };
    let Ok(f_micro) = gfx.create_text_format(
        9.2,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return pop;
    };

    // Row 1: Opacity
    draw_text_simple(
        dc,
        gfx,
        crate::core::i18n::tr(lang, crate::core::i18n::UiKey::OpacityLabel),
        &f_lbl,
        rect(pop.bounds.left + 12.0, pop.bounds.top + 12.0, 66.0, 22.0),
        theme::TEXT_ASH,
    );
    for (r, preset) in [
        (pop.btn_opacity_standard, OpacityPreset::Standard),
        (pop.btn_opacity_light, OpacityPreset::LightGlass),
        (pop.btn_opacity_translucent, OpacityPreset::Translucent),
    ] {
        draw_chip(
            dc,
            gfx,
            nav_to_d2d(r),
            preset.label(lang),
            opacity_preset == preset,
            theme::BRONZE_GOLD,
            theme::BRONZE_WELL,
            alpha,
            hover_pos,
            if lang.is_en() { 8.4 } else { 9.2 },
        );
    }

    // Row 2: Follow System + 2×5 Direct-Click Native-Name Language Grid (International Standard Order)
    draw_text_simple(
        dc,
        gfx,
        crate::core::i18n::tr(lang, crate::core::i18n::UiKey::LanguageLabel),
        &f_lbl,
        rect(pop.bounds.left + 12.0, pop.bounds.top + 38.0, 120.0, 16.0),
        theme::TEXT_ASH,
    );
    draw_chip(
        dc,
        gfx,
        nav_to_d2d(pop.btn_lang_auto),
        crate::core::i18n::tr(lang, crate::core::i18n::UiKey::LanguageFollowSystem),
        lang_pref == LanguagePref::Auto,
        theme::BRONZE_GOLD,
        theme::BRONZE_WELL,
        alpha,
        hover_pos,
        8.8,
    );
    for (idx, &l) in Language::DISPLAY_ORDER.iter().enumerate() {
        draw_chip(
            dc,
            gfx,
            nav_to_d2d(pop.btn_langs[idx]),
            l.native_label(),
            lang_pref == LanguagePref::Fixed(l),
            theme::BRONZE_GOLD,
            theme::BRONZE_WELL,
            alpha,
            hover_pos,
            8.6,
        );
    }

    // Row 3: Combat Auto-Collapse
    let r_auto = nav_to_d2d(pop.btn_combat_auto_collapse);
    fill_chamfer_rect(
        dc,
        gfx,
        r_auto,
        3.0,
        if hovered(r_auto, hover_pos) {
            theme::BG_SLATE_HOVER
        } else {
            theme::BG_SLATE_1
        },
    );
    stroke_chamfer_rect(dc, gfx, r_auto, 3.0, theme::BRONZE_DARK, 0.8);
    draw_text_simple(
        dc,
        gfx,
        crate::core::i18n::tr(lang, crate::core::i18n::UiKey::CombatAutoCollapse),
        &f_lbl,
        rect(r_auto.left + 8.0, r_auto.top, (r_auto.right - r_auto.left - 48.0).max(80.0), 24.0),
        theme::TEXT_IVORY,
    );
    let badge_r = rect(r_auto.right - 36.0, r_auto.top + 4.0, 28.0, 16.0);
    fill_chamfer_rect(
        dc,
        gfx,
        badge_r,
        2.0,
        if combat_auto_collapse {
            theme::RADIANT_WELL
        } else {
            theme::BG_SLATE_2
        },
    );
    stroke_rect(
        dc,
        badge_r,
        if combat_auto_collapse {
            theme::RADIANT
        } else {
            theme::BRONZE_DARK
        },
        0.8,
    );
    draw_text_simple(
        dc,
        gfx,
        if combat_auto_collapse {
            lang.pick("开", "ON")
        } else {
            lang.pick("关", "OFF")
        },
        &f_micro,
        badge_r,
        if combat_auto_collapse {
            theme::WIN_POS
        } else {
            theme::TEXT_ASH
        },
    );

    // Row 4: Reset current panel
    let r_reset = nav_to_d2d(pop.btn_reset_panel);
    fill_chamfer_rect(
        dc,
        gfx,
        r_reset,
        3.0,
        if hovered(r_reset, hover_pos) {
            theme::BG_SLATE_HOVER
        } else {
            theme::BG_SLATE_1
        },
    );
    stroke_chamfer_rect(dc, gfx, r_reset, 3.0, theme::BRONZE_DARK, 0.8);
    draw_text_simple(
        dc,
        gfx,
        crate::core::i18n::tr(lang, crate::core::i18n::UiKey::ResetPanel),
        &f_lbl,
        rect(r_reset.left + 8.0, r_reset.top, (r_reset.right - r_reset.left - 16.0).max(80.0), 24.0),
        theme::TEXT_IVORY,
    );

    // Row 5: Refresh Draft Meta Data
    let r_meta = nav_to_d2d(pop.btn_refresh_meta);
    fill_chamfer_rect(
        dc,
        gfx,
        r_meta,
        3.0,
        if hovered(r_meta, hover_pos) {
            theme::BG_SLATE_HOVER
        } else {
            theme::BG_SLATE_1
        },
    );
    stroke_chamfer_rect(dc, gfx, r_meta, 3.0, theme::BRONZE_DARK, 0.8);
    draw_text_simple(
        dc,
        gfx,
        crate::core::i18n::tr(lang, crate::core::i18n::UiKey::RefreshMeta),
        &f_lbl,
        rect(r_meta.left + 8.0, r_meta.top, (r_meta.right - r_meta.left - 16.0).max(80.0), 24.0),
        theme::TEXT_IVORY,
    );

    // Row 6: Check / View Update
    let r_upd = nav_to_d2d(pop.btn_check_update);
    let (upd_lbl, upd_fg, upd_bg, upd_bdr) = match update_state {
        UpdateState::Available(m) => (
            format!(
                "{} v{}",
                crate::core::i18n::tr(lang, crate::core::i18n::UiKey::UpdateNow),
                m.version
            ),
            theme::WIN_POS,
            theme::RADIANT_WELL,
            theme::RADIANT,
        ),
        UpdateState::Downloading { .. } => (
            format!(
                "{} {}%",
                crate::core::i18n::tr(lang, crate::core::i18n::UiKey::DownloadingUpdate),
                update_state.progress_percent().unwrap_or(0)
            ),
            theme::BRONZE_GOLD,
            theme::BRONZE_WELL,
            theme::BRONZE_DIM,
        ),
        UpdateState::Checking => (
            crate::core::i18n::tr(lang, crate::core::i18n::UiKey::CheckingUpdates).to_string(),
            theme::TEXT_ASH,
            theme::BG_SLATE_1,
            theme::BRONZE_DARK,
        ),
        _ => (
            crate::core::i18n::tr(lang, crate::core::i18n::UiKey::CheckUpdates).to_string(),
            theme::TEXT_IVORY,
            theme::BG_SLATE_1,
            theme::BRONZE_DARK,
        ),
    };
    fill_chamfer_rect(
        dc,
        gfx,
        r_upd,
        3.0,
        if hovered(r_upd, hover_pos) {
            theme::BG_SLATE_HOVER
        } else {
            upd_bg
        },
    );
    stroke_chamfer_rect(dc, gfx, r_upd, 3.0, upd_bdr, 0.85);
    draw_text_simple(
        dc,
        gfx,
        &upd_lbl,
        &f_lbl,
        rect(r_upd.left + 8.0, r_upd.top, (r_upd.right - r_upd.left - 66.0).max(80.0), 24.0),
        upd_fg,
    );
    draw_text_simple(
        dc,
        gfx,
        &format!("v{CURRENT_VERSION}"),
        &f_right,
        rect(r_upd.right - 56.0, r_upd.top, 48.0, 24.0),
        theme::TEXT_ASH,
    );

    // Row 7: About Fulcrum
    let r_about = nav_to_d2d(pop.btn_about);
    fill_chamfer_rect(
        dc,
        gfx,
        r_about,
        3.0,
        if hovered(r_about, hover_pos) {
            theme::BG_SLATE_HOVER
        } else {
            theme::BG_SLATE_1
        },
    );
    stroke_chamfer_rect(dc, gfx, r_about, 3.0, theme::BRONZE_DARK, 0.8);
    draw_text_simple(
        dc,
        gfx,
        crate::core::i18n::tr(lang, crate::core::i18n::UiKey::AboutFulcrum),
        &f_lbl,
        rect(r_about.left + 8.0, r_about.top, 188.0, 24.0),
        theme::TEXT_IVORY,
    );

    pop
}

/// Minimalist open-source About & Manual Update modal (`344 × 316` DIP).
/// Free & open-source quadrant: Author RinChan, MIT License, GitHub link, manual update with release notes,
/// and factual third-party notices. Zero commercial links, zero teaching parentheses.
pub fn render_about_modal(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    lang: Language,
    update_state: &UpdateState,
    alpha: SurfaceAlphaProfile,
    hover_pos: Option<(f32, f32)>,
) -> AboutModalLayout {
    let modal = AboutModalLayout::centered();
    let b = nav_to_d2d(modal.bounds);

    // Subtle dark backdrop scrim over panel
    fill_rect(
        dc,
        rect(1.0, 36.0, EXPANDED_W - 2.0, EXPANDED_H - 37.0),
        crate::platform::d2d::rgba(6, 8, 11, 0.72),
    );
    fill_chamfer_rect(dc, gfx, b, 6.0, theme::BG_OBSIDIAN);
    stroke_chamfer_rect(dc, gfx, b, 6.0, theme::BRONZE_GOLD, 1.2);

    let Ok(f_title) = gfx.create_text_format(
        13.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return modal;
    };
    let Ok(f_lbl) = gfx.create_text_format(
        10.2,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return modal;
    };
    let Ok(f_val) = gfx.create_text_format(
        10.2,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return modal;
    };
    let Ok(f_notes) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
        true,
    ) else {
        return modal;
    };
    let Ok(f_credit) = gfx.create_text_format(
        9.0,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        true,
    ) else {
        return modal;
    };

    let x0 = modal.bounds.left + 16.0;
    let y0 = modal.bounds.top;
    let inner_w = modal.bounds.width() - 32.0;

    // Header: Brand icon + Fulcrum vX.Y.Z + [×]
    gfx.draw_brand_icon(dc, x0, y0 + 14.0, 20.0, 20.0);
    draw_text_simple(
        dc,
        gfx,
        &format!("Fulcrum  v{CURRENT_VERSION}"),
        &f_title,
        rect(x0 + 28.0, y0 + 12.0, 220.0, 24.0),
        theme::TEXT_IVORY,
    );
    draw_chip(
        dc,
        gfx,
        nav_to_d2d(modal.btn_close),
        "×",
        false,
        theme::DIRE,
        theme::DIRE_WELL,
        alpha,
        hover_pos,
        10.5,
    );
    draw_line(dc, x0, y0 + 44.0, x0 + inner_w, y0 + 44.0, theme::BRONZE_DARK, 0.8);

    // Author & License rows
    draw_text_simple(
        dc,
        gfx,
        lang.pick("作者", "Author"),
        &f_lbl,
        rect(x0, y0 + 50.0, 100.0, 20.0),
        theme::TEXT_ASH,
    );
    draw_text_simple(
        dc,
        gfx,
        "RinChan",
        &f_val,
        rect(x0 + 100.0, y0 + 50.0, inner_w - 100.0, 20.0),
        theme::TEXT_IVORY,
    );
    draw_text_simple(
        dc,
        gfx,
        lang.pick("开源协议", "License"),
        &f_lbl,
        rect(x0, y0 + 72.0, 100.0, 20.0),
        theme::TEXT_ASH,
    );
    draw_text_simple(
        dc,
        gfx,
        "MIT License",
        &f_val,
        rect(x0 + 100.0, y0 + 72.0, inner_w - 100.0, 20.0),
        theme::TEXT_IVORY,
    );

    // GitHub repo clickable link
    let r_repo = nav_to_d2d(modal.btn_repo);
    fill_chamfer_rect(
        dc,
        gfx,
        r_repo,
        3.0,
        if hovered(r_repo, hover_pos) {
            theme::BG_SLATE_HOVER
        } else {
            theme::BG_SLATE_1
        },
    );
    stroke_chamfer_rect(dc, gfx, r_repo, 3.0, theme::BRONZE_DARK, 0.8);
    draw_text_simple(
        dc,
        gfx,
        "GitHub",
        &f_lbl,
        rect(r_repo.left + 8.0, r_repo.top, 64.0, 22.0),
        theme::TEXT_ASH,
    );
    draw_text_simple(
        dc,
        gfx,
        "rinchan-hoshino/fulcrum ↗",
        &f_val,
        rect(r_repo.left + 72.0, r_repo.top, inner_w - 80.0, 22.0),
        theme::BRONZE_GOLD,
    );

    // Update section status
    draw_line(dc, x0, y0 + 124.0, x0 + inner_w, y0 + 124.0, theme::BRONZE_DARK, 0.8);
    let status_txt = update_state.drawer_status_text_i18n(lang);
    let status_col = match update_state {
        UpdateState::Available(_) => theme::WIN_POS,
        UpdateState::Failed(_) => theme::WIN_NEG,
        _ => theme::TEXT_IVORY,
    };
    draw_text_simple(
        dc,
        gfx,
        &status_txt,
        &f_lbl,
        rect(x0, y0 + 128.0, inner_w, 20.0),
        status_col,
    );

    // Release notes / status well
    let r_notes = nav_to_d2d(modal.update_notes_rect);
    fill_chamfer_rect(dc, gfx, r_notes, 3.0, theme::BG_SLATE_1);
    fill_rect(
        dc,
        rect(r_notes.left, r_notes.top + 2.0, 2.0, (r_notes.bottom - r_notes.top - 4.0).max(4.0)),
        theme::BRONZE_GOLD,
    );
    stroke_chamfer_rect(dc, gfx, r_notes, 3.0, theme::BRONZE_DARK, 0.75);
    let notes_body = match update_state {
        UpdateState::Available(m) if !m.notes.trim().is_empty() => m.notes.trim(),
        UpdateState::Available(_) => lang.pick("点击下方按钮下载并安装新版本。", "Click below to download and install."),
        UpdateState::UpToDate => lang.pick("当前已是最新版本。", "You are on the latest release."),
        UpdateState::Checking => lang.pick("正在连接 GitHub Releases...", "Contacting GitHub Releases..."),
        UpdateState::Downloading { .. } => lang.pick("正在下载并校验安装包...", "Downloading and verifying update..."),
        UpdateState::Installing => lang.pick("校验通过，正在替换并重启...", "Verified, installing and restarting..."),
        UpdateState::Failed(_) => lang.pick("检查或下载失败，可稍后手动重试。", "Check or download failed. Retry below."),
        UpdateState::Idle => lang.pick("通过 GitHub Releases 手动检查与更新。", "Manual updates via GitHub Releases."),
    };
    draw_text_simple(
        dc,
        gfx,
        notes_body,
        &f_notes,
        rect(r_notes.left + 8.0, r_notes.top + 5.0, inner_w - 14.0, r_notes.bottom - r_notes.top - 8.0),
        theme::TEXT_ASH,
    );

    // Manual update / check button
    let r_btn = nav_to_d2d(modal.btn_update);
    let is_avail = matches!(update_state, UpdateState::Available(_));
    draw_chip(
        dc,
        gfx,
        r_btn,
        update_state.drawer_button_label_i18n(lang),
        is_avail,
        if is_avail { theme::WIN_POS } else { theme::BRONZE_GOLD },
        if is_avail { theme::RADIANT_WELL } else { theme::BRONZE_WELL },
        alpha,
        hover_pos,
        10.2,
    );

    // Third-party acknowledgments
    draw_line(dc, x0, y0 + 250.0, x0 + inner_w, y0 + 250.0, theme::BRONZE_DARK, 0.75);
    draw_text_simple(
        dc,
        gfx,
        lang.pick(
            "致谢：OpenDota · Valve / Dota 2\nrten & PP-OCRv6 · midway-of-madness-cn",
            "Credits: OpenDota · Valve / Dota 2\nrten & PP-OCRv6 · midway-of-madness-cn",
        ),
        &f_credit,
        rect(x0, y0 + 256.0, inner_w, 48.0),
        theme::TEXT_IRON,
    );

    modal
}

/// Interactive draggable scrollbar (4 DIP idle -> 6 DIP weathered bronze `#B89758` on hover/drag).
pub fn draw_interactive_scrollbar(
    dc: &ID2D1DeviceContext,
    geom: &ScrollbarGeometry,
    drag: &ScrollbarDragState,
) {
    if !geom.visible {
        return;
    }
    let active = drag.dragging || drag.hovered;
    let col = if active {
        crate::platform::d2d::rgba(184, 151, 88, 0.96) // #B89758
    } else {
        theme::BRONZE_DIM
    };
    fill_rect(dc, nav_to_d2d(geom.thumb_rect), col);
}

/// Unified 24px bottom status strip at `y = 576..600` for BOTH Mode 1 and Mode 2.
pub fn draw_footer_bar(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    left_text: &str,
    left_color: D2D1_COLOR_F,
    right_text: Option<&str>,
    right_color: D2D1_COLOR_F,
) {
    draw_line(dc, 8.0, FOOTER_Y, EXPANDED_W - 8.0, FOOTER_Y, theme::BRONZE_DARK, 0.8);
    if let Ok(f_left) = gfx.create_text_format(
        9.8,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) {
        draw_text_simple(
            dc,
            gfx,
            left_text,
            &f_left,
            rect(12.0, FOOTER_Y + 1.0, 320.0, FOOTER_H - 2.0),
            left_color,
        );
    }
    if let Some(rt) = right_text {
        if !rt.is_empty() {
            if let Ok(f_right) = gfx.create_text_format(
                9.8,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            ) {
                draw_text_simple(
                    dc,
                    gfx,
                    rt,
                    &f_right,
                    rect(EXPANDED_W - 12.0 - 110.0, FOOTER_Y + 1.0, 110.0, FOOTER_H - 2.0),
                    right_color,
                );
            }
        }
    }
}

// Legacy slim scrollbar helper removed in favor of `draw_interactive_scrollbar`.
