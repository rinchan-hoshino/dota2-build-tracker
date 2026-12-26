//! Window 2: Unified Mode 2 (Midway of Madness) side panel rendered inside Fulcrum's
//! 460×600 Forged-Iron main window (plus 324×40 collapsed capsule).
//!
//! Strictly adheres to SPEC:
//! - Reuses `TopBarLayout` with `[BP | 迷乱]` mode switch pill (zero overlap)
//! - Opening recommended archetype + 1-line reason + one-click switching across valid archetypes
//! - Core (incl. promoted antiques) & Utility dual buckets + collapsible Cross-Pool ("跨池整活") section
//! - Inline collapsible recursive craft tree (checks off owned bag parts, badges shop-available parts,
//!   supports multi-recipe variant cycling, shows `配件已齐，留钱等商店刷出` for ready antiques)
//! - Zero removed features (no achievements, no 1-2-3 order, no reroll %, no stackable CDR, no R11+ reorder)

use crate::core::midway::data::{Archetype, ItemCategory, MidwayDb};
use crate::core::midway::recipe::CraftNode;
use crate::core::midway::recommend::RecommendedItem;
use crate::core::midway::shop::StabilityState;
use crate::core::midway::MidwaySession;
use crate::core::model::{HeroDb, OpacityPreset};
use crate::core::ui_nav::{NavRect, TopBarLayout};
use crate::core::updater::UpdateState;
use crate::platform::d2d::{
    draw_hero_portrait, draw_item_icon, draw_line, draw_text_simple, fill_chamfer_rect,
    fill_diamond, fill_linear_gradient_v, fill_rect, rgba, stroke_chamfer_rect, stroke_rect,
    GraphicsEngine,
};
use crate::platform::ui::{COLLAPSED_H, COLLAPSED_W, EXPANDED_H, EXPANDED_W};
use std::collections::HashSet;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING,
};

// Shared Forged-Iron + Bronze + Arcane palette
const BG_OBSIDIAN: D2D1_COLOR_F = rgba(11, 13, 16, 0.98);
const BG_SLATE_1: D2D1_COLOR_F = rgba(19, 22, 28, 1.0);
const BG_SLATE_2: D2D1_COLOR_F = rgba(26, 30, 38, 1.0);
const BG_SLATE_HOVER: D2D1_COLOR_F = rgba(36, 42, 54, 1.0);
const BG_TREE_WELL: D2D1_COLOR_F = rgba(14, 17, 22, 1.0);

const BRONZE_GOLD: D2D1_COLOR_F = rgba(196, 160, 92, 1.0);
const BRONZE_DIM: D2D1_COLOR_F = rgba(118, 96, 56, 1.0);
const BRONZE_DARK: D2D1_COLOR_F = rgba(59, 49, 32, 1.0);
const BRONZE_WELL: D2D1_COLOR_F = rgba(36, 30, 20, 0.96);

const ANTIQUE_PURP: D2D1_COLOR_F = rgba(188, 126, 242, 1.0);
const ANTIQUE_WELL: D2D1_COLOR_F = rgba(38, 22, 54, 0.96);

const TEAL_ACCENT: D2D1_COLOR_F = rgba(58, 198, 176, 1.0);
const TEAL_WELL: D2D1_COLOR_F = rgba(16, 38, 36, 0.96);

const COPPER_OFFPOOL: D2D1_COLOR_F = rgba(186, 126, 86, 1.0);
const COPPER_WELL: D2D1_COLOR_F = rgba(40, 27, 20, 0.96);

const RADIANT: D2D1_COLOR_F = rgba(62, 142, 99, 1.0);
const RADIANT_WELL: D2D1_COLOR_F = rgba(18, 35, 27, 0.96);
const WIN_POS: D2D1_COLOR_F = rgba(86, 186, 126, 1.0);
const WARN_AMBER: D2D1_COLOR_F = rgba(224, 166, 82, 1.0);

const TEXT_IVORY: D2D1_COLOR_F = rgba(232, 226, 212, 1.0);
const TEXT_ASH: D2D1_COLOR_F = rgba(160, 154, 142, 1.0);
const TEXT_IRON: D2D1_COLOR_F = rgba(102, 99, 92, 1.0);

#[derive(Debug, Clone)]
pub struct MidwayItemHit {
    pub card_rect: D2D_RECT_F,
    pub star_rect: D2D_RECT_F,
    pub variant_rect: Option<D2D_RECT_F>,
    pub item_id: String,
}

#[derive(Debug, Default, Clone)]
pub struct MidwayUiHitMap {
    pub top_bar: TopBarLayout,
    pub hero_cycle_rect: D2D_RECT_F,
    pub btn_toggle_aura_bar: D2D_RECT_F,
    pub btn_toggle_souv_bar: D2D_RECT_F,
    pub btn_early_fill: D2D_RECT_F,
    pub btn_toggle_off_pool: D2D_RECT_F,
    pub archetype_btns: Vec<(D2D_RECT_F, Archetype)>,
    pub aura_chips: Vec<(D2D_RECT_F, String)>,
    pub souv_chips: Vec<(D2D_RECT_F, String)>,
    pub item_hits: Vec<MidwayItemHit>,
    pub scroll_viewport: D2D_RECT_F,
    pub max_scroll: f32,
}

