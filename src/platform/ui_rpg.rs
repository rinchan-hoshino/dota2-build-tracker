//! Fulcrum Mode 2 (Dark Carnival Act II) v2.0 Phase-Driven Forged-Iron & Bronze HUD (Spec §2).
//! Zero permanent tabs: automatically renders one of 4 phase views (`HeroPick`, `TrioDecision`,
//! `ShopDecision`, `CombatCompact`) in a `360×620` DIP sidebar (or `324×40` DIP collapsed capsule),
//! with progressive-disclosure secondary popovers (`RouteSwitch`, `SlotRecipe`, `ToolDrawer`).

use std::collections::HashSet;

use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING,
};

use crate::core::model::{AppMode, OpacityPreset};
use crate::core::rpg::catalog::{
    ArchetypePlan, BuildSlotProgress, RpgCatalogDb, SlotBuildStage,
};
use crate::core::rpg::hero_pick::recommend_rpg_heroes;
use crate::core::rpg::shop_solver::{
    AffixPolarity, LiveActionKind, LiveShopAction, ShopSolveV2Result, TrioRank,
    ICON_ID_AUGMENT_BADGE, ICON_ID_LIFE_BADGE, ICON_ID_REROLL_BADGE,
};
use crate::core::rpg::tracker::{BuildLockState, BuildTracker};
use crate::core::rpg::{rpg_difficulty_label, RpgPhaseView, RpgPopover};
use crate::core::ui_nav::{
    should_show_gsi_launch_banner, NavRect, TopBarLayout, GSI_LAUNCH_OPTION,
};
use crate::core::updater::UpdateState;
use crate::platform::d2d::{
    draw_hero_portrait, draw_line, draw_rpg_icon, draw_text_simple, fill_chamfer_rect,
    fill_diamond, fill_linear_gradient_v, fill_rect, rgba, stroke_chamfer_rect, stroke_rect,
    GraphicsEngine,
};
use crate::platform::ui::{COLLAPSED_H, COLLAPSED_W};

pub const RPG_SIDEBAR_W: f32 = 360.0;
pub const RPG_SIDEBAR_H: f32 = 620.0;

// Shared Mode 1 Forged-Iron & Weathered-Bronze Top-Bar Anchors (cross-mode family unity)
const TOPBAR_OBSIDIAN: D2D1_COLOR_F = rgba(11, 13, 16, 0.98);
const TOPBAR_SLATE_1: D2D1_COLOR_F = rgba(19, 22, 28, 1.0);
const TOPBAR_SLATE_2: D2D1_COLOR_F = rgba(27, 31, 39, 1.0);
const TOPBAR_HOVER: D2D1_COLOR_F = rgba(35, 41, 52, 1.0);
const TOPBAR_BRONZE: D2D1_COLOR_F = rgba(184, 151, 88, 1.0);
const TOPBAR_BRONZE_DARK: D2D1_COLOR_F = rgba(59, 49, 32, 1.0);
const TOPBAR_BRONZE_WELL: D2D1_COLOR_F = rgba(34, 29, 20, 0.96);

// 《迷乱奇境》 Dark-Theatre Velvet, Burgundy & Weathered-Brass Palette (live-sampled)
const BG_OBSIDIAN: D2D1_COLOR_F = rgba(24, 17, 28, 0.98); // #18111C velvet backdrop
const BG_SLATE_1: D2D1_COLOR_F = rgba(30, 22, 36, 1.0); // #1E1624 velvet card 1
const BG_SLATE_2: D2D1_COLOR_F = rgba(33, 23, 40, 1.0); // #211728 velvet card 2
const BG_SLATE_HOVER: D2D1_COLOR_F = rgba(45, 31, 55, 1.0); // #2D1F37 velvet hover
const BG_EMPTY_SLOT: D2D1_COLOR_F = rgba(20, 14, 24, 1.0); // #140E18 recessed slot
const BG_SCRIM: D2D1_COLOR_F = rgba(11, 7, 14, 0.76);

const BURGUNDY_DRAPE: D2D1_COLOR_F = rgba(61, 24, 36, 0.96); // #3D1824 valance & 木偶王 seal
const BURGUNDY_BORDER: D2D1_COLOR_F = rgba(110, 41, 61, 1.0); // #6E293D

const BRONZE_GOLD: D2D1_COLOR_F = rgba(200, 161, 90, 1.0); // #C8A15A weathered brass
const BRONZE_DIM: D2D1_COLOR_F = rgba(138, 108, 60, 1.0); // #8A6C3C inner brass line
const BRONZE_DARK: D2D1_COLOR_F = rgba(76, 58, 34, 1.0); // #4C3A22 dark brass divider
const BRONZE_WELL: D2D1_COLOR_F = rgba(44, 33, 21, 0.96); // #2C2115 warm brass well

const RADIANT: D2D1_COLOR_F = rgba(62, 142, 73, 1.0); // #3E8E49 official -20% / 普通 emerald
const RADIANT_HALF: D2D1_COLOR_F = rgba(62, 142, 73, 0.58);
const RADIANT_GLOW: D2D1_COLOR_F = rgba(62, 142, 73, 0.22);
const RADIANT_WELL: D2D1_COLOR_F = rgba(45, 107, 55, 0.92); // #2D6B37 emerald badge fill

const AUG_PURPLE_WELL: D2D1_COLOR_F = rgba(43, 27, 61, 0.95); // #2B1B3D 强化 purple-gold
const AUG_PURPLE_BORDER: D2D1_COLOR_F = rgba(155, 107, 209, 1.0); // #9B6BD1

const DIRE: D2D1_COLOR_F = rgba(155, 34, 42, 1.0); // #9B222A official 邪异 crimson
const DIRE_WELL: D2D1_COLOR_F = rgba(110, 26, 34, 0.90); // #6E1A22 official 邪异 fill

const TEXT_IVORY: D2D1_COLOR_F = rgba(239, 230, 210, 1.0); // #EFE6D2 parchment ivory
const TEXT_ASH: D2D1_COLOR_F = rgba(180, 168, 148, 1.0); // #B4A894 warm grey-gold
const TEXT_IRON: D2D1_COLOR_F = rgba(126, 115, 104, 1.0); // #7E7368 muted tertiary

const WIN_POS: D2D1_COLOR_F = rgba(140, 224, 151, 1.0);
const WIN_NEG: D2D1_COLOR_F = rgba(242, 160, 155, 1.0);

/// Sidebar summary entry for a detected 3-pick-1 souvenir/affix card.
#[derive(Debug, Clone)]
pub struct RpgTrioSummaryRow {
    pub slot_idx: u8,
    pub zh_name: String,
    pub icon_id: Option<u16>,
    pub badge_text: String,
    pub reason: String,
    pub curse_note: Option<String>,
    pub rank: TrioRank,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToolDrawerSection {
    #[default]
    ManualSouvenir,
    ManualAffix,
    HeroPool,
}

#[derive(Debug, Default, Clone)]
pub struct RpgUiHitMap {
    pub top_bar: TopBarLayout,
    pub drag_bar: D2D_RECT_F,
    pub btn_app_bp: D2D_RECT_F,
    pub btn_app_rpg: D2D_RECT_F,
    pub btn_update: D2D_RECT_F,
    pub btn_tool_drawer: D2D_RECT_F,
    pub btn_click_through: D2D_RECT_F,
    pub btn_pin: D2D_RECT_F,
    pub btn_clear: D2D_RECT_F,
    pub btn_collapse: D2D_RECT_F,
    pub btn_close: D2D_RECT_F,
    pub btn_route_switch: D2D_RECT_F,
    pub btn_toggle_pin_route: D2D_RECT_F,
    pub btn_accept_pivot: D2D_RECT_F,
    pub btn_dismiss_pivot: D2D_RECT_F,
    pub build_slot_rects: [D2D_RECT_F; 6],
    pub trio_manual_pick_btns: Vec<(D2D_RECT_F, u8)>,
    pub btn_open_manual_entry: D2D_RECT_F,
    pub btn_only_unlocked: D2D_RECT_F,
    pub btn_difficulty_toggle: D2D_RECT_F,
    pub btn_manage_pool: D2D_RECT_F,
    pub ally_slots: [D2D_RECT_F; 3],
    pub pick_rec_rows: Vec<(D2D_RECT_F, u16)>,
    pub btn_copy_gsi_opt: D2D_RECT_F,
    pub btn_rescan: D2D_RECT_F,
    // Secondary popover hit targets
    pub popover_rect: D2D_RECT_F,
    pub popover_route_rows: Vec<(D2D_RECT_F, String)>,
    pub popover_btn_pin_route: D2D_RECT_F,
    pub drawer_tab_souv: D2D_RECT_F,
    pub drawer_tab_affix: D2D_RECT_F,
    pub drawer_tab_pool: D2D_RECT_F,
    pub drawer_btn_diff: D2D_RECT_F,
    pub drawer_btn_refresh: D2D_RECT_F,
    pub drawer_btn_click_through: D2D_RECT_F,
    pub drawer_btn_opacity: [D2D_RECT_F; 3],
    pub drawer_btn_check_update: D2D_RECT_F,
    pub drawer_manual_items: Vec<(D2D_RECT_F, String, bool)>, // (rect, id, is_souvenir)
    pub drawer_hero_cells: Vec<(D2D_RECT_F, u16)>,
    pub ally_pick_cells: Vec<(D2D_RECT_F, u16)>,
}

pub struct RpgUiRenderState<'a> {
    pub catalog: &'a RpgCatalogDb,
    pub tracker: &'a BuildTracker,
    pub phase: RpgPhaseView,
    pub collapsed: bool,
    pub popover: RpgPopover,
    pub drawer_section: ToolDrawerSection,
    pub pinned_topmost: bool,
    pub click_through: bool,
    pub alt_temp_interactive: bool,
    pub opacity_preset: OpacityPreset,
    pub gsi_connected: bool,
    pub has_gsi_launch_opt: bool,
    pub gsi_opt_copied: bool,
    pub vision_ready: bool,
    pub difficulty_tier: u8,
    pub unlocked_heroes: &'a HashSet<u16>,
    pub only_unlocked: bool,
    pub chosen_allies: &'a [u16],
    pub shop_result: Option<&'a ShopSolveV2Result>,
    pub trio_summary: &'a [RpgTrioSummaryRow],
    pub status_toast: Option<&'a str>,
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

fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn format_gold_commas(v: u32) -> String {
    let s = v.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + 2);
    for (i, &b) in bytes.iter().enumerate() {
        let rem = bytes.len() - i;
        if i > 0 && rem % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

fn format_deficit_text(remaining_gold: u32) -> String {
    if remaining_gold == 0 {
        "齐件即合".to_string()
    } else {
        format!("差 {} 金", format_gold_commas(remaining_gold))
    }
}

/// Draw an official RPG icon or special forged-iron action emblem (Augment / Reroll / Life).
/// Guarantees zero blank boxes anywhere in the HUD.
fn draw_rpg_icon_or_emblem(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    icon_id: Option<u16>,
    dest: D2D_RECT_F,
    border_col: D2D1_COLOR_F,
) {
    let cx = (dest.left + dest.right) * 0.5;
    let cy = (dest.top + dest.bottom) * 0.5;
    let min_side = (dest.right - dest.left).min(dest.bottom - dest.top);

    match icon_id {
        Some(ICON_ID_AUGMENT_BADGE) => {
            fill_chamfer_rect(dc, gfx, dest, 2.5, BRONZE_WELL);
            fill_diamond(dc, gfx, cx, cy, (min_side * 0.34).clamp(3.5, 7.5), BRONZE_GOLD);
            fill_diamond(dc, gfx, cx, cy, (min_side * 0.16).clamp(1.8, 3.5), TEXT_IVORY);
            stroke_chamfer_rect(dc, gfx, dest, 2.5, BRONZE_GOLD, 0.9);
            return;
        }
        Some(ICON_ID_REROLL_BADGE) => {
            fill_chamfer_rect(dc, gfx, dest, 2.5, BG_SLATE_2);
            if let Ok(fmt) = gfx.create_text_format(
                (min_side * 0.62).clamp(10.0, 15.0),
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            ) {
                draw_text_simple(dc, gfx, "↻", &fmt, dest, BRONZE_GOLD);
            }
            stroke_chamfer_rect(dc, gfx, dest, 2.5, BRONZE_DIM, 0.9);
            return;
        }
        Some(ICON_ID_LIFE_BADGE) => {
            fill_chamfer_rect(dc, gfx, dest, 2.5, RADIANT_WELL);
            if let Ok(fmt) = gfx.create_text_format(
                (min_side * 0.52).clamp(9.0, 13.0),
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            ) {
                draw_text_simple(dc, gfx, "+1", &fmt, dest, WIN_POS);
            }
            stroke_chamfer_rect(dc, gfx, dest, 2.5, RADIANT, 0.9);
            return;
        }
        _ => {}
    }

    let drew = icon_id
        .filter(|&id| id > 0)
        .map(|id| draw_rpg_icon(dc, gfx, id, dest))
        .unwrap_or(false);
    if !drew {
        fill_rect(dc, dest, BG_EMPTY_SLOT);
        let r = (min_side * 0.30).clamp(2.5, 5.5);
        fill_diamond(dc, gfx, cx, cy, r, BRONZE_DIM);
    }
    stroke_rect(dc, dest, border_col, 0.8);
}

pub fn render_rpg_ui(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
) -> RpgUiHitMap {
    if st.collapsed {
        return render_collapsed_capsule(dc, gfx, st);
    }
    render_sidebar_panel(dc, gfx, st)
}

/// Collapsed combat capsule (`324×40` DIP, Spec §2.2 & §2.3D).
fn render_collapsed_capsule(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
) -> RpgUiHitMap {
    let mut hits = RpgUiHitMap::default();
    let alpha = st
        .opacity_preset
        .surface_alphas(st.click_through, st.alt_temp_interactive);
    let top_bar = TopBarLayout::collapsed(AppMode::RpgGuide);
    hits.top_bar = top_bar.clone();
    let bounds = rect(0.5, 0.5, COLLAPSED_W - 1.0, COLLAPSED_H - 1.0);
    fill_chamfer_rect(dc, gfx, bounds, 5.0, with_alpha(BG_OBSIDIAN, alpha.bg_alpha));
    fill_linear_gradient_v(
        dc,
        rect(6.0, 1.0, COLLAPSED_W - 12.0, 10.0),
        RADIANT_GLOW,
        rgba(62, 142, 99, 0.0),
    );
    stroke_chamfer_rect(dc, gfx, bounds, 5.0, BRONZE_GOLD, 1.0);
    fill_rect(dc, rect(1.5, 6.0, 3.0, COLLAPSED_H - 12.0), BRONZE_GOLD);

    let Ok(f_bold) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_lead) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_right) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_micro) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };

    let badge_r = rect(8.0, 10.0, 46.0, 20.0);
    fill_chamfer_rect(dc, gfx, badge_r, 2.5, BURGUNDY_DRAPE);
    stroke_chamfer_rect(dc, gfx, badge_r, 2.5, BRONZE_GOLD, 0.8);
    draw_text_simple(dc, gfx, "迷乱奇境", &f_micro, badge_r, BRONZE_GOLD);

    let active_arch = st
        .tracker
        .active_archetype_id()
        .and_then(|id| st.catalog.archetype(id));
    let arch_name = active_arch
        .map(|a| truncate_chars(&a.zh_name, 4))
        .unwrap_or_else(|| "待选英雄".into());
    draw_text_simple(
        dc,
        gfx,
        &arch_name,
        &f_lead,
        rect(58.0, 0.0, 50.0, COLLAPSED_H),
        TEXT_IVORY,
    );

    let (next_status, is_ready) = active_arch
        .and_then(|arch| {
            let slots = st.catalog.compute_build_slots_progress(
                arch,
                st.tracker.round.max(1),
                &st.tracker.owned_items,
            );
            slots
                .into_iter()
                .filter(|s| {
                    !matches!(
                        s.stage,
                        SlotBuildStage::FinalOwned | SlotBuildStage::EarlyReady
                    )
                })
                .min_by_key(|s| s.buy_priority)
                .map(|s| {
                    let short_item = st
                        .catalog
                        .item(&s.active_target_item_id)
                        .map(|d| truncate_chars(&d.zh_name, 5))
                        .unwrap_or_else(|| "目标".into());
                    let ready = s.recipe.remaining_gold == 0;
                    let txt = if ready {
                        format!("{short_item} 齐件")
                    } else {
                        format!(
                            "{short_item} 差{}",
                            format_gold_commas(s.recipe.remaining_gold)
                        )
                    };
                    (txt, ready)
                })
        })
        .unwrap_or_else(|| ("等待开局".into(), false));

    let def_r = rect(106.0, 10.0, 128.0, 20.0);
    fill_chamfer_rect(
        dc,
        gfx,
        def_r,
        2.5,
        if is_ready { RADIANT_WELL } else { BG_SLATE_2 },
    );
    stroke_chamfer_rect(
        dc,
        gfx,
        def_r,
        2.5,
        if is_ready { RADIANT } else { BRONZE_DIM },
        0.8,
    );
    draw_text_simple(
        dc,
        gfx,
        &next_status,
        &f_micro,
        def_r,
        if is_ready { WIN_POS } else { TEXT_IVORY },
    );

    let gold_val = st
        .shop_result
        .map(|r| r.effective_gold)
        .filter(|&g| g > 0)
        .unwrap_or(st.tracker.gold);
    let gold_txt = format!("{} 金", format_gold_commas(gold_val));
    draw_text_simple(
        dc,
        gfx,
        &gold_txt,
        &f_right,
        rect(236.0, 0.0, 58.0, COLLAPSED_H),
        BRONZE_GOLD,
    );

    hits.btn_collapse = nav_to_d2d(top_bar.btn_collapse);
    if hovered(hits.btn_collapse, st.hover_pos) {
        fill_chamfer_rect(dc, gfx, hits.btn_collapse, 2.0, with_alpha(BG_SLATE_HOVER, alpha.card_alpha));
    }
    draw_text_simple(dc, gfx, "▾", &f_bold, hits.btn_collapse, BRONZE_GOLD);

    if let Some(&seg) = top_bar.drag_segments.first() {
        hits.drag_bar = nav_to_d2d(seg);
    }
    hits
}

