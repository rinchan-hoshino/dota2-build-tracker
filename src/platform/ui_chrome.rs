//! Shared Forged-Iron & Weathered-Bronze UI shell, theme tokens, and reusable primitives.
//! Single source of truth for BOTH Mode 1 (`ui.rs`) and Mode 2 (`midway_ui.rs`).
//! Zero duplicated palette constants, zero duplicated top-bar / collapsed-capsule / footer code.

use crate::core::model::{AppMode, SurfaceAlphaProfile};
use crate::core::ui_nav::{NavRect, TopBarLayout, COLLAPSED_WINDOW_H, COLLAPSED_WINDOW_W, DRAFT_WINDOW_W};
use crate::core::updater::UpdateState;
use crate::platform::d2d::{
    draw_line, draw_text_simple, fill_chamfer_rect, fill_diamond, fill_rect, stroke_chamfer_rect,
    stroke_rect, GraphicsEngine,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING,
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
    if let Ok(fmt) = gfx.create_text_format(
        font_size,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) {
        draw_text_simple(dc, gfx, label, &fmt, r, fg);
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
        if let Ok(ref f) = fmt {
            let fg = if is_act {
                theme::BRONZE_GOLD
            } else if is_hov {
                theme::TEXT_IVORY
            } else {
                theme::TEXT_ASH
            };
            draw_text_simple(dc, gfx, lbl, f, sr, fg);
        }
        rects.push(sr);
    }

    stroke_chamfer_rect(dc, gfx, bounds, 3.0, theme::BRONZE_GOLD, 0.9);
    rects
}

pub struct TopBarProps<'a> {
    pub app_mode: AppMode,
    pub status_label: &'a str,
    pub status_dot: D2D1_COLOR_F,
    pub status_fg: D2D1_COLOR_F,
    pub status_bg: D2D1_COLOR_F,
    pub status_bdr: D2D1_COLOR_F,
    pub update_state: &'a UpdateState,
    pub click_through: bool,
    pub pinned_topmost: bool,
    pub alpha: SurfaceAlphaProfile,
    pub hover_pos: Option<(f32, f32)>,
}