pub struct MidwayRenderState<'a> {
    pub hero_db: &'a HeroDb,
    pub db: &'a MidwayDb,
    pub session: &'a MidwaySession,
    pub collapsed: bool,
    pub pinned_topmost: bool,
    pub click_through: bool,
    pub alt_temp_interactive: bool,
    pub opacity_preset: OpacityPreset,
    pub gsi_connected: bool,
    pub show_aura_bar: bool,
    pub show_souv_bar: bool,
    pub scroll_y: f32,
    pub update_state: &'a UpdateState,
    pub hover_pos: Option<(f32, f32)>,
}

#[inline]
fn nav_to_d2d(r: NavRect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

#[inline]
fn with_alpha(mut c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    c.a = a.clamp(0.0, 1.0);
    c
}

#[inline]
fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

fn hovered(r: D2D_RECT_F, pt: Option<(f32, f32)>) -> bool {
    match pt {
        Some((x, y)) => x >= r.left && x <= r.right && y >= r.top && y <= r.bottom,
        None => false,
    }
}

pub fn render_midway_ui(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &MidwayRenderState<'_>,
) -> MidwayUiHitMap {
    if st.collapsed {
        return render_midway_collapsed(dc, gfx, st);
    }
    render_midway_expanded(dc, gfx, st)
}

fn render_midway_collapsed(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &MidwayRenderState<'_>,
) -> MidwayUiHitMap {
    let mut hits = MidwayUiHitMap::default();
    let alpha = st
        .opacity_preset
        .surface_alphas(st.click_through, st.alt_temp_interactive);
    let top_bar = TopBarLayout::collapsed();
    hits.top_bar = top_bar.clone();

    let bounds = rect(0.5, 0.5, COLLAPSED_W - 1.0, COLLAPSED_H - 1.0);
    fill_chamfer_rect(dc, gfx, bounds, 5.0, with_alpha(BG_OBSIDIAN, alpha.bg_alpha));
    stroke_chamfer_rect(dc, gfx, bounds, 5.0, BRONZE_GOLD, 1.0);
    fill_rect(dc, rect(1.5, 6.0, 3.0, COLLAPSED_H - 12.0), ANTIQUE_PURP);

    let Ok(f_bold) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_center) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };

    let hero_zh = st
        .db
        .hero(&st.session.hero_npc)
        .map(|h| h.zh.as_str())
        .unwrap_or("迷乱奇境");
    if let Some(hid) = st.hero_db.hero_id_by_npc(&st.session.hero_npc) {
        let pr = rect(10.0, 8.0, 42.0, 24.0);
        if !draw_hero_portrait(dc, gfx, hid, pr, false) {
            fill_rect(dc, pr, BG_SLATE_2);
        }
        stroke_rect(dc, pr, BRONZE_DIM, 1.0);
    }

    let starred_n = st.session.current_stars().len();
    let label = format!(
        "{hero_zh} · {} · R{} · 锁{starred_n}",
        st.session.selected_archetype.zh(),
        st.session.round
    );
    draw_text_simple(
        dc,
        gfx,
        &label,
        &f_bold,
        rect(58.0, 0.0, 232.0, COLLAPSED_H),
        TEXT_IVORY,
    );

    let btn_exp = nav_to_d2d(top_bar.btn_collapse);
    if hovered(btn_exp, st.hover_pos) {
        fill_chamfer_rect(dc, gfx, btn_exp, 2.0, with_alpha(BG_SLATE_HOVER, alpha.card_alpha));
    }
    draw_text_simple(dc, gfx, "▾", &f_center, btn_exp, BRONZE_GOLD);
    hits
}