/// Main `360×620` DIP 4-state phase-driven forged-iron sidebar (Spec §2.3).
fn render_sidebar_panel(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
) -> RpgUiHitMap {
    let mut hits = RpgUiHitMap::default();
    let pad = 10.0f32;
    let cw = RPG_SIDEBAR_W - pad * 2.0; // 340.0 DIP
    let alpha = st
        .opacity_preset
        .surface_alphas(st.click_through, st.alt_temp_interactive);

    // Outer dark-theatre velvet chamfered shell with weathered-brass double-line frame & corner rivets
    let shell = rect(0.5, 0.5, RPG_SIDEBAR_W - 1.0, RPG_SIDEBAR_H - 1.0);
    fill_chamfer_rect(dc, gfx, shell, 8.0, with_alpha(BG_OBSIDIAN, alpha.bg_alpha));
    // Shared Mode 1 forged-iron top bar (y = 0..34)
    fill_rect(
        dc,
        rect(1.0, 1.0, RPG_SIDEBAR_W - 2.0, 33.0),
        with_alpha(TOPBAR_SLATE_1, alpha.card_alpha),
    );
    // Subtle burgundy theatre valance strip beneath top bar (y = 34..37)
    fill_rect(
        dc,
        rect(1.0, 34.0, RPG_SIDEBAR_W - 2.0, 3.0),
        with_alpha(BURGUNDY_DRAPE, alpha.well_alpha),
    );
    draw_line(
        dc,
        1.0,
        34.0,
        RPG_SIDEBAR_W - 1.0,
        34.0,
        with_alpha(TOPBAR_BRONZE_DARK, alpha.border_alpha),
        1.0,
    );
    draw_line(
        dc,
        1.0,
        37.0,
        RPG_SIDEBAR_W - 1.0,
        37.0,
        with_alpha(BRONZE_DIM, alpha.border_alpha * 0.75),
        0.8,
    );
    // Double weathered-brass outer + inner trim & 4 corner rivets
    stroke_chamfer_rect(dc, gfx, shell, 8.0, with_alpha(BRONZE_GOLD, alpha.border_alpha), 1.1);
    let inner_shell = rect(3.0, 3.0, RPG_SIDEBAR_W - 6.0, RPG_SIDEBAR_H - 6.0);
    stroke_chamfer_rect(
        dc,
        gfx,
        inner_shell,
        6.0,
        with_alpha(BRONZE_DIM, alpha.border_alpha * 0.55),
        0.75,
    );
    for (rx, ry) in [
        (7.5, 42.0),
        (RPG_SIDEBAR_W - 7.5, 42.0),
        (7.5, RPG_SIDEBAR_H - 7.5),
        (RPG_SIDEBAR_W - 7.5, RPG_SIDEBAR_H - 7.5),
    ] {
        fill_diamond(dc, gfx, rx, ry, 1.6, with_alpha(BRONZE_GOLD, alpha.border_alpha));
    }

    // Top Bar (y = 0..34)
    render_top_bar(dc, gfx, st, &mut hits);

    if st.phase == RpgPhaseView::HeroPick {
        render_hero_pick_view(dc, gfx, st, &mut hits, pad, cw);
    } else {
        // Shared Hero & Route Lock Header (y = 34..88)
        let active_arch = st
            .tracker
            .active_archetype_id()
            .and_then(|id| st.catalog.archetype(id));
        let slots = active_arch
            .map(|a| {
                st.catalog.compute_build_slots_progress(
                    a,
                    st.tracker.round.max(1),
                    &st.tracker.owned_items,
                )
            })
            .unwrap_or_default();

        let stage_top = render_hero_route_header(dc, gfx, st, active_arch, &mut hits, pad, cw);

        // Main Stage (y = stage_top..396)
        match st.phase {
            RpgPhaseView::ShopDecision => {
                render_shop_decision_stage(dc, gfx, st, stage_top, 396.0, pad, cw);
            }
            RpgPhaseView::TrioDecision => {
                render_trio_decision_stage(dc, gfx, st, &mut hits, stage_top, 396.0, pad, cw);
            }
            RpgPhaseView::CombatCompact => {
                render_combat_prep_stage(
                    dc,
                    gfx,
                    st,
                    &slots,
                    &mut hits,
                    stage_top,
                    396.0,
                    pad,
                    cw,
                );
            }
            RpgPhaseView::HeroPick => {}
        }

        // Shared Full 6-Slot Build Chassis + Consumables + Skill Order (y = 402..590)
        render_six_slot_chassis(dc, gfx, st, active_arch, &slots, &mut hits, pad, cw);
        render_skill_strip(dc, gfx, st, active_arch, pad, cw);
    }

    // Unified `-gamestateintegration` Launch Option Banner (auto-hides once connected or configured)
    if should_show_gsi_launch_banner(st.gsi_connected, st.has_gsi_launch_opt) {
        render_gsi_launch_banner(dc, gfx, st, &mut hits, pad, cw);
    }

    // Footer (y = 592..620)
    render_footer(dc, gfx, st, &mut hits, pad);

    // Progressive-Disclosure Secondary Popovers (rendered above main content)
    match st.popover {
        RpgPopover::None => {}
        RpgPopover::RouteSwitch => {
            render_route_switch_popover(dc, gfx, st, &mut hits, pad, cw);
        }
        RpgPopover::SlotRecipe(idx) => {
            render_slot_recipe_popover(dc, gfx, st, idx, &mut hits, pad, cw);
        }
        RpgPopover::ToolDrawer => {
            render_tool_drawer_popover(dc, gfx, st, &mut hits, pad, cw);
        }
        RpgPopover::AllyPick(slot_idx) => {
            render_ally_pick_popover(dc, gfx, st, slot_idx, &mut hits, pad, cw);
        }
    }

    hits
}

