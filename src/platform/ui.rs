use crate::core::engine::DraftReport;
use crate::core::gsi::GamePhase;
use crate::core::model::{DraftState, HeroDb, Side, SlotTarget, ROLE_NAMES};
use crate::core::search::SearchHit;
use crate::platform::d2d::{
    draw_line, draw_text_simple, fill_rect, fill_round_rect, rgba, stroke_round_rect,
    GraphicsEngine,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING,
};

pub const EXPANDED_W: f32 = 420.0;
pub const EXPANDED_H: f32 = 528.0;
pub const COLLAPSED_W: f32 = 188.0;
pub const COLLAPSED_H: f32 = 36.0;

// Unified flat tactical palette (Zero Skeuomorphism, WCAG AA >= 4.5:1)
const BG_BASE: D2D1_COLOR_F = rgba(13, 17, 23, 0.97);
const BG_SURFACE: D2D1_COLOR_F = rgba(21, 27, 36, 1.0);
const BG_ELEVATED: D2D1_COLOR_F = rgba(27, 35, 47, 1.0);
const BG_HOVER: D2D1_COLOR_F = rgba(34, 45, 60, 1.0);
const BORDER_SUBTLE: D2D1_COLOR_F = rgba(42, 54, 72, 1.0);
const BORDER_ACTIVE: D2D1_COLOR_F = rgba(56, 189, 248, 0.85);

const TEXT_PRIMARY: D2D1_COLOR_F = rgba(241, 245, 249, 1.0);
const TEXT_SECONDARY: D2D1_COLOR_F = rgba(148, 163, 184, 1.0);
const TEXT_MUTED: D2D1_COLOR_F = rgba(100, 116, 139, 1.0);

const RADIANT: D2D1_COLOR_F = rgba(20, 184, 166, 1.0);
const RADIANT_BG: D2D1_COLOR_F = rgba(15, 46, 43, 0.92);
const DIRE: D2D1_COLOR_F = rgba(244, 63, 94, 1.0);
const DIRE_BG: D2D1_COLOR_F = rgba(49, 18, 27, 0.92);

const WIN_POS: D2D1_COLOR_F = rgba(34, 197, 94, 1.0);
const WIN_NEG: D2D1_COLOR_F = rgba(248, 113, 113, 1.0);
const AMBER: D2D1_COLOR_F = rgba(245, 158, 11, 1.0);
const AMBER_BG: D2D1_COLOR_F = rgba(54, 38, 12, 0.90);

#[derive(Debug, Default, Clone)]
pub struct UiHitMap {
    pub drag_bar: D2D_RECT_F,
    pub btn_pin: D2D_RECT_F,
    pub btn_collapse: D2D_RECT_F,
    pub btn_clear: D2D_RECT_F,
    pub btn_close: D2D_RECT_F,
    pub ally_slots: [D2D_RECT_F; 5],
    pub enemy_slots: [D2D_RECT_F; 5],
    pub search_box: D2D_RECT_F,
    pub search_hits: Vec<(D2D_RECT_F, u16)>,
    pub role_tabs: [D2D_RECT_F; 6], // 0 = Auto/全部, 1..=5 = Pos 1..5
    pub btn_comfort_filter: D2D_RECT_F,
    pub rec_rows: Vec<(D2D_RECT_F, D2D_RECT_F, u16)>, // (row_rect, star_rect, hero_id)
    pub btn_refresh: D2D_RECT_F,
    pub caret_pos: (f32, f32),
}

pub struct UiRenderState<'a> {
    pub db: &'a HeroDb,
    pub draft: &'a DraftState,
    pub report: &'a DraftReport,
    pub collapsed: bool,
    pub pinned_topmost: bool,
    pub active_slot: Option<SlotTarget>,
    pub search_active: bool,
    pub search_query: &'a str,
    pub ime_comp: &'a str,
    pub search_hits: &'a [SearchHit],
    pub selected_hit_idx: usize,
    pub gsi_connected: bool,
    pub gsi_phase: GamePhase,
    pub has_gsi_launch_opt: bool,
    pub dota_found: bool,
    pub vision_active: bool,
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

pub fn render_ui(dc: &ID2D1DeviceContext, gfx: &GraphicsEngine, st: &UiRenderState<'_>) -> UiHitMap {
    if st.collapsed {
        return render_collapsed(dc, gfx, st);
    }
    render_expanded(dc, gfx, st)
}

