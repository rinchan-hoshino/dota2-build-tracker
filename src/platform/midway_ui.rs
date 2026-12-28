//! Window 2: Mode 2 (Midway of Madness) side panel rendered inside Fulcrum's
//! 460×600 Forged-Iron main window (plus 184×32 ultra-minimal collapsed strip).
//! Shares 100% of theme tokens, top bar, collapsed strip, settings popover, segmented bars,
//! chips, interactive scrollbar, and footer with Mode 1 via `crate::platform::ui_chrome`.

use crate::core::i18n::{
    archetype_guide, archetype_name, hero_name, item_name, tr, Language, LanguagePref, UiKey,
};
use crate::core::midway::data::{ItemCategory, MidwayDb};
use crate::core::midway::models_sync::ModelSyncStatus;
use crate::core::midway::recipe::CraftNode;
use crate::core::midway::recommend::{
    format_win_points, item_matches_other_category, rounded_win_points_tenths, ItemBucket,
    OtherCategory, RecommendedItem, RecommendedKit, RecommendedTransitionItem,
};
use crate::core::midway::shop::StabilityState;
use crate::core::midway::{search_midway_heroes, MidwaySession};
use crate::core::model::{AppMode, HeroDb, OpacityPreset, SurfaceAlphaProfile};
use crate::core::ui_nav::{
    AboutModalLayout, HoverTone, ScrollbarDragState, ScrollbarGeometry, SettingsPopoverLayout,
    TopBarLayout,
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
    pub about_modal: Option<AboutModalLayout>,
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
    pub kit_star_btns: Vec<(D2D_RECT_F, [String; 6])>,
    pub kit_expand_btns: Vec<(D2D_RECT_F, usize)>,
    pub direct_star_btns: Vec<(D2D_RECT_F, String)>,
    pub direct_variant_btns: Vec<(D2D_RECT_F, String)>,
    pub item_hits: Vec<MidwayItemHit>,
    pub scroll_viewport: D2D_RECT_F,
    pub scrollbar: ScrollbarGeometry,
    pub max_scroll: f32,
}