fn render_top_bar(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    hits: &mut RpgUiHitMap,
) {
    let Ok(f_brand) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_micro) = gfx.create_text_format(
        9.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    let alpha = st
        .opacity_preset
        .surface_alphas(st.click_through, st.alt_temp_interactive);
    let update_badge = st.update_state.short_badge_label();
    let top_bar = TopBarLayout::expanded(AppMode::RpgGuide, update_badge.is_some());
    hits.top_bar = top_bar.clone();

    fill_diamond(dc, gfx, 10.0, 17.0, 3.5, TOPBAR_BRONZE);
    draw_text_simple(dc, gfx, "FULCRUM", &f_brand, rect(17.0, 0.0, 50.0, 34.0), TEXT_IVORY);

    // Dual-mode toggle [排位 BP | 迷乱奇境] driven by `TopBarLayout` (shared Mode 1 forged-iron style)
    hits.btn_app_bp = nav_to_d2d(top_bar.btn_app_bp.unwrap());
    hits.btn_app_rpg = nav_to_d2d(top_bar.btn_app_rpg.unwrap());
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_app_bp,
        2.5,
        with_alpha(
            if hovered(hits.btn_app_bp, st.hover_pos) {
                TOPBAR_HOVER
            } else {
                TOPBAR_OBSIDIAN
            },
            alpha.card_alpha,
        ),
    );
    stroke_chamfer_rect(dc, gfx, hits.btn_app_bp, 2.5, TOPBAR_BRONZE_DARK, 0.7);
    draw_text_simple(dc, gfx, "排位 BP", &f_micro, hits.btn_app_bp, TEXT_ASH);

    fill_chamfer_rect(dc, gfx, hits.btn_app_rpg, 2.5, with_alpha(TOPBAR_BRONZE_WELL, alpha.well_alpha));
    stroke_chamfer_rect(dc, gfx, hits.btn_app_rpg, 2.5, TOPBAR_BRONZE, 0.9);
    draw_text_simple(dc, gfx, "迷乱奇境", &f_micro, hits.btn_app_rpg, TOPBAR_BRONZE);

    // Status indicator (or compact bronze update micro-badge when an update is available)
    if let (Some(lbl), Some(ur)) = (update_badge, top_bar.btn_update) {
        let upd_r = nav_to_d2d(ur);
        hits.btn_update = upd_r;
        let bg = if hovered(upd_r, st.hover_pos) {
            with_alpha(BG_SLATE_HOVER, alpha.card_alpha)
        } else {
            with_alpha(BRONZE_WELL, alpha.well_alpha)
        };
        fill_chamfer_rect(dc, gfx, upd_r, 2.5, bg);
        stroke_chamfer_rect(dc, gfx, upd_r, 2.5, BRONZE_GOLD, 0.9);
        draw_text_simple(dc, gfx, &lbl, &f_micro, upd_r, BRONZE_GOLD);
    } else if let Some(sr) = top_bar.sync_rect {
        let (dot_col, status_txt) = if st.gsi_connected {
            (WIN_POS, "已连接")
        } else if st.phase == RpgPhaseView::HeroPick {
            (BRONZE_GOLD, "选人阶段")
        } else {
            (TEXT_IRON, "未连接")
        };
        fill_diamond(dc, gfx, sr.left + 3.0, 17.0, 2.5, dot_col);
        draw_text_simple(
            dc,
            gfx,
            status_txt,
            &f_micro,
            rect(sr.left + 8.0, 0.0, (sr.width() - 8.0).max(28.0), 34.0),
            TEXT_ASH,
        );
    }

    // Right controls driven strictly by `TopBarLayout` (zero overlap with drag_segments)
    hits.btn_close = nav_to_d2d(top_bar.btn_close.unwrap());
    hits.btn_collapse = nav_to_d2d(top_bar.btn_collapse);
    hits.btn_clear = nav_to_d2d(top_bar.btn_clear.unwrap());
    hits.btn_pin = nav_to_d2d(top_bar.btn_pin.unwrap());
    hits.btn_click_through = nav_to_d2d(top_bar.btn_click_through.unwrap());
    hits.btn_tool_drawer = nav_to_d2d(top_bar.btn_tool_drawer.unwrap());

    let drawer_open = st.popover == RpgPopover::ToolDrawer;
    for (r, label, active) in [
        (hits.btn_tool_drawer, "⚙", drawer_open),
        (hits.btn_click_through, "穿透", st.click_through),
        (hits.btn_pin, "置顶", st.pinned_topmost),
        (hits.btn_clear, "重置", false),
        (hits.btn_collapse, "▴", false),
        (hits.btn_close, "×", false),
    ] {
        let bg = if active {
            with_alpha(TOPBAR_BRONZE_WELL, alpha.well_alpha)
        } else if hovered(r, st.hover_pos) {
            with_alpha(TOPBAR_HOVER, alpha.card_alpha)
        } else {
            with_alpha(TOPBAR_SLATE_2, alpha.card_alpha)
        };
        fill_chamfer_rect(dc, gfx, r, 2.5, bg);
        stroke_chamfer_rect(
            dc,
            gfx,
            r,
            2.5,
            if active { TOPBAR_BRONZE } else { TOPBAR_BRONZE_DARK },
            0.8,
        );
        draw_text_simple(
            dc,
            gfx,
            label,
            &f_micro,
            r,
            if active { TOPBAR_BRONZE } else { TEXT_IVORY },
        );
    }

    if let Some(&seg) = top_bar.drag_segments.first() {
        hits.drag_bar = nav_to_d2d(seg);
    }
}

fn render_hero_route_header(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    active_arch: Option<&ArchetypePlan>,
    hits: &mut RpgUiHitMap,
    pad: f32,
    cw: f32,
) -> f32 {
    let y0 = 36.0f32;
    let Ok(f_hero) = gfx.create_text_format(
        12.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return 92.0;
    };
    let Ok(f_gold) = gfx.create_text_format(
        13.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return 92.0;
    };
    let Ok(f_micro) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return 92.0;
    };
    let Ok(f_lead_sm) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return 92.0;
    };

    let alpha = st
        .opacity_preset
        .surface_alphas(st.click_through, st.alt_temp_interactive);
    fill_rect(
        dc,
        rect(1.0, 34.0, RPG_SIDEBAR_W - 2.0, 54.0),
        with_alpha(BG_SLATE_1, alpha.card_alpha),
    );
    draw_line(dc, 1.0, 88.0, RPG_SIDEBAR_W - 1.0, 88.0, BRONZE_DARK, 1.0);

    // 64x36 hero portrait (16:9)
    let pr = rect(pad, y0 + 7.0, 64.0, 36.0);
    if let Some(hid) = st.tracker.hero_id {
        if !draw_hero_portrait(dc, gfx, hid, pr, false) {
            fill_rect(dc, pr, BG_SLATE_2);
        }
    } else {
        fill_rect(dc, pr, BG_EMPTY_SLOT);
    }
    stroke_rect(dc, pr, BRONZE_GOLD, 1.0);

    let hero_zh = st
        .tracker
        .hero_id
        .and_then(|id| st.catalog.hero(id))
        .map(|h| h.zh_name.as_str())
        .unwrap_or("未选英雄");
    let diff_lbl = rpg_difficulty_label(st.difficulty_tier);
    let title_line = format!("{} · 第{}回合 {}", hero_zh, st.tracker.round.max(1), diff_lbl);
    draw_text_simple(
        dc,
        gfx,
        &title_line,
        &f_hero,
        rect(pad + 72.0, y0 + 3.0, 178.0, 20.0),
        TEXT_IVORY,
    );

    let gold_val = st
        .shop_result
        .map(|r| r.effective_gold)
        .filter(|&g| g > 0)
        .unwrap_or(st.tracker.gold);
    let gold_str = format!("{} 金", format_gold_commas(gold_val));
    draw_text_simple(
        dc,
        gfx,
        &gold_str,
        &f_gold,
        rect(pad + cw - 90.0, y0 + 2.0, 90.0, 22.0),
        BRONZE_GOLD,
    );

    // Second line: clickable Route Switch pill + Lock status pill
    let arch_name = active_arch
        .map(|a| format!("当前方案 · {} ▾", truncate_chars(&a.zh_name, 7)))
        .unwrap_or_else(|| "切换方案 ▾".into());
    hits.btn_route_switch = rect(pad + 72.0, y0 + 25.0, 126.0, 21.0);
    let route_open = st.popover == RpgPopover::RouteSwitch;
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_route_switch,
        3.0,
        if route_open || hovered(hits.btn_route_switch, st.hover_pos) {
            BRONZE_WELL
        } else {
            BG_SLATE_2
        },
    );
    stroke_chamfer_rect(
        dc,
        gfx,
        hits.btn_route_switch,
        3.0,
        if route_open { BRONZE_GOLD } else { BRONZE_DIM },
        0.9,
    );
    draw_text_simple(
        dc,
        gfx,
        &arch_name,
        &f_lead_sm,
        rect(
            hits.btn_route_switch.left + 7.0,
            hits.btn_route_switch.top,
            114.0,
            21.0,
        ),
        BRONZE_GOLD,
    );

    let is_pinned = st.tracker.is_manual_pinned();
    let lock_txt = match st.tracker.lock_state {
        BuildLockState::Locked { manual_pin: true, .. } => "已锁死",
        BuildLockState::Locked { .. } => "已锁定",
        BuildLockState::PivotSuggested { .. } => "建议换流",
        BuildLockState::Candidate { .. } => "自动追踪",
    };
    hits.btn_toggle_pin_route = rect(hits.btn_route_switch.right + 6.0, y0 + 25.0, 62.0, 21.0);
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_toggle_pin_route,
        3.0,
        if is_pinned { RADIANT_WELL } else { BG_SLATE_2 },
    );
    stroke_chamfer_rect(
        dc,
        gfx,
        hits.btn_toggle_pin_route,
        3.0,
        if is_pinned { RADIANT } else { BRONZE_DARK },
        0.8,
    );
    draw_text_simple(
        dc,
        gfx,
        lock_txt,
        &f_micro,
        hits.btn_toggle_pin_route,
        if is_pinned { WIN_POS } else { TEXT_ASH },
    );

    // Optional compact pivot suggestion banner (+24px)
    if let BuildLockState::PivotSuggested { ref target_id, .. } = st.tracker.lock_state {
        let target_zh = st
            .catalog
            .archetype(target_id)
            .map(|a| truncate_chars(&a.zh_name, 6))
            .unwrap_or_else(|| "新流派".into());
        let bar = rect(pad, 90.0, cw, 22.0);
        fill_chamfer_rect(dc, gfx, bar, 3.0, BRONZE_WELL);
        stroke_chamfer_rect(dc, gfx, bar, 3.0, BRONZE_GOLD, 0.8);
        draw_text_simple(
            dc,
            gfx,
            &format!("发现更优流派 · {target_zh}"),
            &f_lead_sm,
            rect(pad + 8.0, 90.0, 210.0, 22.0),
            TEXT_IVORY,
        );
        hits.btn_accept_pivot = rect(pad + cw - 86.0, 92.0, 40.0, 18.0);
        hits.btn_dismiss_pivot = rect(pad + cw - 42.0, 92.0, 38.0, 18.0);
        fill_chamfer_rect(dc, gfx, hits.btn_accept_pivot, 2.0, RADIANT_WELL);
        stroke_chamfer_rect(dc, gfx, hits.btn_accept_pivot, 2.0, RADIANT, 0.8);
        draw_text_simple(dc, gfx, "切换", &f_micro, hits.btn_accept_pivot, WIN_POS);
        fill_chamfer_rect(dc, gfx, hits.btn_dismiss_pivot, 2.0, BG_SLATE_2);
        stroke_chamfer_rect(dc, gfx, hits.btn_dismiss_pivot, 2.0, BRONZE_DARK, 0.8);
        draw_text_simple(dc, gfx, "保持", &f_micro, hits.btn_dismiss_pivot, TEXT_ASH);
        return 116.0;
    }

    92.0
}