fn render_collapsed(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &UiRenderState<'_>,
) -> UiHitMap {
    let mut hits = UiHitMap::default();
    let bounds = rect(0.5, 0.5, COLLAPSED_W - 1.0, COLLAPSED_H - 1.0);
    fill_round_rect(dc, bounds, 2.0, BG_BASE);
    stroke_round_rect(dc, bounds, 2.0, BORDER_SUBTLE, 1.0);

    // Dual-side Bauhaus brand stripe on left edge
    fill_rect(dc, rect(1.0, 1.0, 4.0, (COLLAPSED_H - 2.0) * 0.5), RADIANT);
    fill_rect(
        dc,
        rect(1.0, 1.0 + (COLLAPSED_H - 2.0) * 0.5, 4.0, (COLLAPSED_H - 2.0) * 0.5),
        DIRE,
    );

    let Ok(f_bold) = gfx.create_text_format(
        12.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_sm) = gfx.create_text_format(
        11.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_btn) = gfx.create_text_format(
        12.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };

    draw_text_simple(dc, gfx, "DotaBP", &f_bold, rect(12.0, 0.0, 56.0, COLLAPSED_H), TEXT_PRIMARY);

    let win_pct = st.report.baseline_win_prob * 100.0;
    let status_txt = if !st.draft.ally_ids().is_empty() || !st.draft.enemy_ids().is_empty() {
        format!("{win_pct:.1}% 胜率")
    } else if st.gsi_connected {
        "GSI 已连".to_string()
    } else {
        "Alt+B 展开".to_string()
    };
    let status_col = if win_pct >= 51.0 {
        WIN_POS
    } else if win_pct <= 49.0 && (!st.draft.ally_ids().is_empty() || !st.draft.enemy_ids().is_empty()) {
        WIN_NEG
    } else {
        TEXT_SECONDARY
    };
    draw_text_simple(dc, gfx, &status_txt, &f_sm, rect(68.0, 0.0, 86.0, COLLAPSED_H), status_col);

    hits.btn_collapse = rect(COLLAPSED_W - 30.0, 5.0, 24.0, 26.0);
    if hovered(hits.btn_collapse, st.hover_pos) {
        fill_round_rect(dc, hits.btn_collapse, 2.0, BG_HOVER);
    }
    draw_text_simple(dc, gfx, "▾", &f_btn, hits.btn_collapse, TEXT_PRIMARY);

    hits.drag_bar = rect(0.0, 0.0, COLLAPSED_W - 32.0, COLLAPSED_H);
    hits
}

