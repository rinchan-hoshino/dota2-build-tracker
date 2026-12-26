//! Fulcrum Mode 2 Forged-Iron & Weathered-Bronze RPG HUD renderer (Spec §1.4 & §2.5).
//! Renders all 3 progressive-disclosure forms:
//! 1. Combat collapsed capsule (`324×40` DIP)
//! 2. Shop companion compact strip (`252×156` DIP)
//! 3. Expanded 3-tab full panel (`460×600` DIP): `构筑路线` | `手动补录` | `选人推荐`

use std::collections::HashSet;

use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING,
};

use crate::core::rpg::catalog::RpgCatalogDb;
use crate::core::rpg::hero_pick::recommend_rpg_heroes;
use crate::core::rpg::shop_solver::{ShopAction, ShopDecision, TrioRank};
use crate::core::rpg::tracker::{BuildLockState, BuildTracker};
use crate::core::rpg::vision_layout::RpgScreenScene;
use crate::platform::d2d::{
    draw_hero_portrait, draw_line, draw_rpg_icon, draw_text_simple, fill_chamfer_rect,
    fill_diamond, fill_linear_gradient_v, fill_rect, rgba, stroke_chamfer_rect, stroke_rect,
    GraphicsEngine,
};
use crate::platform::ui::{COLLAPSED_H, COLLAPSED_W, EXPANDED_H, EXPANDED_W};

pub const SHOP_STRIP_W: f32 = 252.0;
pub const SHOP_STRIP_H: f32 = 156.0;

// Strictly shared Forged-Iron & Bronze Palette (Spec §1.4)
const BG_OBSIDIAN: D2D1_COLOR_F = rgba(11, 13, 16, 0.98);
const BG_SLATE_1: D2D1_COLOR_F = rgba(19, 22, 28, 1.0);
const BG_SLATE_2: D2D1_COLOR_F = rgba(27, 31, 39, 1.0);
const BG_SLATE_HOVER: D2D1_COLOR_F = rgba(35, 41, 52, 1.0);
const BG_EMPTY_SLOT: D2D1_COLOR_F = rgba(15, 18, 24, 1.0);

const BRONZE_GOLD: D2D1_COLOR_F = rgba(184, 151, 88, 1.0);
const BRONZE_DIM: D2D1_COLOR_F = rgba(111, 90, 53, 1.0);
const BRONZE_DARK: D2D1_COLOR_F = rgba(59, 49, 32, 1.0);
const BRONZE_WELL: D2D1_COLOR_F = rgba(34, 29, 20, 0.96);

const RADIANT: D2D1_COLOR_F = rgba(62, 142, 99, 1.0);
const RADIANT_GLOW: D2D1_COLOR_F = rgba(62, 142, 99, 0.18);
const RADIANT_WELL: D2D1_COLOR_F = rgba(18, 35, 27, 0.96);

const DIRE: D2D1_COLOR_F = rgba(158, 50, 45, 1.0);
const DIRE_GLOW: D2D1_COLOR_F = rgba(158, 50, 45, 0.18);
const DIRE_WELL: D2D1_COLOR_F = rgba(36, 18, 19, 0.96);

const TEXT_IVORY: D2D1_COLOR_F = rgba(230, 223, 209, 1.0);
const TEXT_ASH: D2D1_COLOR_F = rgba(156, 150, 137, 1.0);
const TEXT_IRON: D2D1_COLOR_F = rgba(100, 97, 91, 1.0);

const WIN_POS: D2D1_COLOR_F = rgba(78, 168, 116, 1.0);
const WIN_NEG: D2D1_COLOR_F = rgba(196, 85, 78, 1.0);