/// View A: `ShopDecision` real-time 4-column action queue (Spec §2.3A).
fn render_shop_decision_stage(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    y_top: f32,
    y_bot: f32,
    pad: f32,
    cw: f32,
) {
    let Ok(f_sec) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_sec_r) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_title) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_sub) = gfx.create_text_format(
        9.0,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_badge) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_price) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_micro) = gfx.create_text_format(
        8.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    // Section header
    draw_text_simple(
        dc,
        gfx,
        "商店推荐",
        &f_sec,
        rect(pad, y_top, 215.0, 20.0),
        BRONZE_GOLD,
    );
    if let Some(res) = st.shop_result {
        let right_hint = if res.recommend_free_reroll && res.free_rerolls > 0 {
            format!("可免费刷新 ({})", res.free_rerolls)
        } else if res.free_rerolls > 0 {
            format!("剩余 {} 次免费刷新", res.free_rerolls)
        } else {
            format!("预计余额 {} 金", format_gold_commas(res.remaining_gold))
        };
        draw_text_simple(
            dc,
            gfx,
            &right_hint,
            &f_sec_r,
            rect(pad + cw - 115.0, y_top, 115.0, 20.0),
            if res.recommend_free_reroll && res.free_rerolls > 0 {
                WIN_POS
            } else {
                TEXT_ASH
            },
        );
    }

    let actions: &[LiveShopAction] = st
        .shop_result
        .map(|r| r.actions.as_slice())
        .unwrap_or(&[]);

    if actions.is_empty() {
        let empty_r = rect(pad, y_top + 26.0, cw, (y_bot - y_top - 32.0).max(80.0));
        fill_chamfer_rect(dc, gfx, empty_r, 5.0, BG_SLATE_1);
        stroke_chamfer_rect(dc, gfx, empty_r, 5.0, BRONZE_DARK, 0.9);
        draw_rpg_icon_or_emblem(
            dc,
            gfx,
            Some(ICON_ID_REROLL_BADGE),
            rect(pad + cw * 0.5 - 16.0, y_top + 78.0, 32.0, 24.0),
            BRONZE_DIM,
        );
        draw_text_simple(
            dc,
            gfx,
            "等待商店画面 · 按 Alt+R 重新识别",
            &f_badge,
            rect(pad + 12.0, y_top + 112.0, cw - 24.0, 22.0),
            TEXT_ASH,
        );
        return;
    }

    let mut y = y_top + 22.0;
    for act in actions.iter().take(6) {
        let is_trap = act.kind == LiveActionKind::AvoidTrap;
        let is_unc = act.kind == LiveActionKind::Uncertain;
        let row_h = if is_trap || is_unc { 38.0 } else { 49.0 };
        if y + row_h > y_bot + 2.0 {
            break;
        }

        let card_r = rect(pad, y, cw, row_h);
        let (card_bg, card_border, badge_bg, badge_border, badge_fg) = match act.kind {
            LiveActionKind::FinishNow | LiveActionKind::FlashDealBuy => {
                (RADIANT_WELL, RADIANT, RADIANT_WELL, RADIANT, WIN_POS)
            }
            LiveActionKind::BuyAugment
            | LiveActionKind::BuyComponent(_)
            | LiveActionKind::BuyTempo
            | LiveActionKind::BuyExtraLife => {
                (BRONZE_WELL, BRONZE_GOLD, BRONZE_WELL, BRONZE_GOLD, BRONZE_GOLD)
            }
            LiveActionKind::PinColumn | LiveActionKind::FreeReroll => {
                (BG_SLATE_1, BRONZE_DIM, BRONZE_WELL, BRONZE_DIM, TEXT_IVORY)
            }
            LiveActionKind::PaidReroll | LiveActionKind::SaveGold => {
                (BG_SLATE_1, BRONZE_DARK, BG_SLATE_2, BRONZE_DARK, TEXT_ASH)
            }
            LiveActionKind::AvoidTrap => (DIRE_WELL, DIRE, DIRE_WELL, DIRE, WIN_NEG),
            LiveActionKind::Uncertain => (BG_SLATE_1, TEXT_IRON, BG_SLATE_2, TEXT_IRON, TEXT_ASH),
        };

        fill_chamfer_rect(dc, gfx, card_r, 4.0, card_bg);
        stroke_chamfer_rect(dc, gfx, card_r, 4.0, card_border, if is_trap { 0.85 } else { 1.0 });

        // Left action badge pill (58px wide)
        let b_h = if is_trap || is_unc { 20.0 } else { 22.0 };
        let b_r = rect(pad + 6.0, y + (row_h - b_h) * 0.5, 58.0, b_h);
        fill_chamfer_rect(dc, gfx, b_r, 3.0, badge_bg);
        stroke_chamfer_rect(dc, gfx, b_r, 3.0, badge_border, 0.9);
        draw_text_simple(dc, gfx, &act.badge_text, &f_badge, b_r, badge_fg);

        // Official icon (square 24x24 / 20x20 for augment skill icons, 4:3 32x24 / 24x18 for items)
        let is_square_icon =
            act.kind == LiveActionKind::BuyAugment || act.location_hint == "右上强化";
        let (slot_w, iw, ih) = if is_trap || is_unc {
            if is_square_icon {
                (24.0, 20.0, 20.0)
            } else {
                (24.0, 24.0, 18.0)
            }
        } else if is_square_icon {
            (32.0, 26.0, 26.0)
        } else {
            (32.0, 32.0, 24.0)
        };
        let icon_r = rect(
            b_r.right + 6.0 + (slot_w - iw) * 0.5,
            y + (row_h - ih) * 0.5,
            iw,
            ih,
        );
        draw_rpg_icon_or_emblem(dc, gfx, act.icon_id, icon_r, badge_border);

        // Title + location & reason subtitle (>= 135px wide)
        let text_x = b_r.right + 6.0 + slot_w + 7.0;
        let price_w = 72.0f32;
        let text_w = (pad + cw - price_w - 6.0 - text_x).max(120.0);

        let title_str = truncate_chars(&act.title, 13);
        let sub_str = format!("{} · {}", act.location_hint, act.short_reason);
        if is_trap || is_unc {
            draw_text_simple(
                dc,
                gfx,
                &title_str,
                &f_title,
                rect(text_x, y + 3.0, text_w, 17.0),
                if is_trap { TEXT_IVORY } else { TEXT_ASH },
            );
            draw_text_simple(
                dc,
                gfx,
                &sub_str,
                &f_sub,
                rect(text_x, y + 19.0, text_w, 15.0),
                if is_trap { WIN_NEG } else { TEXT_IRON },
            );
        } else {
            draw_text_simple(
                dc,
                gfx,
                &title_str,
                &f_title,
                rect(text_x, y + 6.0, text_w, 19.0),
                TEXT_IVORY,
            );
            draw_text_simple(
                dc,
                gfx,
                &sub_str,
                &f_sub,
                rect(text_x, y + 26.0, text_w, 16.0),
                TEXT_ASH,
            );
        }

        // Right-aligned price + optional -20% / polarity micro-tag
        let px = pad + cw - price_w - 6.0;
        let price_txt = if let Some(def) = act.deficit_gold {
            format!("差 {} 金", format_gold_commas(def))
        } else if let Some(p) = act.price {
            format!("{} 金", format_gold_commas(p))
        } else {
            String::new()
        };
        if !price_txt.is_empty() {
            let has_pill_tag = !is_trap
                && !is_unc
                && (act.has_discount
                    || act.risk_note.is_some()
                    || matches!(act.affix_polarity, AffixPolarity::Positive(_)));
            let p_y = if has_pill_tag {
                y + 6.0
            } else {
                y + (row_h - 18.0) * 0.5
            };
            draw_text_simple(
                dc,
                gfx,
                &price_txt,
                &f_price,
                rect(px, p_y, price_w, 18.0),
                if act.deficit_gold.is_some() {
                    TEXT_ASH
                } else if is_trap {
                    WIN_NEG
                } else {
                    BRONZE_GOLD
                },
            );
        }
        if act.has_discount && !is_trap {
            let tag_r = rect(pad + cw - 46.0, y + 26.0, 40.0, 15.0);
            fill_chamfer_rect(dc, gfx, tag_r, 2.0, RADIANT_WELL);
            stroke_chamfer_rect(dc, gfx, tag_r, 2.0, RADIANT, 0.7);
            draw_text_simple(dc, gfx, "-20%", &f_micro, tag_r, WIN_POS);
        } else if act.risk_note.is_some() && !is_trap && !is_unc {
            let tag_r = rect(pad + cw - 46.0, y + 26.0, 40.0, 15.0);
            fill_chamfer_rect(dc, gfx, tag_r, 2.0, BG_SLATE_2);
            stroke_chamfer_rect(dc, gfx, tag_r, 2.0, BRONZE_DIM, 0.7);
            draw_text_simple(dc, gfx, "可净化", &f_micro, tag_r, TEXT_ASH);
        } else if matches!(act.affix_polarity, AffixPolarity::Positive(_)) && !is_trap && !is_unc {
            let tag_r = rect(pad + cw - 46.0, y + 26.0, 40.0, 15.0);
            fill_chamfer_rect(dc, gfx, tag_r, 2.0, AUG_PURPLE_WELL);
            stroke_chamfer_rect(dc, gfx, tag_r, 2.0, AUG_PURPLE_BORDER, 0.7);
            draw_text_simple(dc, gfx, "强化", &f_micro, tag_r, BRONZE_GOLD);
        }

        y += row_h + 5.0;
    }
}

/// View B: `TrioDecision` 3-pick-1 souvenir/event cards (Spec §2.3B).
fn render_trio_decision_stage(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    hits: &mut RpgUiHitMap,
    y_top: f32,
    y_bot: f32,
    pad: f32,
    cw: f32,
) {
    let Ok(f_sec) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_title) = gfx.create_text_format(
        12.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_sub) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_badge) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_micro) = gfx.create_text_format(
        8.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    draw_text_simple(
        dc,
        gfx,
        "三选一推荐",
        &f_sec,
        rect(pad, y_top, cw, 20.0),
        BRONZE_GOLD,
    );

    let card_h = ((y_bot - (y_top + 24.0) - 16.0) / 3.0).clamp(76.0, 88.0);
    let slot_names = ["左卡", "中卡", "右卡"];

    for i in 0..3usize {
        let cy = y_top + 24.0 + (i as f32) * (card_h + 8.0);
        let card_r = rect(pad, cy, cw, card_h);
        let row = st.trio_summary.iter().find(|r| r.slot_idx as usize == i);

        let (bg, border, badge_bg, badge_fg, badge_txt) = match row.map(|r| r.rank) {
            Some(TrioRank::Primary) => (BRONZE_WELL, BRONZE_GOLD, BRONZE_WELL, BRONZE_GOLD, "推荐"),
            Some(TrioRank::Secondary) => (BG_SLATE_1, BRONZE_DIM, BG_SLATE_2, TEXT_IVORY, "可选"),
            Some(TrioRank::Avoid) => (DIRE_WELL, DIRE, DIRE_WELL, WIN_NEG, "谨慎购买"),
            _ => (BG_SLATE_1, TEXT_IRON, BG_SLATE_2, TEXT_ASH, "?"),
        };

        fill_chamfer_rect(dc, gfx, card_r, 5.0, bg);
        stroke_chamfer_rect(
            dc,
            gfx,
            card_r,
            5.0,
            border,
            if matches!(row.map(|r| r.rank), Some(TrioRank::Primary)) {
                1.4
            } else {
                0.9
            },
        );

        // Slot position pill (左卡 / 中卡 / 右卡)
        let pos_r = rect(pad + 8.0, cy + 8.0, 34.0, 16.0);
        fill_chamfer_rect(dc, gfx, pos_r, 2.0, BG_SLATE_2);
        stroke_chamfer_rect(dc, gfx, pos_r, 2.0, BRONZE_DARK, 0.7);
        draw_text_simple(dc, gfx, slot_names[i], &f_micro, pos_r, TEXT_ASH);

        // 40x40 souvenir/affix icon
        let icon_r = rect(pad + 8.0, cy + 29.0, 40.0, 40.0);
        draw_rpg_icon_or_emblem(dc, gfx, row.and_then(|r| r.icon_id), icon_r, border);

        // Action badge on top-right
        let act_r = rect(pad + cw - 54.0, cy + 8.0, 46.0, 20.0);
        fill_chamfer_rect(dc, gfx, act_r, 3.0, badge_bg);
        stroke_chamfer_rect(dc, gfx, act_r, 3.0, border, 0.9);
        draw_text_simple(
            dc,
            gfx,
            row.map(|r| r.badge_text.as_str()).unwrap_or(badge_txt),
            &f_badge,
            act_r,
            badge_fg,
        );

        // Title + positive reason + single-line gray curse note
        let tx = icon_r.right + 10.0;
        let tw = cw - (tx - pad) - 62.0;
        let title = row
            .map(|r| r.zh_name.as_str())
            .unwrap_or("未识清纪念品");
        let reason = row.map(|r| r.reason.as_str()).unwrap_or("请核对卡片");

        draw_text_simple(
            dc,
            gfx,
            &truncate_chars(title, 10),
            &f_title,
            rect(tx, cy + 8.0, tw, 22.0),
            TEXT_IVORY,
        );
        draw_text_simple(
            dc,
            gfx,
            reason,
            &f_sub,
            rect(tx, cy + 32.0, tw + 50.0, 18.0),
            if matches!(row.map(|r| r.rank), Some(TrioRank::Primary)) {
                BRONZE_GOLD
            } else {
                TEXT_ASH
            },
        );

        if let Some(curse) = row.and_then(|r| r.curse_note.as_deref()) {
            draw_text_simple(
                dc,
                gfx,
                &truncate_chars(curse, 16),
                &f_sub,
                rect(tx, cy + 54.0, tw, 18.0),
                TEXT_IRON,
            );
        }

        // On uncertain cards, offer lightweight [手动点选] button
        if matches!(row.map(|r| r.rank), None | Some(TrioRank::Uncertain)) {
            let pick_r = rect(pad + cw - 66.0, cy + card_h - 24.0, 58.0, 18.0);
            fill_chamfer_rect(
                dc,
                gfx,
                pick_r,
                2.5,
                if hovered(pick_r, st.hover_pos) {
                    BG_SLATE_HOVER
                } else {
                    BG_SLATE_2
                },
            );
            stroke_chamfer_rect(dc, gfx, pick_r, 2.5, BRONZE_DIM, 0.8);
            draw_text_simple(dc, gfx, "手动点选", &f_micro, pick_r, BRONZE_GOLD);
            hits.trio_manual_pick_btns.push((pick_r, i as u8));
        }
    }
}