fn render_expanded(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &UiRenderState<'_>,
) -> UiHitMap {
    let mut hits = UiHitMap::default();
    let pad = 12.0f32;
    let inner_w = EXPANDED_W - pad * 2.0;

    // Outer frame
    let frame = rect(0.5, 0.5, EXPANDED_W - 1.0, EXPANDED_H - 1.0);
    fill_round_rect(dc, frame, 2.0, BG_BASE);
    stroke_round_rect(dc, frame, 2.0, BORDER_SUBTLE, 1.0);

    // Text formats (3 clean tiers)
    let Ok(f_title) = gfx.create_text_format(
        13.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_body_bold) = gfx.create_text_format(
        13.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_body) = gfx.create_text_format(
        12.0,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_center) = gfx.create_text_format(
        11.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_right_bold) = gfx.create_text_format(
        13.0,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_sm) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_sm_right) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };

    // 1. Top title bar (y: 0..34)
    fill_rect(dc, rect(1.0, 1.0, EXPANDED_W - 2.0, 33.0), BG_SURFACE);
    draw_line(dc, 1.0, 34.0, EXPANDED_W - 1.0, 34.0, BORDER_SUBTLE, 1.0);

    // Mini Bauhaus dual-side logo mark
    fill_rect(dc, rect(pad, 10.0, 7.0, 14.0), RADIANT);
    fill_rect(dc, rect(pad + 7.0, 10.0, 7.0, 14.0), DIRE);
    fill_rect(dc, rect(pad + 5.0, 15.0, 4.0, 4.0), TEXT_PRIMARY);

    draw_text_simple(dc, gfx, "DotaBP", &f_title, rect(pad + 20.0, 1.0, 62.0, 33.0), TEXT_PRIMARY);

    let side_badge = match st.draft.my_side {
        Some(Side::Radiant) => ("己方·天辉", RADIANT, RADIANT_BG),
        Some(Side::Dire) => ("己方·夜魇", DIRE, DIRE_BG),
        None => ("自由推演", TEXT_SECONDARY, BG_ELEVATED),
    };
    let sb_rect = rect(pad + 82.0, 8.0, 68.0, 18.0);
    fill_round_rect(dc, sb_rect, 2.0, side_badge.2);
    draw_text_simple(dc, gfx, side_badge.0, &f_center, sb_rect, side_badge.1);

    // Right window controls
    let btn_y = 6.0;
    let btn_h = 22.0;
    hits.btn_close = rect(EXPANDED_W - pad - 24.0, btn_y, 24.0, btn_h);
    hits.btn_collapse = rect(EXPANDED_W - pad - 52.0, btn_y, 24.0, btn_h);
    hits.btn_clear = rect(EXPANDED_W - pad - 86.0, btn_y, 30.0, btn_h);
    hits.btn_pin = rect(EXPANDED_W - pad - 122.0, btn_y, 32.0, btn_h);
    hits.drag_bar = rect(0.0, 0.0, hits.btn_pin.left - 4.0, 34.0);

    let draw_hdr_btn = |r: D2D_RECT_F, label: &str, active: bool| {
        if hovered(r, st.hover_pos) {
            fill_round_rect(dc, r, 2.0, BG_HOVER);
        } else if active {
            fill_round_rect(dc, r, 2.0, RADIANT_BG);
        }
        draw_text_simple(
            dc,
            gfx,
            label,
            &f_center,
            r,
            if active { RADIANT } else { TEXT_SECONDARY },
        );
    };
    draw_hdr_btn(hits.btn_pin, if st.pinned_topmost { "顶" } else { "浮" }, st.pinned_topmost);
    draw_hdr_btn(hits.btn_clear, "新局", false);
    draw_hdr_btn(hits.btn_collapse, "—", false);
    draw_hdr_btn(hits.btn_close, "×", false);

    // 2. 5v5 Top Draft Slots (y: 42..112)
    let slot_gap = 6.0f32;
    let slot_w = (inner_w - slot_gap * 4.0) / 5.0;
    let slot_h = 28.0f32;

    // Ally row (y: 42)
    let ally_y = 42.0;
    for i in 0..5 {
        let sx = pad + (slot_w + slot_gap) * (i as f32);
        let sr = rect(sx, ally_y, slot_w, slot_h);
        hits.ally_slots[i] = sr;
        let is_active = st.active_slot == Some(SlotTarget::Ally(i));
        let bg = if st.draft.allies[i].is_some() {
            RADIANT_BG
        } else if hovered(sr, st.hover_pos) {
            BG_HOVER
        } else {
            BG_SURFACE
        };
        fill_round_rect(dc, sr, 2.0, bg);
        fill_rect(dc, rect(sx, ally_y, slot_w, 2.0), RADIANT);
        stroke_round_rect(
            dc,
            sr,
            2.0,
            if is_active { BORDER_ACTIVE } else { BORDER_SUBTLE },
            if is_active { 1.5 } else { 1.0 },
        );
        let label = match st.draft.allies[i].and_then(|id| st.db.hero(id)) {
            Some(h) => h.zh.as_str(),
            None => match i {
                0 => "+ 己1",
                1 => "+ 己2",
                2 => "+ 己3",
                3 => "+ 己4",
                _ => "+ 己5",
            },
        };
        draw_text_simple(
            dc,
            gfx,
            label,
            &f_center,
            rect(sx + 2.0, ally_y + 2.0, slot_w - 4.0, slot_h - 2.0),
            if st.draft.allies[i].is_some() {
                TEXT_PRIMARY
            } else {
                TEXT_MUTED
            },
        );
    }

    // Enemy row (y: 76)
    let enemy_y = 76.0;
    for i in 0..5 {
        let sx = pad + (slot_w + slot_gap) * (i as f32);
        let sr = rect(sx, enemy_y, slot_w, slot_h);
        hits.enemy_slots[i] = sr;
        let is_active = st.active_slot == Some(SlotTarget::Enemy(i));
        let bg = if st.draft.enemies[i].is_some() {
            DIRE_BG
        } else if hovered(sr, st.hover_pos) {
            BG_HOVER
        } else {
            BG_SURFACE
        };
        fill_round_rect(dc, sr, 2.0, bg);
        fill_rect(dc, rect(sx, enemy_y, slot_w, 2.0), DIRE);
        stroke_round_rect(
            dc,
            sr,
            2.0,
            if is_active { BORDER_ACTIVE } else { BORDER_SUBTLE },
            if is_active { 1.5 } else { 1.0 },
        );
        let label = match st.draft.enemies[i].and_then(|id| st.db.hero(id)) {
            Some(h) => h.zh.as_str(),
            None => match i {
                0 => "+ 敌1",
                1 => "+ 敌2",
                2 => "+ 敌3",
                3 => "+ 敌4",
                _ => "+ 敌5",
            },
        };
        draw_text_simple(
            dc,
            gfx,
            label,
            &f_center,
            rect(sx + 2.0, enemy_y + 2.0, slot_w - 4.0, slot_h - 2.0),
            if st.draft.enemies[i].is_some() {
                TEXT_PRIMARY
            } else {
                TEXT_MUTED
            },
        );
    }

    // 3. Quick Search Bar (y: 112..142)
    let search_y = 112.0;
    hits.search_box = rect(pad, search_y, inner_w, 28.0);
    fill_round_rect(dc, hits.search_box, 2.0, BG_SURFACE);
    stroke_round_rect(
        dc,
        hits.search_box,
        2.0,
        if st.search_active {
            BORDER_ACTIVE
        } else {
            BORDER_SUBTLE
        },
        if st.search_active { 1.5 } else { 1.0 },
    );

    let slot_hint = match st.active_slot {
        Some(SlotTarget::Ally(i)) => format!("填入己方 {}号槽 · ", i + 1),
        Some(SlotTarget::Enemy(i)) => format!("填入敌方 {}号槽 · ", i + 1),
        None => String::new(),
    };
    let display_q = if st.search_query.is_empty() && st.ime_comp.is_empty() {
        if st.search_active {
            format!("{slot_hint}输入拼音/中文/简称 (如 df, sf, 卡尔) 回车秒填")
        } else {
            "点击上方槽位或按 Alt+B 搜索填选英雄 (支持拼音/俗称)".to_string()
        }
    } else if st.ime_comp.is_empty() {
        format!("{slot_hint}{}|", st.search_query)
    } else {
        format!("{slot_hint}{}[{}]", st.search_query, st.ime_comp)
    };
    let q_color = if st.search_query.is_empty() && st.ime_comp.is_empty() {
        TEXT_MUTED
    } else {
        TEXT_PRIMARY
    };
    draw_text_simple(
        dc,
        gfx,
        &display_q,
        &f_body,
        rect(pad + 8.0, search_y, inner_w - 16.0, 28.0),
        q_color,
    );
    hits.caret_pos = (pad + 12.0, search_y + 24.0);

    // 4. Role Tabs + Comfort Pool Toggle (y: 148..174)
    let tab_y = 148.0;
    let tab_h = 24.0;
    let comfort_w = 72.0;
    let tabs_total_w = inner_w - comfort_w - 8.0;
    let tab_w = tabs_total_w / 6.0;
    let tab_labels = ["自动", "1号", "2号", "3号", "4号", "5号"];

    for i in 0..6 {
        let tr = rect(pad + tab_w * (i as f32), tab_y, tab_w - 2.0, tab_h);
        hits.role_tabs[i] = tr;
        let selected = match (i, st.draft.role_filter) {
            (0, None) => true,
            (k, Some(r)) if k == r + 1 => true,
            _ => false,
        };
        let bg = if selected {
            RADIANT_BG
        } else if hovered(tr, st.hover_pos) {
            BG_HOVER
        } else {
            BG_SURFACE
        };
        fill_round_rect(dc, tr, 2.0, bg);
        stroke_round_rect(
            dc,
            tr,
            2.0,
            if selected { RADIANT } else { BORDER_SUBTLE },
            1.0,
        );
        draw_text_simple(
            dc,
            gfx,
            tab_labels[i],
            &f_center,
            tr,
            if selected { RADIANT } else { TEXT_SECONDARY },
        );
    }

    hits.btn_comfort_filter = rect(pad + inner_w - comfort_w, tab_y, comfort_w, tab_h);
    fill_round_rect(
        dc,
        hits.btn_comfort_filter,
        2.0,
        if st.draft.comfort_only {
            AMBER_BG
        } else if hovered(hits.btn_comfort_filter, st.hover_pos) {
            BG_HOVER
        } else {
            BG_SURFACE
        },
    );
    stroke_round_rect(
        dc,
        hits.btn_comfort_filter,
        2.0,
        if st.draft.comfort_only {
            AMBER
        } else {
            BORDER_SUBTLE
        },
        1.0,
    );
    draw_text_simple(
        dc,
        gfx,
        "★ 顺手池",
        &f_center,
        hits.btn_comfort_filter,
        if st.draft.comfort_only {
            AMBER
        } else {
            TEXT_SECONDARY
        },
    );

    // 5. Top 6 Recommendations List (y: 180..456, 6 rows x 44px + 2px gap)
    let list_y = 180.0;
    let row_h = 44.0;
    let row_gap = 2.0;

    if st.report.recommendations.is_empty() {
        let empty_r = rect(pad, list_y + 20.0, inner_w, 40.0);
        let msg = if st.draft.comfort_only {
            "顺手池为空 — 点击推荐英雄左侧 ★ 即可加入本地顺手池"
        } else {
            "暂无匹配候选英雄"
        };
        draw_text_simple(dc, gfx, msg, &f_center, empty_r, TEXT_MUTED);
    }

    for (idx, rec) in st.report.recommendations.iter().take(6).enumerate() {
        let ry = list_y + (row_h + row_gap) * (idx as f32);
        let rr = rect(pad, ry, inner_w, row_h);
        let star_r = rect(pad + 4.0, ry + 6.0, 24.0, 32.0);
        hits.rec_rows.push((rr, star_r, rec.hero_id));

        let row_bg = if hovered(rr, st.hover_pos) && !st.search_active {
            BG_HOVER
        } else if idx == 0 {
            BG_ELEVATED
        } else {
            BG_SURFACE
        };
        fill_round_rect(dc, rr, 2.0, row_bg);
        if idx == 0 {
            fill_rect(dc, rect(pad, ry, 3.0, row_h), RADIANT);
        }

        // Star icon
        draw_text_simple(
            dc,
            gfx,
            if rec.is_comfort { "★" } else { "☆" },
            &f_center,
            star_r,
            if rec.is_comfort { AMBER } else { TEXT_MUTED },
        );

        // Hero name + role pill
        draw_text_simple(
            dc,
            gfx,
            &rec.zh,
            &f_body_bold,
            rect(pad + 30.0, ry + 3.0, 108.0, 20.0),
            TEXT_PRIMARY,
        );
        let role_r = rect(pad + 138.0, ry + 5.0, 44.0, 16.0);
        fill_round_rect(dc, role_r, 2.0, BG_BASE);
        draw_text_simple(dc, gfx, ROLE_NAMES[rec.best_role], &f_center, role_r, TEXT_SECONDARY);

        // Top reasons (joined cleanly on line 2)
        let reasons_str = rec.reasons.join("  ·  ");
        draw_text_simple(
            dc,
            gfx,
            &reasons_str,
            &f_sm,
            rect(pad + 30.0, ry + 23.0, inner_w - 122.0, 18.0),
            TEXT_SECONDARY,
        );

        // Right winrate + delta bar
        let wr_str = format!("{:.1}%", rec.win_prob * 100.0);
        let delta_str = if rec.delta_pct >= 0.0 {
            format!("+{:.1}%", rec.delta_pct)
        } else {
            format!("{:.1}%", rec.delta_pct)
        };
        let wr_col = if rec.delta_pct >= 0.0 { WIN_POS } else { WIN_NEG };

        draw_text_simple(
            dc,
            gfx,
            &wr_str,
            &f_right_bold,
            rect(pad + inner_w - 86.0, ry + 3.0, 80.0, 19.0),
            wr_col,
        );
        draw_text_simple(
            dc,
            gfx,
            &delta_str,
            &f_sm_right,
            rect(pad + inner_w - 86.0, ry + 20.0, 80.0, 14.0),
            TEXT_SECONDARY,
        );

        // Flat net-gain bar
        let bar_x = pad + inner_w - 82.0;
        let bar_y = ry + 36.0;
        let bar_w = 76.0;
        fill_rect(dc, rect(bar_x, bar_y, bar_w, 3.0), BG_BASE);
        let frac = ((rec.delta_pct + 8.0) / 16.0).clamp(0.08, 1.0) as f32;
        fill_rect(dc, rect(bar_x, bar_y, bar_w * frac, 3.0), wr_col);
    }

    // 6. Bottom Enemy Threat Warning + Status Footer (y: 462..520)
    let threat_y = 462.0;
    let threat_r = rect(pad, threat_y, inner_w, 24.0);
    fill_round_rect(dc, threat_r, 2.0, AMBER_BG);
    let threat_text = if let Some(top) = st.report.enemy_threats.first() {
        let mut s = format!("⚠ 防抢/Ban: {} (+{:.1}% {})", top.zh, top.threat_pct, top.reason);
        if let Some(sec) = st.report.enemy_threats.get(1) {
            s.push_str(&format!(" · {}", sec.zh));
        }
        s
    } else {
        "⚠ 填入己方英雄后自动预警敌方高威胁抢选 / Ban".to_string()
    };
    draw_text_simple(
        dc,
        gfx,
        &threat_text,
        &f_sm,
        rect(pad + 8.0, threat_y, inner_w - 16.0, 24.0),
        AMBER,
    );

    // Status row (y: 492..518)
    let foot_y = 492.0;
    let gsi_dot_col = if st.gsi_connected { WIN_POS } else { TEXT_MUTED };
    let vis_dot_col = if st.vision_active { WIN_POS } else { TEXT_MUTED };

    fill_round_rect(dc, rect(pad, foot_y + 9.0, 6.0, 6.0), 3.0, gsi_dot_col);
    let gsi_label = if st.gsi_connected {
        match st.gsi_phase {
            GamePhase::HeroSelection => "GSI 选人中",
            GamePhase::StrategyTime => "GSI 策略阶段",
            GamePhase::InGame => "GSI 对局中",
            _ => "GSI 已连",
        }
    } else if !st.has_gsi_launch_opt {
        "GSI 待机 (可加启动项 -gamestateintegration)"
    } else {
        "GSI 就绪"
    };
    draw_text_simple(
        dc,
        gfx,
        gsi_label,
        &f_sm,
        rect(pad + 10.0, foot_y, 240.0, 24.0),
        TEXT_SECONDARY,
    );

    fill_round_rect(dc, rect(pad + 252.0, foot_y + 9.0, 6.0, 6.0), 3.0, vis_dot_col);
    let vis_label = if st.vision_active {
        "识图在线"
    } else if st.dota_found {
        "已见客户端"
    } else {
        "手动模式"
    };
    draw_text_simple(
        dc,
        gfx,
        vis_label,
        &f_sm,
        rect(pad + 262.0, foot_y, 76.0, 24.0),
        TEXT_SECONDARY,
    );

    hits.btn_refresh = rect(pad + inner_w - 58.0, foot_y + 2.0, 58.0, 20.0);
    fill_round_rect(
        dc,
        hits.btn_refresh,
        2.0,
        if hovered(hits.btn_refresh, st.hover_pos) {
            BG_HOVER
        } else {
            BG_SURFACE
        },
    );
    stroke_round_rect(dc, hits.btn_refresh, 2.0, BORDER_SUBTLE, 1.0);
    let ref_label = st.status_toast.unwrap_or("刷新数据");
    draw_text_simple(dc, gfx, ref_label, &f_center, hits.btn_refresh, TEXT_SECONDARY);

    // 7. Search Dropdown Overlay (drawn last so it cleanly floats above list)
    if st.search_active && !st.search_hits.is_empty() {
        let drop_y = search_y + 30.0;
        let item_h = 28.0;
        let count = st.search_hits.len().min(5);
        let drop_r = rect(pad, drop_y, inner_w, item_h * (count as f32) + 4.0);
        fill_round_rect(dc, drop_r, 2.0, BG_BASE);
        stroke_round_rect(dc, drop_r, 2.0, BORDER_ACTIVE, 1.0);

        for (i, hit) in st.search_hits.iter().take(5).enumerate() {
            let hr = rect(pad + 2.0, drop_y + 2.0 + item_h * (i as f32), inner_w - 4.0, item_h);
            hits.search_hits.push((hr, hit.hero_id));
            if i == st.selected_hit_idx || hovered(hr, st.hover_pos) {
                fill_round_rect(dc, hr, 2.0, BG_HOVER);
            }
            draw_text_simple(
                dc,
                gfx,
                &hit.zh,
                &f_body_bold,
                rect(hr.left + 8.0, hr.top, 140.0, item_h),
                TEXT_PRIMARY,
            );
            draw_text_simple(
                dc,
                gfx,
                &hit.en,
                &f_sm,
                rect(hr.left + 150.0, hr.top, 160.0, item_h),
                TEXT_SECONDARY,
            );
            if i == st.selected_hit_idx {
                draw_text_simple(
                    dc,
                    gfx,
                    "Enter 填入",
                    &f_sm_right,
                    rect(hr.right - 84.0, hr.top, 76.0, item_h),
                    RADIANT,
                );
            }
        }
    }

    hits
}