/// Compact sidebar summary entry for a detected 3-pick-1 souvenir/affix card (dual-insurance HUD).
#[derive(Debug, Clone)]
pub struct RpgTrioSummaryRow {
    pub slot_idx: u8,
    pub zh_name: String,
    pub badge_text: String,
    pub reason: String,
    pub rank: TrioRank,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RpgHudForm {
    #[default]
    Expanded,
    CollapsedCapsule,
    ShopStrip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RpgPanelTab {
    #[default]
    BuildRoute,
    ManualEntry,
    HeroPick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ManualCategory {
    #[default]
    Souvenir,
    Affix,
}

#[derive(Debug, Default, Clone)]
pub struct RpgUiHitMap {
    pub drag_bar: D2D_RECT_F,
    pub btn_app_bp: D2D_RECT_F,
    pub btn_app_rpg: D2D_RECT_F,
    pub btn_pin: D2D_RECT_F,
    pub btn_clear: D2D_RECT_F,
    pub btn_collapse: D2D_RECT_F,
    pub btn_close: D2D_RECT_F,
    pub btn_toggle_pin_route: D2D_RECT_F,
    pub btn_cycle_route: D2D_RECT_F,
    pub btn_accept_pivot: D2D_RECT_F,
    pub btn_dismiss_pivot: D2D_RECT_F,
    pub tabs: [D2D_RECT_F; 3],
    pub btn_manual_cat_souv: D2D_RECT_F,
    pub btn_manual_cat_affix: D2D_RECT_F,
    pub manual_items: Vec<(D2D_RECT_F, String, ManualCategory)>,
    pub btn_only_unlocked: D2D_RECT_F,
    pub btn_difficulty_toggle: D2D_RECT_F,
    pub unlocked_hero_cells: Vec<(D2D_RECT_F, u16)>,
    pub pick_rec_rows: Vec<(D2D_RECT_F, u16)>,
    pub btn_rescan: D2D_RECT_F,
    pub btn_refresh_rpg: D2D_RECT_F,
}

pub struct RpgUiRenderState<'a> {
    pub catalog: &'a RpgCatalogDb,
    pub tracker: &'a BuildTracker,
    pub form: RpgHudForm,
    pub active_tab: RpgPanelTab,
    pub manual_cat: ManualCategory,
    pub pinned_topmost: bool,
    pub gsi_connected: bool,
    pub vision_ready: bool,
    pub difficulty_tier: u8,
    pub unlocked_heroes: &'a HashSet<u16>,
    pub only_unlocked: bool,
    pub chosen_allies: &'a [u16],
    pub live_scene: RpgScreenScene,
    pub shop_decisions: &'a [ShopDecision],
    pub recommend_reroll: bool,
    pub trio_summary: &'a [RpgTrioSummaryRow],
    pub status_toast: Option<&'a str>,
    pub hover_pos: Option<(f32, f32)>,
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

/// Format deficit text cleanly: when 0 deficit, strictly show `齐件即合` instead of `差 0 金`.
fn format_deficit_text(remaining_gold: u32) -> String {
    if remaining_gold == 0 {
        "齐件即合".to_string()
    } else {
        format!("差 {remaining_gold} 金")
    }
}

/// Draw an RPG item/component icon with forged-iron bronze rune fallback (never leaves a blank box).
fn draw_rpg_icon_with_fallback(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    icon_id: Option<u16>,
    dest: D2D_RECT_F,
    border_col: D2D1_COLOR_F,
) {
    let drew = icon_id
        .filter(|&id| id > 0)
        .map(|id| draw_rpg_icon(dc, gfx, id, dest))
        .unwrap_or(false);
    if !drew {
        fill_rect(dc, dest, BG_EMPTY_SLOT);
        let cx = (dest.left + dest.right) * 0.5;
        let cy = (dest.top + dest.bottom) * 0.5;
        let r = ((dest.right - dest.left).min(dest.bottom - dest.top) * 0.30).clamp(2.5, 5.5);
        fill_diamond(dc, gfx, cx, cy, r, BRONZE_DIM);
    }
    stroke_rect(dc, dest, border_col, 0.7);
}

pub fn render_rpg_ui(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
) -> RpgUiHitMap {
    match st.form {
        RpgHudForm::CollapsedCapsule => render_collapsed_capsule(dc, gfx, st),
        RpgHudForm::ShopStrip => render_shop_strip(dc, gfx, st),
        RpgHudForm::Expanded => render_expanded_panel(dc, gfx, st),
    }
}

/// Form A1: Combat collapsed capsule (`324×40` DIP)
fn render_collapsed_capsule(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
) -> RpgUiHitMap {
    let mut hits = RpgUiHitMap::default();
    let bounds = rect(0.5, 0.5, COLLAPSED_W - 1.0, COLLAPSED_H - 1.0);
    fill_chamfer_rect(dc, gfx, bounds, 5.0, BG_OBSIDIAN);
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

    // `[狂欢]` badge
    let badge_r = rect(10.0, 10.0, 38.0, 20.0);
    fill_chamfer_rect(dc, gfx, badge_r, 2.5, BRONZE_WELL);
    stroke_chamfer_rect(dc, gfx, badge_r, 2.5, BRONZE_GOLD, 0.8);
    draw_text_simple(dc, gfx, "狂欢", &f_micro, badge_r, BRONZE_GOLD);

    let active_arch = st
        .tracker
        .active_archetype_id()
        .and_then(|id| st.catalog.archetype(id));
    let arch_name = active_arch
        .map(|a| truncate_chars(&a.zh_name, 6))
        .unwrap_or_else(|| "待选流派".into());
    draw_text_simple(
        dc,
        gfx,
        &arch_name,
        &f_lead,
        rect(54.0, 0.0, 76.0, COLLAPSED_H),
        TEXT_IVORY,
    );

    // Next target deficit pill (strictly `齐件即合` when 0 deficit)
    let next_status = active_arch
        .and_then(|arch| {
            let mut owned = RpgCatalogDb::owned_multiset(&st.tracker.owned_items);
            arch.target_items.iter().find_map(|tid| {
                let prog = st.catalog.compute_recipe_progress(tid, &mut owned);
                if !prog.owned_target {
                    Some(prog.remaining_gold)
                } else {
                    None
                }
            })
        })
        .map(format_deficit_text)
        .unwrap_or_else(|| "等待开局".into());

    let is_ready = next_status == "齐件即合";
    let def_r = rect(132.0, 10.0, 74.0, 20.0);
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

    // Real-time gold
    let gold_txt = format!("{} 金", st.tracker.gold);
    draw_text_simple(
        dc,
        gfx,
        &gold_txt,
        &f_right,
        rect(210.0, 0.0, 80.0, COLLAPSED_H),
        BRONZE_GOLD,
    );

    // Expand chevron
    hits.btn_collapse = rect(COLLAPSED_W - 28.0, 7.0, 22.0, 26.0);
    if hovered(hits.btn_collapse, st.hover_pos) {
        fill_chamfer_rect(dc, gfx, hits.btn_collapse, 2.0, BG_SLATE_HOVER);
    }
    draw_text_simple(dc, gfx, "▾", &f_bold, hits.btn_collapse, BRONZE_GOLD);

    hits.drag_bar = rect(0.0, 0.0, COLLAPSED_W - 32.0, COLLAPSED_H);
    hits
}

/// Form A2: Shop companion compact strip (`252×156` DIP)
fn render_shop_strip(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
) -> RpgUiHitMap {
    let mut hits = RpgUiHitMap::default();
    let pad = 8.0f32;
    let frame = rect(0.5, 0.5, SHOP_STRIP_W - 1.0, SHOP_STRIP_H - 1.0);
    fill_chamfer_rect(dc, gfx, frame, 6.0, BG_OBSIDIAN);
    fill_rect(dc, rect(1.0, 1.0, SHOP_STRIP_W - 2.0, 22.0), BG_SLATE_1);
    draw_line(dc, 1.0, 23.0, SHOP_STRIP_W - 1.0, 23.0, BRONZE_DARK, 1.0);
    stroke_chamfer_rect(dc, gfx, frame, 6.0, BRONZE_DIM, 1.0);

    let Ok(f_bold) = gfx.create_text_format(
        10.5,
        DWRITE_FONT_WEIGHT_BOLD,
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
        9.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_sm) = gfx.create_text_format(
        9.5,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };

    // Header bar
    draw_text_simple(dc, gfx, "FULCRUM", &f_bold, rect(pad, 2.0, 64.0, 20.0), TEXT_IVORY);
    let mode_r = rect(pad + 66.0, 4.0, 32.0, 16.0);
    fill_chamfer_rect(dc, gfx, mode_r, 2.0, BRONZE_WELL);
    stroke_chamfer_rect(dc, gfx, mode_r, 2.0, BRONZE_GOLD, 0.7);
    draw_text_simple(dc, gfx, "狂欢", &f_micro, mode_r, BRONZE_GOLD);

    hits.btn_collapse = rect(SHOP_STRIP_W - pad - 56.0, 4.0, 56.0, 16.0);
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_collapse,
        2.0,
        if hovered(hits.btn_collapse, st.hover_pos) {
            BG_SLATE_HOVER
        } else {
            BG_SLATE_2
        },
    );
    stroke_chamfer_rect(dc, gfx, hits.btn_collapse, 2.0, BRONZE_DARK, 0.7);
    draw_text_simple(dc, gfx, "Alt+B 展开", &f_micro, hits.btn_collapse, TEXT_ASH);
    hits.drag_bar = rect(0.0, 0.0, hits.btn_collapse.left - 4.0, 23.0);

    // Row 1: Hero + Active Archetype + Pin/Cycle controls
    let active_arch = st
        .tracker
        .active_archetype_id()
        .and_then(|id| st.catalog.archetype(id));
    let arch_name = active_arch
        .map(|a| truncate_chars(&a.zh_name, 7))
        .unwrap_or_else(|| "待定流派".into());
    if let Some(hid) = st.tracker.hero_id {
        let pr = rect(pad, 28.0, 36.0, 20.0);
        if !draw_hero_portrait(dc, gfx, hid, pr, false) {
            fill_rect(dc, pr, BG_SLATE_2);
        }
        stroke_rect(dc, pr, BRONZE_DIM, 0.8);
    }
    draw_text_simple(
        dc,
        gfx,
        &arch_name,
        &f_bold,
        rect(pad + 42.0, 27.0, 96.0, 22.0),
        TEXT_IVORY,
    );

    hits.btn_toggle_pin_route = rect(SHOP_STRIP_W - pad - 76.0, 29.0, 38.0, 18.0);
    let pinned = st.tracker.is_manual_pinned();
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_toggle_pin_route,
        2.0,
        if pinned { BRONZE_WELL } else { BG_SLATE_2 },
    );
    stroke_chamfer_rect(
        dc,
        gfx,
        hits.btn_toggle_pin_route,
        2.0,
        if pinned { BRONZE_GOLD } else { BRONZE_DARK },
        0.7,
    );
    draw_text_simple(
        dc,
        gfx,
        if pinned { "已锁死" } else { "锁死" },
        &f_micro,
        hits.btn_toggle_pin_route,
        if pinned { BRONZE_GOLD } else { TEXT_ASH },
    );

    hits.btn_cycle_route = rect(SHOP_STRIP_W - pad - 34.0, 29.0, 34.0, 18.0);
    fill_chamfer_rect(dc, gfx, hits.btn_cycle_route, 2.0, BG_SLATE_2);
    stroke_chamfer_rect(dc, gfx, hits.btn_cycle_route, 2.0, BRONZE_DARK, 0.7);
    draw_text_simple(dc, gfx, "换流", &f_micro, hits.btn_cycle_route, TEXT_ASH);

    // Row 2: Gold + Next target status card
    let card_r = rect(pad, 54.0, SHOP_STRIP_W - pad * 2.0, 44.0);
    fill_chamfer_rect(dc, gfx, card_r, 3.0, BG_SLATE_1);
    stroke_chamfer_rect(dc, gfx, card_r, 3.0, BRONZE_DARK, 0.8);

    draw_text_simple(dc, gfx, "当前可用金币", &f_sm, rect(pad + 6.0, 57.0, 88.0, 16.0), TEXT_ASH);
    let gold_txt = format!("{} 金", st.tracker.gold);
    draw_text_simple(
        dc,
        gfx,
        &gold_txt,
        &f_right,
        rect(SHOP_STRIP_W - pad - 92.0, 56.0, 86.0, 18.0),
        BRONZE_GOLD,
    );

    let (next_name, next_deficit) = active_arch
        .and_then(|arch| {
            let mut owned = RpgCatalogDb::owned_multiset(&st.tracker.owned_items);
            arch.target_items.iter().find_map(|tid| {
                let prog = st.catalog.compute_recipe_progress(tid, &mut owned);
                if !prog.owned_target {
                    let nm = st
                        .catalog
                        .item(tid)
                        .map(|d| d.zh_name.clone())
                        .unwrap_or_else(|| "核心装备".into());
                    Some((nm, prog.remaining_gold))
                } else {
                    None
                }
            })
        })
        .unwrap_or_else(|| ("核心成型".into(), 0));
    let def_str = format_deficit_text(next_deficit);
    draw_text_simple(
        dc,
        gfx,
        &format!("下步 · {}", truncate_chars(&next_name, 6)),
        &f_sm,
        rect(pad + 6.0, 76.0, 136.0, 18.0),
        TEXT_IVORY,
    );
    draw_text_simple(
        dc,
        gfx,
        &def_str,
        &f_right,
        rect(SHOP_STRIP_W - pad - 78.0, 76.0, 72.0, 18.0),
        if next_deficit == 0 { WIN_POS } else { TEXT_ASH },
    );

    // Row 3: Live Trio or Shop decisions summary (dual-insurance strip)
    let mut y = 103.0f32;
    let mut shown = 0usize;
    if st.live_scene == RpgScreenScene::TrioPopup && !st.trio_summary.is_empty() {
        for row in st.trio_summary {
            if shown >= 2 {
                break;
            }
            if row.rank == TrioRank::Primary || row.rank == TrioRank::Secondary {
                let pos = match row.slot_idx {
                    0 => "左",
                    1 => "中",
                    _ => "右",
                };
                let col = if row.rank == TrioRank::Primary {
                    BRONZE_GOLD
                } else {
                    TEXT_ASH
                };
                let line = format!("{pos}·{} [{}] {}", truncate_chars(&row.zh_name, 5), row.badge_text, row.reason);
                draw_text_simple(
                    dc,
                    gfx,
                    &line,
                    &f_sm,
                    rect(pad + 2.0, y, SHOP_STRIP_W - pad * 2.0 - 4.0, 14.0),
                    col,
                );
                y += 15.0;
                shown += 1;
            }
        }
    } else {
        for dec in st.shop_decisions {
            if shown >= 2 {
                break;
            }
            if matches!(
                dec.action,
                ShopAction::FinishNow | ShopAction::BuyOrder(_) | ShopAction::LockDeficit { .. }
            ) {
                let col = match dec.action {
                    ShopAction::FinishNow => WIN_POS,
                    ShopAction::BuyOrder(_) => BRONZE_GOLD,
                    _ => TEXT_ASH,
                };
                let icon_id = dec
                    .target_item_id
                    .as_deref()
                    .and_then(|tid| st.catalog.item(tid))
                    .map(|d| d.icon_id);
                let text_x = if icon_id.is_some() {
                    let ir = rect(pad + 2.0, y + 1.0, 16.0, 12.0);
                    draw_rpg_icon_with_fallback(dc, gfx, icon_id, ir, col);
                    pad + 21.0
                } else {
                    pad + 2.0
                };
                let line = format!("{} · {}", dec.badge_text, dec.reason);
                draw_text_simple(
                    dc,
                    gfx,
                    &line,
                    &f_sm,
                    rect(text_x, y, (SHOP_STRIP_W - pad - text_x - 2.0).max(40.0), 14.0),
                    col,
                );
                y += 15.0;
                shown += 1;
            }
        }
    }
    if shown == 0 {
        let fallback = if st.recommend_reroll {
            "本页无关 · 建议刷新商店"
        } else {
            "等待商店识别或手动补录"
        };
        draw_text_simple(
            dc,
            gfx,
            fallback,
            &f_sm,
            rect(pad + 2.0, 108.0, SHOP_STRIP_W - pad * 2.0 - 4.0, 16.0),
            if st.recommend_reroll { BRONZE_GOLD } else { TEXT_IRON },
        );
    }

    // Footer bar
    draw_line(dc, 1.0, SHOP_STRIP_H - 22.0, SHOP_STRIP_W - 1.0, SHOP_STRIP_H - 22.0, BRONZE_DARK, 0.8);
    let dot_col = if st.gsi_connected { WIN_POS } else { TEXT_IRON };
    fill_diamond(dc, gfx, pad + 4.0, SHOP_STRIP_H - 11.0, 2.5, dot_col);
    draw_text_simple(
        dc,
        gfx,
        if st.gsi_connected { "对局已连" } else { "等待对局" },
        &f_sm,
        rect(pad + 11.0, SHOP_STRIP_H - 20.0, 76.0, 18.0),
        TEXT_ASH,
    );
    hits.btn_rescan = rect(SHOP_STRIP_W - pad - 68.0, SHOP_STRIP_H - 19.0, 68.0, 15.0);
    draw_text_simple(dc, gfx, "Alt+R 重扫", &f_micro, hits.btn_rescan, BRONZE_GOLD);

    hits
}

/// Form B: Expanded 3-tab forged-iron panel (`460×600` DIP)
fn render_expanded_panel(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
) -> RpgUiHitMap {
    let mut hits = RpgUiHitMap::default();
    let pad = 12.0f32;
    let inner_w = EXPANDED_W - pad * 2.0;

    let frame = rect(0.5, 0.5, EXPANDED_W - 1.0, EXPANDED_H - 1.0);
    fill_chamfer_rect(dc, gfx, frame, 8.0, BG_OBSIDIAN);

    // Top bar chrome (0..34)
    fill_chamfer_rect(dc, gfx, rect(1.0, 1.0, EXPANDED_W - 2.0, 34.0), 8.0, BG_SLATE_1);
    fill_rect(dc, rect(1.0, 10.0, EXPANDED_W - 2.0, 24.5), BG_SLATE_1);
    fill_linear_gradient_v(
        dc,
        rect(8.0, 1.0, (EXPANDED_W - 16.0) * 0.5, 22.0),
        RADIANT_GLOW,
        rgba(62, 142, 99, 0.0),
    );
    fill_linear_gradient_v(
        dc,
        rect(8.0 + (EXPANDED_W - 16.0) * 0.5, 1.0, (EXPANDED_W - 16.0) * 0.5, 22.0),
        DIRE_GLOW,
        rgba(158, 50, 45, 0.0),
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
        13.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_body) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_center) = gfx.create_text_format(
        10.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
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
    let Ok(f_sm) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_right_bold) = gfx.create_text_format(
        12.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };

    // 1. Top Header Bar
    let emb = rect(pad, 10.0, 14.0, 14.0);
    fill_chamfer_rect(dc, gfx, emb, 3.0, BG_OBSIDIAN);
    stroke_chamfer_rect(dc, gfx, emb, 3.0, BRONZE_GOLD, 1.0);
    fill_diamond(dc, gfx, pad + 7.0, 17.0, 3.2, BRONZE_GOLD);
    draw_text_simple(dc, gfx, "FULCRUM", &f_brand, rect(pad + 18.0, 2.0, 74.0, 32.0), TEXT_IVORY);

    // Dual-mode toggle: BP | 狂欢
    hits.btn_app_bp = rect(pad + 94.0, 8.0, 25.0, 19.0);
    hits.btn_app_rpg = rect(pad + 119.0, 8.0, 33.0, 19.0);
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_app_bp,
        2.5,
        if hovered(hits.btn_app_bp, st.hover_pos) {
            BG_SLATE_HOVER
        } else {
            BG_OBSIDIAN
        },
    );
    stroke_chamfer_rect(dc, gfx, hits.btn_app_bp, 2.5, BRONZE_DARK, 0.8);
    draw_text_simple(dc, gfx, "BP", &f_micro, hits.btn_app_bp, TEXT_ASH);

    fill_chamfer_rect(dc, gfx, hits.btn_app_rpg, 2.5, BRONZE_WELL);
    stroke_chamfer_rect(dc, gfx, hits.btn_app_rpg, 2.5, BRONZE_GOLD, 0.8);
    draw_text_simple(dc, gfx, "狂欢", &f_micro, hits.btn_app_rpg, BRONZE_GOLD);

    // Live status pill
    let sync_r = rect(pad + 158.0, 8.0, 76.0, 19.0);
    fill_chamfer_rect(
        dc,
        gfx,
        sync_r,
        3.0,
        if st.gsi_connected { RADIANT_WELL } else { BG_SLATE_2 },
    );
    stroke_chamfer_rect(
        dc,
        gfx,
        sync_r,
        3.0,
        if st.gsi_connected { RADIANT } else { BRONZE_DARK },
        0.8,
    );
    fill_diamond(
        dc,
        gfx,
        sync_r.left + 9.0,
        sync_r.top + 9.5,
        2.8,
        if st.gsi_connected { WIN_POS } else { TEXT_IRON },
    );
    draw_text_simple(
        dc,
        gfx,
        if st.gsi_connected { "对局已连" } else { "等待对局" },
        &f_sm,
        rect(sync_r.left + 15.0, sync_r.top, 56.0, 19.0),
        if st.gsi_connected { WIN_POS } else { TEXT_ASH },
    );

    // Window controls (use ▴ instead of em-dash)
    let btn_y = 7.0;
    let btn_h = 21.0;
    hits.btn_close = rect(EXPANDED_W - pad - 22.0, btn_y, 22.0, btn_h);
    hits.btn_collapse = rect(EXPANDED_W - pad - 47.0, btn_y, 22.0, btn_h);
    hits.btn_clear = rect(EXPANDED_W - pad - 80.0, btn_y, 30.0, btn_h);
    hits.btn_pin = rect(EXPANDED_W - pad - 107.0, btn_y, 24.0, btn_h);
    hits.drag_bar = rect(0.0, 0.0, hits.btn_app_bp.left - 2.0, 34.0);

    let draw_hdr_btn = |r: D2D_RECT_F,
                        label: &str,
                        active: bool,
                        accent: D2D1_COLOR_F,
                        accent_bg: D2D1_COLOR_F| {
        let bg = if hovered(r, st.hover_pos) {
            BG_SLATE_HOVER
        } else if active {
            accent_bg
        } else {
            BG_OBSIDIAN
        };
        fill_chamfer_rect(dc, gfx, r, 2.5, bg);
        stroke_chamfer_rect(dc, gfx, r, 2.5, if active { accent } else { BRONZE_DARK }, 0.8);
        draw_text_simple(dc, gfx, label, &f_center, r, if active { accent } else { TEXT_ASH });
    };
    draw_hdr_btn(
        hits.btn_pin,
        if st.pinned_topmost { "顶" } else { "浮" },
        st.pinned_topmost,
        RADIANT,
        RADIANT_WELL,
    );
    draw_hdr_btn(hits.btn_clear, "新局", false, BRONZE_GOLD, BRONZE_WELL);
    draw_hdr_btn(hits.btn_collapse, "▴", false, BRONZE_GOLD, BRONZE_WELL);
    draw_hdr_btn(hits.btn_close, "×", false, DIRE, DIRE_WELL);

    // 2. Battle & Route Lock Header (40..108)
    let hdr_card = rect(pad, 40.0, inner_w, 64.0);
    fill_chamfer_rect(dc, gfx, hdr_card, 4.0, BG_SLATE_1);
    stroke_chamfer_rect(dc, gfx, hdr_card, 4.0, BRONZE_DARK, 1.0);

    // 16:9 Hero Portrait
    let pr = rect(pad + 8.0, 48.0, 76.0, 44.0);
    if let Some(hid) = st.tracker.hero_id {
        if !draw_hero_portrait(dc, gfx, hid, pr, false) {
            fill_rect(dc, pr, BG_EMPTY_SLOT);
        }
    } else {
        fill_rect(dc, pr, BG_EMPTY_SLOT);
        draw_text_simple(dc, gfx, "选人中", &f_micro, pr, TEXT_IRON);
    }
    stroke_rect(dc, pr, BRONZE_DIM, 1.0);

    let hero_name = st
        .tracker
        .hero_id
        .and_then(|id| st.catalog.hero(id))
        .map(|h| h.zh_name.as_str())
        .unwrap_or("等待英雄");
    draw_text_simple(dc, gfx, hero_name, &f_title, rect(pad + 92.0, 46.0, 96.0, 22.0), TEXT_IVORY);

    let diff_tag = if st.difficulty_tier >= 5 { "难五" } else { "常规" };
    let rnd_txt = format!("第 {} 回合 · {diff_tag}", st.tracker.round);
    let rnd_r = rect(pad + 184.0, 48.0, 92.0, 18.0);
    fill_chamfer_rect(dc, gfx, rnd_r, 2.5, BG_SLATE_2);
    stroke_chamfer_rect(dc, gfx, rnd_r, 2.5, BRONZE_DARK, 0.7);
    draw_text_simple(dc, gfx, &rnd_txt, &f_micro, rnd_r, TEXT_ASH);

    // Live gold plate
    let gold_txt = format!("{} 金", st.tracker.gold);
    draw_text_simple(
        dc,
        gfx,
        &gold_txt,
        &f_right_bold,
        rect(EXPANDED_W - pad - 96.0, 46.0, 88.0, 22.0),
        BRONZE_GOLD,
    );

    // Active locked archetype + lock/cycle buttons
    let active_arch = st
        .tracker
        .active_archetype_id()
        .and_then(|id| st.catalog.archetype(id));
    let arch_label = match active_arch {
        Some(a) => format!("已锁流派  {}", a.zh_name),
        None => "流派候选中".to_string(),
    };
    draw_text_simple(
        dc,
        gfx,
        &arch_label,
        &f_body,
        rect(pad + 92.0, 74.0, 210.0, 22.0),
        BRONZE_GOLD,
    );

    let pinned = st.tracker.is_manual_pinned();
    hits.btn_toggle_pin_route = rect(EXPANDED_W - pad - 102.0, 74.0, 46.0, 21.0);
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_toggle_pin_route,
        2.5,
        if pinned { BRONZE_WELL } else { BG_SLATE_2 },
    );
    stroke_chamfer_rect(
        dc,
        gfx,
        hits.btn_toggle_pin_route,
        2.5,
        if pinned { BRONZE_GOLD } else { BRONZE_DARK },
        0.8,
    );
    draw_text_simple(
        dc,
        gfx,
        if pinned { "已锁死" } else { "锁死" },
        &f_micro,
        hits.btn_toggle_pin_route,
        if pinned { BRONZE_GOLD } else { TEXT_ASH },
    );

    hits.btn_cycle_route = rect(EXPANDED_W - pad - 50.0, 74.0, 42.0, 21.0);
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_cycle_route,
        2.5,
        if hovered(hits.btn_cycle_route, st.hover_pos) {
            BG_SLATE_HOVER
        } else {
            BG_SLATE_2
        },
    );
    stroke_chamfer_rect(dc, gfx, hits.btn_cycle_route, 2.5, BRONZE_DIM, 0.8);
    draw_text_simple(dc, gfx, "换流", &f_micro, hits.btn_cycle_route, TEXT_IVORY);

    // Optional PivotSuggested banner (24px)
    let mut tab_y = 112.0f32;
    if let BuildLockState::PivotSuggested {
        ref target_id,
        delta_score,
        ..
    } = st.tracker.lock_state
    {
        let tgt_zh = st
            .catalog
            .archetype(target_id)
            .map(|a| a.zh_name.as_str())
            .unwrap_or("新流派");
        let pct = (delta_score * 100.0).round() as i32;
        let banner = rect(pad, 108.0, inner_w, 22.0);
        fill_chamfer_rect(dc, gfx, banner, 2.5, BRONZE_WELL);
        stroke_chamfer_rect(dc, gfx, banner, 2.5, BRONZE_GOLD, 0.8);
        draw_text_simple(
            dc,
            gfx,
            &format!("可换流 · {tgt_zh} +{pct}%"),
            &f_sm,
            rect(pad + 8.0, 108.0, 260.0, 22.0),
            BRONZE_GOLD,
        );

        hits.btn_accept_pivot = rect(EXPANDED_W - pad - 88.0, 110.0, 40.0, 18.0);
        fill_chamfer_rect(dc, gfx, hits.btn_accept_pivot, 2.0, RADIANT_WELL);
        stroke_chamfer_rect(dc, gfx, hits.btn_accept_pivot, 2.0, RADIANT, 0.8);
        draw_text_simple(dc, gfx, "切换", &f_micro, hits.btn_accept_pivot, WIN_POS);

        hits.btn_dismiss_pivot = rect(EXPANDED_W - pad - 44.0, 110.0, 40.0, 18.0);
        fill_chamfer_rect(dc, gfx, hits.btn_dismiss_pivot, 2.0, BG_SLATE_2);
        stroke_chamfer_rect(dc, gfx, hits.btn_dismiss_pivot, 2.0, BRONZE_DARK, 0.8);
        draw_text_simple(dc, gfx, "保持", &f_micro, hits.btn_dismiss_pivot, TEXT_ASH);

        tab_y = 136.0;
    }

    // 3. Three-tab forged switcher
    let tab_labels = ["构筑路线", "手动补录", "选人推荐"];
    let tab_w = (inner_w - 8.0) / 3.0;
    for (idx, lbl) in tab_labels.iter().enumerate() {
        let tx = pad + (tab_w + 4.0) * (idx as f32);
        let tr = rect(tx, tab_y, tab_w, 24.0);
        hits.tabs[idx] = tr;
        let active = matches!(
            (idx, st.active_tab),
            (0, RpgPanelTab::BuildRoute)
                | (1, RpgPanelTab::ManualEntry)
                | (2, RpgPanelTab::HeroPick)
        );
        fill_chamfer_rect(
            dc,
            gfx,
            tr,
            3.0,
            if active {
                BRONZE_WELL
            } else if hovered(tr, st.hover_pos) {
                BG_SLATE_HOVER
            } else {
                BG_SLATE_1
            },
        );
        stroke_chamfer_rect(
            dc,
            gfx,
            tr,
            3.0,
            if active { BRONZE_GOLD } else { BRONZE_DARK },
            0.9,
        );
        draw_text_simple(
            dc,
            gfx,
            lbl,
            &f_center,
            tr,
            if active { BRONZE_GOLD } else { TEXT_ASH },
        );
    }

    let content_top = tab_y + 30.0;
    let content_bottom = 566.0;

    // 4. Main Content Area
    match st.active_tab {
        RpgPanelTab::BuildRoute => {
            render_tab_build_route(
                dc,
                gfx,
                st,
                pad,
                inner_w,
                content_top,
                content_bottom,
                &f_title,
                &f_body,
                &f_sm,
                &f_micro,
                &f_right_bold,
            );
        }
        RpgPanelTab::ManualEntry => {
            render_tab_manual_entry(
                dc,
                gfx,
                st,
                &mut hits,
                pad,
                inner_w,
                content_top,
                content_bottom,
                &f_center,
                &f_body,
                &f_micro,
            );
        }
        RpgPanelTab::HeroPick => {
            render_tab_hero_pick(
                dc,
                gfx,
                st,
                &mut hits,
                pad,
                inner_w,
                content_top,
                content_bottom,
                &f_title,
                &f_center,
                &f_sm,
                &f_micro,
            );
        }
    }

    // 5. Footer bar (570..596)
    draw_line(dc, 1.0, 570.0, EXPANDED_W - 1.0, 570.0, BRONZE_DARK, 1.0);
    fill_diamond(
        dc,
        gfx,
        pad + 5.0,
        584.0,
        2.8,
        if st.gsi_connected { WIN_POS } else { TEXT_IRON },
    );
    draw_text_simple(
        dc,
        gfx,
        if st.gsi_connected { "对局已连" } else { "等待对局" },
        &f_sm,
        rect(pad + 12.0, 574.0, 62.0, 20.0),
        TEXT_ASH,
    );

    fill_diamond(
        dc,
        gfx,
        pad + 80.0,
        584.0,
        2.8,
        if st.vision_ready { BRONZE_GOLD } else { TEXT_IRON },
    );
    draw_text_simple(
        dc,
        gfx,
        if st.vision_ready { "识图就绪" } else { "识图待命" },
        &f_sm,
        rect(pad + 87.0, 574.0, 66.0, 20.0),
        TEXT_ASH,
    );

    if let Some(toast) = st.status_toast {
        draw_text_simple(
            dc,
            gfx,
            toast,
            &f_sm,
            rect(pad + 158.0, 574.0, 120.0, 20.0),
            BRONZE_GOLD,
        );
    }

    hits.btn_rescan = rect(EXPANDED_W - pad - 134.0, 575.0, 66.0, 18.0);
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_rescan,
        2.0,
        if hovered(hits.btn_rescan, st.hover_pos) {
            BG_SLATE_HOVER
        } else {
            BG_SLATE_2
        },
    );
    stroke_chamfer_rect(dc, gfx, hits.btn_rescan, 2.0, BRONZE_DARK, 0.7);
    draw_text_simple(dc, gfx, "Alt+R 重扫", &f_micro, hits.btn_rescan, TEXT_IVORY);

    hits.btn_refresh_rpg = rect(EXPANDED_W - pad - 62.0, 575.0, 62.0, 18.0);
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_refresh_rpg,
        2.0,
        if hovered(hits.btn_refresh_rpg, st.hover_pos) {
            BG_SLATE_HOVER
        } else {
            BG_SLATE_2
        },
    );
    stroke_chamfer_rect(dc, gfx, hits.btn_refresh_rpg, 2.0, BRONZE_DARK, 0.7);
    draw_text_simple(dc, gfx, "刷新数据", &f_micro, hits.btn_refresh_rpg, BRONZE_GOLD);

    stroke_chamfer_rect(dc, gfx, frame, 8.0, BRONZE_DIM, 1.0);
    hits
}