fn render_midway_expanded(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &MidwayRenderState<'_>,
) -> MidwayUiHitMap {
    let mut hits = MidwayUiHitMap::default();
    let pad = 12.0f32;
    let inner_w = EXPANDED_W - pad * 2.0;
    let alpha = st
        .opacity_preset
        .surface_alphas(st.click_through, st.alt_temp_interactive);
    let bg_obsidian = with_alpha(BG_OBSIDIAN, alpha.bg_alpha);
    let bg_slate_1 = with_alpha(BG_SLATE_1, alpha.card_alpha);
    let bg_slate_2 = with_alpha(BG_SLATE_2, alpha.card_alpha);
    let bg_slate_hover = with_alpha(BG_SLATE_HOVER, alpha.card_alpha);
    let bronze_well = with_alpha(BRONZE_WELL, alpha.well_alpha);
    let radiant_well = with_alpha(RADIANT_WELL, alpha.well_alpha);
    let antique_well = with_alpha(ANTIQUE_WELL, alpha.well_alpha);
    let teal_well = with_alpha(TEAL_WELL, alpha.well_alpha);
    let copper_well = with_alpha(COPPER_WELL, alpha.well_alpha);

    // Outer forged-iron chamfered chassis
    let frame = rect(0.5, 0.5, EXPANDED_W - 1.0, EXPANDED_H - 1.0);
    fill_chamfer_rect(dc, gfx, frame, 8.0, bg_obsidian);
    fill_chamfer_rect(dc, gfx, rect(1.0, 1.0, EXPANDED_W - 2.0, 34.0), 8.0, bg_slate_1);
    fill_rect(dc, rect(1.0, 10.0, EXPANDED_W - 2.0, 24.5), bg_slate_1);
    fill_linear_gradient_v(
        dc,
        rect(8.0, 1.0, EXPANDED_W - 16.0, 24.0),
        rgba(148, 92, 212, 0.16),
        rgba(148, 92, 212, 0.0),
    );
    fill_rect(dc, rect(9.0, 1.0, EXPANDED_W - 18.0, 1.8), BRONZE_GOLD);
    draw_line(dc, 1.0, 34.5, EXPANDED_W - 1.0, 34.5, BRONZE_DARK, 1.0);

    let Ok(f_brand) = gfx.create_text_format(
        12.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_title) = gfx.create_text_format(
        12.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_body) = gfx.create_text_format(
        10.5,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_sm) = gfx.create_text_format(
        9.8,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_center) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_micro) = gfx.create_text_format(
        9.2,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_right) = gfx.create_text_format(
        10.2,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };

    // 1. Top Header Bar (strictly driven by `TopBarLayout`)
    let update_badge = st.update_state.short_badge_label();
    let top_bar = TopBarLayout::expanded(update_badge.is_some());
    hits.top_bar = top_bar.clone();

    let emb = rect(pad, 10.0, 14.0, 14.0);
    fill_chamfer_rect(dc, gfx, emb, 3.0, bg_obsidian);
    stroke_chamfer_rect(dc, gfx, emb, 3.0, BRONZE_GOLD, 1.0);
    draw_line(dc, pad + 3.0, 17.5, pad + 11.0, 14.5, BRONZE_GOLD, 1.4);
    fill_diamond(dc, gfx, pad + 7.0, 19.5, 2.2, BRONZE_GOLD);
    draw_text_simple(
        dc,
        gfx,
        "FULCRUM",
        &f_brand,
        rect(pad + 17.0, 2.0, 66.0, 32.0),
        TEXT_IVORY,
    );

    let (sync_lbl, sync_dot, sync_fg, sync_bg, sync_bdr) = match st.session.stabilizer.state {
        StabilityState::Locked => ("商店锁定", TEAL_ACCENT, TEAL_ACCENT, teal_well, TEAL_ACCENT),
        StabilityState::Scanning | StabilityState::Unstable => {
            ("商店识别中", BRONZE_GOLD, BRONZE_GOLD, bronze_well, BRONZE_DIM)
        }
        StabilityState::Idle => {
            if st.gsi_connected {
                ("迷乱同步", WIN_POS, WIN_POS, radiant_well, RADIANT)
            } else {
                ("迷乱待机", TEXT_IRON, TEXT_ASH, bg_slate_2, BRONZE_DARK)
            }
        }
    };
    if let Some(sr) = top_bar.sync_rect {
        let sync_r = nav_to_d2d(sr);
        fill_chamfer_rect(dc, gfx, sync_r, 3.0, sync_bg);
        stroke_chamfer_rect(dc, gfx, sync_r, 3.0, sync_bdr, 0.8);
        fill_diamond(dc, gfx, sync_r.left + 9.0, sync_r.top + 9.5, 2.8, sync_dot);
        draw_text_simple(
            dc,
            gfx,
            sync_lbl,
            &f_sm,
            rect(sync_r.left + 15.0, sync_r.top, sr.width() - 17.0, 19.0),
            sync_fg,
        );
    }

    if let (Some(ref lbl), Some(ur)) = (&update_badge, top_bar.btn_update) {
        let upd_r = nav_to_d2d(ur);
        fill_chamfer_rect(
            dc,
            gfx,
            upd_r,
            3.0,
            if hovered(upd_r, st.hover_pos) {
                bg_slate_hover
            } else {
                bronze_well
            },
        );
        stroke_chamfer_rect(dc, gfx, upd_r, 3.0, BRONZE_GOLD, 1.0);
        draw_text_simple(dc, gfx, lbl, &f_center, upd_r, BRONZE_GOLD);
    }

    // [BP | 迷乱] segmented capsule (active on 迷乱)
    if let Some(amr) = top_bar.btn_app_mode {
        let r = nav_to_d2d(amr);
        let half = amr.width() * 0.5;
        fill_chamfer_rect(
            dc,
            gfx,
            r,
            3.0,
            if hovered(r, st.hover_pos) {
                bg_slate_hover
            } else {
                bg_slate_2
            },
        );
        fill_rect(dc, rect(r.left + half, r.top + 1.0, half - 1.0, amr.height() - 2.0), antique_well);
        stroke_chamfer_rect(dc, gfx, r, 3.0, ANTIQUE_PURP, 0.95);
        draw_text_simple(dc, gfx, "BP", &f_micro, rect(r.left, r.top, half, amr.height()), TEXT_IRON);
        draw_text_simple(
            dc,
            gfx,
            "迷乱",
            &f_micro,
            rect(r.left + half, r.top, half, amr.height()),
            ANTIQUE_PURP,
        );
    }

    let draw_hdr_btn = |r: D2D_RECT_F,
                        label: &str,
                        active: bool,
                        accent: D2D1_COLOR_F,
                        accent_bg: D2D1_COLOR_F| {
        let bg = if hovered(r, st.hover_pos) {
            bg_slate_hover
        } else if active {
            accent_bg
        } else {
            bg_slate_2
        };
        let bdr = if active { accent } else { BRONZE_DARK };
        let fg = if active { accent } else { TEXT_ASH };
        fill_chamfer_rect(dc, gfx, r, 2.5, bg);
        stroke_chamfer_rect(dc, gfx, r, 2.5, bdr, 0.85);
        draw_text_simple(dc, gfx, label, &f_micro, r, fg);
    };

    // In Mode 2, the 26px slot acts as quick Round indicator / hero cycle button
    if let Some(dmr) = top_bar.btn_draft_mode {
        let r = nav_to_d2d(dmr);
        draw_hdr_btn(r, &format!("R{}", st.session.round), false, BRONZE_GOLD, bronze_well);
    }
    if let Some(ctr) = top_bar.btn_click_through {
        let r = nav_to_d2d(ctr);
        let (lbl, act) = if st.alt_temp_interactive {
            ("点选", true)
        } else {
            ("穿透", st.click_through)
        };
        draw_hdr_btn(r, lbl, act, BRONZE_GOLD, bronze_well);
    }
    if let Some(pr) = top_bar.btn_pin {
        draw_hdr_btn(nav_to_d2d(pr), "置顶", st.pinned_topmost, BRONZE_GOLD, bronze_well);
    }
    if let Some(cr) = top_bar.btn_clear {
        draw_hdr_btn(nav_to_d2d(cr), "重置", false, TEXT_ASH, bg_slate_2);
    }
    draw_hdr_btn(nav_to_d2d(top_bar.btn_collapse), "▴", false, BRONZE_GOLD, bronze_well);
    if let Some(clr) = top_bar.btn_close {
        draw_hdr_btn(nav_to_d2d(clr), "×", false, WARN_AMBER, bg_slate_2);
    }

    // 2. Hero Status Strip (y = 40..80)
    let mut y = 40.0f32;
    let hero_strip = rect(pad, y, inner_w, 40.0);
    fill_chamfer_rect(dc, gfx, hero_strip, 4.0, bg_slate_1);
    stroke_chamfer_rect(dc, gfx, hero_strip, 4.0, BRONZE_DARK, 0.9);

    let hero_port_r = rect(pad + 6.0, y + 6.0, 50.0, 28.0);
    hits.hero_cycle_rect = rect(pad + 4.0, y + 4.0, 170.0, 32.0);
    if let Some(hid) = st.hero_db.hero_id_by_npc(&st.session.hero_npc) {
        if !draw_hero_portrait(dc, gfx, hid, hero_port_r, false) {
            fill_rect(dc, hero_port_r, bg_slate_2);
        }
    } else {
        fill_rect(dc, hero_port_r, bg_slate_2);
    }
    stroke_rect(dc, hero_port_r, BRONZE_DIM, 1.0);

    let hero_zh = st
        .db
        .hero(&st.session.hero_npc)
        .map(|h| h.zh.as_str())
        .unwrap_or(&st.session.hero_npc);
    draw_text_simple(
        dc,
        gfx,
        hero_zh,
        &f_title,
        rect(pad + 62.0, y + 4.0, 110.0, 17.0),
        TEXT_IVORY,
    );
    draw_text_simple(
        dc,
        gfx,
        &format!("R{} · {} 金", st.session.round, st.session.gold),
        &f_sm,
        rect(pad + 62.0, y + 21.0, 118.0, 15.0),
        BRONZE_GOLD,
    );

    // Clickable Souvenir & Teammate Aura quick chips on right side of hero strip
    let aura_btn = rect(EXPANDED_W - pad - 82.0, y + 8.0, 76.0, 24.0);
    let souv_btn = rect(aura_btn.left - 78.0, y + 8.0, 72.0, 24.0);
    hits.btn_toggle_aura_bar = aura_btn;
    hits.btn_toggle_souv_bar = souv_btn;

    let aura_cnt = st.session.teammate_auras.len();
    let aura_lbl = if aura_cnt > 0 {
        format!("光环({aura_cnt})")
    } else {
        "队友光环".to_string()
    };
    draw_hdr_btn(
        aura_btn,
        &aura_lbl,
        st.show_aura_bar || aura_cnt > 0,
        TEAL_ACCENT,
        teal_well,
    );

    let souv_cnt = st.session.souvenirs.len();
    let souv_lbl = if souv_cnt > 0 {
        format!("纪念品({souv_cnt})")
    } else {
        "纪念品".to_string()
    };
    draw_hdr_btn(
        souv_btn,
        &souv_lbl,
        st.show_souv_bar || souv_cnt > 0,
        BRONZE_GOLD,
        bronze_well,
    );

    y += 45.0;

    // Optional inline 6-team-aura manual calibration strip
    if st.show_aura_bar {
        let bar_r = rect(pad, y, inner_w, 26.0);
        fill_chamfer_rect(dc, gfx, bar_r, 3.0, BG_TREE_WELL);
        stroke_rect(dc, bar_r, BRONZE_DARK, 0.8);
        let groups = &st.db.raw.team_auras;
        if !groups.is_empty() {
            let chip_w = ((inner_w - 8.0) / groups.len() as f32).min(72.0);
            for (i, g) in groups.iter().enumerate() {
                let cr = rect(pad + 4.0 + i as f32 * chip_w, y + 3.0, chip_w - 3.0, 20.0);
                let active = st.session.teammate_auras.contains(&g.key);
                draw_hdr_btn(cr, &g.zh, active, TEAL_ACCENT, teal_well);
                hits.aura_chips.push((cr, g.key.clone()));
            }
        }
        y += 30.0;
    }

    // Optional inline top souvenirs manual toggle strip
    if st.show_souv_bar {
        let bar_r = rect(pad, y, inner_w, 26.0);
        fill_chamfer_rect(dc, gfx, bar_r, 3.0, BG_TREE_WELL);
        stroke_rect(dc, bar_r, BRONZE_DARK, 0.8);
        let mut top_souvs: Vec<_> = st
            .db
            .raw
            .souvenirs
            .iter()
            .map(|s| (s, st.db.souv_win_points(&st.session.hero_npc, &s.short)))
            .collect();
        top_souvs.sort_by(|a, b| b.1.total_cmp(&a.1));
        let show_n = 5usize.min(top_souvs.len());
        if show_n > 0 {
            let chip_w = (inner_w - 8.0) / show_n as f32;
            for (i, (s, _)) in top_souvs.into_iter().take(show_n).enumerate() {
                let cr = rect(pad + 4.0 + i as f32 * chip_w, y + 3.0, chip_w - 3.0, 20.0);
                let active = st.session.souvenirs.iter().any(|x| x == &s.short);
                let short_lbl: String = s.zh.chars().take(5).collect();
                draw_hdr_btn(cr, &short_lbl, active, BRONZE_GOLD, bronze_well);
                hits.souv_chips.push((cr, s.short.clone()));
            }
        }
        y += 30.0;
    }

    // 3. Archetype Bar (Opening recommendation + 1-line reason + instant switching)
    let arch_box = rect(pad, y, inner_w, 48.0);
    fill_chamfer_rect(dc, gfx, arch_box, 4.0, bg_slate_1);
    stroke_chamfer_rect(dc, gfx, arch_box, 4.0, BRONZE_DARK, 0.85);

    let mut ax = pad + 6.0;
    draw_text_simple(dc, gfx, "流派", &f_sm, rect(ax, y + 4.0, 28.0, 20.0), TEXT_ASH);
    ax += 30.0;
    for &arch in &st.session.archetype_rec.available {
        let is_sel = arch == st.session.selected_archetype;
        let is_rec = arch == st.session.archetype_rec.recommended;
        let lbl = if is_rec {
            format!("★{}", arch.zh())
        } else {
            arch.zh().to_string()
        };
        let bw = if is_rec { 58.0 } else { 46.0 };
        let ar = rect(ax, y + 4.0, bw, 20.0);
        draw_hdr_btn(ar, &lbl, is_sel, BRONZE_GOLD, bronze_well);
        hits.archetype_btns.push((ar, arch));
        ax += bw + 5.0;
    }

    draw_text_simple(
        dc,
        gfx,
        &st.session.archetype_rec.reason_zh,
        &f_sm,
        rect(pad + 8.0, y + 26.0, inner_w - 16.0, 18.0),
        TEXT_ASH,
    );

    y += 53.0;

    // 4. Scrollable Item Board (Core + Utility + Collapsible Off-Pool)
    let footer_h = 22.0f32;
    let viewport = rect(pad, y, inner_w, (EXPANDED_H - footer_h - 6.0 - y).max(80.0));
    hits.scroll_viewport = viewport;

    let shop_ids = st.session.stabilizer.visible_shop_item_ids();
    let starred_core_cnt = st.session.board.core.iter().filter(|r| r.starred).count();
    let starred_util_cnt = st.session.board.utility.iter().filter(|r| r.starred).count();

    unsafe {
        dc.PushAxisAlignedClip(&viewport, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }

    let mut cy = viewport.top - st.scroll_y;

    // --- Core Section Header + [过渡:开/关] Toggle ---
    let core_hdr = rect(pad, cy, inner_w - 78.0, 20.0);
    let core_title = if starred_core_cnt > 0 {
        format!("核心装（含古董）· 已锁 {starred_core_cnt} 件 · 商店仅亮已锁")
    } else {
        "核心装（含古董）· 默认亮推荐核心".to_string()
    };
    draw_text_simple(dc, gfx, &core_title, &f_sm, core_hdr, BRONZE_GOLD);

    let early_btn = rect(pad + inner_w - 74.0, cy, 74.0, 19.0);
    if early_btn.bottom >= viewport.top && early_btn.top <= viewport.bottom {
        hits.btn_early_fill = early_btn;
    }
    let early_lbl = if st.session.early_fill_enabled {
        "过渡:开"
    } else {
        "过渡:关"
    };
    draw_hdr_btn(
        early_btn,
        early_lbl,
        st.session.early_fill_enabled,
        WARN_AMBER,
        bronze_well,
    );
    cy += 23.0;

    for rec in &st.session.board.core {
        cy = draw_item_card(
            dc,
            gfx,
            st,
            rec,
            pad,
            cy,
            inner_w,
            viewport,
            &shop_ids,
            bg_slate_1,
            bg_slate_2,
            bg_slate_hover,
            bronze_well,
            antique_well,
            teal_well,
            copper_well,
            &f_title,
            &f_body,
            &f_sm,
            &f_micro,
            &f_right,
            &mut hits,
        );
    }

    // --- Utility Section Header ---
    cy += 4.0;
    let util_title = if starred_util_cnt > 0 {
        format!("功能装 · 已锁 {starred_util_cnt} 件 · 商店仅亮已锁")
    } else {
        "功能装 · 未收藏则画面不亮".to_string()
    };
    draw_text_simple(dc, gfx, &util_title, &f_sm, rect(pad, cy, inner_w, 20.0), TEAL_ACCENT);
    cy += 22.0;

    for rec in &st.session.board.utility {
        cy = draw_item_card(
            dc,
            gfx,
            st,
            rec,
            pad,
            cy,
            inner_w,
            viewport,
            &shop_ids,
            bg_slate_1,
            bg_slate_2,
            bg_slate_hover,
            bronze_well,
            antique_well,
            teal_well,
            copper_well,
            &f_title,
            &f_body,
            &f_sm,
            &f_micro,
            &f_right,
            &mut hits,
        );
    }

    // --- Collapsible Cross-Pool ("跨池整活装") Section ---
    cy += 6.0;
    let off_hdr = rect(pad, cy, inner_w, 22.0);
    fill_chamfer_rect(
        dc,
        gfx,
        off_hdr,
        3.0,
        if hovered(off_hdr, st.hover_pos) {
            bg_slate_hover
        } else {
            copper_well
        },
    );
    stroke_chamfer_rect(dc, gfx, off_hdr, 3.0, COPPER_OFFPOOL, 0.8);
    let arrow = if st.session.show_off_pool { "▾" } else { "▸" };
    draw_text_simple(
        dc,
        gfx,
        &format!(
            "{arrow} 跨池整活装（{} 件 · 可星标追踪）",
            st.session.board.off_pool.len()
        ),
        &f_sm,
        rect(off_hdr.left + 8.0, off_hdr.top, inner_w - 16.0, 22.0),
        COPPER_OFFPOOL,
    );
    if off_hdr.bottom >= viewport.top && off_hdr.top <= viewport.bottom {
        hits.btn_toggle_off_pool = off_hdr;
    }
    cy += 26.0;

    if st.session.show_off_pool {
        for rec in &st.session.board.off_pool {
            cy = draw_item_card(
                dc,
                gfx,
                st,
                rec,
                pad,
                cy,
                inner_w,
                viewport,
                &shop_ids,
                bg_slate_1,
                bg_slate_2,
                bg_slate_hover,
                bronze_well,
                antique_well,
                teal_well,
                copper_well,
                &f_title,
                &f_body,
                &f_sm,
                &f_micro,
                &f_right,
                &mut hits,
            );
        }
    }

    unsafe {
        dc.PopAxisAlignedClip();
    }

    let content_h = (cy + st.scroll_y) - viewport.top;
    let vp_h = viewport.bottom - viewport.top;
    hits.max_scroll = (content_h - vp_h).max(0.0);

    // Subtle right scrollbar thumb when scrollable
    if hits.max_scroll > 1.0 {
        let track_x = EXPANDED_W - 6.0;
        let thumb_h = ((vp_h / content_h.max(1.0)) * vp_h).clamp(24.0, vp_h);
        let frac = (st.scroll_y / hits.max_scroll).clamp(0.0, 1.0);
        let thumb_y = viewport.top + frac * (vp_h - thumb_h);
        fill_rect(dc, rect(track_x, thumb_y, 3.0, thumb_h), BRONZE_DIM);
    }

    // 5. Footer Status Bar
    let fy = EXPANDED_H - footer_h;
    draw_line(dc, 8.0, fy, EXPANDED_W - 8.0, fy, BRONZE_DARK, 0.8);
    draw_text_simple(
        dc,
        gfx,
        "点击装备展开合成树 · Alt+T穿透(按住Alt点选) · Alt+B隐藏",
        &f_sm,
        rect(pad, fy + 1.0, inner_w - 60.0, footer_h - 2.0),
        TEXT_IRON,
    );
    let bag_note = format!("包 {}", st.session.bag.len());
    draw_text_simple(
        dc,
        gfx,
        &bag_note,
        &f_right,
        rect(EXPANDED_W - pad - 56.0, fy + 1.0, 56.0, footer_h - 2.0),
        TEXT_ASH,
    );

    // Crisp outer chassis border
    stroke_chamfer_rect(dc, gfx, frame, 8.0, BRONZE_DIM, 1.0);
    hits
}