/// View D (Expanded): `CombatCompact` prep stage showing priority recipe components + owned souvenirs.
#[allow(clippy::too_many_arguments)]
fn render_combat_prep_stage(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    slots: &[BuildSlotProgress],
    hits: &mut RpgUiHitMap,
    y_top: f32,
    y_bot: f32,
    pad: f32,
    cw: f32,
) {
    let Ok(f_sec) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_title) = gfx.create_text_format(
        12.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_right) = gfx.create_text_format(
        10.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_sm) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_micro) = gfx.create_text_format(
        8.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    // Priority build target card
    draw_text_simple(
        dc,
        gfx,
        "当前优先合成目标 · 带图标小件配方",
        &f_sec,
        rect(pad, y_top, cw, 20.0),
        BRONZE_GOLD,
    );

    let focus = slots
        .iter()
        .filter(|s| {
            !matches!(
                s.stage,
                SlotBuildStage::FinalOwned | SlotBuildStage::EarlyReady
            )
        })
        .min_by_key(|s| s.buy_priority);

    let card_r = rect(pad, y_top + 22.0, cw, 134.0);
    fill_chamfer_rect(dc, gfx, card_r, 5.0, BG_SLATE_1);
    stroke_chamfer_rect(dc, gfx, card_r, 5.0, BRONZE_DIM, 1.0);

    if let Some(sp) = focus {
        let item_def = st.catalog.item(&sp.active_target_item_id);
        let target_zh = item_def
            .map(|d| d.zh_name.as_str())
            .unwrap_or("核心目标");
        let icon_r = rect(pad + 10.0, card_r.top + 10.0, 44.0, 33.0);
        draw_rpg_icon_or_emblem(dc, gfx, item_def.map(|d| d.icon_id), icon_r, BRONZE_GOLD);

        draw_text_simple(
            dc,
            gfx,
            &format!("{} · {}", sp.role.zh_label(), target_zh),
            &f_title,
            rect(icon_r.right + 8.0, card_r.top + 8.0, 172.0, 20.0),
            TEXT_IVORY,
        );
        let def_txt = format_deficit_text(sp.recipe.remaining_gold);
        draw_text_simple(
            dc,
            gfx,
            &def_txt,
            &f_right,
            rect(pad + cw - 92.0, card_r.top + 8.0, 82.0, 20.0),
            if sp.recipe.remaining_gold == 0 {
                WIN_POS
            } else {
                BRONZE_GOLD
            },
        );
        draw_text_simple(
            dc,
            gfx,
            &format!("总价 {} 金", format_gold_commas(sp.recipe.total_cost)),
            &f_sm,
            rect(icon_r.right + 8.0, card_r.top + 28.0, 150.0, 16.0),
            TEXT_ASH,
        );

        // Component pills grid (2 columns, each with 24x18 official icon + name + owned ✓ or gold)
        let mut comp_entries: Vec<(&str, bool)> = Vec::new();
        for oc in &sp.recipe.owned_components {
            comp_entries.push((oc.as_str(), true));
        }
        for mc in &sp.recipe.missing_components {
            comp_entries.push((mc.as_str(), false));
        }

        let pill_w = (cw - 26.0) * 0.5;
        let pill_h = 24.0f32;
        for (idx, (cid, owned)) in comp_entries.iter().take(6).enumerate() {
            let col = idx % 2;
            let row = idx / 2;
            let px = pad + 10.0 + (col as f32) * (pill_w + 6.0);
            let py = card_r.top + 50.0 + (row as f32) * (pill_h + 4.0);
            let pr = rect(px, py, pill_w, pill_h);
            fill_chamfer_rect(
                dc,
                gfx,
                pr,
                3.0,
                if *owned { RADIANT_WELL } else { BG_SLATE_2 },
            );
            stroke_chamfer_rect(
                dc,
                gfx,
                pr,
                3.0,
                if *owned { RADIANT } else { BRONZE_DARK },
                0.8,
            );
            let cdef = st.catalog.item(cid);
            draw_rpg_icon_or_emblem(
                dc,
                gfx,
                cdef.map(|d| d.icon_id),
                rect(px + 4.0, py + 3.0, 24.0, 18.0),
                if *owned { RADIANT } else { BRONZE_DIM },
            );
            let cname = cdef.map(|d| d.zh_name.as_str()).unwrap_or("散件");
            draw_text_simple(
                dc,
                gfx,
                &truncate_chars(cname, 5),
                &f_sm,
                rect(px + 32.0, py, pill_w - 72.0, pill_h),
                if *owned { WIN_POS } else { TEXT_IVORY },
            );
            let right_s = if *owned {
                "✓".to_string()
            } else {
                format!("{}金", cdef.map(|d| d.cost).unwrap_or(0))
            };
            draw_text_simple(
                dc,
                gfx,
                &right_s,
                &f_right,
                rect(px + pill_w - 44.0, py, 39.0, pill_h),
                if *owned { WIN_POS } else { BRONZE_GOLD },
            );
        }
    } else {
        draw_text_simple(
            dc,
            gfx,
            "六格装备已全部成型 · 专心迎战",
            &f_title,
            rect(pad + 16.0, card_r.top + 54.0, cw - 32.0, 24.0),
            WIN_POS,
        );
    }

    // Owned Souvenirs & Affixes summary box
    let sy = card_r.bottom + 10.0;
    let sh = (y_bot - sy).max(60.0);
    draw_text_simple(
        dc,
        gfx,
        "已持有纪念品与强化",
        &f_sec,
        rect(pad, sy, 180.0, 18.0),
        TEXT_ASH,
    );
    hits.btn_open_manual_entry = rect(pad + cw - 72.0, sy, 72.0, 18.0);
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_open_manual_entry,
        2.5,
        if hovered(hits.btn_open_manual_entry, st.hover_pos) {
            BG_SLATE_HOVER
        } else {
            BG_SLATE_2
        },
    );
    stroke_chamfer_rect(dc, gfx, hits.btn_open_manual_entry, 2.5, BRONZE_DIM, 0.8);
    draw_text_simple(
        dc,
        gfx,
        "+ 手动补录",
        &f_micro,
        hits.btn_open_manual_entry,
        BRONZE_GOLD,
    );

    let box_r = rect(pad, sy + 22.0, cw, (sh - 22.0).max(40.0));
    fill_chamfer_rect(dc, gfx, box_r, 4.0, BG_SLATE_1);
    stroke_chamfer_rect(dc, gfx, box_r, 4.0, BRONZE_DARK, 0.8);

    let mut owned_badges: Vec<(Option<u16>, String)> = Vec::new();
    for sid in &st.tracker.owned_souvenirs {
        if let Some(s) = st.catalog.souvenir(sid) {
            owned_badges.push((Some(s.icon_id), s.zh_name.clone()));
        }
    }
    for aid in &st.tracker.owned_affixes {
        if let Some(a) = st.catalog.affix(aid) {
            owned_badges.push((Some(a.icon_id), a.zh_name.clone()));
        }
    }

    if owned_badges.is_empty() {
        draw_text_simple(
            dc,
            gfx,
            "暂无记录 · 进三选一自动识图或点右上补录",
            &f_sm,
            rect(pad + 12.0, box_r.top + 16.0, cw - 24.0, 20.0),
            TEXT_IRON,
        );
    } else {
        let chip_w = (cw - 24.0) * 0.5;
        let chip_h = 24.0f32;
        for (i, (iid, name)) in owned_badges.iter().take(6).enumerate() {
            let col = i % 2;
            let row = i / 2;
            let cx = pad + 8.0 + (col as f32) * (chip_w + 8.0);
            let cy = box_r.top + 8.0 + (row as f32) * (chip_h + 6.0);
            if cy + chip_h > box_r.bottom - 4.0 {
                break;
            }
            let cr = rect(cx, cy, chip_w, chip_h);
            fill_chamfer_rect(dc, gfx, cr, 3.0, BG_SLATE_2);
            stroke_chamfer_rect(dc, gfx, cr, 3.0, BRONZE_DARK, 0.7);
            draw_rpg_icon_or_emblem(
                dc,
                gfx,
                *iid,
                rect(cx + 3.0, cy + 2.0, 20.0, 20.0),
                BRONZE_DIM,
            );
            draw_text_simple(
                dc,
                gfx,
                &truncate_chars(name, 7),
                &f_sm,
                rect(cx + 27.0, cy, chip_w - 30.0, chip_h),
                TEXT_IVORY,
            );
        }
    }
}

/// View C: `HeroPick` opening recommender (Spec §2.3C).
fn render_hero_pick_view(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    hits: &mut RpgUiHitMap,
    pad: f32,
    cw: f32,
) {
    let Ok(f_micro) = gfx.create_text_format(
        9.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_lead_sm) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_hero) = gfx.create_text_format(
        11.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_wr) = gfx.create_text_format(
        10.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    // Row 1 (y = 40..64): Difficulty toggle + Only Unlocked + Manage Hero Pool
    hits.btn_difficulty_toggle = rect(pad, 40.0, 96.0, 22.0);
    hits.btn_only_unlocked = rect(pad + 102.0, 40.0, 92.0, 22.0);
    hits.btn_manage_pool = rect(pad + cw - 86.0, 40.0, 86.0, 22.0);

    let diff_txt = format!("难度 · {}", rpg_difficulty_label(st.difficulty_tier));
    for (r, label, active, is_burgundy) in [
        (hits.btn_difficulty_toggle, diff_txt.as_str(), st.difficulty_tier >= 5, st.difficulty_tier >= 5),
        (hits.btn_only_unlocked, "只看已解锁", st.only_unlocked, false),
        (hits.btn_manage_pool, "英雄池设置", false, false),
    ] {
        fill_chamfer_rect(
            dc,
            gfx,
            r,
            3.0,
            if is_burgundy {
                BURGUNDY_DRAPE
            } else if active {
                BRONZE_WELL
            } else if hovered(r, st.hover_pos) {
                BG_SLATE_HOVER
            } else {
                BG_SLATE_2
            },
        );
        stroke_chamfer_rect(
            dc,
            gfx,
            r,
            3.0,
            if is_burgundy {
                BURGUNDY_BORDER
            } else if active {
                BRONZE_GOLD
            } else {
                BRONZE_DARK
            },
            0.85,
        );
        draw_text_simple(
            dc,
            gfx,
            label,
            &f_micro,
            r,
            if active || is_burgundy { BRONZE_GOLD } else { TEXT_IVORY },
        );
    }

    // Row 2 (y = 68..96): 3 Ally slots + Team role gap hint
    for i in 0..3usize {
        let ar = rect(pad + (i as f32) * 52.0, 68.0, 46.0, 26.0);
        hits.ally_slots[i] = ar;
        if let Some(&aid) = st.chosen_allies.get(i) {
            if !draw_hero_portrait(dc, gfx, aid, ar, false) {
                fill_rect(dc, ar, BG_SLATE_2);
            }
            stroke_rect(dc, ar, RADIANT, 1.0);
        } else {
            fill_chamfer_rect(dc, gfx, ar, 3.0, BG_EMPTY_SLOT);
            stroke_chamfer_rect(dc, gfx, ar, 3.0, BRONZE_DARK, 0.8);
            draw_text_simple(dc, gfx, &format!("队友{}", i + 1), &f_micro, ar, TEXT_IRON);
        }
    }

    // Compute weakest team role gap hint
    let gap_hint = if st.chosen_allies.is_empty() {
        "点击英雄可预览推荐出装"
    } else {
        let mut dims = [0.0f32; 4];
        for &aid in st.chosen_allies {
            if let Some(h) = st.catalog.hero(aid) {
                for d in 0..4 {
                    dims[d] += h.role_dims[d];
                }
            }
        }
        let weakest = dims
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, _)| i)
            .unwrap_or(0);
        match weakest {
            0 => "阵容缺少前排承伤",
            1 => "阵容缺少清兵爆发",
            2 => "阵容缺少单体输出",
            _ => "阵容缺少控制支援",
        }
    };
    draw_text_simple(
        dc,
        gfx,
        gap_hint,
        &f_lead_sm,
        rect(pad + 162.0, 68.0, cw - 162.0, 26.0),
        TEXT_ASH,
    );

    // Top 5 Recommended Hero Cards (y = 104..584)
    let empty_set = HashSet::new();
    let filter_set = if st.only_unlocked {
        st.unlocked_heroes
    } else {
        &empty_set
    };
    let recs = recommend_rpg_heroes(
        st.catalog,
        filter_set,
        st.chosen_allies,
        st.difficulty_tier,
        5,
    );

    let card_h = 88.0f32;
    let gap_y = 8.0f32;
    for (idx, rec) in recs.iter().enumerate() {
        let cy = 104.0 + (idx as f32) * (card_h + gap_y);
        let cr = rect(pad, cy, cw, card_h);
        let is_top = idx == 0;
        let is_hov = hovered(cr, st.hover_pos);

        fill_chamfer_rect(
            dc,
            gfx,
            cr,
            5.0,
            if is_top {
                BRONZE_WELL
            } else if is_hov {
                BG_SLATE_HOVER
            } else {
                BG_SLATE_1
            },
        );
        stroke_chamfer_rect(
            dc,
            gfx,
            cr,
            5.0,
            if is_top { BRONZE_GOLD } else { BRONZE_DARK },
            if is_top { 1.3 } else { 0.9 },
        );

        // 72x40 16:9 hero portrait
        let pr = rect(pad + 8.0, cy + 8.0, 72.0, 40.0);
        if !draw_hero_portrait(dc, gfx, rec.hero_id, pr, false) {
            fill_rect(dc, pr, BG_SLATE_2);
        }
        stroke_rect(dc, pr, if is_top { BRONZE_GOLD } else { BRONZE_DIM }, 0.9);

        // Top row: Hero name + badge + winrate
        let badge_r = rect(pad + 86.0, cy + 9.0, 34.0, 17.0);
        fill_chamfer_rect(dc, gfx, badge_r, 2.0, if is_top { BRONZE_WELL } else { BG_SLATE_2 });
        stroke_chamfer_rect(
            dc,
            gfx,
            badge_r,
            2.0,
            if is_top { BRONZE_GOLD } else { BRONZE_DIM },
            0.8,
        );
        draw_text_simple(
            dc,
            gfx,
            &rec.badge,
            &f_micro,
            badge_r,
            if is_top { BRONZE_GOLD } else { TEXT_ASH },
        );

        draw_text_simple(
            dc,
            gfx,
            &truncate_chars(&rec.zh_name, 6),
            &f_hero,
            rect(badge_r.right + 6.0, cy + 7.0, 126.0, 20.0),
            TEXT_IVORY,
        );
        draw_text_simple(
            dc,
            gfx,
            &format!("{:.1}%", rec.d5_winrate * 100.0),
            &f_wr,
            rect(pad + cw - 66.0, cy + 7.0, 58.0, 20.0),
            WIN_POS,
        );

        // Middle line: short reason + archetype name
        let top_arch = st
            .catalog
            .archetypes_for_hero(rec.hero_id)
            .into_iter()
            .next();
        let arch_label = top_arch
            .map(|a| format!("{} · {}", rec.short_reason, truncate_chars(&a.zh_name, 7)))
            .unwrap_or_else(|| rec.short_reason.clone());
        draw_text_simple(
            dc,
            gfx,
            &arch_label,
            &f_lead_sm,
            rect(pad + 86.0, cy + 30.0, cw - 94.0, 17.0),
            TEXT_ASH,
        );

        // Bottom row: 6 miniature 20x15 icons of the hero's full 6-slot build!
        draw_text_simple(
            dc,
            gfx,
            "推荐出装",
            &f_micro,
            rect(pad + 8.0, cy + 58.0, 44.0, 18.0),
            TEXT_IRON,
        );
        if let Some(arch) = top_arch {
            for (si, slot) in arch.build_slots.iter().take(6).enumerate() {
                let ix = pad + 52.0 + (si as f32) * 26.0;
                let ir = rect(ix, cy + 59.0, 20.0, 15.0);
                let iid = st.catalog.item(&slot.final_item).map(|d| d.icon_id);
                draw_rpg_icon_or_emblem(dc, gfx, iid, ir, BRONZE_DARK);
            }
        }

        hits.pick_rec_rows.push((cr, rec.hero_id));
    }
}

