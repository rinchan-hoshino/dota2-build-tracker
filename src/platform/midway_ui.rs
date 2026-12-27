//! Window 2: Mode 2 (Midway of Madness) side panel rendered inside Fulcrum's
//! 460×600 Forged-Iron main window (plus 184×32 ultra-minimal collapsed strip).
//! Shares 100% of theme tokens, top bar, collapsed strip, settings popover, segmented bars,
//! chips, interactive scrollbar, and footer with Mode 1 via `crate::platform::ui_chrome`.

use crate::core::midway::data::{ItemCategory, MidwayDb};
use crate::core::midway::models_sync::ModelSyncStatus;
use crate::core::midway::recipe::CraftNode;
use crate::core::midway::recommend::{
    format_win_points, item_matches_other_category, rounded_win_points_tenths, ItemBucket,
    OtherCategory, RecommendedItem,
};
use crate::core::midway::shop::StabilityState;
use crate::core::midway::{search_midway_heroes, MidwaySession};
use crate::core::model::{AppMode, HeroDb, OpacityPreset};
use crate::core::ui_nav::{
    ScrollbarDragState, ScrollbarGeometry, SettingsPopoverLayout, TopBarLayout,
};
use crate::core::updater::UpdateState;
use crate::platform::d2d::{
    draw_hero_portrait, draw_item_icon, draw_text_simple, fill_chamfer_rect, fill_rect, rgba,
    stroke_chamfer_rect, stroke_rect, GraphicsEngine,
};
use crate::platform::ui_chrome::{
    self, hovered, rect, theme::*, truncate_chars, with_alpha, TopBarProps, EXPANDED_W, FOOTER_Y,
};
use std::collections::HashSet;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
};

const PAD: f32 = 12.0;
const INNER_W: f32 = EXPANDED_W - PAD * 2.0; // 436.0
const CONTENT_W: f32 = 432.0; // x = 12..444 (leaves room for interactive scrollbar)
const COL_W: f32 = 212.0;
const COL_GUTTER: f32 = 8.0;
const LEFT_COL_X: f32 = PAD;
const RIGHT_COL_X: f32 = PAD + COL_W + COL_GUTTER; // 232.0
const CARD_H: f32 = 42.0;
const CARD_GAP: f32 = 4.0;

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
    pub settings_popover: Option<SettingsPopoverLayout>,
    pub hero_selector_rect: D2D_RECT_F,
    pub btn_back_to_picks: D2D_RECT_F,
    pub hero_picker_rect: D2D_RECT_F,
    pub hero_picker_cells: Vec<(D2D_RECT_F, String)>,
    pub hero_pick_cards: Vec<(D2D_RECT_F, String)>,
    pub caret_pos: (f32, f32),
    pub btn_toggle_other: D2D_RECT_F,
    pub archetype_btns: Vec<(D2D_RECT_F, String)>,
    pub switch_hint_accept_rect: Option<D2D_RECT_F>,
    pub switch_hint_dismiss_rect: Option<D2D_RECT_F>,
    pub other_cat_btns: Vec<(D2D_RECT_F, OtherCategory)>,
    pub item_hits: Vec<MidwayItemHit>,
    pub scroll_viewport: D2D_RECT_F,
    pub scrollbar: ScrollbarGeometry,
    pub max_scroll: f32,
}

pub struct MidwayRenderState<'a> {
    pub hero_db: &'a HeroDb,
    pub db: &'a MidwayDb,
    pub session: &'a MidwaySession,
    pub collapsed: bool,
    pub pinned_topmost: bool,
    pub click_through: bool,
    pub settings_open: bool,
    pub combat_auto_collapse: bool,
    pub hotkey_label: &'a str,
    pub model_sync_status: ModelSyncStatus,
    pub opacity_preset: OpacityPreset,
    pub gsi_connected: bool,
    pub hero_picker_open: bool,
    pub hero_picker_query: &'a str,
    pub ime_comp: &'a str,
    pub scroll_y: f32,
    pub scrollbar_drag: ScrollbarDragState,
    pub update_state: &'a UpdateState,
    pub hover_pos: Option<(f32, f32)>,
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
    let alpha = st.opacity_preset.surface_alphas(st.click_through);
    let guide = st.session.active_guide_zh(st.db);
    if !guide.trim().is_empty() {
        let hero_zh = st
            .db
            .hero(&st.session.hero_npc)
            .map(|h| h.zh.as_str())
            .unwrap_or(&st.session.hero_npc);
        let arch_zh = st.session.active_archetype_name_zh(st.db);
        hits.top_bar = ui_chrome::render_midway_collapsed_strip(
            dc,
            gfx,
            hero_zh,
            arch_zh,
            guide,
            st.click_through,
            alpha,
            st.hover_pos,
        );
    } else {
        hits.top_bar =
            ui_chrome::render_collapsed_strip(dc, gfx, st.click_through, alpha, st.hover_pos);
    }
    hits
}

fn draw_hero_portrait_or_monogram(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    hero_db: &HeroDb,
    npc: &str,
    zh: &str,
    short: &str,
    r: D2D_RECT_F,
) {
    let drawn = hero_db
        .hero_id_by_npc(npc)
        .is_some_and(|hid| draw_hero_portrait(dc, gfx, hid, r, false));
    if !drawn {
        ui_chrome::draw_hero_monogram(dc, gfx, r, zh, short);
    } else {
        stroke_rect(dc, r, BRONZE_DIM, 0.9);
    }
}