#[allow(clippy::too_many_arguments)]
fn draw_item_card(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &MidwayRenderState<'_>,
    rec: &RecommendedItem,
    x: f32,
    y: f32,
    w: f32,
    viewport: D2D_RECT_F,
    shop_ids: &HashSet<String>,
    bg_slate_1: D2D1_COLOR_F,
    bg_slate_2: D2D1_COLOR_F,
    bg_slate_hover: D2D1_COLOR_F,
    bronze_well: D2D1_COLOR_F,
    antique_well: D2D1_COLOR_F,
    teal_well: D2D1_COLOR_F,
    copper_well: D2D1_COLOR_F,
    f_title: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_body: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sm: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_micro: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_right: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    hits: &mut MidwayUiHitMap,
) -> f32 {
    let expanded = st.session.expanded_items.contains(&rec.item_id);
    let base_h = 46.0f32;
    let tree_rows = if expanded {
        let mut count = count_craft_rows(&rec.craft.root.children);
        if rec.craft.variant_count > 1 || rec.craft.antique_wait_shop_roll {
            count += 1;
        }
        count
    } else {
        0
    };
    let tree_h = if expanded {
        10.0 + (tree_rows as f32) * 20.0
    } else {
        0.0
    };
    let total_h = base_h + tree_h;
    let card_r = rect(x, y, w, base_h);

    // Cull cards completely outside scroll viewport (still return height advance)
    if y + total_h < viewport.top - 4.0 || y > viewport.bottom + 4.0 {
        return y + total_h + 5.0;
    }

    let is_antique = rec.category == ItemCategory::Antique;
    let bg = if hovered(card_r, st.hover_pos) {
        bg_slate_hover
    } else if rec.starred {
        if is_antique { antique_well } else { bronze_well }
    } else {
        bg_slate_1
    };
    let bdr = if rec.starred {
        if is_antique { ANTIQUE_PURP } else { BRONZE_GOLD }
    } else if is_antique {
        rgba(140, 86, 190, 0.72)
    } else if !rec.in_native_pool {
        rgba(156, 102, 68, 0.65)
    } else {
        BRONZE_DARK
    };

    let full_r = rect(x, y, w, total_h);
    fill_chamfer_rect(dc, gfx, full_r, 4.0, bg);
    stroke_chamfer_rect(dc, gfx, full_r, 4.0, bdr, if rec.starred { 1.15 } else { 0.85 });

    // Real item icon (38×28px)
    let icon_r = rect(x + 7.0, y + 9.0, 38.0, 28.0);
    if !draw_item_icon(dc, gfx, rec.icon_id, icon_r) {
        fill_rect(dc, icon_r, bg_slate_2);
    }
    stroke_rect(
        dc,
        icon_r,
        if is_antique { ANTIQUE_PURP } else { BRONZE_DIM },
        0.9,
    );

    // Star button
    let star_r = rect(x + w - 26.0, y + 6.0, 20.0, 20.0);
    if hovered(star_r, st.hover_pos) {
        fill_chamfer_rect(dc, gfx, star_r, 2.0, bg_slate_hover);
    }
    draw_text_simple(
        dc,
        gfx,
        if rec.starred { "★" } else { "☆" },
        f_title,
        rect(star_r.left + 3.0, star_r.top, 18.0, 20.0),
        if rec.starred { BRONZE_GOLD } else { TEXT_IRON },
    );

    // Item name + inline badges (古董 / 跨池 / 队友已有)
    let mut nx = x + 51.0;
    let name_w = (rec.zh.chars().count() as f32 * 12.2 + 4.0).clamp(42.0, 146.0);
    draw_text_simple(
        dc,
        gfx,
        &rec.zh,
        f_title,
        rect(nx, y + 5.0, name_w, 18.0),
        if rec.craft.completed { WIN_POS } else { TEXT_IVORY },
    );
    nx += name_w + 4.0;

    if is_antique {
        let br = rect(nx, y + 7.0, 30.0, 14.0);
        fill_chamfer_rect(dc, gfx, br, 2.0, antique_well);
        stroke_rect(dc, br, ANTIQUE_PURP, 0.75);
        draw_text_simple(dc, gfx, "古董", f_micro, br, ANTIQUE_PURP);
        nx += 34.0;
    }
    if !rec.in_native_pool {
        let br = rect(nx, y + 7.0, 30.0, 14.0);
        fill_chamfer_rect(dc, gfx, br, 2.0, copper_well);
        stroke_rect(dc, br, COPPER_OFFPOOL, 0.75);
        draw_text_simple(dc, gfx, "跨池", f_micro, br, COPPER_OFFPOOL);
        nx += 34.0;
    }
    if let Some(ref note) = rec.teammate_aura_note {
        let nw = (note.chars().count() as f32 * 9.0 + 10.0).min(86.0);
        let br = rect(nx, y + 7.0, nw, 14.0);
        fill_chamfer_rect(dc, gfx, br, 2.0, teal_well);
        stroke_rect(dc, br, TEAL_ACCENT, 0.75);
        draw_text_simple(dc, gfx, note, f_micro, br, TEAL_ACCENT);
    }

    // Right gold gap / completion status
    let (gold_lbl, gold_col) = if rec.craft.completed {
        ("已合成".to_string(), WIN_POS)
    } else if rec.craft.antique_wait_shop_roll {
        ("配件齐·等刷".to_string(), ANTIQUE_PURP)
    } else if rec.craft.remaining_gold_needed <= st.session.gold {
        (format!("可合 {}g", rec.craft.remaining_gold_needed), WIN_POS)
    } else {
        (
            format!("差 {}g", rec.craft.remaining_gold_needed - st.session.gold),
            BRONZE_GOLD,
        )
    };
    draw_text_simple(
        dc,
        gfx,
        &gold_lbl,
        f_right,
        rect(x + w - 108.0, y + 6.0, 80.0, 17.0),
        gold_col,
    );

    // Plain-language one-liner blurb
    let chev = if expanded { "▾ " } else { "▸ " };
    draw_text_simple(
        dc,
        gfx,
        &format!("{chev}{}", rec.blurb_zh),
        f_body,
        rect(x + 51.0, y + 24.0, w - 62.0, 18.0),
        TEXT_ASH,
    );

    // Inline Collapsible Recursive Craft Tree
    let mut variant_rect = None;
    if expanded {
        let tree_box = rect(x + 6.0, y + base_h, w - 12.0, tree_h - 5.0);
        fill_chamfer_rect(dc, gfx, tree_box, 3.0, BG_TREE_WELL);
        stroke_rect(dc, tree_box, BRONZE_DARK, 0.75);

        let mut ty = tree_box.top + 4.0;
        if rec.craft.antique_wait_shop_roll || rec.craft.variant_count > 1 {
            if rec.craft.antique_wait_shop_roll {
                draw_text_simple(
                    dc,
                    gfx,
                    "✦ 配件已齐，留钱等商店刷出",
                    f_sm,
                    rect(tree_box.left + 8.0, ty, tree_box.right - tree_box.left - 96.0, 18.0),
                    ANTIQUE_PURP,
                );
            }
            if rec.craft.variant_count > 1 {
                let vr = rect(tree_box.right - 88.0, ty, 82.0, 18.0);
                fill_chamfer_rect(
                    dc,
                    gfx,
                    vr,
                    2.0,
                    if hovered(vr, st.hover_pos) {
                        bg_slate_hover
                    } else {
                        bronze_well
                    },
                );
                stroke_rect(dc, vr, BRONZE_GOLD, 0.8);
                draw_text_simple(
                    dc,
                    gfx,
                    &format!(
                        "切换配方 {}/{}",
                        rec.craft.variant_index + 1,
                        rec.craft.variant_count
                    ),
                    f_micro,
                    vr,
                    BRONZE_GOLD,
                );
                variant_rect = Some(vr);
            }
            ty += 20.0;
        }

        draw_craft_nodes(
            dc,
            gfx,
            &rec.craft.root.children,
            tree_box.left + 8.0,
            tree_box.right - 8.0,
            &mut ty,
            0,
            shop_ids,
            teal_well,
            f_sm,
            f_micro,
            f_right,
        );
    }

    // Register clickable hit areas clipped to scroll viewport
    let clipped_card = D2D_RECT_F {
        left: card_r.left,
        top: card_r.top.max(viewport.top),
        right: card_r.right,
        bottom: card_r.bottom.min(viewport.bottom),
    };
    if clipped_card.bottom > clipped_card.top {
        hits.item_hits.push(MidwayItemHit {
            card_rect: clipped_card,
            star_rect: star_r,
            variant_rect,
            item_id: rec.item_id.clone(),
        });
    }

    y + total_h + 5.0
}