#[allow(clippy::too_many_arguments)]
fn render_tab_build_route(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    pad: f32,
    inner_w: f32,
    top: f32,
    bottom: f32,
    f_title: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_body: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sm: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_micro: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_right_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    let mut section_top = top;

    // Dual-insurance live recognition summary card (always visible in sidebar when Trio or Shop is detected)
    if st.live_scene == RpgScreenScene::TrioPopup && !st.trio_summary.is_empty() {
        let live_h = 54.0f32;
        let live_box = rect(pad, section_top, inner_w, live_h);
        fill_chamfer_rect(dc, gfx, live_box, 4.0, BG_SLATE_2);
        stroke_chamfer_rect(dc, gfx, live_box, 4.0, BRONZE_GOLD, 0.9);
        draw_text_simple(
            dc,
            gfx,
            "当前三选一建议",
            f_sm,
            rect(pad + 8.0, section_top + 3.0, 120.0, 15.0),
            BRONZE_GOLD,
        );
        let col_gap = 5.0f32;
        let col_w = (inner_w - 16.0 - col_gap * 2.0) / 3.0;
        for row in st.trio_summary.iter().take(3) {
            let ci = (row.slot_idx as usize).min(2);
            let cx = pad + 8.0 + (col_w + col_gap) * (ci as f32);
            let cr = rect(cx, section_top + 20.0, col_w, 28.0);
            let (bg, border, fg) = match row.rank {
                TrioRank::Primary => (BRONZE_WELL, BRONZE_GOLD, BRONZE_GOLD),
                TrioRank::Secondary => (BG_SLATE_1, BRONZE_DIM, TEXT_IVORY),
                TrioRank::Avoid => (DIRE_WELL, DIRE, WIN_NEG),
                TrioRank::Uncertain => (BG_EMPTY_SLOT, TEXT_IRON, TEXT_ASH),
            };
            fill_chamfer_rect(dc, gfx, cr, 2.5, bg);
            stroke_chamfer_rect(dc, gfx, cr, 2.5, border, 0.8);
            let pos = match ci {
                0 => "左",
                1 => "中",
                _ => "右",
            };
            let line1 = format!("{pos}·{} {}", row.badge_text, truncate_chars(&row.zh_name, 5));
            draw_text_simple(dc, gfx, &line1, f_micro, rect(cx + 2.0, section_top + 21.0, col_w - 4.0, 14.0), fg);
            draw_text_simple(
                dc,
                gfx,
                truncate_chars(&row.reason, 6).as_str(),
                f_micro,
                rect(cx + 2.0, section_top + 34.0, col_w - 4.0, 13.0),
                TEXT_ASH,
            );
        }
        section_top += live_h + 6.0;
    } else if matches!(st.live_scene, RpgScreenScene::Shop(_)) {
        let live_h = 42.0f32;
        let live_box = rect(pad, section_top, inner_w, live_h);
        fill_chamfer_rect(dc, gfx, live_box, 4.0, BG_SLATE_2);
        stroke_chamfer_rect(dc, gfx, live_box, 4.0, BRONZE_DIM, 0.9);
        draw_text_simple(
            dc,
            gfx,
            "当前商店建议",
            f_sm,
            rect(pad + 8.0, section_top + 3.0, 100.0, 15.0),
            BRONZE_GOLD,
        );
        let active_decs: Vec<&ShopDecision> = st
            .shop_decisions
            .iter()
            .filter(|d| {
                matches!(
                    d.action,
                    ShopAction::FinishNow | ShopAction::BuyOrder(_) | ShopAction::LockDeficit { .. }
                )
            })
            .take(3)
            .collect();
        if !active_decs.is_empty() {
            let gap = 5.0f32;
            let chip_w = (inner_w - 16.0 - gap * ((active_decs.len() - 1) as f32))
                / (active_decs.len() as f32);
            let f_chip = gfx.create_text_format(
                8.8,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                false,
            );
            for (ci, dec) in active_decs.iter().enumerate() {
                let cx = pad + 8.0 + (chip_w + gap) * (ci as f32);
                let cr = rect(cx, section_top + 20.0, chip_w, 18.0);
                let (bg, border, fg) = match dec.action {
                    ShopAction::FinishNow => (RADIANT_WELL, RADIANT, WIN_POS),
                    ShopAction::BuyOrder(_) => (BRONZE_WELL, BRONZE_GOLD, BRONZE_GOLD),
                    _ => (BG_SLATE_1, BRONZE_DIM, TEXT_IVORY),
                };
                fill_chamfer_rect(dc, gfx, cr, 2.0, bg);
                stroke_chamfer_rect(dc, gfx, cr, 2.0, border, 0.7);
                let item_def = dec
                    .target_item_id
                    .as_deref()
                    .and_then(|tid| st.catalog.item(tid));
                let ir = rect(cx + 3.0, section_top + 23.0, 16.0, 12.0);
                draw_rpg_icon_with_fallback(dc, gfx, item_def.map(|d| d.icon_id), ir, border);
                let label = if let Some(d) = item_def {
                    format!("{} {}", dec.badge_text, truncate_chars(&d.zh_name, 5))
                } else {
                    format!("{} {}", dec.badge_text, truncate_chars(&dec.reason, 5))
                };
                if let Ok(ref fmt) = f_chip {
                    draw_text_simple(
                        dc,
                        gfx,
                        &label,
                        fmt,
                        rect(cx + 22.0, section_top + 20.0, (chip_w - 25.0).max(20.0), 18.0),
                        fg,
                    );
                }
            }
        } else {
            let summary_txt = if st.recommend_reroll {
                "本页无关 · 建议点击刷新商店"
            } else {
                "已识别商店 · 暂无锁定路线缺件"
            };
            draw_text_simple(
                dc,
                gfx,
                summary_txt,
                f_sm,
                rect(pad + 8.0, section_top + 20.0, inner_w - 16.0, 16.0),
                if st.recommend_reroll { BRONZE_GOLD } else { TEXT_IVORY },
            );
        }
        section_top += live_h + 6.0;
    }

    draw_text_simple(dc, gfx, "目标古董与核心出装", f_sm, rect(pad, section_top, 160.0, 16.0), TEXT_ASH);
    draw_text_simple(
        dc,
        gfx,
        "按当前背包实时算差价",
        f_sm,
        rect(EXPANDED_W - pad - 130.0, section_top, 130.0, 16.0),
        TEXT_IRON,
    );

    let active_arch = st
        .tracker
        .active_archetype_id()
        .and_then(|id| st.catalog.archetype(id));

    let skill_bar_h = 86.0f32;
    let sk_y = bottom - skill_bar_h - 2.0;
    let items_limit_y = sk_y - 10.0;

    if let Some(arch) = active_arch {
        let mut owned = RpgCatalogDb::owned_multiset(&st.tracker.owned_items);
        let cards_start_y = section_top + 20.0;
        let card_count = arch.target_items.len().min(4);
        let card_h = 66.0f32;
        let card_gap = if card_count > 1 {
            let avail = items_limit_y - cards_start_y;
            ((avail - card_h * (card_count as f32)) / ((card_count - 1) as f32)).clamp(6.0, 11.0)
        } else {
            8.0
        };

        let mut y = cards_start_y;
        for tid in arch.target_items.iter().take(4) {
            if y + card_h > items_limit_y + 1.0 {
                break;
            }
            let prog = st.catalog.compute_recipe_progress(tid, &mut owned);
            let item_def = st.catalog.item(tid);
            let zh_name = item_def.map(|d| d.zh_name.as_str()).unwrap_or("核心装备");
            let is_antique = item_def.map(|d| d.is_antique).unwrap_or(false);
            let short_tag = item_def.map(|d| d.short_tag.as_str()).unwrap_or("核心配件");

            let card_r = rect(pad, y, inner_w, card_h);
            let is_ready = !prog.owned_target && prog.remaining_gold == 0;
            fill_chamfer_rect(
                dc,
                gfx,
                card_r,
                4.0,
                if prog.owned_target || is_ready {
                    RADIANT_WELL
                } else {
                    BG_SLATE_1
                },
            );
            stroke_chamfer_rect(
                dc,
                gfx,
                card_r,
                4.0,
                if prog.owned_target || is_ready {
                    RADIANT
                } else if is_antique {
                    BRONZE_GOLD
                } else {
                    BRONZE_DARK
                },
                0.9,
            );

            // Item icon
            let ir = rect(pad + 8.0, y + 8.0, 32.0, 24.0);
            draw_rpg_icon_with_fallback(dc, gfx, item_def.map(|d| d.icon_id), ir, BRONZE_DIM);

            // Name + antique/tag badge
            draw_text_simple(
                dc,
                gfx,
                truncate_chars(zh_name, 8).as_str(),
                f_title,
                rect(pad + 46.0, y + 7.0, 120.0, 22.0),
                TEXT_IVORY,
            );
            let tag_x = pad + 156.0;
            if is_antique {
                let ant_r = rect(tag_x, y + 10.0, 34.0, 16.0);
                fill_chamfer_rect(dc, gfx, ant_r, 2.0, BRONZE_WELL);
                stroke_chamfer_rect(dc, gfx, ant_r, 2.0, BRONZE_GOLD, 0.7);
                draw_text_simple(dc, gfx, "古董", f_micro, ant_r, BRONZE_GOLD);
            }
            let st_r = rect(if is_antique { tag_x + 38.0 } else { tag_x }, y + 10.0, 62.0, 16.0);
            fill_chamfer_rect(dc, gfx, st_r, 2.0, BG_SLATE_2);
            draw_text_simple(dc, gfx, short_tag, f_micro, st_r, TEXT_ASH);

            // Right deficit text
            let status_txt = if prog.owned_target {
                "已拥有".to_string()
            } else {
                format_deficit_text(prog.remaining_gold)
            };
            let status_col = if prog.owned_target || is_ready {
                WIN_POS
            } else {
                TEXT_IVORY
            };
            draw_text_simple(
                dc,
                gfx,
                &status_txt,
                f_right_bold,
                rect(EXPANDED_W - pad - 104.0, y + 7.0, 96.0, 22.0),
                status_col,
            );

            // Recipe component pills row: dynamically distribute full row width across N (1..=4) pills,
            // each rendering the component's real 4:3 icon on the left (with bronze rune fallback)
            // followed by compact name + right-aligned price so neither icon nor price is clipped.
            let mut pills: Vec<(bool, Option<u16>, String, u32)> = Vec::with_capacity(4);
            for oc in &prog.owned_components {
                if pills.len() >= 4 {
                    break;
                }
                let (icon_id, cname) = st
                    .catalog
                    .item(oc)
                    .map(|d| (Some(d.icon_id), d.zh_name.clone()))
                    .unwrap_or_else(|| (None, "配件".into()));
                pills.push((true, icon_id, cname, 0));
            }
            for mc in &prog.missing_components {
                if pills.len() >= 4 {
                    break;
                }
                let (icon_id, cname, ccost) = st
                    .catalog
                    .item(mc)
                    .map(|d| (Some(d.icon_id), d.zh_name.clone(), d.cost))
                    .unwrap_or_else(|| (None, "配件".into(), 0));
                pills.push((false, icon_id, cname, ccost));
            }

            let py = y + 38.0;
            let row_w = inner_w - 16.0;
            if !pills.is_empty() {
                let n = pills.len();
                let gap = 5.0f32;
                let pill_w = (row_w - gap * ((n - 1) as f32)) / (n as f32);
                let (icon_w, icon_h) = if n <= 3 { (18.0f32, 14.0f32) } else { (16.0f32, 13.0f32) };
                let f_pill_name = gfx.create_text_format(
                    if n <= 3 { 9.0 } else { 8.4 },
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                );
                let f_pill_price = gfx.create_text_format(
                    if n <= 3 { 8.8 } else { 8.2 },
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                );
                for (p_idx, (is_owned, icon_id, cname, ccost)) in pills.iter().enumerate() {
                    let px = pad + 8.0 + (pill_w + gap) * (p_idx as f32);
                    let pr = rect(px, py, pill_w, 20.0);
                    let icon_r = rect(px + 3.0, py + (20.0 - icon_h) * 0.5, icon_w, icon_h);
                    let name_x = px + 3.0 + icon_w + 3.5;

                    if *is_owned {
                        fill_chamfer_rect(dc, gfx, pr, 2.0, RADIANT_WELL);
                        stroke_chamfer_rect(dc, gfx, pr, 2.0, RADIANT, 0.7);
                        draw_rpg_icon_with_fallback(dc, gfx, *icon_id, icon_r, RADIANT);
                        let name_w = (px + pill_w - name_x - 3.0).max(18.0);
                        let char_px = if n <= 3 { 9.2 } else { 8.6 };
                        let max_chars = (((name_w - 11.0) / char_px).floor() as usize).max(2);
                        let disp = if cname.chars().count() > max_chars {
                            truncate_chars(cname, max_chars)
                        } else {
                            cname.clone()
                        };
                        if let Ok(ref fmt) = f_pill_name {
                            draw_text_simple(
                                dc,
                                gfx,
                                &format!("✓{disp}"),
                                fmt,
                                rect(name_x, py, name_w, 20.0),
                                WIN_POS,
                            );
                        }
                    } else {
                        fill_chamfer_rect(dc, gfx, pr, 2.0, BG_EMPTY_SLOT);
                        stroke_chamfer_rect(dc, gfx, pr, 2.0, BRONZE_DARK, 0.7);
                        draw_rpg_icon_with_fallback(dc, gfx, *icon_id, icon_r, BRONZE_DIM);
                        let price_txt = if *ccost > 0 {
                            ccost.to_string()
                        } else {
                            String::new()
                        };
                        let price_w = if price_txt.is_empty() {
                            0.0
                        } else if *ccost >= 1000 {
                            27.0
                        } else {
                            22.0
                        };
                        let name_w = (px + pill_w - name_x - price_w - 4.0).max(16.0);
                        let char_px = if n <= 3 { 9.2 } else { 8.6 };
                        let max_chars = ((name_w / char_px).floor() as usize).max(2);
                        let disp = if cname.chars().count() > max_chars {
                            truncate_chars(cname, max_chars)
                        } else {
                            cname.clone()
                        };
                        if let Ok(ref fmt) = f_pill_name {
                            draw_text_simple(
                                dc,
                                gfx,
                                &disp,
                                fmt,
                                rect(name_x, py, name_w, 20.0),
                                TEXT_IVORY,
                            );
                        }
                        if !price_txt.is_empty() {
                            if let Ok(ref fmt_p) = f_pill_price {
                                draw_text_simple(
                                    dc,
                                    gfx,
                                    &price_txt,
                                    fmt_p,
                                    rect(px + pill_w - price_w - 3.0, py, price_w, 20.0),
                                    BRONZE_GOLD,
                                );
                            }
                        }
                    }
                }
            } else if !prog.owned_target {
                let pr = rect(pad + 8.0, py, row_w, 20.0);
                fill_chamfer_rect(dc, gfx, pr, 2.0, BG_EMPTY_SLOT);
                stroke_chamfer_rect(dc, gfx, pr, 2.0, BRONZE_DARK, 0.7);
                draw_text_simple(
                    dc,
                    gfx,
                    &format!("直购 {} 金", prog.total_cost),
                    f_micro,
                    pr,
                    TEXT_ASH,
                );
            }

            y += card_h + card_gap;
        }

        // Bottom Skill Order Bar
        let sk_box = rect(pad, sk_y, inner_w, skill_bar_h);
        fill_chamfer_rect(dc, gfx, sk_box, 4.0, BG_SLATE_1);
        stroke_chamfer_rect(dc, gfx, sk_box, 4.0, BRONZE_DARK, 0.9);

        draw_text_simple(
            dc,
            gfx,
            "技能加点顺序",
            f_sm,
            rect(pad + 8.0, sk_y + 6.0, 110.0, 16.0),
            TEXT_ASH,
        );
        draw_text_simple(
            dc,
            gfx,
            &arch.skill_summary,
            f_sm,
            rect(EXPANDED_W - pad - 150.0, sk_y + 6.0, 142.0, 16.0),
            BRONZE_GOLD,
        );

        let next_slot = st.tracker.next_skill_slot(st.catalog);
        let slot_labels = ["1 键技能", "2 键技能", "3 键技能", "大招"];
        let box_w = (inner_w - 28.0) / 4.0;
        for s_idx in 0u8..4 {
            let bx = pad + 8.0 + (box_w + 4.0) * (s_idx as f32);
            let br = rect(bx, sk_y + 27.0, box_w, 50.0);
            let is_next = next_slot == Some(s_idx);
            fill_chamfer_rect(
                dc,
                gfx,
                br,
                3.0,
                if is_next { BRONZE_WELL } else { BG_SLATE_2 },
            );
            stroke_chamfer_rect(
                dc,
                gfx,
                br,
                3.0,
                if is_next { BRONZE_GOLD } else { BRONZE_DARK },
                if is_next { 1.3 } else { 0.8 },
            );
            draw_text_simple(
                dc,
                gfx,
                slot_labels[s_idx as usize],
                f_micro,
                rect(bx, sk_y + 31.0, box_w, 16.0),
                if is_next { BRONZE_GOLD } else { TEXT_IVORY },
            );
            let cur_lvl = st
                .tracker
                .abilities
                .iter()
                .find(|a| a.slot_idx == s_idx)
                .map(|a| a.level)
                .unwrap_or(0);
            let sub = if is_next {
                "下级点它".to_string()
            } else {
                format!("当前 {cur_lvl} 级")
            };
            draw_text_simple(
                dc,
                gfx,
                &sub,
                f_micro,
                rect(bx, sk_y + 50.0, box_w, 16.0),
                if is_next { WIN_POS } else { TEXT_ASH },
            );
        }
    } else {
        draw_text_simple(
            dc,
            gfx,
            "进入暗黑狂欢对局或前往选人推荐选择英雄",
            f_body,
            rect(pad, top + 40.0, inner_w, 28.0),
            TEXT_ASH,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_tab_manual_entry(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    hits: &mut RpgUiHitMap,
    pad: f32,
    inner_w: f32,
    top: f32,
    bottom: f32,
    f_center: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_body: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_micro: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    // Category pills: 纪念品 | 强化
    hits.btn_manual_cat_souv = rect(pad, top, 88.0, 22.0);
    hits.btn_manual_cat_affix = rect(pad + 94.0, top, 88.0, 22.0);
    let is_souv = st.manual_cat == ManualCategory::Souvenir;

    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_manual_cat_souv,
        2.5,
        if is_souv { BRONZE_WELL } else { BG_SLATE_1 },
    );
    stroke_chamfer_rect(
        dc,
        gfx,
        hits.btn_manual_cat_souv,
        2.5,
        if is_souv { BRONZE_GOLD } else { BRONZE_DARK },
        0.8,
    );
    draw_text_simple(
        dc,
        gfx,
        "纪念品补录",
        f_center,
        hits.btn_manual_cat_souv,
        if is_souv { BRONZE_GOLD } else { TEXT_ASH },
    );

    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_manual_cat_affix,
        2.5,
        if !is_souv { BRONZE_WELL } else { BG_SLATE_1 },
    );
    stroke_chamfer_rect(
        dc,
        gfx,
        hits.btn_manual_cat_affix,
        2.5,
        if !is_souv { BRONZE_GOLD } else { BRONZE_DARK },
        0.8,
    );
    draw_text_simple(
        dc,
        gfx,
        "强化补录",
        f_center,
        hits.btn_manual_cat_affix,
        if !is_souv { BRONZE_GOLD } else { TEXT_ASH },
    );

    let mut y = top + 30.0;
    let col_w = (inner_w - 6.0) * 0.5;
    let row_h = 34.0;
    let max_rows = ((bottom - y) / (row_h + 4.0)).floor().max(1.0) as usize;
    let max_items = max_rows * 2;

    if is_souv {
        let mut list: Vec<_> = st
            .catalog
            .catalog
            .souvenirs
            .iter()
            .filter(|s| s.hero_id.is_none() || s.hero_id == st.tracker.hero_id)
            .collect();
        list.sort_by(|a, b| {
            b.hero_id
                .is_some()
                .cmp(&a.hero_id.is_some())
                .then_with(|| {
                    b.d5_winrate
                        .partial_cmp(&a.d5_winrate)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });
        for (idx, s) in list.into_iter().take(max_items).enumerate() {
            let col = idx % 2;
            let row = idx / 2;
            let x = pad + (col as f32) * (col_w + 6.0);
            let ry = y + (row as f32) * (row_h + 4.0);
            let r = rect(x, ry, col_w, row_h);
            let owned = st.tracker.owned_souvenirs.contains(&s.souvenir_id);
            fill_chamfer_rect(
                dc,
                gfx,
                r,
                3.0,
                if owned {
                    RADIANT_WELL
                } else if hovered(r, st.hover_pos) {
                    BG_SLATE_HOVER
                } else {
                    BG_SLATE_1
                },
            );
            stroke_chamfer_rect(
                dc,
                gfx,
                r,
                3.0,
                if owned { RADIANT } else { BRONZE_DARK },
                0.8,
            );
            draw_text_simple(
                dc,
                gfx,
                &truncate_chars(&s.zh_name, 8),
                f_body,
                rect(x + 8.0, ry + 2.0, col_w - 64.0, row_h - 4.0),
                if owned { WIN_POS } else { TEXT_IVORY },
            );
            draw_text_simple(
                dc,
                gfx,
                if owned { "已选" } else { &s.short_tag },
                f_micro,
                rect(x + col_w - 56.0, ry + 4.0, 50.0, row_h - 8.0),
                if owned { WIN_POS } else { TEXT_ASH },
            );
            hits.manual_items
                .push((r, s.souvenir_id.clone(), ManualCategory::Souvenir));
        }
    } else {
        for (idx, a) in st.catalog.catalog.affixes.iter().take(max_items).enumerate() {
            let col = idx % 2;
            let row = idx / 2;
            let x = pad + (col as f32) * (col_w + 6.0);
            let ry = y + (row as f32) * (row_h + 4.0);
            let r = rect(x, ry, col_w, row_h);
            let owned = st.tracker.owned_affixes.contains(&a.affix_id);
            fill_chamfer_rect(
                dc,
                gfx,
                r,
                3.0,
                if owned {
                    RADIANT_WELL
                } else if hovered(r, st.hover_pos) {
                    BG_SLATE_HOVER
                } else {
                    BG_SLATE_1
                },
            );
            stroke_chamfer_rect(
                dc,
                gfx,
                r,
                3.0,
                if owned { RADIANT } else { BRONZE_DARK },
                0.8,
            );
            draw_text_simple(
                dc,
                gfx,
                &truncate_chars(&a.zh_name, 8),
                f_body,
                rect(x + 8.0, ry + 2.0, col_w - 64.0, row_h - 4.0),
                if owned { WIN_POS } else { TEXT_IVORY },
            );
            draw_text_simple(
                dc,
                gfx,
                if owned { "已选" } else { &a.short_tag },
                f_micro,
                rect(x + col_w - 56.0, ry + 4.0, 50.0, row_h - 8.0),
                if owned { WIN_POS } else { TEXT_ASH },
            );
            hits.manual_items
                .push((r, a.affix_id.clone(), ManualCategory::Affix));
        }
    }
    let _ = &mut y;
}

#[allow(clippy::too_many_arguments)]
fn render_tab_hero_pick(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &RpgUiRenderState<'_>,
    hits: &mut RpgUiHitMap,
    pad: f32,
    inner_w: f32,
    top: f32,
    _bottom: f32,
    f_title: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_center: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sm: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_micro: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    // Filter controls
    hits.btn_only_unlocked = rect(pad, top, 102.0, 22.0);
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_only_unlocked,
        2.5,
        if st.only_unlocked { BRONZE_WELL } else { BG_SLATE_1 },
    );
    stroke_chamfer_rect(
        dc,
        gfx,
        hits.btn_only_unlocked,
        2.5,
        if st.only_unlocked { BRONZE_GOLD } else { BRONZE_DARK },
        0.8,
    );
    draw_text_simple(
        dc,
        gfx,
        if st.only_unlocked { "✓ 只看已解锁" } else { "全部英雄池" },
        f_micro,
        hits.btn_only_unlocked,
        if st.only_unlocked { BRONZE_GOLD } else { TEXT_ASH },
    );

    hits.btn_difficulty_toggle = rect(pad + 108.0, top, 104.0, 22.0);
    fill_chamfer_rect(dc, gfx, hits.btn_difficulty_toggle, 2.5, BG_SLATE_1);
    stroke_chamfer_rect(dc, gfx, hits.btn_difficulty_toggle, 2.5, BRONZE_DARK, 0.8);
    draw_text_simple(
        dc,
        gfx,
        if st.difficulty_tier >= 5 { "难五及以上" } else { "难一至难四" },
        f_micro,
        hits.btn_difficulty_toggle,
        TEXT_IVORY,
    );

    // Top 3 Recommended Heroes (72x40 16:9 portrait rows)
    let empty_set = HashSet::new();
    let filter_set = if st.only_unlocked {
        st.unlocked_heroes
    } else {
        &empty_set
    };
    let recs = recommend_rpg_heroes(st.catalog, filter_set, st.chosen_allies, st.difficulty_tier, 3);

    let mut y = top + 30.0;
    for (idx, rec) in recs.iter().enumerate() {
        let row_r = rect(pad, y, inner_w, 50.0);
        let is_top = idx == 0;
        fill_chamfer_rect(
            dc,
            gfx,
            row_r,
            4.0,
            if hovered(row_r, st.hover_pos) {
                BG_SLATE_HOVER
            } else if is_top {
                BG_SLATE_2
            } else {
                BG_SLATE_1
            },
        );
        stroke_chamfer_rect(
            dc,
            gfx,
            row_r,
            4.0,
            if is_top { BRONZE_GOLD } else { BRONZE_DARK },
            if is_top { 1.1 } else { 0.8 },
        );

        let pr = rect(pad + 6.0, y + 5.0, 72.0, 40.0);
        if !draw_hero_portrait(dc, gfx, rec.hero_id, pr, false) {
            fill_rect(dc, pr, BG_EMPTY_SLOT);
        }
        stroke_rect(dc, pr, if is_top { BRONZE_GOLD } else { BRONZE_DIM }, 0.9);

        draw_text_simple(
            dc,
            gfx,
            &rec.zh_name,
            f_title,
            rect(pad + 86.0, y + 6.0, 120.0, 20.0),
            TEXT_IVORY,
        );

        let badge_r = rect(pad + 86.0, y + 28.0, 38.0, 16.0);
        fill_chamfer_rect(
            dc,
            gfx,
            badge_r,
            2.0,
            if is_top { BRONZE_WELL } else { BG_SLATE_2 },
        );
        stroke_chamfer_rect(
            dc,
            gfx,
            badge_r,
            2.0,
            if is_top { BRONZE_GOLD } else { BRONZE_DARK },
            0.7,
        );
        draw_text_simple(
            dc,
            gfx,
            &rec.badge,
            f_micro,
            badge_r,
            if is_top { BRONZE_GOLD } else { TEXT_ASH },
        );

        draw_text_simple(
            dc,
            gfx,
            &rec.short_reason,
            f_sm,
            rect(pad + 130.0, y + 26.0, 150.0, 20.0),
            TEXT_ASH,
        );

        let wr_pct = (rec.d5_winrate * 100.0).round() as i32;
        draw_text_simple(
            dc,
            gfx,
            &format!("{wr_pct}%"),
            f_center,
            rect(EXPANDED_W - pad - 52.0, y + 12.0, 46.0, 26.0),
            if is_top { WIN_POS } else { BRONZE_GOLD },
        );

        hits.pick_rec_rows.push((row_r, rec.hero_id));
        y += 56.0;
    }

    // Unlocked Hero Quick Toggle Grid (compact 5-col grid)
    y += 6.0;
    draw_text_simple(
        dc,
        gfx,
        "已解锁英雄勾选（点击切换）",
        f_sm,
        rect(pad, y, inner_w, 16.0),
        TEXT_ASH,
    );
    y += 20.0;
    let cols = 5usize;
    let cell_w = (inner_w - (cols as f32 - 1.0) * 4.0) / (cols as f32);
    let cell_h = 22.0f32;
    for (idx, h) in st.catalog.catalog.heroes.iter().take(31).enumerate() {
        let c = idx % cols;
        let r_idx = idx / cols;
        let cx = pad + (c as f32) * (cell_w + 4.0);
        let cy = y + (r_idx as f32) * (cell_h + 3.0);
        if cy + cell_h > 562.0 {
            break;
        }
        let cr = rect(cx, cy, cell_w, cell_h);
        let is_unlk = st.unlocked_heroes.contains(&h.hero_id);
        fill_chamfer_rect(
            dc,
            gfx,
            cr,
            2.0,
            if is_unlk { RADIANT_WELL } else { BG_SLATE_1 },
        );
        stroke_chamfer_rect(
            dc,
            gfx,
            cr,
            2.0,
            if is_unlk { RADIANT } else { BRONZE_DARK },
            0.7,
        );
        draw_text_simple(
            dc,
            gfx,
            &truncate_chars(&h.zh_name, 4),
            f_micro,
            cr,
            if is_unlk { WIN_POS } else { TEXT_IRON },
        );
        hits.unlocked_hero_cells.push((cr, h.hero_id));
    }
}