fn render_midway_expanded(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &MidwayRenderState<'_>,
) -> MidwayUiHitMap {
    let mut hits = MidwayUiHitMap::default();
    let alpha = st.opacity_preset.surface_alphas(st.click_through);
    let bg_slate_1 = with_alpha(BG_SLATE_1, alpha.card_alpha);
    let bg_slate_2 = with_alpha(BG_SLATE_2, alpha.card_alpha);
    let bg_slate_hover = with_alpha(BG_SLATE_HOVER, alpha.card_alpha);
    let bronze_well = with_alpha(BRONZE_WELL, alpha.well_alpha);
    let antique_well = with_alpha(ANTIQUE_WELL, alpha.well_alpha);
    let teal_well = with_alpha(TEAL_WELL, alpha.well_alpha);

    // 0. Unified Forged-Iron window shell
    ui_chrome::draw_window_shell(dc, gfx, alpha);

    // 1. Unified Pixel-Identical Top Bar (`ui_chrome::render_top_bar`)
    let (sync_lbl, sync_dot, sync_fg, sync_bg, sync_bdr) =
        if st.model_sync_status == ModelSyncStatus::Syncing {
            ("同步模型", BRONZE_GOLD, BRONZE_GOLD, BRONZE_WELL, BRONZE_DIM)
        } else {
            match st.session.stabilizer.state {
                StabilityState::Locked => {
                    ("商店锁定", TEAL_ACCENT, TEAL_ACCENT, TEAL_WELL, TEAL_ACCENT)
                }
                StabilityState::Scanning | StabilityState::Unstable => {
                    ("商店识别", BRONZE_GOLD, BRONZE_GOLD, BRONZE_WELL, BRONZE_DIM)
                }
                StabilityState::Idle => {
                    if st.gsi_connected {
                        ("迷乱同步", WIN_POS, WIN_POS, RADIANT_WELL, RADIANT)
                    } else {
                        ("迷乱待机", TEXT_IRON, TEXT_ASH, BG_SLATE_2, BRONZE_DARK)
                    }
                }
            }
        };
    hits.top_bar = ui_chrome::render_top_bar(
        dc,
        gfx,
        &TopBarProps {
            app_mode: AppMode::Midway,
            status_label: sync_lbl,
            status_dot: sync_dot,
            status_fg: sync_fg,
            status_bg: sync_bg,
            status_bdr: sync_bdr,
            update_state: st.update_state,
            click_through: st.click_through,
            pinned_topmost: st.pinned_topmost,
            settings_open: st.settings_open,
            alpha,
            hover_pos: st.hover_pos,
        },
    );

    let Ok(f_hero) = gfx.create_text_format(
        13.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_card_title) = gfx.create_text_format(
        11.2,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_body) = gfx.create_text_format(
        10.2,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_sm) = gfx.create_text_format(
        9.6,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_sm_bold) = gfx.create_text_format(
        9.8,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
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
    let Ok(f_right) = gfx.create_text_format(
        9.8,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_gold) = gfx.create_text_format(
        11.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_star) = gfx.create_text_format(
        12.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };

    // 2. Compact Hero Strip (`y = 40..74`, `h = 34.0`) — ZERO manual souvenir / aura debug toggles!
    let hero_sel_r = rect(PAD, 42.0, 224.0, 30.0);
    hits.hero_selector_rect = hero_sel_r;
    let sel_hov = hovered(hero_sel_r, st.hover_pos);
    let sel_bg = if st.hero_picker_open {
        bronze_well
    } else if sel_hov {
        bg_slate_hover
    } else {
        bg_slate_1
    };
    let sel_bdr = if st.hero_picker_open || sel_hov {
        BRONZE_GOLD
    } else {
        BRONZE_DARK
    };
    fill_chamfer_rect(dc, gfx, hero_sel_r, 3.5, sel_bg);
    stroke_chamfer_rect(dc, gfx, hero_sel_r, 3.5, sel_bdr, 0.9);

    let hero_info = st.db.hero(&st.session.hero_npc);
    let hero_zh = hero_info
        .map(|h| h.zh.as_str())
        .unwrap_or(&st.session.hero_npc);
    let hero_short = hero_info.map(|h| h.short.as_str()).unwrap_or("hero");

    let hero_port_r = rect(hero_sel_r.left + 4.0, hero_sel_r.top + 1.5, 48.0, 27.0);
    draw_hero_portrait_or_monogram(
        dc,
        gfx,
        st.hero_db,
        &st.session.hero_npc,
        hero_zh,
        hero_short,
        hero_port_r,
    );
    draw_text_simple(
        dc,
        gfx,
        hero_zh,
        &f_hero,
        rect(hero_sel_r.left + 58.0, hero_sel_r.top, 138.0, 30.0),
        TEXT_IVORY,
    );
    draw_text_simple(
        dc,
        gfx,
        if st.hero_picker_open { "▴" } else { "▾" },
        &f_star,
        rect(hero_sel_r.right - 22.0, hero_sel_r.top, 18.0, 30.0),
        if st.hero_picker_open || sel_hov {
            BRONZE_GOLD
        } else {
            TEXT_ASH
        },
    );

    // Honest Idle Pricing: show live gold ONLY when `session.live_match_active` (ZERO fake `600 金`!)
    if st.session.live_match_active {
        draw_text_simple(
            dc,
            gfx,
            &format!("{} 金", st.session.gold),
            &f_gold,
            rect(244.0, 42.0, 120.0, 30.0),
            BRONZE_GOLD,
        );
        if st.session.overlay.is_final_shop || st.session.round >= 14 {
            let badge_r = rect(374.0, 46.0, 70.0, 22.0);
            ui_chrome::draw_chip(
                dc,
                gfx,
                badge_r,
                "末关清仓",
                true,
                BRONZE_GOLD,
                BRONZE_WELL,
                alpha,
                None,
                9.2,
            );
        }
    } else if !st.session.hero_pick_recs.is_empty()
        && st.session.manual_hero_preview
        && st.session.overlay.hero_pick_grid.is_none()
    {
        let back_r = rect(356.0, 46.0, 88.0, 22.0);
        hits.btn_back_to_picks = back_r;
        ui_chrome::draw_chip(
            dc,
            gfx,
            back_r,
            "← 推荐英雄",
            true,
            BRONZE_GOLD,
            BRONZE_WELL,
            alpha,
            st.hover_pos,
            9.3,
        );
    }

    // 3. Archetype Strip (`y = 78`, wraps cleanly to 2 rows when 4..=5 capsules are visible)
    draw_text_simple(dc, gfx, "流派", &f_sm, rect(PAD, 78.0, 26.0, 22.0), TEXT_ASH);
    let caps = &st.session.visible_archetypes;
    let arch_labels: Vec<String> = caps
        .iter()
        .map(|c| {
            if c.win_rate > 0.0 {
                format!("{} {:.1}%", c.name_zh, c.win_rate)
            } else {
                c.name_zh.clone()
            }
        })
        .collect();
    let active_arch_idx = caps
        .iter()
        .position(|c| c.id == st.session.selected_archetype_id)
        .unwrap_or(0);
    let max_per_row = 3usize;
    let row_h = 22.0f32;
    let row_gap = 4.0f32;
    let mut strip_bottom = 78.0 + row_h;
    for (row_idx, chunk_start) in (0..caps.len()).step_by(max_per_row).take(2).enumerate() {
        let chunk_end = if row_idx == 1 {
            caps.len()
        } else {
            (chunk_start + max_per_row).min(caps.len())
        };
        let row_labels: Vec<&str> = arch_labels[chunk_start..chunk_end]
            .iter()
            .map(|s| s.as_str())
            .collect();
        let row_y = 78.0 + (row_idx as f32) * (row_h + row_gap);
        strip_bottom = row_y + row_h;
        let row_w = ((row_labels.len().max(1) as f32) * 134.0).clamp(112.0, 404.0);
        let row_active = if active_arch_idx >= chunk_start && active_arch_idx < chunk_end {
            active_arch_idx - chunk_start
        } else {
            usize::MAX
        };
        let arch_rects = ui_chrome::draw_segmented_bar(
            dc,
            gfx,
            rect(40.0, row_y, row_w, row_h),
            &row_labels,
            row_active,
            alpha,
            st.hover_pos,
            9.2,
        );
        for (r, c) in arch_rects.into_iter().zip(caps[chunk_start..chunk_end].iter()) {
            hits.archetype_btns.push((r, c.id.clone()));
        }
    }

    // 3b. Compact mid-run switch hint bar (`可转 <流派短名> <XX.X%>` + `×`) right below archetype strip
    let mut viewport_top = strip_bottom + 6.0;
    if let Some(ref hint) = st.session.switch_hint {
        let bar_y = strip_bottom + 4.0;
        let bar_r = rect(PAD, bar_y, CONTENT_W, 20.0);
        let dismiss_r = rect(bar_r.right - 22.0, bar_r.top, 22.0, 20.0);
        let accept_r = rect(bar_r.left, bar_r.top, CONTENT_W - 22.0, 20.0);
        let acc_hov = !st.hero_picker_open && !st.settings_open && hovered(accept_r, st.hover_pos);
        let dis_hov = !st.hero_picker_open && !st.settings_open && hovered(dismiss_r, st.hover_pos);
        fill_chamfer_rect(
            dc,
            gfx,
            bar_r,
            3.0,
            if acc_hov { bronze_well } else { bg_slate_1 },
        );
        stroke_chamfer_rect(dc, gfx, bar_r, 3.0, BRONZE_GOLD, 0.9);
        draw_text_simple(
            dc,
            gfx,
            &format!("可转 {} {:.1}%", hint.name_zh, hint.win_rate),
            &f_sm_bold,
            rect(accept_r.left + 8.0, accept_r.top, accept_r.right - accept_r.left - 12.0, 20.0),
            BRONZE_GOLD,
        );
        draw_text_simple(
            dc,
            gfx,
            "×",
            &f_sm_bold,
            dismiss_r,
            if dis_hov { TEXT_IVORY } else { TEXT_ASH },
        );
        hits.switch_hint_accept_rect = Some(accept_r);
        hits.switch_hint_dismiss_rect = Some(dismiss_r);
        viewport_top = bar_y + 24.0;
    }

    // 4. Scrollable Viewport
    let viewport = rect(PAD, viewport_top, CONTENT_W, FOOTER_Y - viewport_top - 2.0);
    hits.scroll_viewport = viewport;

    let shop_ids = st.session.stabilizer.visible_shop_item_ids();
    let starred_core_cnt = st.session.board.core.iter().filter(|r| r.starred).count();
    let starred_util_cnt = st.session.board.utility.iter().filter(|r| r.starred).count();

    unsafe {
        dc.PushAxisAlignedClip(&viewport, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }

    let mut cy = viewport.top - st.scroll_y;

    // 4a. Hero Selection Recommendations Section inside Window 2 (hidden when direct hero-pick overlay is active)
    let show_hero_picks = !st.session.hero_pick_recs.is_empty()
        && !st.session.manual_hero_preview
        && st.session.overlay.hero_pick_grid.is_none();
    if show_hero_picks {
        draw_text_simple(
            dc,
            gfx,
            "推荐英雄",
            &f_sm_bold,
            rect(LEFT_COL_X, cy, CONTENT_W, 18.0),
            BRONZE_GOLD,
        );
        cy += 22.0;

        for rec in &st.session.hero_pick_recs {
            let card_r = rect(LEFT_COL_X, cy, CONTENT_W, 46.0);
            let is_hov = !st.hero_picker_open && !st.settings_open && hovered(card_r, st.hover_pos);
            fill_chamfer_rect(
                dc,
                gfx,
                card_r,
                3.5,
                if is_hov { bg_slate_hover } else { bg_slate_1 },
            );
            stroke_chamfer_rect(
                dc,
                gfx,
                card_r,
                3.5,
                if is_hov { BRONZE_GOLD } else { BRONZE_DARK },
                0.9,
            );

            // Real 16:9 Valve portrait (`52 × 29 DIP`)
            let port_r = rect(card_r.left + 8.0, card_r.top + 8.5, 52.0, 29.0);
            let short = st
                .db
                .hero(&rec.hero_npc)
                .map(|h| h.short.as_str())
                .unwrap_or("hero");
            draw_hero_portrait_or_monogram(
                dc,
                gfx,
                st.hero_db,
                &rec.hero_npc,
                &rec.zh,
                short,
                port_r,
            );

            // Middle-top: Chinese name + role chip
            draw_text_simple(
                dc,
                gfx,
                &rec.zh,
                &f_hero,
                rect(card_r.left + 68.0, card_r.top + 5.0, 140.0, 18.0),
                TEXT_IVORY,
            );
            let role_chip = rect(card_r.left + 212.0, card_r.top + 6.0, 38.0, 16.0);
            fill_chamfer_rect(dc, gfx, role_chip, 2.0, bronze_well);
            stroke_rect(dc, role_chip, BRONZE_DIM, 0.75);
            draw_text_simple(
                dc,
                gfx,
                rec.primary_archetype.zh(),
                &f_micro,
                role_chip,
                BRONZE_GOLD,
            );

            // Middle-bottom: factual team reason
            draw_text_simple(
                dc,
                gfx,
                &rec.reason_zh,
                &f_sm,
                rect(card_r.left + 68.0, card_r.top + 25.0, 270.0, 16.0),
                TEXT_ASH,
            );

            // Right: real win-rate delta
            let delta_str = format_win_points(rec.win_delta);
            let delta_col = if rec.win_delta >= 0.5 {
                WIN_POS
            } else if rec.win_delta <= -0.5 {
                WIN_NEG
            } else {
                TEXT_IVORY
            };
            draw_text_simple(
                dc,
                gfx,
                &delta_str,
                &f_gold,
                rect(card_r.right - 84.0, card_r.top + 4.0, 74.0, 38.0),
                delta_col,
            );

            let clipped = D2D_RECT_F {
                left: card_r.left,
                top: card_r.top.max(viewport.top),
                right: card_r.right,
                bottom: card_r.bottom.min(viewport.bottom),
            };
            if clipped.bottom > clipped.top {
                hits.hero_pick_cards.push((clipped, rec.hero_npc.clone()));
            }
            cy += 50.0;
        }
        cy += 6.0;
    }

    // 4b. Active Archetype Playstyle Guide (`#13161C` dark backing + left `2px` `#B89758` accent bar + `#D8D2C5` 11.5px)
    // Placed directly below the archetype strip / optional switch hint and right above `核心装 | 功能装`.
    let guide_zh = st.session.active_guide_zh(st.db).trim();
    if !guide_zh.is_empty() {
        if let Ok(f_guide) = gfx.create_text_format(
            11.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            true,
        ) {
            let text_w = CONTENT_W - 18.0;
            let (_, measured_h) = gfx.measure_text(guide_zh, &f_guide, text_w);
            let box_h = (measured_h.ceil() + 12.0).max(38.0);
            let guide_r = rect(LEFT_COL_X, cy, CONTENT_W, box_h);
            fill_chamfer_rect(dc, gfx, guide_r, 3.0, bg_slate_1);
            fill_rect(
                dc,
                rect(guide_r.left, guide_r.top + 2.0, 2.0, (box_h - 4.0).max(4.0)),
                rgba(184, 151, 88, 1.0), // #B89758
            );
            draw_text_simple(
                dc,
                gfx,
                guide_zh,
                &f_guide,
                rect(guide_r.left + 10.0, guide_r.top + 5.0, text_w, box_h - 9.0),
                rgba(216, 210, 197, 1.0), // #D8D2C5
            );
            cy += box_h + 6.0;
        }
    }

    // 0-Star empty-state bright-gold guidance strip (ONLY when 0 stars in active archetype; vanishes immediately on >= 1 star)
    if starred_core_cnt + starred_util_cnt == 0 {
        let guide_r = rect(LEFT_COL_X, cy, CONTENT_W, 24.0);
        fill_chamfer_rect(dc, gfx, guide_r, 3.0, bronze_well);
        stroke_chamfer_rect(dc, gfx, guide_r, 3.0, rgba(232, 197, 116, 0.85), 1.1);
        draw_text_simple(
            dc,
            gfx,
            "点 ☆ 收藏要追踪的目标装",
            &f_sm,
            rect(guide_r.left + 8.0, guide_r.top, CONTENT_W - 16.0, 24.0),
            rgba(232, 197, 116, 0.98),
        );
        cy += 28.0;
    }

    // Dual Column Headers (`核心装` left | `功能装` right)
    let core_title = if starred_core_cnt > 0 {
        format!("核心装 · 锁{starred_core_cnt}")
    } else {
        "核心装".to_string()
    };
    let util_title = if starred_util_cnt > 0 {
        format!("功能装 · 锁{starred_util_cnt}")
    } else {
        "功能装".to_string()
    };
    draw_text_simple(
        dc,
        gfx,
        &core_title,
        &f_sm_bold,
        rect(LEFT_COL_X, cy, COL_W, 18.0),
        BRONZE_GOLD,
    );
    draw_text_simple(
        dc,
        gfx,
        &util_title,
        &f_sm_bold,
        rect(RIGHT_COL_X, cy, COL_W, 18.0),
        TEAL_ACCENT,
    );
    cy += 20.0;

    // Row-paired Dual Columns (`核心装` | `功能装`) with full-width `432px` inline craft-tree drawer
    let pair_rows = st.session.board.core.len().max(st.session.board.utility.len());
    for i in 0..pair_rows {
        let left_item = st.session.board.core.get(i);
        let right_item = st.session.board.utility.get(i);

        let left_idx = left_item.and_then(|rec| {
            draw_compact_item_card(
                dc,
                gfx,
                st,
                rec,
                LEFT_COL_X,
                cy,
                viewport,
                bg_slate_1,
                bg_slate_2,
                bg_slate_hover,
                bronze_well,
                antique_well,
                &f_card_title,
                &f_sm_bold,
                &f_micro,
                &f_right,
                &f_star,
                &mut hits,
            )
        });
        let right_idx = right_item.and_then(|rec| {
            draw_compact_item_card(
                dc,
                gfx,
                st,
                rec,
                RIGHT_COL_X,
                cy,
                viewport,
                bg_slate_1,
                bg_slate_2,
                bg_slate_hover,
                bronze_well,
                antique_well,
                &f_card_title,
                &f_sm_bold,
                &f_micro,
                &f_right,
                &f_star,
                &mut hits,
            )
        });

        cy += CARD_H + CARD_GAP;

        // If EITHER card in this row is expanded, draw full-width 432px drawer immediately below row
        for (opt_rec, opt_hit_idx) in [(left_item, left_idx), (right_item, right_idx)] {
            if let Some(rec) = opt_rec {
                if st.session.expanded_items.contains(&rec.item_id) {
                    let vr = draw_full_width_drawer(
                        dc,
                        gfx,
                        st,
                        rec,
                        LEFT_COL_X,
                        &mut cy,
                        CONTENT_W,
                        viewport,
                        &shop_ids,
                        bg_slate_hover,
                        bronze_well,
                        teal_well,
                        &f_card_title,
                        &f_body,
                        &f_sm,
                        &f_micro,
                        &f_right,
                    );
                    if let (Some(idx), Some(vrect)) = (opt_hit_idx, vr) {
                        if let Some(hit) = hits.item_hits.get_mut(idx) {
                            hit.variant_rect = Some(vrect);
                        }
                    }
                }
            }
        }
    }

    // Bottom Collapsible Section `其他`
    cy += 8.0;
    let other_hdr = rect(LEFT_COL_X, cy, CONTENT_W, 26.0);
    fill_chamfer_rect(
        dc,
        gfx,
        other_hdr,
        3.0,
        if hovered(other_hdr, st.hover_pos) {
            bg_slate_hover
        } else {
            bg_slate_1
        },
    );
    stroke_chamfer_rect(dc, gfx, other_hdr, 3.0, BRONZE_DIM, 0.85);
    let arrow = if st.session.show_other { "▾" } else { "▸" };
    draw_text_simple(
        dc,
        gfx,
        &format!("{arrow} 其他 ({})", st.session.board.other.len()),
        &f_sm_bold,
        rect(other_hdr.left + 8.0, other_hdr.top, CONTENT_W - 16.0, 26.0),
        BRONZE_GOLD,
    );
    if other_hdr.bottom >= viewport.top && other_hdr.top <= viewport.bottom {
        hits.btn_toggle_other = other_hdr;
    }
    cy += 30.0;

    if st.session.show_other {
        // 5-category segmented tab bar: 物理 | 法系 | 前排 | 辅助 | 功能
        let cat_labels: [&str; 5] = [
            OtherCategory::Physical.zh(),
            OtherCategory::Magic.zh(),
            OtherCategory::Frontline.zh(),
            OtherCategory::Support.zh(),
            OtherCategory::Utility.zh(),
        ];
        let active_cat_idx = OtherCategory::ALL
            .iter()
            .position(|&c| c == st.session.other_category)
            .unwrap_or(0);
        let cat_bar_r = rect(LEFT_COL_X, cy, CONTENT_W, 24.0);
        let segs = ui_chrome::draw_segmented_bar(
            dc,
            gfx,
            cat_bar_r,
            &cat_labels,
            active_cat_idx,
            alpha,
            st.hover_pos,
            9.6,
        );
        if cat_bar_r.bottom >= viewport.top && cat_bar_r.top <= viewport.bottom {
            for (r, &cat) in segs.into_iter().zip(OtherCategory::ALL.iter()) {
                hits.other_cat_btns.push((r, cat));
            }
        }
        cy += 28.0;

        let filtered_other: Vec<&RecommendedItem> = st
            .session
            .board
            .other
            .iter()
            .filter(|rec| {
                st.db.item(&rec.item_id).is_some_and(|it| {
                    item_matches_other_category(st.db, it, st.session.other_category)
                })
            })
            .collect();

        cy = draw_two_col_ref_grid(
            dc,
            gfx,
            st,
            &filtered_other,
            cy,
            viewport,
            &shop_ids,
            bg_slate_1,
            bg_slate_2,
            bg_slate_hover,
            bronze_well,
            antique_well,
            teal_well,
            &f_card_title,
            &f_body,
            &f_sm,
            &f_sm_bold,
            &f_micro,
            &f_right,
            &f_star,
            &mut hits,
        );
    }

    unsafe {
        dc.PopAxisAlignedClip();
    }

    let content_h = (cy + st.scroll_y) - viewport.top;
    let vp_h = viewport.bottom - viewport.top;
    hits.max_scroll = (content_h - vp_h).max(0.0);

    // Interactive draggable scrollbar (4 DIP idle -> 6 DIP `#B89758` on hover/drag)
    hits.scrollbar = ScrollbarGeometry::compute(
        EXPANDED_W,
        viewport.top,
        vp_h,
        content_h,
        st.scroll_y,
        st.scrollbar_drag.dragging || st.scrollbar_drag.hovered,
    );
    ui_chrome::draw_interactive_scrollbar(dc, &hits.scrollbar, &st.scrollbar_drag);

    // 5. Unified Footer Status Bar (`y = 576..600`)
    let shop_status = match st.session.stabilizer.state {
        StabilityState::Locked => "商店已识别",
        _ => "等待商店",
    };
    let shop_col = if st.session.stabilizer.state == StabilityState::Locked {
        TEAL_ACCENT
    } else {
        TEXT_IRON
    };
    let bag_note = if !st.session.bag.is_empty() {
        Some(format!("背包 {}", st.session.bag.len()))
    } else {
        None
    };
    ui_chrome::draw_footer_bar(dc, gfx, shop_status, shop_col, bag_note.as_deref(), TEXT_ASH);

    // 6. Floating 31-Hero Visual Picker Popover (drawn on top of scrolled list!)
    if st.hero_picker_open {
        draw_hero_picker_popover(dc, gfx, st, bg_slate_1, bg_slate_hover, bronze_well, &f_body, &f_micro, &mut hits);
    }

    // 7. Shared In-App `[⚙]` Settings Popover (drawn on top when open!)
    if st.settings_open {
        hits.settings_popover = Some(ui_chrome::render_settings_popover(
            dc,
            gfx,
            st.opacity_preset,
            st.combat_auto_collapse,
            st.update_state,
            st.hotkey_label,
            alpha,
            st.hover_pos,
        ));
    }

    // Crisp outer chassis border
    ui_chrome::draw_window_shell_border(dc, gfx);
    hits
}

#[allow(clippy::too_many_arguments)]
fn draw_hero_picker_popover(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &MidwayRenderState<'_>,
    bg_slate_1: D2D1_COLOR_F,
    bg_slate_hover: D2D1_COLOR_F,
    bronze_well: D2D1_COLOR_F,
    f_body: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_micro: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    hits: &mut MidwayUiHitMap,
) {
    // Dim backdrop scrim over content area
    fill_rect(dc, rect(1.0, 74.0, EXPANDED_W - 2.0, FOOTER_Y - 74.0), rgba(6, 8, 11, 0.76));

    let filtered = search_midway_heroes(st.db, st.hero_picker_query);
    let cols = 6usize;
    let rows = filtered.len().div_ceil(cols).clamp(1, 6);
    let cell_w = 68.0f32;
    let cell_h = 46.0f32;
    let gap = 4.0f32;
    let pop_x = PAD;
    let pop_y = 76.0f32;
    let pop_w = INNER_W; // 436.0 (6*68 + 5*4 = 428, 4px padding each side)
    let pop_h = 8.0 + 26.0 + 8.0 + (rows as f32) * (cell_h + gap) - gap + 8.0;
    let pop_r = rect(pop_x, pop_y, pop_w, pop_h);
    hits.hero_picker_rect = pop_r;

    fill_chamfer_rect(dc, gfx, pop_r, 5.0, BG_OBSIDIAN);
    stroke_chamfer_rect(dc, gfx, pop_r, 5.0, BRONZE_GOLD, 1.2);

    // Search input row (`h = 26.0`, placeholder `搜英雄`)
    let input_r = rect(pop_x + 8.0, pop_y + 8.0, pop_w - 16.0, 26.0);
    fill_chamfer_rect(dc, gfx, input_r, 3.0, bg_slate_1);
    stroke_chamfer_rect(dc, gfx, input_r, 3.0, BRONZE_DIM, 0.9);
    let (q_txt, q_col) = if st.hero_picker_query.is_empty() && st.ime_comp.is_empty() {
        ("搜英雄".to_string(), TEXT_IRON)
    } else if st.ime_comp.is_empty() {
        (format!("{}|", st.hero_picker_query), TEXT_IVORY)
    } else {
        (format!("{}[{}]", st.hero_picker_query, st.ime_comp), TEXT_IVORY)
    };
    draw_text_simple(
        dc,
        gfx,
        &q_txt,
        f_body,
        rect(input_r.left + 8.0, input_r.top, input_r.right - input_r.left - 16.0, 26.0),
        q_col,
    );
    hits.caret_pos = (input_r.left + 8.0, input_r.bottom);

    // 6-column portrait grid (fits all 31 Midway heroes at once with zero scrolling!)
    let grid_x0 = pop_x + 4.0;
    let grid_y0 = pop_y + 42.0;
    for (idx, h) in filtered.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let cx = grid_x0 + (col as f32) * (cell_w + gap);
        let cy = grid_y0 + (row as f32) * (cell_h + gap);
        let cr = rect(cx, cy, cell_w, cell_h);

        let is_cur = h.npc == st.session.hero_npc;
        let is_hov = hovered(cr, st.hover_pos);
        let bg = if is_cur {
            bronze_well
        } else if is_hov {
            bg_slate_hover
        } else {
            bg_slate_1
        };
        let bdr = if is_cur {
            BRONZE_GOLD
        } else if is_hov {
            BRONZE_DIM
        } else {
            BRONZE_DARK
        };
        fill_chamfer_rect(dc, gfx, cr, 3.0, bg);
        stroke_chamfer_rect(dc, gfx, cr, 3.0, bdr, if is_cur { 1.1 } else { 0.75 });

        let pr = rect(cx + 10.0, cy + 3.0, 48.0, 27.0);
        draw_hero_portrait_or_monogram(dc, gfx, st.hero_db, &h.npc, &h.zh, &h.short, pr);

        let short_name = truncate_chars(&h.zh, 5);
        draw_text_simple(
            dc,
            gfx,
            &short_name,
            f_micro,
            rect(cx + 2.0, cy + 31.0, cell_w - 4.0, 14.0),
            if is_cur { BRONZE_GOLD } else { TEXT_IVORY },
        );
        hits.hero_picker_cells.push((cr, h.npc.clone()));
    }
}

/// Shared 2-column reference item grid for the collapsible `其他` section.
#[allow(clippy::too_many_arguments)]
fn draw_two_col_ref_grid(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &MidwayRenderState<'_>,
    items: &[&RecommendedItem],
    mut cy: f32,
    viewport: D2D_RECT_F,
    shop_ids: &HashSet<String>,
    bg_slate_1: D2D1_COLOR_F,
    bg_slate_2: D2D1_COLOR_F,
    bg_slate_hover: D2D1_COLOR_F,
    bronze_well: D2D1_COLOR_F,
    antique_well: D2D1_COLOR_F,
    teal_well: D2D1_COLOR_F,
    f_card_title: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_body: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sm: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sm_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_micro: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_right: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_star: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    hits: &mut MidwayUiHitMap,
) -> f32 {
    for pair in items.chunks(2) {
        let left_item = pair.first().copied();
        let right_item = pair.get(1).copied();

        let left_idx = left_item.and_then(|rec| {
            draw_compact_item_card(
                dc,
                gfx,
                st,
                rec,
                LEFT_COL_X,
                cy,
                viewport,
                bg_slate_1,
                bg_slate_2,
                bg_slate_hover,
                bronze_well,
                antique_well,
                f_card_title,
                f_sm_bold,
                f_micro,
                f_right,
                f_star,
                hits,
            )
        });
        let right_idx = right_item.and_then(|rec| {
            draw_compact_item_card(
                dc,
                gfx,
                st,
                rec,
                RIGHT_COL_X,
                cy,
                viewport,
                bg_slate_1,
                bg_slate_2,
                bg_slate_hover,
                bronze_well,
                antique_well,
                f_card_title,
                f_sm_bold,
                f_micro,
                f_right,
                f_star,
                hits,
            )
        });

        cy += CARD_H + CARD_GAP;

        for (opt_rec, opt_hit_idx) in [(left_item, left_idx), (right_item, right_idx)] {
            if let Some(rec) = opt_rec {
                if st.session.expanded_items.contains(&rec.item_id) {
                    let vr = draw_full_width_drawer(
                        dc,
                        gfx,
                        st,
                        rec,
                        LEFT_COL_X,
                        &mut cy,
                        CONTENT_W,
                        viewport,
                        shop_ids,
                        bg_slate_hover,
                        bronze_well,
                        teal_well,
                        f_card_title,
                        f_body,
                        f_sm,
                        f_micro,
                        f_right,
                    );
                    if let (Some(idx), Some(vrect)) = (opt_hit_idx, vr) {
                        if let Some(h) = hits.item_hits.get_mut(idx) {
                            h.variant_rect = Some(vrect);
                        }
                    }
                }
            }
        }
    }
    cy
}

/// Shared compact 2-line item card (`212 × 42` DIP, exact `11:8` `36×26` item icon) reused identically
/// across Core, Utility, and `其他`.
#[allow(clippy::too_many_arguments)]
fn draw_compact_item_card(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &MidwayRenderState<'_>,
    rec: &RecommendedItem,
    x: f32,
    y: f32,
    viewport: D2D_RECT_F,
    bg_slate_1: D2D1_COLOR_F,
    bg_slate_2: D2D1_COLOR_F,
    bg_slate_hover: D2D1_COLOR_F,
    bronze_well: D2D1_COLOR_F,
    antique_well: D2D1_COLOR_F,
    f_card_title: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sm_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_micro: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_right: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_star: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    hits: &mut MidwayUiHitMap,
) -> Option<usize> {
    let card_r = rect(x, y, COL_W, CARD_H);
    if y + CARD_H < viewport.top - 4.0 || y > viewport.bottom + 4.0 {
        return None;
    }

    let is_antique = rec.category == ItemCategory::Antique;
    let is_expanded = st.session.expanded_items.contains(&rec.item_id);
    let bg = if !st.hero_picker_open && hovered(card_r, st.hover_pos) {
        bg_slate_hover
    } else if rec.starred {
        bronze_well
    } else if is_antique {
        antique_well
    } else {
        bg_slate_1
    };
    let bdr = if rec.starred || is_expanded {
        BRONZE_GOLD
    } else if is_antique {
        rgba(156, 102, 212, 0.72)
    } else {
        BRONZE_DARK
    };

    fill_chamfer_rect(dc, gfx, card_r, 3.5, bg);
    stroke_chamfer_rect(
        dc,
        gfx,
        card_r,
        3.5,
        bdr,
        if rec.starred || is_expanded { 1.1 } else { 0.8 },
    );

    // Left icon (exact `11:8` aspect ratio: `36 × 26` DIP, vertically centered in `42 DIP` card)
    let icon_r = rect(x + 5.0, y + 8.0, 36.0, 26.0);
    if !draw_item_icon(dc, gfx, rec.icon_id, icon_r) {
        fill_rect(dc, icon_r, bg_slate_2);
    }
    stroke_rect(
        dc,
        icon_r,
        if is_antique { ANTIQUE_PURP } else { BRONZE_DIM },
        0.8,
    );

    // Line 1: Item Chinese name + compact `古` badge (if antique) + rightmost star button
    let max_name_chars = if is_antique { 6 } else { 8 };
    let display_name = truncate_chars(&rec.zh, max_name_chars);
    let name_w = if is_antique { 122.0 } else { 142.0 };
    draw_text_simple(
        dc,
        gfx,
        &display_name,
        f_card_title,
        rect(x + 46.0, y + 4.0, name_w, 16.0),
        if st.session.live_match_active && rec.craft.completed {
            WIN_POS
        } else {
            TEXT_IVORY
        },
    );

    if is_antique {
        let badge_r = rect(x + COL_W - 40.0, y + 5.0, 16.0, 14.0);
        fill_chamfer_rect(dc, gfx, badge_r, 2.0, antique_well);
        stroke_rect(dc, badge_r, ANTIQUE_PURP, 0.75);
        draw_text_simple(dc, gfx, "古", f_micro, badge_r, ANTIQUE_PURP);
    }

    let star_r = rect(x + COL_W - 22.0, y + 3.0, 20.0, 20.0);
    if !st.hero_picker_open && hovered(star_r, st.hover_pos) {
        fill_chamfer_rect(dc, gfx, star_r, 2.0, bg_slate_hover);
    }
    draw_text_simple(
        dc,
        gfx,
        if rec.starred { "★" } else { "☆" },
        f_star,
        star_r,
        if rec.starred { BRONZE_GOLD } else { TEXT_IRON },
    );

    // Line 2 Left:
    // - Utility column (Plan 1): real high-difficulty pick rate (`出场 XX%`)
    // - Core & Other columns: equal-wealth win-rate delta (`+X.X%` green, zero/negative soft neutral ash)
    if rec.bucket == ItemBucket::Utility {
        let pick_pct = (rec.pick_rate * 100.0).round().max(1.0) as i32;
        let pick_lbl = format!("出场 {pick_pct}%");
        draw_text_simple(
            dc,
            gfx,
            &pick_lbl,
            f_sm_bold,
            rect(x + 46.0, y + 22.0, 66.0, 16.0),
            rgba(130, 198, 190, 0.94),
        );
    } else {
        let tenths = rounded_win_points_tenths(rec.win_points);
        let wp_lbl = format_win_points(rec.win_points);
        let wp_col = if !rec.in_native_pool {
            TEXT_ASH
        } else if tenths > 0 {
            WIN_POS
        } else {
            TEXT_ASH
        };
        draw_text_simple(
            dc,
            gfx,
            &wp_lbl,
            f_sm_bold,
            rect(x + 46.0, y + 22.0, 44.0, 16.0),
            wp_col,
        );

        // Subtle muted `他池` badge on line 2 for off-pool items inside `其他` (zero crowding on line 1)
        if !rec.in_native_pool {
            let tag_r = rect(x + 90.0, y + 23.5, 24.0, 13.0);
            fill_chamfer_rect(dc, gfx, tag_r, 2.0, bg_slate_2);
            stroke_rect(dc, tag_r, BRONZE_DARK, 0.7);
            draw_text_simple(dc, gfx, "他池", f_micro, tag_r, TEXT_IRON);
        }
    }

    // Line 2 Right: Honest Price / Live Craft Status
    let (price_lbl, price_col) = if !st.session.live_match_active {
        (format!("{}g", rec.cost), TEXT_ASH)
    } else if rec.craft.completed {
        ("已有".to_string(), BRONZE_GOLD)
    } else if rec.craft.antique_wait_shop_roll {
        ("等刷".to_string(), ANTIQUE_PURP)
    } else if rec.craft.remaining_gold_needed <= st.session.gold {
        ("可合".to_string(), WIN_POS)
    } else {
        (
            format!("差 {}g", rec.craft.remaining_gold_needed - st.session.gold),
            TEXT_ASH,
        )
    };
    draw_text_simple(
        dc,
        gfx,
        &price_lbl,
        f_right,
        rect(x + 114.0, y + 22.0, COL_W - 120.0, 16.0),
        price_col,
    );

    let clipped_card = D2D_RECT_F {
        left: card_r.left,
        top: card_r.top.max(viewport.top),
        right: card_r.right,
        bottom: card_r.bottom.min(viewport.bottom),
    };
    if clipped_card.bottom > clipped_card.top {
        let idx = hits.item_hits.len();
        hits.item_hits.push(MidwayItemHit {
            card_rect: clipped_card,
            star_rect: star_r,
            variant_rect: None,
            item_id: rec.item_id.clone(),
        });
        Some(idx)
    } else {
        None
    }
}

/// Full-width `432px` inline craft-tree & 1-line blurb drawer directly beneath an expanded row.
#[allow(clippy::too_many_arguments)]
fn draw_full_width_drawer(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &MidwayRenderState<'_>,
    rec: &RecommendedItem,
    x: f32,
    cy: &mut f32,
    w: f32,
    viewport: D2D_RECT_F,
    shop_ids: &HashSet<String>,
    bg_slate_hover: D2D1_COLOR_F,
    bronze_well: D2D1_COLOR_F,
    teal_well: D2D1_COLOR_F,
    f_card_title: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_body: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sm: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_micro: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_right: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) -> Option<D2D_RECT_F> {
    let tree_rows = count_craft_rows(&rec.craft.root.children);
    let extra_status = if rec.craft.antique_wait_shop_roll { 1 } else { 0 };
    let header_h = 38.0f32;
    let total_h = header_h + ((tree_rows + extra_status) as f32) * 20.0 + 8.0;
    let y = *cy;
    *cy += total_h + CARD_GAP;

    if y + total_h < viewport.top - 4.0 || y > viewport.bottom + 4.0 {
        return None;
    }

    let box_r = rect(x, y, w, total_h);
    fill_chamfer_rect(dc, gfx, box_r, 3.5, BG_WELL);
    stroke_chamfer_rect(dc, gfx, box_r, 3.5, BRONZE_DIM, 0.9);

    // Header: Item name + optional `[换配方]` button + 1-line plain Chinese blurb
    draw_text_simple(
        dc,
        gfx,
        &rec.zh,
        f_card_title,
        rect(x + 8.0, y + 4.0, w - 104.0, 16.0),
        BRONZE_GOLD,
    );

    let mut variant_rect = None;
    if rec.craft.variant_count > 1 {
        let vr = rect(x + w - 76.0, y + 4.0, 68.0, 17.0);
        fill_chamfer_rect(
            dc,
            gfx,
            vr,
            2.0,
            if !st.hero_picker_open && hovered(vr, st.hover_pos) {
                bg_slate_hover
            } else {
                bronze_well
            },
        );
        stroke_rect(dc, vr, BRONZE_GOLD, 0.8);
        draw_text_simple(
            dc,
            gfx,
            &format!("换配方 {}/{}", rec.craft.variant_index + 1, rec.craft.variant_count),
            f_micro,
            vr,
            BRONZE_GOLD,
        );
        if vr.bottom >= viewport.top && vr.top <= viewport.bottom {
            variant_rect = Some(vr);
        }
    }

    draw_text_simple(
        dc,
        gfx,
        &rec.blurb_zh,
        f_body,
        rect(x + 8.0, y + 20.0, w - 16.0, 16.0),
        TEXT_ASH,
    );

    let mut ty = y + header_h;
    if rec.craft.antique_wait_shop_roll {
        draw_text_simple(
            dc,
            gfx,
            "配件齐 · 等商店刷出",
            f_sm,
            rect(x + 8.0, ty, w - 16.0, 18.0),
            ANTIQUE_PURP,
        );
        ty += 20.0;
    }

    draw_craft_nodes(
        dc,
        gfx,
        &rec.craft.root.children,
        x + 8.0,
        x + w - 8.0,
        &mut ty,
        0,
        shop_ids,
        teal_well,
        f_sm,
        f_micro,
        f_right,
    );

    variant_rect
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
            let ir = rect(tx, row_y + 1.0, 22.0, 16.0);
            let _ = draw_item_icon(dc, gfx, node.icon_id, ir);
            tx += 26.0;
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