/// Shared Full 6-Slot Build Chassis + Non-Slot Consumables Strip (y = 402..516, Spec §2.3 & §2.4).
fn render_six_slot_chassis(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    active_arch: Option<&ArchetypePlan>,
    slots: &[BuildSlotProgress],
    hits: &mut RpgUiHitMap,
    pad: f32,
    cw: f32,
) {
    let Ok(f_sec) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_name) = gfx.create_text_format(
        8.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_role) = gfx.create_text_format(
        8.5,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_cons) = gfx.create_text_format(
        9.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    draw_line(dc, pad, 399.0, pad + cw, 399.0, BRONZE_DARK, 1.0);
    draw_text_simple(
        dc,
        gfx,
        "推荐出装 · 点击查看合成路线",
        &f_sec,
        rect(pad, 402.0, cw, 18.0),
        TEXT_ASH,
    );

    // Find highest-priority active build slot for bronze highlight
    let focus_idx = slots
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            !matches!(
                s.stage,
                SlotBuildStage::FinalOwned | SlotBuildStage::EarlyReady
            )
        })
        .min_by_key(|(_, s)| s.buy_priority)
        .map(|(i, _)| i);

    let slot_w = 52.0f32;
    let slot_h = 66.0f32;
    let gap_x = 5.6f32; // 6 * 52 + 5 * 5.6 = 340.0 DIP exact
    let sy = 422.0f32;

    for i in 0..6usize {
        let sx = pad + (i as f32) * (slot_w + gap_x);
        let sr = rect(sx, sy, slot_w, slot_h);
        hits.build_slot_rects[i] = sr;

        let is_selected = st.popover == RpgPopover::SlotRecipe(i as u8);
        let is_hov = hovered(sr, st.hover_pos);

        if let Some(sp) = slots.get(i) {
            let (bg, border, role_col) = match sp.stage {
                SlotBuildStage::FinalOwned => (RADIANT_WELL, RADIANT, WIN_POS),
                SlotBuildStage::EarlyReady => (BG_SLATE_1, RADIANT_HALF, WIN_POS),
                SlotBuildStage::BuildingEarly | SlotBuildStage::BuildingFinal => {
                    if focus_idx == Some(i) || is_selected {
                        (BRONZE_WELL, BRONZE_GOLD, BRONZE_GOLD)
                    } else if is_hov {
                        (BG_SLATE_HOVER, BRONZE_DIM, TEXT_ASH)
                    } else {
                        (BG_SLATE_1, BRONZE_DARK, TEXT_IRON)
                    }
                }
            };

            fill_chamfer_rect(dc, gfx, sr, 3.0, bg);
            stroke_chamfer_rect(
                dc,
                gfx,
                sr,
                3.0,
                border,
                if is_selected || focus_idx == Some(i) {
                    1.3
                } else {
                    0.9
                },
            );

            // 46x34 official icon (exact 4:3, zero stretch)
            let idef = st.catalog.item(&sp.active_target_item_id);
            let icon_r = rect(sx + 3.0, sy + 3.0, 46.0, 34.0);
            draw_rpg_icon_or_emblem(dc, gfx, idef.map(|d| d.icon_id), icon_r, border);

            // Small completion dot for owned/early-ready slots
            if matches!(
                sp.stage,
                SlotBuildStage::FinalOwned | SlotBuildStage::EarlyReady
            ) {
                fill_diamond(
                    dc,
                    gfx,
                    icon_r.right - 5.0,
                    icon_r.top + 5.0,
                    3.2,
                    if sp.stage == SlotBuildStage::FinalOwned {
                        WIN_POS
                    } else {
                        RADIANT_HALF
                    },
                );
            }

            let short_name = idef
                .map(|d| truncate_chars(&d.zh_name, 4))
                .unwrap_or_else(|| "装备".into());
            draw_text_simple(
                dc,
                gfx,
                &short_name,
                &f_name,
                rect(sx + 1.0, sy + 39.0, slot_w - 2.0, 14.0),
                TEXT_IVORY,
            );
            let role_txt = if matches!(
                sp.stage,
                SlotBuildStage::FinalOwned | SlotBuildStage::EarlyReady
            ) {
                "已拥有"
            } else if focus_idx == Some(i) {
                "当前目标"
            } else {
                sp.role.zh_label()
            };
            draw_text_simple(
                dc,
                gfx,
                role_txt,
                &f_role,
                rect(sx + 1.0, sy + 52.0, slot_w - 2.0, 12.0),
                role_col,
            );
        } else {
            fill_chamfer_rect(dc, gfx, sr, 3.0, BG_EMPTY_SLOT);
            stroke_chamfer_rect(dc, gfx, sr, 3.0, BRONZE_DARK, 0.7);
        }
    }

    // Non-slot consumables bar (y = 492..516, 20x15 icons)
    let cy = 493.0f32;
    draw_text_simple(
        dc,
        gfx,
        "消耗品托管",
        &f_cons,
        rect(pad, cy, 56.0, 20.0),
        TEXT_IRON,
    );
    if let Some(arch) = active_arch {
        let mut cx = pad + 60.0;
        for cons in arch.consumables.iter().take(2) {
            let owned = st.tracker.owned_items.iter().any(|it| it == &cons.item_id);
            let idef = st.catalog.item(&cons.item_id);
            let ir = rect(cx, cy + 2.5, 20.0, 15.0);
            draw_rpg_icon_or_emblem(
                dc,
                gfx,
                idef.map(|d| d.icon_id),
                ir,
                if owned { RADIANT } else { BRONZE_DIM },
            );
            let short = idef
                .map(|d| truncate_chars(&d.zh_name, 4))
                .unwrap_or_else(|| "消耗品".into());
            let label = if owned {
                format!("{short} ✓")
            } else {
                format!("{short}·{}", truncate_chars(&cons.short_reason, 4))
            };
            draw_text_simple(
                dc,
                gfx,
                &label,
                &f_cons,
                rect(ir.right + 4.0, cy, 110.0, 20.0),
                if owned { WIN_POS } else { TEXT_ASH },
            );
            cx += 138.0;
        }
    }
}

/// Compact skill-order strip (y = 518..588, Spec §2.3A).
fn render_skill_strip(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    active_arch: Option<&ArchetypePlan>,
    pad: f32,
    cw: f32,
) {
    let Ok(f_sec) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_sub) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_key) = gfx.create_text_format(
        9.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_slot) = gfx.create_text_format(
        8.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    draw_line(dc, pad, 518.0, pad + cw, 518.0, BRONZE_DARK, 1.0);
    let next_slot = st.tracker.next_skill_slot(st.catalog);
    let summary = active_arch
        .map(|a| a.skill_summary.as_str())
        .unwrap_or("优先 Q · 次选 W · 终极技能优先");

    draw_text_simple(
        dc,
        gfx,
        "下一级加点",
        &f_sec,
        rect(pad, 522.0, 72.0, 18.0),
        BRONZE_GOLD,
    );
    draw_text_simple(
        dc,
        gfx,
        summary,
        &f_sub,
        rect(pad + 80.0, 522.0, cw - 80.0, 18.0),
        TEXT_ASH,
    );

    let keys = ["1 技能", "2 技能", "3 技能", "大招"];
    let box_w = (cw - 18.0) / 4.0;
    for i in 0..4usize {
        let bx = pad + (i as f32) * (box_w + 6.0);
        let br = rect(bx, 544.0, box_w, 38.0);
        let is_next = next_slot == Some(i as u8);
        fill_chamfer_rect(
            dc,
            gfx,
            br,
            3.0,
            if is_next { BRONZE_WELL } else { BG_SLATE_1 },
        );
        stroke_chamfer_rect(
            dc,
            gfx,
            br,
            3.0,
            if is_next { BRONZE_GOLD } else { BRONZE_DARK },
            if is_next { 1.3 } else { 0.8 },
        );

        let abil_icon = active_arch
            .map(|a| a.ability_icon_ids[i])
            .filter(|&id| id > 0);
        let icon_r = rect(bx + 4.0, 551.0, 24.0, 24.0);
        draw_rpg_icon_or_emblem(
            dc,
            gfx,
            abil_icon,
            icon_r,
            if is_next { BRONZE_GOLD } else { BRONZE_DIM },
        );

        let abil_name = active_arch
            .and_then(|a| a.ability_zh_names.get(i))
            .filter(|s| !s.is_empty())
            .map(|s| truncate_chars(s, 4))
            .unwrap_or_else(|| keys[i].to_string());
        let tx = bx + 31.0;
        let tw = box_w - 34.0;
        draw_text_simple(
            dc,
            gfx,
            &abil_name,
            &f_key,
            rect(tx, 546.0, tw, 17.0),
            if is_next { BRONZE_GOLD } else { TEXT_IVORY },
        );
        draw_text_simple(
            dc,
            gfx,
            if is_next { "优先升级" } else { keys[i] },
            &f_slot,
            rect(tx, 563.0, tw, 15.0),
            if is_next { WIN_POS } else { TEXT_IRON },
        );
    }
}