/// Unified pixel-identical top header bar (`460 × 36` DIP) shared by Mode 1 and Mode 2.
pub fn render_top_bar(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    p: &TopBarProps<'_>,
) -> TopBarLayout {
    let update_badge = p.update_state.short_badge_label();
    let top_bar = TopBarLayout::expanded(p.app_mode, update_badge.is_some());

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

    // `[BP | 迷乱]` segmented mode capsule — FIXED at `x = 218.0, w = 68.0`, identical BRONZE style in both modes
    if let Some(amr) = top_bar.btn_app_mode {
        let active_idx = match p.app_mode {
            AppMode::DraftBp => 0,
            AppMode::Midway => 1,
        };
        let _ = draw_segmented_bar(
            dc,
            gfx,
            nav_to_d2d(amr),
            &["BP", "迷乱"],
            active_idx,
            p.alpha,
            p.hover_pos,
            9.3,
        );
    }

    // Right controls: `穿透`, `置顶`, `重置`, `▴`, `×` — identical coordinates & BRONZE theme in both modes
    if let Some(ctr) = top_bar.btn_click_through {
        draw_chip(
            dc,
            gfx,
            nav_to_d2d(ctr),
            "穿透",
            p.click_through,
            theme::BRONZE_GOLD,
            theme::BRONZE_WELL,
            p.alpha,
            p.hover_pos,
            9.3,
        );
    }
    if let Some(pr) = top_bar.btn_pin {
        draw_chip(
            dc,
            gfx,
            nav_to_d2d(pr),
            "置顶",
            p.pinned_topmost,
            theme::BRONZE_GOLD,
            theme::BRONZE_WELL,
            p.alpha,
            p.hover_pos,
            9.3,
        );
    }
    if let Some(cr) = top_bar.btn_clear {
        draw_chip(
            dc,
            gfx,
            nav_to_d2d(cr),
            "重置",
            false,
            theme::BRONZE_GOLD,
            theme::BRONZE_WELL,
            p.alpha,
            p.hover_pos,
            9.3,
        );
    }
    draw_chip(
        dc,
        gfx,
        nav_to_d2d(top_bar.btn_collapse),
        "▴",
        false,
        theme::BRONZE_GOLD,
        theme::BRONZE_WELL,
        p.alpha,
        p.hover_pos,
        10.0,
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

/// Unified `324 × 40` DIP collapsed capsule shared by Mode 1 and Mode 2.
pub fn render_collapsed_capsule(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    status_dot: D2D1_COLOR_F,
    summary: &str,
    alpha: SurfaceAlphaProfile,
    hover_pos: Option<(f32, f32)>,
) -> TopBarLayout {
    let top_bar = TopBarLayout::collapsed();
    let bounds = rect(0.5, 0.5, COLLAPSED_W - 1.0, COLLAPSED_H - 1.0);
    fill_chamfer_rect(
        dc,
        gfx,
        bounds,
        5.0,
        with_alpha(theme::BG_OBSIDIAN, alpha.bg_alpha),
    );
    stroke_chamfer_rect(dc, gfx, bounds, 5.0, theme::BRONZE_GOLD, 1.0);

    // Brand icon (`16×16` at `x = 10, y = 12`)
    gfx.draw_brand_icon(dc, 10.0, 12.0, 16.0, 16.0);

    // Status dot + summary text (`x = 34..260`)
    fill_diamond(dc, gfx, 34.0, COLLAPSED_H * 0.5, 2.8, status_dot);
    if let Ok(f_lead) = gfx.create_text_format(
        10.8,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) {
        draw_text_simple(
            dc,
            gfx,
            summary,
            &f_lead,
            rect(42.0, 0.0, 218.0, COLLAPSED_H),
            theme::TEXT_IVORY,
        );
    }

    // Expand `[▾]` and Close `[×]` buttons
    let btn_exp = nav_to_d2d(top_bar.btn_collapse);
    if hovered(btn_exp, hover_pos) {
        fill_chamfer_rect(
            dc,
            gfx,
            btn_exp,
            2.0,
            with_alpha(theme::BG_SLATE_HOVER, alpha.card_alpha),
        );
    }
    if let Ok(f_bold) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) {
        draw_text_simple(dc, gfx, "▾", &f_bold, btn_exp, theme::BRONZE_GOLD);
    }

    if let Some(clr) = top_bar.btn_close {
        let btn_cls = nav_to_d2d(clr);
        if hovered(btn_cls, hover_pos) {
            fill_chamfer_rect(
                dc,
                gfx,
                btn_cls,
                2.0,
                with_alpha(theme::BG_SLATE_HOVER, alpha.card_alpha),
            );
        }
        if let Ok(f_micro) = gfx.create_text_format(
            9.5,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            false,
        ) {
            draw_text_simple(dc, gfx, "×", &f_micro, btn_cls, theme::TEXT_ASH);
        }
    }

    top_bar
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

/// Slim 3px scrollbar thumb on right edge `x = 452` when `max_scroll > 0`.
pub fn draw_scrollbar(
    dc: &ID2D1DeviceContext,
    viewport: D2D_RECT_F,
    scroll_y: f32,
    max_scroll: f32,
    content_h: f32,
) {
    if max_scroll <= 1.0 {
        return;
    }
    let vp_h = (viewport.bottom - viewport.top).max(1.0);
    let thumb_h = ((vp_h / content_h.max(1.0)) * vp_h).clamp(24.0, vp_h);
    let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let thumb_y = viewport.top + frac * (vp_h - thumb_h);
    fill_rect(dc, rect(452.0, thumb_y, 3.0, thumb_h), theme::BRONZE_DIM);
}