fn count_craft_rows(nodes: &[CraftNode]) -> usize {
    let mut n = 0;
    for node in nodes {
        n += 1;
        if !node.owned {
            n += count_craft_rows(&node.children);
        }
    }
    n
}

#[allow(clippy::too_many_arguments)]
fn draw_craft_nodes(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    nodes: &[CraftNode],
    left: f32,
    right: f32,
    ty: &mut f32,
    depth: usize,
    shop_ids: &HashSet<String>,
    teal_well: D2D1_COLOR_F,
    f_sm: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_micro: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_right: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    let indent = left + (depth as f32) * 14.0;
    for node in nodes {
        let row_y = *ty;
        let prefix = if node.owned {
            "✓"
        } else if node.is_recipe_scroll {
            "卷"
        } else {
            "└"
        };
        let pcol = if node.owned { WIN_POS } else { TEXT_IRON };
        draw_text_simple(dc, gfx, prefix, f_sm, rect(indent, row_y, 14.0, 18.0), pcol);

        let mut tx = indent + 15.0;
        if node.icon_id > 0 {
            let ir = rect(tx, row_y + 2.0, 20.0, 14.0);
            let _ = draw_item_icon(dc, gfx, node.icon_id, ir);
            tx += 24.0;
        }

        let name_col = if node.owned { TEXT_IRON } else { TEXT_IVORY };
        draw_text_simple(
            dc,
            gfx,
            &node.zh,
            f_sm,
            rect(tx, row_y, (right - tx - 108.0).max(40.0), 18.0),
            name_col,
        );

        if !node.owned && !node.is_recipe_scroll && shop_ids.contains(&node.item_id) {
            let sr = rect(right - 104.0, row_y + 2.0, 48.0, 14.0);
            fill_chamfer_rect(dc, gfx, sr, 2.0, teal_well);
            stroke_rect(dc, sr, TEAL_ACCENT, 0.7);
            draw_text_simple(dc, gfx, "商店可买", f_micro, sr, TEAL_ACCENT);
        }

        let cost_txt = if node.owned {
            "已有".to_string()
        } else {
            format!("{}g", node.cost)
        };
        draw_text_simple(
            dc,
            gfx,
            &cost_txt,
            f_right,
            rect(right - 52.0, row_y, 50.0, 18.0),
            if node.owned { WIN_POS } else { BRONZE_GOLD },
        );

        *ty += 20.0;
        if !node.owned && !node.children.is_empty() {
            draw_craft_nodes(
                dc,
                gfx,
                &node.children,
                left,
                right,
                ty,
                depth + 1,
                shop_ids,
                teal_well,
                f_sm,
                f_micro,
                f_right,
            );
        }
    }
}