/// Unified `-gamestateintegration` launch option banner rendered cleanly above the footer.
fn render_gsi_launch_banner(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    hits: &mut RpgUiHitMap,
    pad: f32,
    cw: f32,
) {
    let Ok(f_sm) = gfx.create_text_format(
        9.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_btn) = gfx.create_text_format(
        9.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    let banner_r = rect(pad, 565.0, cw, 24.0);
    fill_chamfer_rect(dc, gfx, banner_r, 3.0, BRONZE_WELL);
    stroke_chamfer_rect(dc, gfx, banner_r, 3.0, BRONZE_GOLD, 0.9);

    let msg = format!("未检测到启动选项 {GSI_LAUNCH_OPTION}，无法自动同步金币与物品");
    draw_text_simple(
        dc,
        gfx,
        &msg,
        &f_sm,
        rect(banner_r.left + 7.0, banner_r.top, cw - 68.0, 24.0),
        TEXT_IVORY,
    );

    let copy_r = rect(banner_r.right - 58.0, banner_r.top + 3.0, 54.0, 18.0);
    hits.btn_copy_gsi_opt = copy_r;
    let copy_bg = if st.gsi_opt_copied {
        RADIANT_WELL
    } else if hovered(copy_r, st.hover_pos) {
        BG_SLATE_HOVER
    } else {
        BG_OBSIDIAN
    };
    fill_chamfer_rect(dc, gfx, copy_r, 2.5, copy_bg);
    stroke_chamfer_rect(
        dc,
        gfx,
        copy_r,
        2.5,
        if st.gsi_opt_copied { RADIANT } else { BRONZE_GOLD },
        0.8,
    );
    draw_text_simple(
        dc,
        gfx,
        if st.gsi_opt_copied { "已复制" } else { "复制参数" },
        &f_btn,
        copy_r,
        if st.gsi_opt_copied { WIN_POS } else { BRONZE_GOLD },
    );
}

/// Footer bar (y = 592..620).
fn render_footer(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    hits: &mut RpgUiHitMap,
    pad: f32,
) {
    let alpha = st
        .opacity_preset
        .surface_alphas(st.click_through, st.alt_temp_interactive);
    let Ok(f_sm) = gfx.create_text_format(
        9.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_btn) = gfx.create_text_format(
        9.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    fill_rect(
        dc,
        rect(1.0, 592.0, RPG_SIDEBAR_W - 2.0, 27.0),
        with_alpha(BG_SLATE_1, alpha.card_alpha),
    );
    draw_line(dc, 1.0, 592.0, RPG_SIDEBAR_W - 1.0, 592.0, BRONZE_DARK, 1.0);

    let left_status = if let Some(toast) = st.status_toast {
        toast.to_string()
    } else if st.click_through {
        "鼠标穿透已开启 · 按 Alt+T 恢复交互".to_string()
    } else {
        let gsi_s = if st.gsi_connected {
            "已连接"
        } else if st.has_gsi_launch_opt {
            "连接就绪"
        } else {
            "未配置启动项"
        };
        let vis_s = if st.vision_ready { "识别就绪" } else { "识别待机" };
        format!("{gsi_s} · {vis_s}")
    };
    fill_diamond(
        dc,
        gfx,
        pad + 4.0,
        605.5,
        3.0,
        if st.click_through {
            BRONZE_GOLD
        } else if st.gsi_connected {
            WIN_POS
        } else {
            BRONZE_DIM
        },
    );
    draw_text_simple(
        dc,
        gfx,
        &left_status,
        &f_sm,
        rect(pad + 12.0, 592.0, 232.0, 27.0),
        if st.click_through { BRONZE_GOLD } else { TEXT_ASH },
    );

    hits.btn_rescan = rect(RPG_SIDEBAR_W - pad - 92.0, 596.0, 92.0, 19.0);
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_rescan,
        2.5,
        if hovered(hits.btn_rescan, st.hover_pos) {
            BG_SLATE_HOVER
        } else {
            BG_SLATE_2
        },
    );
    stroke_chamfer_rect(dc, gfx, hits.btn_rescan, 2.5, BRONZE_DIM, 0.8);
    draw_text_simple(dc, gfx, "Alt+R 重新识别", &f_btn, hits.btn_rescan, BRONZE_GOLD);
}

/// Popover 4: `AllyPick` — pick a teammate hero for the specified ally slot in HeroPick view.
fn render_ally_pick_popover(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    slot_idx: u8,
    hits: &mut RpgUiHitMap,
    pad: f32,
    cw: f32,
) {
    fill_rect(
        dc,
        rect(1.0, 34.0, RPG_SIDEBAR_W - 2.0, RPG_SIDEBAR_H - 35.0),
        BG_SCRIM,
    );

    let pr = rect(pad + 4.0, 98.0, cw - 8.0, 480.0);
    hits.popover_rect = pr;
    fill_chamfer_rect(dc, gfx, pr, 6.0, BG_OBSIDIAN);
    stroke_chamfer_rect(dc, gfx, pr, 6.0, BRONZE_GOLD, 1.2);

    let Ok(f_title) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_micro) = gfx.create_text_format(
        8.5,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    let title = format!("选择队友 {} 英雄", slot_idx + 1);
    draw_text_simple(
        dc,
        gfx,
        &title,
        &f_title,
        rect(pr.left + 12.0, pr.top + 8.0, pr.right - pr.left - 24.0, 22.0),
        BRONZE_GOLD,
    );

    let cols = 4usize;
    let gap = 5.0f32;
    let inner_w = (pr.right - pr.left) - 20.0;
    let cell_w = (inner_w - gap * ((cols - 1) as f32)) / (cols as f32);
    let cell_h = 48.0f32;
    let start_x = pr.left + 10.0;
    let start_y = pr.top + 36.0;

    for (idx, h) in st.catalog.catalog.heroes.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let cx = start_x + (col as f32) * (cell_w + gap);
        let cy = start_y + (row as f32) * (cell_h + gap);
        if cy + cell_h > pr.bottom - 8.0 {
            break;
        }
        let cr = rect(cx, cy, cell_w, cell_h);
        let chosen = st.chosen_allies.contains(&h.hero_id);
        let is_hov = hovered(cr, st.hover_pos);

        fill_chamfer_rect(
            dc,
            gfx,
            cr,
            3.0,
            if chosen {
                BRONZE_WELL
            } else if is_hov {
                BG_SLATE_HOVER
            } else {
                BG_SLATE_2
            },
        );
        stroke_chamfer_rect(
            dc,
            gfx,
            cr,
            3.0,
            if chosen {
                RADIANT
            } else if is_hov {
                BRONZE_GOLD
            } else {
                BRONZE_DARK
            },
            0.85,
        );

        let port_r = rect(cx + 4.0, cy + 3.0, cell_w - 8.0, 27.0);
        if !draw_hero_portrait(dc, gfx, h.hero_id, port_r, false) {
            fill_rect(dc, port_r, BG_EMPTY_SLOT);
        }
        draw_text_simple(
            dc,
            gfx,
            &h.zh_name,
            &f_micro,
            rect(cx + 2.0, cy + 31.0, cell_w - 4.0, 15.0),
            if chosen { BRONZE_GOLD } else { TEXT_IVORY },
        );
        hits.ally_pick_cells.push((cr, h.hero_id));
    }
}

/// Popover 1: `RouteSwitch` — switch or lock archetype for current hero.
fn render_route_switch_popover(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    hits: &mut RpgUiHitMap,
    pad: f32,
    cw: f32,
) {
    fill_rect(dc, rect(1.0, 34.0, RPG_SIDEBAR_W - 2.0, RPG_SIDEBAR_H - 35.0), BG_SCRIM);

    let archetypes = st
        .tracker
        .hero_id
        .map(|hid| st.catalog.archetypes_for_hero(hid))
        .unwrap_or_default();
    let pop_h = (64.0 + (archetypes.len().max(1) as f32) * 62.0).min(360.0);
    let pr = rect(pad + 6.0, 88.0, cw - 12.0, pop_h);
    hits.popover_rect = pr;

    fill_chamfer_rect(dc, gfx, pr, 6.0, BG_OBSIDIAN);
    stroke_chamfer_rect(dc, gfx, pr, 6.0, BRONZE_GOLD, 1.2);

    let Ok(f_title) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_sm) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_btn) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    draw_text_simple(
        dc,
        gfx,
        "切换方案 · 点击外部收起",
        &f_title,
        rect(pr.left + 10.0, pr.top + 8.0, 210.0, 20.0),
        BRONZE_GOLD,
    );

    let active_id = st.tracker.active_archetype_id();
    let mut y = pr.top + 34.0;
    for arch in archetypes {
        let rr = rect(pr.left + 8.0, y, pr.right - pr.left - 16.0, 54.0);
        let is_cur = active_id == Some(arch.id.as_str());
        fill_chamfer_rect(
            dc,
            gfx,
            rr,
            4.0,
            if is_cur {
                BRONZE_WELL
            } else if hovered(rr, st.hover_pos) {
                BG_SLATE_HOVER
            } else {
                BG_SLATE_1
            },
        );
        stroke_chamfer_rect(
            dc,
            gfx,
            rr,
            4.0,
            if is_cur { BRONZE_GOLD } else { BRONZE_DARK },
            1.0,
        );
        draw_text_simple(
            dc,
            gfx,
            &format!("{} · {:.1}%", arch.zh_name, arch.d5_winrate * 100.0),
            &f_title,
            rect(rr.left + 8.0, rr.top + 4.0, 220.0, 18.0),
            if is_cur { BRONZE_GOLD } else { TEXT_IVORY },
        );
        draw_text_simple(
            dc,
            gfx,
            &arch.short_desc,
            &f_sm,
            rect(rr.left + 8.0, rr.top + 22.0, 140.0, 14.0),
            TEXT_ASH,
        );
        for (si, slot) in arch.build_slots.iter().take(6).enumerate() {
            let ix = rr.left + 8.0 + (si as f32) * 24.0;
            let ir = rect(ix, rr.top + 36.0, 20.0, 15.0);
            let iid = st.catalog.item(&slot.final_item).map(|d| d.icon_id);
            draw_rpg_icon_or_emblem(dc, gfx, iid, ir, BRONZE_DARK);
        }
        hits.popover_route_rows.push((rr, arch.id.clone()));
        y += 60.0;
    }

    hits.popover_btn_pin_route = rect(pr.left + 8.0, pr.bottom - 26.0, pr.right - pr.left - 16.0, 20.0);
    let pinned = st.tracker.is_manual_pinned();
    fill_chamfer_rect(
        dc,
        gfx,
        hits.popover_btn_pin_route,
        3.0,
        if pinned { RADIANT_WELL } else { BG_SLATE_2 },
    );
    stroke_chamfer_rect(
        dc,
        gfx,
        hits.popover_btn_pin_route,
        3.0,
        if pinned { RADIANT } else { BRONZE_DIM },
        0.9,
    );
    draw_text_simple(
        dc,
        gfx,
        if pinned {
            "已锁定当前方案 · 点击解除锁定"
        } else {
            "锁定当前方案 · 暂停自动切换"
        },
        &f_btn,
        hits.popover_btn_pin_route,
        if pinned { WIN_POS } else { BRONZE_GOLD },
    );
}

/// Popover 2: `SlotRecipe(idx)` — shows full iconized component breakdown for any of the 6 build slots.
fn render_slot_recipe_popover(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    slot_idx: u8,
    hits: &mut RpgUiHitMap,
    pad: f32,
    cw: f32,
) {
    let Some(arch) = st
        .tracker
        .active_archetype_id()
        .and_then(|id| st.catalog.archetype(id))
    else {
        return;
    };
    let slots = st.catalog.compute_build_slots_progress(
        arch,
        st.tracker.round.max(1),
        &st.tracker.owned_items,
    );
    let Some(sp) = slots.get(slot_idx as usize) else {
        return;
    };

    fill_rect(dc, rect(1.0, 34.0, RPG_SIDEBAR_W - 2.0, 368.0), BG_SCRIM);

    let pr = rect(pad + 4.0, 210.0, cw - 8.0, 184.0);
    hits.popover_rect = pr;
    fill_chamfer_rect(dc, gfx, pr, 6.0, BG_OBSIDIAN);
    stroke_chamfer_rect(dc, gfx, pr, 6.0, BRONZE_GOLD, 1.3);

    let Ok(f_title) = gfx.create_text_format(
        11.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_sm) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_right) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    let idef = st.catalog.item(&sp.active_target_item_id);
    let icon_r = rect(pr.left + 10.0, pr.top + 10.0, 44.0, 33.0);
    draw_rpg_icon_or_emblem(dc, gfx, idef.map(|d| d.icon_id), icon_r, BRONZE_GOLD);

    let name = idef.map(|d| d.zh_name.as_str()).unwrap_or("装备");
    draw_text_simple(
        dc,
        gfx,
        &format!("{} · {}", sp.role.zh_label(), name),
        &f_title,
        rect(icon_r.right + 8.0, pr.top + 9.0, 165.0, 18.0),
        TEXT_IVORY,
    );
    draw_text_simple(
        dc,
        gfx,
        &format_deficit_text(sp.recipe.remaining_gold),
        &f_right,
        rect(pr.right - 92.0, pr.top + 9.0, 82.0, 18.0),
        if sp.recipe.remaining_gold == 0 {
            WIN_POS
        } else {
            BRONZE_GOLD
        },
    );

    // Upgrade path note
    let path_note = if let Some(ref early) = sp.early_item {
        if early != &sp.final_item {
            let e_zh = st.catalog.item(early).map(|d| d.zh_name.as_str()).unwrap_or("前期件");
            let f_zh = st
                .catalog
                .item(&sp.final_item)
                .map(|d| d.zh_name.as_str())
                .unwrap_or("终极件");
            format!("过渡路径 · {e_zh} → {f_zh}")
        } else {
            format!("总价 {} 金", format_gold_commas(sp.recipe.total_cost))
        }
    } else {
        format!("总价 {} 金", format_gold_commas(sp.recipe.total_cost))
    };
    draw_text_simple(
        dc,
        gfx,
        &path_note,
        &f_sm,
        rect(icon_r.right + 8.0, pr.top + 28.0, 240.0, 16.0),
        TEXT_ASH,
    );

    draw_line(dc, pr.left + 10.0, pr.top + 49.0, pr.right - 10.0, pr.top + 49.0, BRONZE_DARK, 0.9);

    // All components as 24x18 official icon pills
    let mut comps: Vec<(&str, bool)> = Vec::new();
    for c in &sp.recipe.owned_components {
        comps.push((c.as_str(), true));
    }
    for c in &sp.recipe.missing_components {
        comps.push((c.as_str(), false));
    }

    let pill_w = (pr.right - pr.left - 26.0) * 0.5;
    let pill_h = 26.0f32;
    for (idx, (cid, owned)) in comps.iter().take(8).enumerate() {
        let col = idx % 2;
        let row = idx / 2;
        let px = pr.left + 10.0 + (col as f32) * (pill_w + 6.0);
        let py = pr.top + 56.0 + (row as f32) * (pill_h + 5.0);
        if py + pill_h > pr.bottom - 6.0 {
            break;
        }
        let cr = rect(px, py, pill_w, pill_h);
        fill_chamfer_rect(dc, gfx, cr, 3.0, if *owned { RADIANT_WELL } else { BG_SLATE_2 });
        stroke_chamfer_rect(
            dc,
            gfx,
            cr,
            3.0,
            if *owned { RADIANT } else { BRONZE_DARK },
            0.85,
        );
        let cdef = st.catalog.item(cid);
        draw_rpg_icon_or_emblem(
            dc,
            gfx,
            cdef.map(|d| d.icon_id),
            rect(px + 4.0, py + 4.0, 24.0, 18.0),
            if *owned { RADIANT } else { BRONZE_DIM },
        );
        let cname = cdef.map(|d| d.zh_name.as_str()).unwrap_or("散件");
        draw_text_simple(
            dc,
            gfx,
            &truncate_chars(cname, 5),
            &f_sm,
            rect(px + 32.0, py, pill_w - 72.0, pill_h),
            if *owned { WIN_POS } else { TEXT_IVORY },
        );
        let rtxt = if *owned {
            "✓".to_string()
        } else {
            format!("{}金", cdef.map(|d| d.cost).unwrap_or(0))
        };
        draw_text_simple(
            dc,
            gfx,
            &rtxt,
            &f_right,
            rect(px + pill_w - 44.0, py, 39.0, pill_h),
            if *owned { WIN_POS } else { BRONZE_GOLD },
        );
    }
}