pub struct MidwayRenderState<'a> {
    pub hero_db: &'a HeroDb,
    pub db: &'a MidwayDb,
    pub session: &'a MidwaySession,
    pub lang: Language,
    pub lang_pref: LanguagePref,
    pub collapsed: bool,
    pub pinned_topmost: bool,
    pub click_through: bool,
    pub settings_open: bool,
    pub about_open: bool,
    pub combat_auto_collapse: bool,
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
    let raw_guide = st.session.active_guide_zh(st.db);
    let guide = archetype_guide(
        st.lang,
        &st.session.selected_archetype_id,
        raw_guide,
        st.session.selected_archetype.key(),
    );
    if !guide.trim().is_empty() {
        let hero_lbl = st
            .db
            .hero(&st.session.hero_npc)
            .map(|h| hero_name(st.lang, &h.npc, &h.zh, &h.en))
            .unwrap_or_else(|| st.session.hero_npc.clone());
        let arch_lbl = archetype_name(
            st.lang,
            &st.session.selected_archetype_id,
            st.session.active_archetype_name_zh(st.db),
        );
        hits.top_bar = ui_chrome::render_midway_collapsed_strip(
            dc,
            gfx,
            st.lang,
            &hero_lbl,
            &arch_lbl,
            &guide,
            st.click_through,
            alpha,
            st.hover_pos,
        );
    } else {
        hits.top_bar = ui_chrome::render_collapsed_strip(
            dc,
            gfx,
            st.lang,
            st.click_through,
            alpha,
            st.hover_pos,
        );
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
    let bronze_well = with_alpha(BRONZE_WELL, alpha.well_alpha);
    let antique_well = with_alpha(ANTIQUE_WELL, alpha.well_alpha);
    let teal_well = with_alpha(TEAL_WELL, alpha.well_alpha);
    let topbar_hover = if st.about_open { None } else { st.hover_pos };
    let hero_sel_hover = if st.settings_open || st.about_open {
        None
    } else {
        st.hover_pos
    };
    let content_hover = if st.hero_picker_open || st.settings_open || st.about_open {
        None
    } else {
        st.hover_pos
    };

    // 0. Unified Forged-Iron window shell
    ui_chrome::draw_window_shell(dc, gfx, alpha);

    // 1. Unified Pixel-Identical Top Bar (`ui_chrome::render_top_bar`)
    let lang = st.lang;
    let (sync_lbl, sync_dot, sync_fg, sync_bg, sync_bdr) =
        if st.model_sync_status == ModelSyncStatus::Syncing {
            (
                tr(lang, UiKey::SyncingModels),
                BRONZE_GOLD,
                BRONZE_GOLD,
                BRONZE_WELL,
                BRONZE_DIM,
            )
        } else {
            match st.session.stabilizer.state {
                StabilityState::Locked => (
                    lang.pick10([
                        "商店锁定", "商店鎖定", "Shop Locked", "Магазин", "店ロック",
                        "상점 고정", "Shop aktiv", "Boutique", "Tienda", "Loja",
                    ]),
                    TEAL_ACCENT,
                    TEAL_ACCENT,
                    TEAL_WELL,
                    TEAL_ACCENT,
                ),
                StabilityState::Scanning | StabilityState::Unstable => (
                    lang.pick10([
                        "商店识别", "商店辨識", "Scanning", "Скан...", "認識中",
                        "인식 중", "Scanne", "Scan", "Escaneo", "Lendo",
                    ]),
                    BRONZE_GOLD,
                    BRONZE_GOLD,
                    BRONZE_WELL,
                    BRONZE_DIM,
                ),
                StabilityState::Idle => {
                    if st.gsi_connected {
                        (
                            lang.pick10([
                                "迷乱同步", "迷亂同步", "Midway Live", "Онлайн", "同期中",
                                "실시간", "Live", "Actif", "En vivo", "Ativo",
                            ]),
                            WIN_POS,
                            WIN_POS,
                            RADIANT_WELL,
                            RADIANT,
                        )
                    } else {
                        (
                            lang.pick10([
                                "迷乱待机", "迷亂待機", "Standby", "Ожидание", "待機中",
                                "대기 중", "Bereit", "Veille", "En espera", "Espera",
                            ]),
                            TEXT_IRON,
                            TEXT_ASH,
                            BG_SLATE_2,
                            BRONZE_DARK,
                        )
                    }
                }
            }
        };
    hits.top_bar = ui_chrome::render_top_bar(
        dc,
        gfx,
        &TopBarProps {
            app_mode: AppMode::Midway,
            lang,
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
            hover_pos: topbar_hover,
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
    let sel_hov = hovered(hero_sel_r, hero_sel_hover);
    let sel_style = ui_chrome::resolve_interactive_style(
        if st.hero_picker_open {
            HoverTone::Active
        } else {
            HoverTone::CardRow
        },
        st.hero_picker_open,
        sel_hov,
        alpha,
        if st.hero_picker_open { BRONZE_WELL } else { BG_SLATE_1 },
        if st.hero_picker_open { BRONZE_GOLD } else { BRONZE_DARK },
        if st.hero_picker_open { BRONZE_GOLD } else { TEXT_ASH },
    );
    fill_chamfer_rect(dc, gfx, hero_sel_r, 3.5, sel_style.bg);
    stroke_chamfer_rect(dc, gfx, hero_sel_r, 3.5, sel_style.border, sel_style.stroke_w);

    let hero_info = st.db.hero(&st.session.hero_npc);
    let hero_display = hero_info
        .map(|h| hero_name(lang, &h.npc, &h.zh, &h.en))
        .unwrap_or_else(|| st.session.hero_npc.clone());
    let hero_short = hero_info.map(|h| h.short.as_str()).unwrap_or("hero");

    let hero_port_r = rect(hero_sel_r.left + 4.0, hero_sel_r.top + 1.5, 48.0, 27.0);
    draw_hero_portrait_or_monogram(
        dc,
        gfx,
        st.hero_db,
        &st.session.hero_npc,
        &hero_display,
        hero_short,
        hero_port_r,
    );
    draw_text_simple(
        dc,
        gfx,
        &hero_display,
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
        sel_style.fg,
    );

    // Honest Idle Pricing: show live gold ONLY when `session.live_match_active`
    if st.session.live_match_active {
        let gold_lbl = if lang.is_zh() {
            format!("{} 金", st.session.gold)
        } else {
            format!("{}g", st.session.gold)
        };
        draw_text_simple(
            dc,
            gfx,
            &gold_lbl,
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
                tr(lang, UiKey::FinalShopPill),
                true,
                BRONZE_GOLD,
                BRONZE_WELL,
                alpha,
                None,
                if lang.is_en() { 8.4 } else { 9.2 },
            );
        }
    } else if !st.session.hero_pick_recs.is_empty()
        && st.session.manual_hero_preview
        && st.session.overlay.hero_pick_grid.is_none()
    {
        let back_r = rect(350.0, 46.0, 94.0, 22.0);
        hits.btn_back_to_picks = back_r;
        let back_lbl = format!("← {}", tr(lang, UiKey::HeroRecsTitle));
        ui_chrome::draw_chip(
            dc,
            gfx,
            back_r,
            &back_lbl,
            true,
            BRONZE_GOLD,
            BRONZE_WELL,
            alpha,
            content_hover,
            if lang.is_en() { 8.4 } else { 9.3 },
        );
    }

    // 3. Archetype Strip
    let arch_lbl = tr(lang, UiKey::ArchetypeLabel);
    let arch_lbl_w = (gfx.measure_text(arch_lbl, &f_sm, 120.0).0 + 4.0).clamp(44.0, 62.0);
    draw_text_simple(
        dc,
        gfx,
        arch_lbl,
        &f_sm,
        rect(PAD, 78.0, arch_lbl_w, 22.0),
        TEXT_ASH,
    );
    let arch_bar_x = PAD + arch_lbl_w + 4.0;
    let arch_bar_max_w = (460.0 - PAD - arch_bar_x).max(240.0);
    let caps = &st.session.visible_archetypes;
    let arch_labels: Vec<String> = caps
        .iter()
        .map(|c| {
            let aname = archetype_name(lang, &c.id, &c.name_zh);
            if c.win_rate > 0.0 {
                format!("{aname} {:.1}%", c.win_rate)
            } else {
                aname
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
        let row_w = ((row_labels.len().max(1) as f32) * 126.0).clamp(112.0, arch_bar_max_w);
        let row_active = if active_arch_idx >= chunk_start && active_arch_idx < chunk_end {
            active_arch_idx - chunk_start
        } else {
            usize::MAX
        };
        let arch_rects = ui_chrome::draw_segmented_bar(
            dc,
            gfx,
            rect(arch_bar_x, row_y, row_w, row_h),
            &row_labels,
            row_active,
            alpha,
            content_hover,
            9.2,
        );
        for (r, c) in arch_rects.into_iter().zip(caps[chunk_start..chunk_end].iter()) {
            if c.is_aghanim {
                let active = c.id == st.session.selected_archetype_id;
                let agh_hov = hovered(r, content_hover);
                let base_bg = rgba(26, 38, 56, 1.0);
                let base_bdr = if active {
                    rgba(124, 178, 228, 0.95)
                } else {
                    rgba(92, 138, 184, 0.78)
                };
                let base_fg = if active {
                    rgba(176, 214, 248, 1.0)
                } else {
                    rgba(148, 184, 218, 0.96)
                };
                let agh_st = ui_chrome::resolve_interactive_style(
                    HoverTone::Accent,
                    active,
                    agh_hov,
                    alpha,
                    base_bg,
                    base_bdr,
                    base_fg,
                );
                let inner = rect(
                    r.left + 1.0,
                    r.top + 1.0,
                    (r.right - r.left - 2.0).max(1.0),
                    (r.bottom - r.top - 2.0).max(1.0),
                );
                fill_rect(dc, inner, agh_st.bg);
                stroke_rect(dc, inner, agh_st.border, agh_st.stroke_w);
                let aname = archetype_name(lang, &c.id, &c.name_zh);
                let lbl = if c.win_rate > 0.0 {
                    format!("{aname} {:.1}%", c.win_rate)
                } else {
                    aname
                };
                if let Ok(f_agh) = gfx.create_text_format(
                    9.2,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                    false,
                ) {
                    draw_text_simple(dc, gfx, &lbl, &f_agh, r, agh_st.fg);
                }
            }
            hits.archetype_btns.push((r, c.id.clone()));
        }
    }

    // 3b. Compact mid-run switch hint bar (`可转 <流派短名> <XX.X%>` + `×`) right below archetype strip
    let mut viewport_top = strip_bottom + 6.0;
    if let Some(ref hint) = st.session.switch_hint {
        let bar_y = strip_bottom + 4.0;
        let bar_r = rect(PAD, bar_y, CONTENT_W, 20.0);
        let dismiss_r = rect(bar_r.right - 22.0, bar_r.top + 1.0, 21.0, 18.0);
        let accept_r = rect(bar_r.left, bar_r.top, CONTENT_W - 22.0, 20.0);
        let acc_hov = hovered(accept_r, content_hover);
        let dis_hov = hovered(dismiss_r, content_hover);
        let acc_st = ui_chrome::resolve_interactive_style(
            HoverTone::CardRow,
            false,
            acc_hov,
            alpha,
            BG_SLATE_1,
            BRONZE_GOLD,
            BRONZE_GOLD,
        );
        fill_chamfer_rect(dc, gfx, bar_r, 3.0, acc_st.bg);
        stroke_chamfer_rect(dc, gfx, bar_r, 3.0, acc_st.border, acc_st.stroke_w);
        let hint_arch_name = archetype_name(lang, &hint.archetype_id, &hint.name_zh);
        draw_text_simple(
            dc,
            gfx,
            &format!(
                "{} {} {:.1}%",
                tr(lang, UiKey::SwitchHintPrefix),
                hint_arch_name,
                hint.win_rate
            ),
            &f_sm_bold,
            rect(accept_r.left + 8.0, accept_r.top, accept_r.right - accept_r.left - 12.0, 20.0),
            if acc_hov { HOVER_ACTIVE_FG } else { BRONZE_GOLD },
        );
        let dis_st = ui_chrome::resolve_interactive_style(
            HoverTone::Danger,
            false,
            dis_hov,
            alpha,
            BG_SLATE_1,
            BRONZE_DARK,
            TEXT_ASH,
        );
        if dis_hov {
            fill_chamfer_rect(dc, gfx, dismiss_r, 2.0, dis_st.bg);
            stroke_chamfer_rect(dc, gfx, dismiss_r, 2.0, dis_st.border, dis_st.stroke_w);
        }
        draw_text_simple(
            dc,
            gfx,
            "×",
            &f_sm_bold,
            dismiss_r,
            dis_st.fg,
        );
        hits.switch_hint_accept_rect = Some(accept_r);
        hits.switch_hint_dismiss_rect = Some(dismiss_r);
        viewport_top = bar_y + 24.0;
    }

    // 3c. Subtle non-intrusive visitor item-custody strip (`访客寄存 · {item}`, localized prefix, zero round tags)
    if let Some(notice) = st.session.held_visitor_notice_zh() {
        let localized_notice = if let Some(rest) = notice.strip_prefix("访客寄存") {
            format!("{}{rest}", tr(lang, UiKey::OverlayVisitorCustody))
        } else {
            notice
        };
        let bar_y = viewport_top - 2.0;
        let bar_r = rect(PAD, bar_y, CONTENT_W, 20.0);
        fill_chamfer_rect(dc, gfx, bar_r, 3.0, rgba(22, 26, 34, 0.94));
        stroke_rect(dc, bar_r, rgba(184, 151, 88, 0.55), 1.0);
        draw_text_simple(
            dc,
            gfx,
            &localized_notice,
            &f_sm_bold,
            rect(bar_r.left + 8.0, bar_r.top, bar_r.right - bar_r.left - 12.0, 20.0),
            BRONZE_GOLD,
        );
        viewport_top = bar_y + 24.0;
    }

    // 4. Scrollable Viewport
    let viewport = rect(PAD, viewport_top, CONTENT_W, FOOTER_Y - viewport_top - 2.0);
    hits.scroll_viewport = viewport;

    let shop_ids = st.session.stabilizer.visible_shop_item_ids();
    let total_starred_cnt = st.session.starred_count();
    let starred_tr_cnt = st.session.starred_transition_count();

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
            tr(lang, UiKey::HeroRecsTitle),
            &f_sm_bold,
            rect(LEFT_COL_X, cy, CONTENT_W, 18.0),
            BRONZE_GOLD,
        );
        cy += 22.0;

        for rec in &st.session.hero_pick_recs {
            let card_r = rect(LEFT_COL_X, cy, CONTENT_W, 46.0);
            let is_hov = hovered(card_r, content_hover);
            let card_st = ui_chrome::resolve_interactive_style(
                HoverTone::CardRow,
                false,
                is_hov,
                alpha,
                BG_SLATE_1,
                BRONZE_DARK,
                TEXT_IVORY,
            );
            fill_chamfer_rect(dc, gfx, card_r, 3.5, card_st.bg);
            stroke_chamfer_rect(dc, gfx, card_r, 3.5, card_st.border, card_st.stroke_w);

            // Real 16:9 Valve portrait (`52 × 29 DIP`)
            let port_r = rect(card_r.left + 8.0, card_r.top + 8.5, 52.0, 29.0);
            let h_info = st.db.hero(&rec.hero_npc);
            let short = h_info.map(|h| h.short.as_str()).unwrap_or("hero");
            let en = h_info.map(|h| h.en.as_str()).unwrap_or(&rec.zh);
            let h_disp = hero_name(lang, &rec.hero_npc, &rec.zh, en);
            draw_hero_portrait_or_monogram(
                dc,
                gfx,
                st.hero_db,
                &rec.hero_npc,
                &h_disp,
                short,
                port_r,
            );

            // Middle-top: localized hero name + role chip
            draw_text_simple(
                dc,
                gfx,
                &h_disp,
                &f_hero,
                rect(card_r.left + 68.0, card_r.top + 5.0, 140.0, 18.0),
                TEXT_IVORY,
            );
            let role_chip = rect(card_r.left + 212.0, card_r.top + 6.0, 44.0, 16.0);
            fill_chamfer_rect(dc, gfx, role_chip, 2.0, bronze_well);
            stroke_rect(dc, role_chip, BRONZE_DIM, 0.75);
            draw_text_simple(
                dc,
                gfx,
                OtherCategory::from_archetype(rec.primary_archetype).label(lang),
                &f_micro,
                role_chip,
                BRONZE_GOLD,
            );

            // Middle-bottom: factual team reason (zh) or top archetype name (non-zh)
            let reason_txt = if lang.is_zh() {
                rec.reason_zh.clone()
            } else {
                st.db
                    .default_build_archetype(&rec.hero_npc)
                    .map(|a| archetype_name(lang, &a.id, &a.name_zh))
                    .unwrap_or_default()
            };
            draw_text_simple(
                dc,
                gfx,
                &reason_txt,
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
    let raw_guide = st.session.active_guide_zh(st.db).trim();
    let guide_txt = if raw_guide.is_empty() {
        String::new()
    } else {
        archetype_guide(
            lang,
            &st.session.selected_archetype_id,
            raw_guide,
            st.session.selected_archetype.key(),
        )
    };
    if !guide_txt.trim().is_empty() {
        if let Ok(f_guide) = gfx.create_text_format(
            11.5,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            true,
        ) {
            let text_w = CONTENT_W - 18.0;
            let (_, measured_h) = gfx.measure_text(&guide_txt, &f_guide, text_w);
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
                &guide_txt,
                &f_guide,
                rect(guide_r.left + 10.0, guide_r.top + 5.0, text_w, box_h - 9.0),
                rgba(216, 210, 197, 1.0), // #D8D2C5
            );
            cy += box_h + 6.0;
        }
    }

    // 4c. 0-Star empty-state bright-gold guidance strip
    if total_starred_cnt == 0 {
        let guide_r = rect(LEFT_COL_X, cy, CONTENT_W, 24.0);
        fill_chamfer_rect(dc, gfx, guide_r, 3.0, bronze_well);
        stroke_chamfer_rect(dc, gfx, guide_r, 3.0, rgba(232, 197, 116, 0.85), 1.1);
        draw_text_simple(
            dc,
            gfx,
            tr(lang, UiKey::EmptyStarBanner),
            &f_sm,
            rect(guide_r.left + 8.0, guide_r.top, CONTENT_W - 16.0, 24.0),
            rgba(232, 197, 116, 0.98),
        );
        cy += 28.0;
    }

    // 4d. Primary Section — Complete 6-Slot Kits (`六件套`, SPEC §3.1)
    let kits_hdr_title = if total_starred_cnt > 0 {
        format!(
            "{} · {}{total_starred_cnt}",
            tr(lang, UiKey::KitsSectionTitle),
            tr(lang, UiKey::LockedCountPrefix)
        )
    } else {
        tr(lang, UiKey::KitsSectionTitle).to_string()
    };
    draw_text_simple(
        dc,
        gfx,
        &kits_hdr_title,
        &f_sm_bold,
        rect(LEFT_COL_X, cy, CONTENT_W, 18.0),
        BRONZE_GOLD,
    );
    cy += 20.0;

    for (kit_idx, kit) in st.session.board.kits.iter().enumerate() {
        let is_expanded = st.session.expanded_kit_idx == Some(kit_idx);
        cy = draw_kit_card_and_drawer(
            dc,
            gfx,
            st,
            kit_idx,
            kit,
            is_expanded,
            cy,
            viewport,
            &shop_ids,
            alpha,
            content_hover,
            bg_slate_1,
            teal_well,
            &f_card_title,
            &f_sm,
            &f_sm_bold,
            &f_micro,
            &f_right,
            &f_star,
            &mut hits,
        );
    }

    // 4e. Secondary Section — Transition Items (`过渡装`, omitted if empty for active archetype)
    if !st.session.board.transitions.is_empty() {
        cy += 6.0;
        let tr_title = if starred_tr_cnt > 0 {
            format!(
                "{} · {}{starred_tr_cnt}",
                tr(lang, UiKey::TransitionsTitle),
                tr(lang, UiKey::LockedCountPrefix)
            )
        } else {
            tr(lang, UiKey::TransitionsTitle).to_string()
        };
        draw_text_simple(
            dc,
            gfx,
            &tr_title,
            &f_sm_bold,
            rect(LEFT_COL_X, cy, CONTENT_W, 18.0),
            TEAL_ACCENT,
        );
        cy += 20.0;

        cy = draw_transition_grid(
            dc,
            gfx,
            st,
            &st.session.board.transitions,
            cy,
            viewport,
            &shop_ids,
            alpha,
            content_hover,
            bg_slate_2,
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

    // Bottom Collapsible Section `其他`
    cy += 8.0;
    let other_hdr = rect(LEFT_COL_X, cy, CONTENT_W, 26.0);
    let other_hov = hovered(other_hdr, content_hover);
    let other_st = ui_chrome::resolve_interactive_style(
        HoverTone::CardRow,
        false,
        other_hov,
        alpha,
        BG_SLATE_1,
        BRONZE_DIM,
        BRONZE_GOLD,
    );
    fill_chamfer_rect(dc, gfx, other_hdr, 3.0, other_st.bg);
    stroke_chamfer_rect(dc, gfx, other_hdr, 3.0, other_st.border, other_st.stroke_w);
    let arrow = if st.session.show_other { "▾" } else { "▸" };
    draw_text_simple(
        dc,
        gfx,
        &format!(
            "{arrow} {} ({})",
            tr(lang, UiKey::OtherPoolTitle),
            st.session.board.other.len()
        ),
        &f_sm_bold,
        rect(other_hdr.left + 8.0, other_hdr.top, CONTENT_W - 16.0, 26.0),
        if other_hov { HOVER_ACTIVE_FG } else { BRONZE_GOLD },
    );
    if other_hdr.bottom >= viewport.top && other_hdr.top <= viewport.bottom {
        hits.btn_toggle_other = other_hdr;
    }
    cy += 30.0;

    if st.session.show_other {
        // 5-category segmented tab bar
        let cat_labels: [&str; 5] = [
            OtherCategory::Physical.label(lang),
            OtherCategory::Magic.label(lang),
            OtherCategory::Frontline.label(lang),
            OtherCategory::Support.label(lang),
            OtherCategory::Utility.label(lang),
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
            content_hover,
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
            alpha,
            content_hover,
            bg_slate_2,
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
        StabilityState::Locked => lang.pick10([
            "商店已识别", "商店已辨識", "Shop Locked", "Магазин распознан", "ショップ認識済",
            "상점 인식됨", "Shop erkannt", "Boutique détectée", "Tienda detectada", "Loja detectada",
        ]),
        _ => lang.pick10([
            "等待商店", "等待商店", "Waiting for Shop", "Ожидание магазина", "ショップ待機中",
            "상점 대기 중", "Warte auf Shop", "En attente boutique", "Esperando tienda", "Aguardando loja",
        ]),
    };
    let shop_col = if st.session.stabilizer.state == StabilityState::Locked {
        TEAL_ACCENT
    } else {
        TEXT_IRON
    };
    let bag_note = if !st.session.bag.is_empty() {
        let bag_lbl = lang.pick10([
            "背包", "背包", "Bag", "Сумка", "所持", "가방", "Tasche", "Sac", "Bolsa", "Bolsa",
        ]);
        Some(format!("{bag_lbl} {}", st.session.bag.len()))
    } else {
        None
    };
    ui_chrome::draw_footer_bar(dc, gfx, shop_status, shop_col, bag_note.as_deref(), TEXT_ASH);

    // 6. Floating 31-Hero Visual Picker Popover (drawn on top of scrolled list!)
    if st.hero_picker_open {
        draw_hero_picker_popover(
            dc,
            gfx,
            st,
            alpha,
            hero_sel_hover,
            bg_slate_1,
            &f_body,
            &f_micro,
            &mut hits,
        );
    }

    // 7. Shared In-App `[⚙]` Settings Popover (drawn on top when open!)
    if st.settings_open {
        hits.settings_popover = Some(ui_chrome::render_settings_popover(
            dc,
            gfx,
            lang,
            st.lang_pref,
            st.opacity_preset,
            st.combat_auto_collapse,
            st.update_state,
            alpha,
            st.hover_pos,
        ));
    }

    // 8. Minimalist open-source About & Update modal drawn on top when open!
    if st.about_open {
        hits.about_modal = Some(ui_chrome::render_about_modal(
            dc,
            gfx,
            lang,
            st.update_state,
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
    alpha: SurfaceAlphaProfile,
    picker_hover: Option<(f32, f32)>,
    bg_slate_1: D2D1_COLOR_F,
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
        (
            st.lang
                .pick10([
                    "搜英雄", "搜英雄", "Search Hero", "Поиск героя", "ヒーロー検索",
                    "영웅 검색", "Held suchen", "Chercher héros", "Buscar héroe", "Buscar herói",
                ])
                .to_string(),
            TEXT_IRON,
        )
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
        let is_hov = hovered(cr, picker_hover);
        let cell_st = ui_chrome::resolve_interactive_style(
            if is_cur {
                HoverTone::Active
            } else {
                HoverTone::CardRow
            },
            is_cur,
            is_hov,
            alpha,
            if is_cur { BRONZE_WELL } else { BG_SLATE_1 },
            if is_cur { BRONZE_GOLD } else { BRONZE_DARK },
            if is_cur { BRONZE_GOLD } else { TEXT_IVORY },
        );
        fill_chamfer_rect(dc, gfx, cr, 3.0, cell_st.bg);
        stroke_chamfer_rect(dc, gfx, cr, 3.0, cell_st.border, cell_st.stroke_w);

        let pr = rect(cx + 10.0, cy + 3.0, 48.0, 27.0);
        let h_disp = hero_name(st.lang, &h.npc, &h.zh, &h.en);
        draw_hero_portrait_or_monogram(dc, gfx, st.hero_db, &h.npc, &h_disp, &h.short, pr);

        let short_name = truncate_chars(&h_disp, if st.lang.is_zh() { 5 } else { 8 });
        draw_text_simple(
            dc,
            gfx,
            &short_name,
            f_micro,
            rect(cx + 2.0, cy + 31.0, cell_w - 4.0, 14.0),
            cell_st.fg,
        );
        hits.hero_picker_cells.push((cr, h.npc.clone()));
    }
}

fn format_price_or_craft(
    lang: Language,
    live_match_active: bool,
    gold: i32,
    cost: i32,
    craft: &crate::core::midway::recipe::CraftTree,
) -> (String, D2D1_COLOR_F) {
    if !live_match_active {
        (format!("{cost}g"), TEXT_ASH)
    } else if craft.completed {
        (
            lang.pick10([
                "已有", "已有", "Owned", "Есть", "所持", "보유", "Besitz", "Acquis", "Tuyo", "Tem",
            ])
            .to_string(),
            BRONZE_GOLD,
        )
    } else if craft.antique_wait_shop_roll {
        (
            lang.pick10([
                "等刷", "等刷", "Roll", "Ролл", "待機", "대기", "Roll", "Roll", "Roll", "Roll",
            ])
            .to_string(),
            ANTIQUE_PURP,
        )
    } else if craft.remaining_gold_needed <= gold {
        (
            lang.pick10([
                "可合", "可合", "Craft", "Крафт", "合成可", "조합", "Bau", "Forge", "Crear", "Criar",
            ])
            .to_string(),
            WIN_POS,
        )
    } else {
        let diff = craft.remaining_gold_needed - gold;
        let lbl = if lang.is_zh() {
            format!("差 {diff}g")
        } else {
            format!("-{diff}g")
        };
        (lbl, TEXT_ASH)
    }
}

/// Complete 6-slot kit full-width card (`432 × 56 DIP`) + inline craft-tree & `替补` flex drawer (SPEC §3.1).
#[allow(clippy::too_many_arguments)]
fn draw_kit_card_and_drawer(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &MidwayRenderState<'_>,
    kit_idx: usize,
    kit: &RecommendedKit,
    is_expanded: bool,
    mut cy: f32,
    viewport: D2D_RECT_F,
    shop_ids: &HashSet<String>,
    alpha: SurfaceAlphaProfile,
    content_hover: Option<(f32, f32)>,
    bg_slate_1: D2D1_COLOR_F,
    teal_well: D2D1_COLOR_F,
    f_card_title: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sm: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sm_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_micro: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_right: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_star: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    hits: &mut MidwayUiHitMap,
) -> f32 {
    let lang = st.lang;
    let card_h = 56.0f32;
    let card_r = rect(LEFT_COL_X, cy, CONTENT_W, card_h);
    let visible = cy + card_h >= viewport.top - 4.0 && cy <= viewport.bottom + 4.0;

    if visible {
        let hdr_y = cy + 4.0;
        let right = LEFT_COL_X + CONTENT_W;
        let star_kit_r = rect(right - 84.0, hdr_y, 56.0, 18.0);
        let chev_r = rect(right - 24.0, hdr_y, 20.0, 18.0);
        let hdr_expand_r = rect(LEFT_COL_X, cy, CONTENT_W - 86.0, 24.0);
        let expand_hov = hovered(hdr_expand_r, content_hover) || hovered(chev_r, content_hover);

        let card_st = ui_chrome::resolve_interactive_style(
            if kit.all_starred {
                HoverTone::Active
            } else {
                HoverTone::CardRow
            },
            kit.all_starred,
            expand_hov,
            alpha,
            if kit.all_starred { BRONZE_WELL } else { BG_SLATE_1 },
            if kit.all_starred || is_expanded {
                BRONZE_GOLD
            } else {
                BRONZE_DIM
            },
            TEXT_IVORY,
        );
        fill_chamfer_rect(dc, gfx, card_r, 3.5, card_st.bg);
        stroke_chamfer_rect(
            dc,
            gfx,
            card_r,
            3.5,
            card_st.border,
            if kit.all_starred || is_expanded || expand_hov {
                1.1
            } else {
                0.9
            },
        );

        // Card Header Row (`y + 4, h = 18`): `#N` rank + `满装 XX.X%` + `占比 X%` | `[★/☆ 全套]` + `[▾/▴]`
        let rank_lbl = format!("#{}", kit_idx + 1);
        draw_text_simple(
            dc,
            gfx,
            &rank_lbl,
            f_sm_bold,
            rect(LEFT_COL_X + 8.0, hdr_y, 24.0, 18.0),
            BRONZE_GOLD,
        );
        let wr_lbl = format!("{} {:.1}%", tr(lang, UiKey::KitFullWrPrefix), kit.kit.win_rate);
        let wr_w = (gfx.measure_text(&wr_lbl, f_card_title, 180.0).0 + 6.0).clamp(64.0, 140.0);
        let wr_col = if kit.kit.wr_delta >= 0.5 {
            WIN_POS
        } else {
            rgba(232, 223, 206, 1.0) // #E8DFCE
        };
        draw_text_simple(
            dc,
            gfx,
            &wr_lbl,
            f_card_title,
            rect(LEFT_COL_X + 32.0, hdr_y, wr_w, 18.0),
            wr_col,
        );
        let pick_lbl = format!(
            "{} {:.0}%",
            tr(lang, UiKey::KitPickPrefix),
            kit.kit.pick_pct.max(1.0)
        );
        let pick_x = LEFT_COL_X + 32.0 + wr_w + 8.0;
        let pick_w = ((LEFT_COL_X + CONTENT_W - 88.0) - pick_x).max(48.0);
        draw_text_simple(
            dc,
            gfx,
            &pick_lbl,
            f_sm,
            rect(pick_x, hdr_y, pick_w, 18.0),
            TEXT_ASH,
        );

        // Right side: Whole-Kit Star button (`w = 56, h = 18`) + Expand chevron (`w = 20, h = 18`)
        let star_kit_lbl = if kit.all_starred {
            tr(lang, UiKey::UnstarWholeKit)
        } else {
            tr(lang, UiKey::StarWholeKit)
        };
        ui_chrome::draw_chip(
            dc,
            gfx,
            star_kit_r,
            star_kit_lbl,
            kit.all_starred,
            BRONZE_GOLD,
            BRONZE_WELL,
            alpha,
            content_hover,
            9.0,
        );

        let chev_st = ui_chrome::resolve_interactive_style(
            if is_expanded {
                HoverTone::Active
            } else {
                HoverTone::Standard
            },
            is_expanded,
            expand_hov,
            alpha,
            if is_expanded { BRONZE_WELL } else { BG_SLATE_2 },
            if is_expanded { BRONZE_GOLD } else { BRONZE_DARK },
            if is_expanded { BRONZE_GOLD } else { TEXT_ASH },
        );
        if expand_hov {
            fill_chamfer_rect(dc, gfx, chev_r, 2.0, chev_st.bg);
            stroke_chamfer_rect(dc, gfx, chev_r, 2.0, chev_st.border, chev_st.stroke_w);
        }
        draw_text_simple(
            dc,
            gfx,
            if is_expanded { "▴" } else { "▾" },
            f_sm_bold,
            chev_r,
            chev_st.fg,
        );

        // Hit rects for header expand (blank area left of star button + chevron) & whole-kit star
        let clip_rect = |r: D2D_RECT_F| -> Option<D2D_RECT_F> {
            let c = D2D_RECT_F {
                left: r.left,
                top: r.top.max(viewport.top),
                right: r.right,
                bottom: r.bottom.min(viewport.bottom),
            };
            (c.bottom > c.top).then_some(c)
        };
        if let Some(c) = clip_rect(star_kit_r) {
            hits.kit_star_btns.push((c, kit.kit.items.clone()));
        }
        if let Some(c) = clip_rect(hdr_expand_r) {
            hits.kit_expand_btns.push((c, kit_idx));
        }
        if let Some(c) = clip_rect(chev_r) {
            hits.kit_expand_btns.push((c, kit_idx));
        }

        // Card 6-Slot Item Row (`y + 24, h = 28`): 6 clickable `66×26` slots with `4 DIP` gap (`416 DIP` centered)
        let slot_w = 66.0f32;
        let slot_h = 26.0f32;
        let slot_gap = 4.0f32;
        let slot_x0 = LEFT_COL_X + 8.0;
        let slot_y = cy + 25.0;

        for (si, slot) in kit.slots.iter().take(6).enumerate() {
            let sx = slot_x0 + (si as f32) * (slot_w + slot_gap);
            let sr = rect(sx, slot_y, slot_w, slot_h);
            let s_hov = hovered(sr, content_hover);
            let is_ant = slot.category == ItemCategory::Antique;
            let slot_tone = if slot.starred {
                HoverTone::Active
            } else if is_ant {
                HoverTone::Accent
            } else {
                HoverTone::Standard
            };
            let s_st = ui_chrome::resolve_interactive_style(
                slot_tone,
                slot.starred,
                s_hov,
                alpha,
                if slot.starred {
                    BRONZE_WELL
                } else if is_ant {
                    ANTIQUE_WELL
                } else {
                    BG_SLATE_2
                },
                if slot.starred {
                    BRONZE_GOLD
                } else if is_ant {
                    rgba(156, 102, 212, 0.72)
                } else {
                    BRONZE_DARK
                },
                if slot.starred {
                    rgba(232, 197, 116, 1.0)
                } else {
                    rgba(110, 115, 125, 1.0)
                },
            );
            fill_chamfer_rect(dc, gfx, sr, 2.5, s_st.bg);
            stroke_chamfer_rect(dc, gfx, sr, 2.5, s_st.border, s_st.stroke_w);

            // Official `11:8` item icon (`34 × 25 DIP`)
            let ir = rect(sx + 2.0, slot_y + 0.5, 34.0, 25.0);
            if !draw_item_icon(dc, gfx, slot.icon_id, ir) {
                fill_rect(dc, ir, bg_slate_1);
            }
            stroke_rect(
                dc,
                ir,
                if is_ant { ANTIQUE_PURP } else { BRONZE_DIM },
                0.7,
            );

            // Right side (`w = 24`): individual star `★`/`☆` + subtle emerald owned dot
            draw_text_simple(
                dc,
                gfx,
                if slot.starred { "★" } else { "☆" },
                f_star,
                rect(sx + 38.0, slot_y, 24.0, slot_h),
                s_st.fg,
            );
            if st.session.live_match_active && slot.owned {
                fill_rect(dc, rect(sr.right - 6.0, sr.top + 3.0, 4.0, 4.0), WIN_POS);
            }

            if let Some(c) = clip_rect(sr) {
                hits.direct_star_btns.push((c, slot.item_id.clone()));
            }
        }
    }

    cy += card_h + CARD_GAP;

    // Inline Expanded Kit Drawer (`432 DIP` full-width): all 6 items + recursive craft trees + `替补` flex row
    if is_expanded {
        let mut drawer_rows = 0usize;
        for slot in &kit.slots {
            drawer_rows += 1;
            if slot.craft.antique_wait_shop_roll {
                drawer_rows += 1;
            }
            if !slot.owned {
                drawer_rows += count_craft_rows(&slot.craft.root.children);
            }
        }
        let has_flex = !kit.flex_items.is_empty();
        let flex_h = if has_flex { 34.0 } else { 0.0 };
        let total_h = (drawer_rows as f32) * 20.0 + flex_h + 12.0;
        let dy0 = cy;
        cy += total_h + CARD_GAP;

        if dy0 + total_h >= viewport.top - 4.0 && dy0 <= viewport.bottom + 4.0 {
            let box_r = rect(LEFT_COL_X, dy0, CONTENT_W, total_h);
            fill_chamfer_rect(dc, gfx, box_r, 3.5, BG_WELL);
            stroke_chamfer_rect(dc, gfx, box_r, 3.5, BRONZE_DIM, 0.9);

            let mut ty = dy0 + 6.0;
            let right = LEFT_COL_X + CONTENT_W - 8.0;

            for slot in &kit.slots {
                let icon_r = rect(LEFT_COL_X + 8.0, ty + 1.0, 22.0, 16.0);
                let _ = draw_item_icon(dc, gfx, slot.icon_id, icon_r);

                let loc_name = item_name(lang, &slot.item_id, &slot.zh, &slot.en);
                draw_text_simple(
                    dc,
                    gfx,
                    &loc_name,
                    f_sm_bold,
                    rect(LEFT_COL_X + 34.0, ty, CONTENT_W - 180.0, 18.0),
                    if st.session.live_match_active && slot.owned {
                        WIN_POS
                    } else if slot.starred {
                        BRONZE_GOLD
                    } else {
                        TEXT_IVORY
                    },
                );

                // Optional multi-recipe Alt button
                if slot.craft.variant_count > 1 {
                    let vr = rect(right - 118.0, ty + 1.0, 58.0, 16.0);
                    let v_lbl = format!(
                        "{} {}/{}",
                        tr(lang, UiKey::AltRecipe),
                        slot.craft.variant_index + 1,
                        slot.craft.variant_count
                    );
                    ui_chrome::draw_chip(
                        dc,
                        gfx,
                        vr,
                        &v_lbl,
                        true,
                        BRONZE_GOLD,
                        BRONZE_WELL,
                        alpha,
                        content_hover,
                        8.8,
                    );
                    if vr.bottom >= viewport.top && vr.top <= viewport.bottom {
                        hits.direct_variant_btns.push((vr, slot.item_id.clone()));
                    }
                }

                let (price_lbl, price_col) = format_price_or_craft(
                    lang,
                    st.session.live_match_active,
                    st.session.gold,
                    slot.cost,
                    &slot.craft,
                );
                draw_text_simple(
                    dc,
                    gfx,
                    &price_lbl,
                    f_right,
                    rect(right - 56.0, ty, 56.0, 18.0),
                    price_col,
                );
                ty += 20.0;

                if slot.craft.antique_wait_shop_roll {
                    draw_text_simple(
                        dc,
                        gfx,
                        tr(lang, UiKey::OverlayAntiqueRoll),
                        f_sm,
                        rect(LEFT_COL_X + 22.0, ty, CONTENT_W - 30.0, 18.0),
                        ANTIQUE_PURP,
                    );
                    ty += 20.0;
                }

                if !slot.owned && !slot.craft.root.children.is_empty() {
                    draw_craft_nodes(
                        dc,
                        gfx,
                        st.db,
                        lang,
                        &slot.craft.root.children,
                        LEFT_COL_X + 16.0,
                        right,
                        &mut ty,
                        0,
                        shop_ids,
                        teal_well,
                        f_sm,
                        f_micro,
                        f_right,
                    );
                }
            }

            if has_flex {
                ty += 2.0;
                draw_text_simple(
                    dc,
                    gfx,
                    tr(lang, UiKey::FlexDrawerLabel),
                    f_sm_bold,
                    rect(LEFT_COL_X + 8.0, ty + 3.0, 42.0, 22.0),
                    BRONZE_GOLD,
                );
                let chip_x0 = LEFT_COL_X + 52.0;
                let chip_w = 120.0f32;
                let chip_gap = 4.0f32;
                for (fi, flex) in kit.flex_items.iter().take(3).enumerate() {
                    let fx = chip_x0 + (fi as f32) * (chip_w + chip_gap);
                    let fr = rect(fx, ty + 2.0, chip_w, 26.0);
                    let f_hov = hovered(fr, content_hover);
                    let f_st = ui_chrome::resolve_interactive_style(
                        if flex.starred {
                            HoverTone::Active
                        } else {
                            HoverTone::Standard
                        },
                        flex.starred,
                        f_hov,
                        alpha,
                        if flex.starred { BRONZE_WELL } else { BG_SLATE_2 },
                        if flex.starred { BRONZE_GOLD } else { BRONZE_DARK },
                        if flex.starred { BRONZE_GOLD } else { TEXT_IVORY },
                    );
                    fill_chamfer_rect(dc, gfx, fr, 2.5, f_st.bg);
                    stroke_chamfer_rect(dc, gfx, fr, 2.5, f_st.border, f_st.stroke_w);
                    let ir = rect(fx + 2.0, ty + 2.5, 34.0, 25.0);
                    let _ = draw_item_icon(dc, gfx, flex.icon_id, ir);
                    let fname = item_name(lang, &flex.item_id, &flex.zh, &flex.en);
                    let short_f = truncate_chars(&fname, if lang.is_zh() { 4 } else { 7 });
                    draw_text_simple(
                        dc,
                        gfx,
                        &short_f,
                        f_micro,
                        rect(fx + 38.0, ty + 2.0, 62.0, 26.0),
                        f_st.fg,
                    );
                    draw_text_simple(
                        dc,
                        gfx,
                        if flex.starred { "★" } else { "☆" },
                        f_sm_bold,
                        rect(fx + 100.0, ty + 2.0, 18.0, 26.0),
                        if flex.starred || f_hov { f_st.fg } else { TEXT_IRON },
                    );
                    let clipped = D2D_RECT_F {
                        left: fr.left,
                        top: fr.top.max(viewport.top),
                        right: fr.right,
                        bottom: fr.bottom.min(viewport.bottom),
                    };
                    if clipped.bottom > clipped.top {
                        hits.direct_star_btns.push((clipped, flex.item_id.clone()));
                    }
                }
            }
        }
    }

    cy
}

/// 2-column compact transition item grid (`过渡装`, default unstarred, clickable to star or expand craft tree).
#[allow(clippy::too_many_arguments)]
fn draw_transition_grid(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &MidwayRenderState<'_>,
    transitions: &[RecommendedTransitionItem],
    cy: f32,
    viewport: D2D_RECT_F,
    shop_ids: &HashSet<String>,
    alpha: SurfaceAlphaProfile,
    content_hover: Option<(f32, f32)>,
    bg_slate_2: D2D1_COLOR_F,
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
    let as_rec = |t: &RecommendedTransitionItem| -> RecommendedItem {
        RecommendedItem {
            item_id: t.transition.item_id.clone(),
            icon_id: t.icon_id,
            zh: t.zh.clone(),
            blurb_zh: t.blurb_zh.clone(),
            category: t.category,
            bucket: ItemBucket::Core,
            cost: t.cost,
            win_points: t.transition.delta_pct,
            pick_rate: 0.0,
            sample_runs: t.transition.sample_n as f32,
            in_native_pool: true,
            starred: t.starred,
            has_owned_parts: t.has_owned_parts,
            teammate_aura_note: None,
            craft: t.craft.clone(),
        }
    };
    let recs: Vec<RecommendedItem> = transitions.iter().map(as_rec).collect();
    let refs: Vec<&RecommendedItem> = recs.iter().collect();
    draw_two_col_ref_grid(
        dc,
        gfx,
        st,
        &refs,
        cy,
        viewport,
        shop_ids,
        alpha,
        content_hover,
        bg_slate_2,
        antique_well,
        teal_well,
        f_card_title,
        f_body,
        f_sm,
        f_sm_bold,
        f_micro,
        f_right,
        f_star,
        hits,
    )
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
    alpha: SurfaceAlphaProfile,
    content_hover: Option<(f32, f32)>,
    bg_slate_2: D2D1_COLOR_F,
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
                alpha,
                content_hover,
                bg_slate_2,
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
                alpha,
                content_hover,
                bg_slate_2,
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
                        alpha,
                        content_hover,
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
    alpha: SurfaceAlphaProfile,
    content_hover: Option<(f32, f32)>,
    bg_slate_2: D2D1_COLOR_F,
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

    let lang = st.lang;
    let is_antique = rec.category == ItemCategory::Antique;
    let is_expanded = st.session.expanded_items.contains(&rec.item_id);
    let star_r = rect(x + COL_W - 22.0, y + 3.0, 20.0, 20.0);
    let star_hov = hovered(star_r, content_hover);
    let card_hov = hovered(card_r, content_hover) && !star_hov;
    let card_tone = if rec.starred {
        HoverTone::Active
    } else if is_antique {
        HoverTone::Accent
    } else {
        HoverTone::CardRow
    };
    let card_st = ui_chrome::resolve_interactive_style(
        card_tone,
        rec.starred,
        card_hov,
        alpha,
        if rec.starred {
            BRONZE_WELL
        } else if is_antique {
            ANTIQUE_WELL
        } else {
            BG_SLATE_1
        },
        if rec.starred || is_expanded {
            BRONZE_GOLD
        } else if is_antique {
            rgba(156, 102, 212, 0.72)
        } else {
            BRONZE_DARK
        },
        TEXT_IVORY,
    );

    fill_chamfer_rect(dc, gfx, card_r, 3.5, card_st.bg);
    stroke_chamfer_rect(
        dc,
        gfx,
        card_r,
        3.5,
        card_st.border,
        if rec.starred || is_expanded || card_hov {
            card_st.stroke_w.max(1.0)
        } else {
            0.8
        },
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

    // Line 1: Localized official item name + compact `古` badge (if antique) + rightmost star button
    let item_en = st
        .db
        .item(&rec.item_id)
        .map(|it| it.en.as_str())
        .unwrap_or(&rec.zh);
    let loc_name = item_name(lang, &rec.item_id, &rec.zh, item_en);
    let max_name_chars = if lang.is_zh() {
        if is_antique { 6 } else { 8 }
    } else if is_antique {
        11
    } else {
        14
    };
    let display_name = truncate_chars(&loc_name, max_name_chars);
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
        draw_text_simple(dc, gfx, lang.pick("古", "A"), f_micro, badge_r, ANTIQUE_PURP);
    }

    let star_st = ui_chrome::resolve_interactive_style(
        if rec.starred {
            HoverTone::Active
        } else {
            HoverTone::Standard
        },
        rec.starred,
        star_hov,
        alpha,
        if rec.starred { BRONZE_WELL } else { BG_SLATE_2 },
        if rec.starred { BRONZE_GOLD } else { BRONZE_DARK },
        if rec.starred { BRONZE_GOLD } else { TEXT_IRON },
    );
    if star_hov {
        fill_chamfer_rect(dc, gfx, star_r, 2.0, star_st.bg);
        stroke_chamfer_rect(dc, gfx, star_r, 2.0, star_st.border, star_st.stroke_w);
    }
    draw_text_simple(
        dc,
        gfx,
        if rec.starred { "★" } else { "☆" },
        f_star,
        star_r,
        star_st.fg,
    );

    // Line 2 Left:
    // - Utility bucket: pick rate
    // - Core / Transition / Other: win-rate delta (`+X.X%` green, zero/negative soft neutral ash)
    if rec.bucket == ItemBucket::Utility {
        let pick_pct = (rec.pick_rate * 100.0).round().max(1.0) as i32;
        let pick_lbl = if lang.is_zh() {
            format!("出场 {pick_pct}%")
        } else {
            format!("Pick {pick_pct}%")
        };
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
        let wp_lbl = if rec.in_native_pool {
            format!(
                "{} {}",
                tr(lang, UiKey::WinRateShort),
                format_win_points(rec.win_points)
            )
        } else {
            format_win_points(rec.win_points)
        };
        let wp_w = if rec.in_native_pool { 72.0 } else { 44.0 };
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
            rect(x + 46.0, y + 22.0, wp_w, 16.0),
            wp_col,
        );

        // Subtle muted off-pool badge on line 2 for off-pool items inside Other (zero crowding on line 1)
        if !rec.in_native_pool {
            let tag_r = rect(x + 90.0, y + 23.5, 24.0, 13.0);
            fill_chamfer_rect(dc, gfx, tag_r, 2.0, bg_slate_2);
            stroke_rect(dc, tag_r, BRONZE_DARK, 0.7);
            draw_text_simple(dc, gfx, lang.pick("他池", "Off"), f_micro, tag_r, TEXT_IRON);
        }
    }

    // Line 2 Right: Honest Price / Live Craft Status
    let (price_lbl, price_col) = format_price_or_craft(
        lang,
        st.session.live_match_active,
        st.session.gold,
        rec.cost,
        &rec.craft,
    );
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
    alpha: SurfaceAlphaProfile,
    content_hover: Option<(f32, f32)>,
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

    // Header: Localized Item name + optional `[换配方]` button + 1-line blurb (zh only)
    let lang = st.lang;
    let item_en = st
        .db
        .item(&rec.item_id)
        .map(|it| it.en.as_str())
        .unwrap_or(&rec.zh);
    let loc_name = item_name(lang, &rec.item_id, &rec.zh, item_en);
    draw_text_simple(
        dc,
        gfx,
        &loc_name,
        f_card_title,
        rect(x + 8.0, y + 4.0, w - 104.0, 16.0),
        BRONZE_GOLD,
    );

    let mut variant_rect = None;
    if rec.craft.variant_count > 1 {
        let vr = rect(x + w - 76.0, y + 4.0, 68.0, 17.0);
        let variant_lbl = format!(
            "{} {}/{}",
            tr(lang, UiKey::AltRecipe),
            rec.craft.variant_index + 1,
            rec.craft.variant_count
        );
        ui_chrome::draw_chip(
            dc,
            gfx,
            vr,
            &variant_lbl,
            true,
            BRONZE_GOLD,
            BRONZE_WELL,
            alpha,
            content_hover,
            9.0,
        );
        if vr.bottom >= viewport.top && vr.top <= viewport.bottom {
            variant_rect = Some(vr);
        }
    }

    if lang.is_zh() {
        draw_text_simple(
            dc,
            gfx,
            &rec.blurb_zh,
            f_body,
            rect(x + 8.0, y + 20.0, w - 16.0, 16.0),
            TEXT_ASH,
        );
    }

    let mut ty = y + header_h;
    if rec.craft.antique_wait_shop_roll {
        draw_text_simple(
            dc,
            gfx,
            tr(lang, UiKey::OverlayAntiqueRoll),
            f_sm,
            rect(x + 8.0, ty, w - 16.0, 18.0),
            ANTIQUE_PURP,
        );
        ty += 20.0;
    }

    draw_craft_nodes(
        dc,
        gfx,
        st.db,
        lang,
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
    db: &MidwayDb,
    lang: Language,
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
            lang.pick("卷", "R")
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
        let node_name = if node.is_recipe_scroll {
            lang.pick10([
                "卷轴", "卷軸", "Recipe", "Рецепт", "レシピ",
                "조합법", "Rezept", "Recette", "Receta", "Receita",
            ])
            .to_string()
        } else {
            let en = db
                .item(&node.item_id)
                .map(|it| it.en.as_str())
                .unwrap_or(&node.zh);
            item_name(lang, &node.item_id, &node.zh, en)
        };
        draw_text_simple(
            dc,
            gfx,
            &node_name,
            f_sm,
            rect(tx, row_y, (right - tx - 108.0).max(40.0), 18.0),
            name_col,
        );

        if !node.owned && !node.is_recipe_scroll && shop_ids.contains(&node.item_id) {
            let sr = rect(right - 104.0, row_y + 2.0, 48.0, 14.0);
            fill_chamfer_rect(dc, gfx, sr, 2.0, teal_well);
            stroke_rect(dc, sr, TEAL_ACCENT, 0.7);
            let shop_lbl = lang.pick10([
                "商店可买", "商店可買", "In Shop", "В лавке", "販売中",
                "상점", "Im Shop", "En stock", "En tienda", "Na loja",
            ]);
            draw_text_simple(dc, gfx, shop_lbl, f_micro, sr, TEAL_ACCENT);
        }

        let cost_txt = if node.owned {
            lang.pick10([
                "已有", "已有", "Owned", "Есть", "所持", "보유", "Besitz", "Acquis", "Tuyo", "Tem",
            ])
            .to_string()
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
                db,
                lang,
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