/// Popover 3: `ToolDrawer` — low-frequency manual entry, unlocked hero pool, difficulty & catalog refresh.
fn render_tool_drawer_popover(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    hits: &mut RpgUiHitMap,
    pad: f32,
    cw: f32,
) {
    fill_rect(dc, rect(1.0, 34.0, RPG_SIDEBAR_W - 2.0, RPG_SIDEBAR_H - 35.0), BG_SCRIM);

    let pr = rect(pad, 42.0, cw, 536.0);
    hits.popover_rect = pr;
    fill_chamfer_rect(dc, gfx, pr, 6.0, BG_OBSIDIAN);
    stroke_chamfer_rect(dc, gfx, pr, 6.0, BRONZE_GOLD, 1.2);

    let Ok(f_title) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_btn) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_sm) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    draw_text_simple(
        dc,
        gfx,
        "工具箱 · 补录与设置",
        &f_title,
        rect(pr.left + 10.0, pr.top + 8.0, 170.0, 20.0),
        BRONZE_GOLD,
    );

    // Quick settings row: Difficulty toggle + Refresh catalog
    hits.drawer_btn_diff = rect(pr.right - 156.0, pr.top + 8.0, 72.0, 20.0);
    hits.drawer_btn_refresh = rect(pr.right - 80.0, pr.top + 8.0, 70.0, 20.0);
    let drawer_diff_txt = format!("难度 {}", rpg_difficulty_label(st.difficulty_tier));
    for (r, txt, active) in [
        (
            hits.drawer_btn_diff,
            drawer_diff_txt.as_str(),
            st.difficulty_tier >= 5,
        ),
        (hits.drawer_btn_refresh, "刷新目录", false),
    ] {
        fill_chamfer_rect(dc, gfx, r, 2.5, if active { BRONZE_WELL } else { BG_SLATE_2 });
        stroke_chamfer_rect(
            dc,
            gfx,
            r,
            2.5,
            if active { BRONZE_GOLD } else { BRONZE_DARK },
            0.8,
        );
        draw_text_simple(
            dc,
            gfx,
            txt,
            &f_btn,
            r,
            if active { BRONZE_GOLD } else { TEXT_IVORY },
        );
    }

    // Window interaction row: Click-through (Alt+T) + 3 Opacity Presets
    let ct_y = pr.top + 34.0;
    hits.drawer_btn_click_through = rect(pr.left + 10.0, ct_y, 128.0, 20.0);
    fill_chamfer_rect(
        dc,
        gfx,
        hits.drawer_btn_click_through,
        2.5,
        if st.click_through { BRONZE_WELL } else { BG_SLATE_2 },
    );
    stroke_chamfer_rect(
        dc,
        gfx,
        hits.drawer_btn_click_through,
        2.5,
        if st.click_through { BRONZE_GOLD } else { BRONZE_DARK },
        0.8,
    );
    draw_text_simple(
        dc,
        gfx,
        if st.click_through {
            "鼠标穿透 已开 (Alt+T)"
        } else {
            "鼠标穿透 (Alt+T)"
        },
        &f_btn,
        hits.drawer_btn_click_through,
        if st.click_through { BRONZE_GOLD } else { TEXT_IVORY },
    );

    let op_start_x = hits.drawer_btn_click_through.right + 6.0;
    let op_w = (pr.right - 10.0 - op_start_x - 8.0) / 3.0;
    for (i, preset) in OpacityPreset::ALL.iter().enumerate() {
        let r = rect(op_start_x + (i as f32) * (op_w + 4.0), ct_y, op_w, 20.0);
        hits.drawer_btn_opacity[i] = r;
        let active = st.opacity_preset == *preset;
        fill_chamfer_rect(dc, gfx, r, 2.5, if active { BRONZE_WELL } else { BG_SLATE_2 });
        stroke_chamfer_rect(
            dc,
            gfx,
            r,
            2.5,
            if active { BRONZE_GOLD } else { BRONZE_DARK },
            0.8,
        );
        draw_text_simple(
            dc,
            gfx,
            preset.zh_label(),
            &f_btn,
            r,
            if active { BRONZE_GOLD } else { TEXT_ASH },
        );
    }

    // Drawer section switchers (inside the secondary drawer, NOT permanent top-level tabs)
    let sw_w = (pr.right - pr.left - 28.0) / 3.0;
    hits.drawer_tab_souv = rect(pr.left + 10.0, pr.top + 60.0, sw_w, 22.0);
    hits.drawer_tab_affix = rect(hits.drawer_tab_souv.right + 4.0, pr.top + 60.0, sw_w, 22.0);
    hits.drawer_tab_pool = rect(hits.drawer_tab_affix.right + 4.0, pr.top + 60.0, sw_w, 22.0);
    for (r, txt, active) in [
        (
            hits.drawer_tab_souv,
            "补录纪念品",
            st.drawer_section == ToolDrawerSection::ManualSouvenir,
        ),
        (
            hits.drawer_tab_affix,
            "补录强化",
            st.drawer_section == ToolDrawerSection::ManualAffix,
        ),
        (
            hits.drawer_tab_pool,
            "已解锁英雄",
            st.drawer_section == ToolDrawerSection::HeroPool,
        ),
    ] {
        fill_chamfer_rect(dc, gfx, r, 3.0, if active { BRONZE_WELL } else { BG_SLATE_2 });
        stroke_chamfer_rect(
            dc,
            gfx,
            r,
            3.0,
            if active { BRONZE_GOLD } else { BRONZE_DARK },
            0.85,
        );
        draw_text_simple(
            dc,
            gfx,
            txt,
            &f_btn,
            r,
            if active { BRONZE_GOLD } else { TEXT_ASH },
        );
    }

    let body_top = pr.top + 90.0;
    let body_w = pr.right - pr.left - 20.0;

    match st.drawer_section {
        ToolDrawerSection::ManualSouvenir | ToolDrawerSection::ManualAffix => {
            let is_souv = st.drawer_section == ToolDrawerSection::ManualSouvenir;
            let cell_w = (body_w - 6.0) * 0.5;
            let cell_h = 28.0f32;
            let mut entries: Vec<(String, String, u16, bool)> = Vec::new();

            if is_souv {
                let hero_id = st.tracker.hero_id;
                for s in &st.catalog.catalog.souvenirs {
                    if s.hero_id.is_none() || s.hero_id == hero_id {
                        let owned = st.tracker.owned_souvenirs.contains(&s.souvenir_id);
                        entries.push((s.souvenir_id.clone(), s.zh_name.clone(), s.icon_id, owned));
                    }
                }
            } else {
                for a in &st.catalog.catalog.affixes {
                    let owned = st.tracker.owned_affixes.contains(&a.affix_id);
                    entries.push((a.affix_id.clone(), a.zh_name.clone(), a.icon_id, owned));
                }
            }

            // Sort owned first so player can easily toggle them off
            entries.sort_by(|a, b| b.3.cmp(&a.3));

            for (i, (id, name, icon_id, owned)) in entries.into_iter().take(28).enumerate() {
                let col = i % 2;
                let row = i / 2;
                let cx = pr.left + 10.0 + (col as f32) * (cell_w + 6.0);
                let cy = body_top + (row as f32) * (cell_h + 5.0);
                if cy + cell_h > pr.bottom - 42.0 {
                    break;
                }
                let cr = rect(cx, cy, cell_w, cell_h);
                fill_chamfer_rect(
                    dc,
                    gfx,
                    cr,
                    3.0,
                    if owned { RADIANT_WELL } else { BG_SLATE_1 },
                );
                stroke_chamfer_rect(
                    dc,
                    gfx,
                    cr,
                    3.0,
                    if owned { RADIANT } else { BRONZE_DARK },
                    0.8,
                );
                draw_rpg_icon_or_emblem(
                    dc,
                    gfx,
                    Some(icon_id),
                    rect(cx + 4.0, cy + 4.0, 20.0, 20.0),
                    if owned { RADIANT } else { BRONZE_DIM },
                );
                draw_text_simple(
                    dc,
                    gfx,
                    &truncate_chars(&name, 7),
                    &f_sm,
                    rect(cx + 28.0, cy, cell_w - 34.0, cell_h),
                    if owned { WIN_POS } else { TEXT_IVORY },
                );
                hits.drawer_manual_items.push((cr, id, is_souv));
            }
        }
        ToolDrawerSection::HeroPool => {
            let cols = 4usize;
            let cell_w = (body_w - 18.0) / (cols as f32);
            let cell_h = 46.0f32;
            for (i, h) in st.catalog.catalog.heroes.iter().enumerate() {
                let col = i % cols;
                let row = i / cols;
                let cx = pr.left + 10.0 + (col as f32) * (cell_w + 6.0);
                let cy = body_top + (row as f32) * (cell_h + 6.0);
                if cy + cell_h > pr.bottom - 42.0 {
                    break;
                }
                let cr = rect(cx, cy, cell_w, cell_h);
                let unlocked = st.unlocked_heroes.contains(&h.hero_id);
                fill_chamfer_rect(
                    dc,
                    gfx,
                    cr,
                    3.0,
                    if unlocked { RADIANT_WELL } else { BG_SLATE_1 },
                );
                stroke_chamfer_rect(
                    dc,
                    gfx,
                    cr,
                    3.0,
                    if unlocked { RADIANT } else { BRONZE_DARK },
                    0.85,
                );
                let ir = rect(cx + 6.0, cy + 4.0, cell_w - 12.0, 24.0);
                if !draw_hero_portrait(dc, gfx, h.hero_id, ir, !unlocked) {
                    fill_rect(dc, ir, BG_SLATE_2);
                }
                draw_text_simple(
                    dc,
                    gfx,
                    &truncate_chars(&h.zh_name, 4),
                    &f_btn,
                    rect(cx + 2.0, cy + 29.0, cell_w - 4.0, 15.0),
                    if unlocked { TEXT_IVORY } else { TEXT_IRON },
                );
                hits.drawer_hero_cells.push((cr, h.hero_id));
            }
        }
    }

    // Bottom Version & Check Update Bar inside ToolDrawer
    let bar_y = pr.bottom - 36.0;
    draw_line(
        dc,
        pr.left + 10.0,
        bar_y,
        pr.right - 10.0,
        bar_y,
        BRONZE_DARK,
        0.9,
    );
    let ver_status = st.update_state.drawer_status_text();
    let status_col = match st.update_state {
        UpdateState::Available(_) => BRONZE_GOLD,
        UpdateState::UpToDate => WIN_POS,
        UpdateState::Failed(_) => WIN_NEG,
        _ => TEXT_ASH,
    };
    draw_text_simple(
        dc,
        gfx,
        &ver_status,
        &f_sm,
        rect(pr.left + 10.0, bar_y + 6.0, pr.right - pr.left - 104.0, 24.0),
        status_col,
    );

    let upd_btn = rect(pr.right - 86.0, bar_y + 7.0, 76.0, 22.0);
    hits.drawer_btn_check_update = upd_btn;
    let is_avail = matches!(st.update_state, UpdateState::Available(_));
    let btn_bg = if is_avail {
        BRONZE_WELL
    } else if hovered(upd_btn, st.hover_pos) && !st.update_state.is_busy() {
        BG_SLATE_HOVER
    } else {
        BG_SLATE_2
    };
    fill_chamfer_rect(dc, gfx, upd_btn, 3.0, btn_bg);
    stroke_chamfer_rect(
        dc,
        gfx,
        upd_btn,
        3.0,
        if is_avail { BRONZE_GOLD } else { BRONZE_DIM },
        0.9,
    );
    draw_text_simple(
        dc,
        gfx,
        st.update_state.drawer_button_label(),
        &f_btn,
        upd_btn,
        if is_avail { BRONZE_GOLD } else { TEXT_IVORY },
    );
}
