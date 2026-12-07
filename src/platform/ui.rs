use crate::core::engine::DraftReport;
use crate::core::gsi::GamePhase;
use crate::core::model::{
    DraftAction, DraftMode, DraftState, HeroDb, Side, SlotTarget, SyncSource, ROLE_NAMES,
};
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

pub const EXPANDED_W: f32 = 440.0;
pub const EXPANDED_H: f32 = 556.0;
pub const COLLAPSED_W: f32 = 276.0;
pub const COLLAPSED_H: f32 = 36.0;

// Unified flat esports tactical palette (Zero Skeuomorphism, WCAG AA >= 4.5:1)
const BG_BASE: D2D1_COLOR_F = rgba(13, 17, 23, 0.97);
const BG_SURFACE: D2D1_COLOR_F = rgba(21, 27, 36, 1.0);
const BG_ELEVATED: D2D1_COLOR_F = rgba(27, 35, 47, 1.0);
const BG_HOVER: D2D1_COLOR_F = rgba(34, 45, 60, 1.0);
const BG_BAN_SLOT: D2D1_COLOR_F = rgba(24, 24, 30, 1.0);
const BORDER_SUBTLE: D2D1_COLOR_F = rgba(42, 54, 72, 1.0);
const BORDER_ACTIVE: D2D1_COLOR_F = rgba(56, 189, 248, 0.90);

const TEXT_PRIMARY: D2D1_COLOR_F = rgba(241, 245, 249, 1.0);
const TEXT_SECONDARY: D2D1_COLOR_F = rgba(148, 163, 184, 1.0);
const TEXT_MUTED: D2D1_COLOR_F = rgba(100, 116, 139, 1.0);

const RADIANT: D2D1_COLOR_F = rgba(20, 184, 166, 1.0);
const RADIANT_BG: D2D1_COLOR_F = rgba(15, 46, 43, 0.92);
const DIRE: D2D1_COLOR_F = rgba(244, 63, 94, 1.0);
const DIRE_BG: D2D1_COLOR_F = rgba(49, 18, 27, 0.92);
const BAN_SLASH: D2D1_COLOR_F = rgba(239, 68, 68, 0.88);

const WIN_POS: D2D1_COLOR_F = rgba(34, 197, 94, 1.0);
const WIN_NEG: D2D1_COLOR_F = rgba(248, 113, 113, 1.0);
const AMBER: D2D1_COLOR_F = rgba(245, 158, 11, 1.0);
const AMBER_BG: D2D1_COLOR_F = rgba(54, 38, 12, 0.90);
const CYAN: D2D1_COLOR_F = rgba(56, 189, 248, 1.0);
const CYAN_BG: D2D1_COLOR_F = rgba(14, 42, 58, 0.92);

#[derive(Debug, Default, Clone)]
pub struct UiHitMap {
    pub drag_bar: D2D_RECT_F,
    pub btn_mode: D2D_RECT_F,
    pub btn_pin: D2D_RECT_F,
    pub btn_collapse: D2D_RECT_F,
    pub btn_clear: D2D_RECT_F,
    pub btn_close: D2D_RECT_F,
    pub radiant_picks: [D2D_RECT_F; 5],
    pub dire_picks: [D2D_RECT_F; 5],
    pub radiant_bans: [D2D_RECT_F; 7],
    pub dire_bans: [D2D_RECT_F; 7],
    pub btn_switch_side: D2D_RECT_F,
    pub popover_rect: D2D_RECT_F,
    pub search_hits: Vec<(D2D_RECT_F, u16)>,
    pub role_tabs: [D2D_RECT_F; 6], // 0 = 自动, 1..=5 = Pos 1..5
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
    fill_round_rect(dc, bounds, 3.0, BG_BASE);
    stroke_round_rect(dc, bounds, 3.0, BORDER_SUBTLE, 1.0);

    // Dual-side Bauhaus brand stripe on left edge
    fill_rect(dc, rect(1.0, 1.0, 4.0, (COLLAPSED_H - 2.0) * 0.5), RADIANT);
    fill_rect(
        dc,
        rect(1.0, 1.0 + (COLLAPSED_H - 2.0) * 0.5, 4.0, (COLLAPSED_H - 2.0) * 0.5),
        DIRE,
    );

    let Ok(f_bold) = gfx.create_text_format(
        11.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_sm) = gfx.create_text_format(
        11.0,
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

    // Lead side winrate pill: e.g. `天辉 54%`
    let rad_pct = (st.report.balance.radiant_win_prob * 100.0).round() as i32;
    let dire_pct = 100 - rad_pct;
    let (lead_txt, lead_col, lead_bg) = if rad_pct >= 50 {
        (format!("天辉 {rad_pct}%"), RADIANT, RADIANT_BG)
    } else {
        (format!("夜魇 {dire_pct}%"), DIRE, DIRE_BG)
    };
    let pill_r = rect(10.0, 7.0, 62.0, 22.0);
    fill_round_rect(dc, pill_r, 2.0, lead_bg);
    draw_text_simple(dc, gfx, &lead_txt, &f_bold, rect(15.0, 7.0, 56.0, 22.0), lead_col);

    // Top 2 Ban or Pick recommendation summary: `· 推荐禁用: 帕克 / 玛尔斯`
    let top_names: Vec<&str> = st
        .report
        .recommendations
        .iter()
        .take(2)
        .map(|r| r.zh.as_str())
        .collect();
    let rec_prefix = match st.report.action_mode {
        DraftAction::Ban => "推荐禁用:",
        DraftAction::Pick => "推荐选用:",
    };
    let rec_col = match st.report.action_mode {
        DraftAction::Ban => AMBER,
        DraftAction::Pick => TEXT_PRIMARY,
    };
    let rec_txt = if !top_names.is_empty() {
        format!("· {rec_prefix} {}", top_names.join(" / "))
    } else {
        "· 等待选人阶段...".to_string()
    };
    draw_text_simple(dc, gfx, &rec_txt, &f_sm, rect(78.0, 0.0, 166.0, COLLAPSED_H), rec_col);

    hits.btn_collapse = rect(COLLAPSED_W - 28.0, 5.0, 22.0, 26.0);
    if hovered(hits.btn_collapse, st.hover_pos) {
        fill_round_rect(dc, hits.btn_collapse, 2.0, BG_HOVER);
    }
    draw_text_simple(dc, gfx, "▾", &f_btn, hits.btn_collapse, TEXT_PRIMARY);

    hits.drag_bar = rect(0.0, 0.0, COLLAPSED_W - 30.0, COLLAPSED_H);
    hits
}

fn short_ban_name(zh: &str) -> String {
    let chars: Vec<char> = zh.chars().collect();
    if chars.len() <= 3 {
        zh.to_string()
    } else {
        chars[..2].iter().collect()
    }
}

fn render_expanded(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &UiRenderState<'_>,
) -> UiHitMap {
    let mut hits = UiHitMap::default();
    let pad = 12.0f32;
    let inner_w = EXPANDED_W - pad * 2.0;

    let frame = rect(0.5, 0.5, EXPANDED_W - 1.0, EXPANDED_H - 1.0);
    fill_round_rect(dc, frame, 3.0, BG_BASE);
    stroke_round_rect(dc, frame, 3.0, BORDER_SUBTLE, 1.0);

    let Ok(f_title) = gfx.create_text_format(
        13.0,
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
        11.5,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_center) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_micro) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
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
    let Ok(f_sm) = gfx.create_text_format(
        10.5,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_sm_right) = gfx.create_text_format(
        10.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };

    // 1. Top Header Bar (y: 0..34) — Live Auto-Sync Mode Pill, ZERO manual input bar
    fill_rect(dc, rect(1.0, 1.0, EXPANDED_W - 2.0, 33.0), BG_SURFACE);
    draw_line(dc, 1.0, 34.0, EXPANDED_W - 1.0, 34.0, BORDER_SUBTLE, 1.0);

    // Bauhaus Fulcrum mini emblem (Radiant teal + Dire crimson + obsidian base + tilted lever)
    fill_rect(dc, rect(pad, 10.0, 12.0, 14.0), DIRE);
    fill_rect(dc, rect(pad, 10.0, 12.0, 7.0), RADIANT);
    fill_rect(dc, rect(pad + 3.0, 19.0, 6.0, 5.0), BG_BASE);
    fill_rect(dc, rect(pad + 2.0, 16.0, 4.0, 2.0), TEXT_PRIMARY);
    fill_rect(dc, rect(pad + 6.0, 14.0, 4.0, 2.0), TEXT_PRIMARY);
    fill_rect(dc, rect(pad + 4.0, 19.0, 4.0, 3.0), TEXT_PRIMARY);

    draw_text_simple(dc, gfx, "Fulcrum", &f_title, rect(pad + 18.0, 1.0, 62.0, 33.0), TEXT_PRIMARY);

    // Auto-sync live status pill
    let (sync_label, sync_dot, sync_fg, sync_bg) = match st.draft.sync_source {
        SyncSource::GsiSpectator => ("GSI 观战直连 · 自动跟盘", WIN_POS, WIN_POS, RADIANT_BG),
        SyncSource::VisionAuto => ("实况视觉跟盘 · 自动识图", CYAN, CYAN, CYAN_BG),
        SyncSource::GsiPlayer => ("GSI 选人直连 · 自动跟盘", RADIANT, RADIANT, RADIANT_BG),
        SyncSource::Waiting => ("等待选人阶段...", TEXT_MUTED, TEXT_SECONDARY, BG_ELEVATED),
    };
    let pill_w = 152.0f32;
    let sync_r = rect(pad + 82.0, 7.0, pill_w, 20.0);
    fill_round_rect(dc, sync_r, 10.0, sync_bg);
    fill_round_rect(dc, rect(sync_r.left + 7.0, sync_r.top + 7.0, 6.0, 6.0), 3.0, sync_dot);
    draw_text_simple(
        dc,
        gfx,
        sync_label,
        &f_sm,
        rect(sync_r.left + 17.0, sync_r.top, pill_w - 22.0, 20.0),
        sync_fg,
    );

    // Right window controls
    let btn_y = 6.0;
    let btn_h = 22.0;
    hits.btn_close = rect(EXPANDED_W - pad - 22.0, btn_y, 22.0, btn_h);
    hits.btn_collapse = rect(EXPANDED_W - pad - 46.0, btn_y, 22.0, btn_h);
    hits.btn_clear = rect(EXPANDED_W - pad - 78.0, btn_y, 30.0, btn_h);
    hits.btn_pin = rect(EXPANDED_W - pad - 104.0, btn_y, 24.0, btn_h);
    hits.btn_mode = rect(EXPANDED_W - pad - 140.0, btn_y, 34.0, btn_h);
    hits.drag_bar = rect(0.0, 0.0, hits.btn_mode.left - 4.0, 34.0);

    let draw_hdr_btn = |r: D2D_RECT_F, label: &str, active: bool, accent: D2D1_COLOR_F, accent_bg: D2D1_COLOR_F| {
        if hovered(r, st.hover_pos) {
            fill_round_rect(dc, r, 2.0, BG_HOVER);
        } else if active {
            fill_round_rect(dc, r, 2.0, accent_bg);
        }
        draw_text_simple(
            dc,
            gfx,
            label,
            &f_center,
            r,
            if active { accent } else { TEXT_SECONDARY },
        );
    };
    let is_cm = st.draft.mode == DraftMode::CaptainsMode;
    draw_hdr_btn(
        hits.btn_mode,
        if is_cm { "CM" } else { "AP" },
        is_cm,
        AMBER,
        AMBER_BG,
    );
    draw_hdr_btn(hits.btn_pin, if st.pinned_topmost { "顶" } else { "浮" }, st.pinned_topmost, RADIANT, RADIANT_BG);
    draw_hdr_btn(hits.btn_clear, "新局", false, RADIANT, RADIANT_BG);
    draw_hdr_btn(hits.btn_collapse, "—", false, RADIANT, RADIANT_BG);
    draw_hdr_btn(hits.btn_close, "×", false, RADIANT, RADIANT_BG);

    // 2. Step Timeline + Spectator Win-Rate Balance Bar (y: 40..88)
    let meta_y = 40.0;
    if is_cm {
        let turn = st.draft.current_turn();
        let (step_text, badge_col, badge_bg) = match turn {
            Some(t) => {
                let act_zh = match t.action {
                    DraftAction::Ban => "禁用",
                    DraftAction::Pick => "选用",
                };
                let step_s = t.step_num.map(|n| format!("第{n}手")).unwrap_or_else(|| "进行中".into());
                let clk = t.time_remaining.map(|s| format!(" · 0:{s:02}")).unwrap_or_default();
                let (fg, bg) = match t.action {
                    DraftAction::Ban => (AMBER, AMBER_BG),
                    DraftAction::Pick => (RADIANT, RADIANT_BG),
                };
                (format!("CM {step_s} · {}{act_zh}{clk}", t.side.zh()), fg, bg)
            }
            None => ("CM 队长模式 · 阵容已完赛".to_string(), TEXT_SECONDARY, BG_ELEVATED),
        };
        let step_r = rect(pad, meta_y, 206.0, 20.0);
        fill_round_rect(dc, step_r, 2.0, badge_bg);
        draw_text_simple(dc, gfx, &step_text, &f_center, step_r, badge_col);

        // 24-step mini progress timeline on right
        let done_steps = st.draft.total_picks_and_bans().min(24);
        let cur_step = turn.and_then(|t| t.step_num).unwrap_or(done_steps as u8);
        let tl_x = pad + 214.0;
        let tl_w = inner_w - 214.0;
        let seg_gap = 2.0f32;
        let seg_w = (tl_w - seg_gap * 23.0) / 24.0;
        for i in 0..24 {
            let sx = tl_x + (seg_w + seg_gap) * (i as f32);
            let step_idx = (i + 1) as u8;
            let col = if step_idx < cur_step {
                RADIANT
            } else if step_idx == cur_step {
                if st.report.action_mode == DraftAction::Ban { AMBER } else { CYAN }
            } else {
                BG_ELEVATED
            };
            fill_rect(dc, rect(sx, meta_y + 7.0, seg_w.max(2.0), 6.0), col);
        }
    } else {
        // All Pick mode header strip
        let ap_r = rect(pad, meta_y, 210.0, 20.0);
        fill_round_rect(dc, ap_r, 2.0, BG_SURFACE);
        draw_text_simple(dc, gfx, "排位全英雄选择 · 自动识别选人与禁选", &f_sm, rect(pad + 8.0, meta_y, 198.0, 20.0), TEXT_SECONDARY);

        let (side_txt, side_col, side_bg) = match st.draft.my_side {
            Some(Side::Radiant) => ("己方 · 天辉", RADIANT, RADIANT_BG),
            Some(Side::Dire) => ("己方 · 夜魇", DIRE, DIRE_BG),
            None => ("观战视角 · 天辉", TEXT_SECONDARY, BG_ELEVATED),
        };
        let side_r = rect(pad + inner_w - 92.0, meta_y, 92.0, 20.0);
        fill_round_rect(dc, side_r, 2.0, side_bg);
        draw_text_simple(dc, gfx, side_txt, &f_center, side_r, side_col);
    }

    // Spectator / Match Win-Rate Balance Bar (`天辉 53.8% ━━━●━━ 46.2% 夜魇`)
    let bal_y = 65.0;
    let bal_r = rect(pad, bal_y, inner_w, 22.0);
    fill_round_rect(dc, bal_r, 2.0, BG_SURFACE);
    let rad_p = (st.report.balance.radiant_win_prob * 100.0).clamp(5.0, 95.0);
    let dire_p = 100.0 - rad_p;
    draw_text_simple(
        dc,
        gfx,
        &format!("天辉 {rad_p:.1}%"),
        &f_body_bold,
        rect(pad + 6.0, bal_y, 78.0, 22.0),
        RADIANT,
    );
    draw_text_simple(
        dc,
        gfx,
        &format!("{dire_p:.1}% 夜魇"),
        &f_right_bold,
        rect(pad + inner_w - 84.0, bal_y, 78.0, 22.0),
        DIRE,
    );

    let bar_x = pad + 88.0;
    let bar_w = inner_w - 176.0;
    let bar_cy = bal_y + 11.0;
    let split = bar_w * (rad_p as f32 / 100.0);
    fill_round_rect(dc, rect(bar_x, bar_cy - 3.0, split.max(4.0), 6.0), 2.0, RADIANT);
    fill_round_rect(
        dc,
        rect(bar_x + split, bar_cy - 3.0, (bar_w - split).max(4.0), 6.0),
        2.0,
        DIRE,
    );
    // 50% center tick & live pointer dot
    draw_line(dc, bar_x + bar_w * 0.5, bar_cy - 6.0, bar_x + bar_w * 0.5, bar_cy + 6.0, BORDER_SUBTLE, 1.0);
    fill_round_rect(dc, rect(bar_x + split - 4.0, bar_cy - 4.0, 8.0, 8.0), 4.0, TEXT_PRIMARY);

    // 3. 5v5 Picks + 7v7 Bans Board (y: 93..205)
    let slot_gap = 5.0f32;
    let slot_w = (inner_w - slot_gap * 4.0) / 5.0;
    let pick_h = 27.0f32;

    // Radiant Picks (y: 93)
    let rp_y = 93.0;
    for i in 0..5 {
        let sx = pad + (slot_w + slot_gap) * (i as f32);
        let sr = rect(sx, rp_y, slot_w, pick_h);
        hits.radiant_picks[i] = sr;
        let is_active = st.active_slot == Some(SlotTarget::RadiantPick(i));
        let filled = st.draft.radiant_picks[i].is_some();
        let bg = if filled {
            RADIANT_BG
        } else if hovered(sr, st.hover_pos) {
            BG_HOVER
        } else {
            BG_SURFACE
        };
        fill_round_rect(dc, sr, 2.0, bg);
        fill_rect(dc, rect(sx, rp_y, slot_w, 2.0), RADIANT);
        stroke_round_rect(
            dc,
            sr,
            2.0,
            if is_active { BORDER_ACTIVE } else { BORDER_SUBTLE },
            if is_active { 1.5 } else { 1.0 },
        );
        let label = match st.draft.radiant_picks[i].and_then(|id| st.db.hero(id)) {
            Some(h) => h.zh.as_str(),
            None => match i {
                0 => "天辉1",
                1 => "天辉2",
                2 => "天辉3",
                3 => "天辉4",
                _ => "天辉5",
            },
        };
        draw_text_simple(
            dc,
            gfx,
            label,
            &f_center,
            rect(sx + 2.0, rp_y + 2.0, slot_w - 4.0, pick_h - 2.0),
            if filled { TEXT_PRIMARY } else { TEXT_MUTED },
        );
    }

    // Radiant Bans (7 slots, y: 123..143)
    let rb_y = 123.0;
    let ban_lbl_w = 34.0f32;
    let ban_gap = 3.0f32;
    let ban_w = (inner_w - ban_lbl_w - ban_gap * 6.0) / 7.0;
    let ban_h = 20.0f32;
    draw_text_simple(dc, gfx, "天辉禁", &f_micro, rect(pad, rb_y, ban_lbl_w, ban_h), TEXT_MUTED);
    for i in 0..7 {
        let bx = pad + ban_lbl_w + (ban_w + ban_gap) * (i as f32);
        let br = rect(bx, rb_y, ban_w, ban_h);
        hits.radiant_bans[i] = br;
        let is_active = st.active_slot == Some(SlotTarget::RadiantBan(i));
        let hero = st.draft.radiant_bans[i].and_then(|id| st.db.hero(id));
        fill_round_rect(
            dc,
            br,
            2.0,
            if hero.is_some() {
                BG_BAN_SLOT
            } else if hovered(br, st.hover_pos) {
                BG_HOVER
            } else {
                BG_BASE
            },
        );
        stroke_round_rect(
            dc,
            br,
            2.0,
            if is_active {
                BORDER_ACTIVE
            } else if hero.is_some() {
                rgba(127, 29, 29, 0.85)
            } else {
                BORDER_SUBTLE
            },
            if is_active { 1.4 } else { 1.0 },
        );
        if let Some(h) = hero {
            let txt = short_ban_name(&h.zh);
            draw_text_simple(dc, gfx, &txt, &f_micro, br, TEXT_SECONDARY);
            // Crisp red diagonal ban slash
            draw_line(dc, br.left + 2.0, br.bottom - 2.0, br.right - 2.0, br.top + 2.0, BAN_SLASH, 1.3);
        } else {
            draw_text_simple(dc, gfx, "—", &f_micro, br, rgba(71, 85, 105, 0.6));
        }
    }

    // Dire Picks (y: 150)
    let dp_y = 150.0;
    for i in 0..5 {
        let sx = pad + (slot_w + slot_gap) * (i as f32);
        let sr = rect(sx, dp_y, slot_w, pick_h);
        hits.dire_picks[i] = sr;
        let is_active = st.active_slot == Some(SlotTarget::DirePick(i));
        let filled = st.draft.dire_picks[i].is_some();
        let bg = if filled {
            DIRE_BG
        } else if hovered(sr, st.hover_pos) {
            BG_HOVER
        } else {
            BG_SURFACE
        };
        fill_round_rect(dc, sr, 2.0, bg);
        fill_rect(dc, rect(sx, dp_y, slot_w, 2.0), DIRE);
        stroke_round_rect(
            dc,
            sr,
            2.0,
            if is_active { BORDER_ACTIVE } else { BORDER_SUBTLE },
            if is_active { 1.5 } else { 1.0 },
        );
        let label = match st.draft.dire_picks[i].and_then(|id| st.db.hero(id)) {
            Some(h) => h.zh.as_str(),
            None => match i {
                0 => "夜魇1",
                1 => "夜魇2",
                2 => "夜魇3",
                3 => "夜魇4",
                _ => "夜魇5",
            },
        };
        draw_text_simple(
            dc,
            gfx,
            label,
            &f_center,
            rect(sx + 2.0, dp_y + 2.0, slot_w - 4.0, pick_h - 2.0),
            if filled { TEXT_PRIMARY } else { TEXT_MUTED },
        );
    }

    // Dire Bans (7 slots, y: 180..200)
    let db_y = 180.0;
    draw_text_simple(dc, gfx, "夜魇禁", &f_micro, rect(pad, db_y, ban_lbl_w, ban_h), TEXT_MUTED);
    for i in 0..7 {
        let bx = pad + ban_lbl_w + (ban_w + ban_gap) * (i as f32);
        let br = rect(bx, db_y, ban_w, ban_h);
        hits.dire_bans[i] = br;
        let is_active = st.active_slot == Some(SlotTarget::DireBan(i));
        let hero = st.draft.dire_bans[i].and_then(|id| st.db.hero(id));
        fill_round_rect(
            dc,
            br,
            2.0,
            if hero.is_some() {
                BG_BAN_SLOT
            } else if hovered(br, st.hover_pos) {
                BG_HOVER
            } else {
                BG_BASE
            },
        );
        stroke_round_rect(
            dc,
            br,
            2.0,
            if is_active {
                BORDER_ACTIVE
            } else if hero.is_some() {
                rgba(127, 29, 29, 0.85)
            } else {
                BORDER_SUBTLE
            },
            if is_active { 1.4 } else { 1.0 },
        );
        if let Some(h) = hero {
            let txt = short_ban_name(&h.zh);
            draw_text_simple(dc, gfx, &txt, &f_micro, br, TEXT_SECONDARY);
            draw_line(dc, br.left + 2.0, br.bottom - 2.0, br.right - 2.0, br.top + 2.0, BAN_SLASH, 1.3);
        } else {
            draw_text_simple(dc, gfx, "—", &f_micro, br, rgba(71, 85, 105, 0.6));
        }
    }

    // 4. Recommendation Header + Role Filter / Ban Perspective Switch (y: 208..236)
    let ctrl_y = 208.0;
    let ctrl_h = 24.0;
    let is_ban_mode = st.report.action_mode == DraftAction::Ban;

    if is_ban_mode {
        let badge_r = rect(pad, ctrl_y, 114.0, ctrl_h);
        fill_round_rect(dc, badge_r, 2.0, DIRE_BG);
        stroke_round_rect(dc, badge_r, 2.0, DIRE, 1.0);
        draw_text_simple(dc, gfx, "⊘ 推荐禁用 Top 5", &f_center, badge_r, DIRE);

        let target_enemy = st.report.perspective.opposite().zh();
        let sub_txt = format!("为{}封锁{}核心威胁", st.report.perspective.zh(), target_enemy);
        draw_text_simple(
            dc,
            gfx,
            &sub_txt,
            &f_sm,
            rect(pad + 122.0, ctrl_y, 196.0, ctrl_h),
            TEXT_SECONDARY,
        );

        hits.btn_switch_side = rect(pad + inner_w - 86.0, ctrl_y, 86.0, ctrl_h);
        fill_round_rect(
            dc,
            hits.btn_switch_side,
            2.0,
            if hovered(hits.btn_switch_side, st.hover_pos) {
                BG_HOVER
            } else {
                BG_SURFACE
            },
        );
        stroke_round_rect(dc, hits.btn_switch_side, 2.0, BORDER_SUBTLE, 1.0);
        draw_text_simple(
            dc,
            gfx,
            &format!("切{}视角", target_enemy),
            &f_center,
            hits.btn_switch_side,
            TEXT_PRIMARY,
        );
    } else {
        // Pick mode: `推荐选用` + Role tabs + `★ 顺手池`
        let badge_w = 72.0;
        let badge_r = rect(pad, ctrl_y, badge_w, ctrl_h);
        fill_round_rect(dc, badge_r, 2.0, RADIANT_BG);
        draw_text_simple(dc, gfx, "推荐选用", &f_center, badge_r, RADIANT);

        let comfort_w = 68.0;
        let tabs_x = pad + badge_w + 6.0;
        let tabs_total_w = inner_w - badge_w - comfort_w - 12.0;
        let tab_w = tabs_total_w / 6.0;
        let tab_labels = ["自动", "1号", "2号", "3号", "4号", "5号"];

        for i in 0..6 {
            let tr = rect(tabs_x + tab_w * (i as f32), ctrl_y, tab_w - 2.0, ctrl_h);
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

        hits.btn_comfort_filter = rect(pad + inner_w - comfort_w, ctrl_y, comfort_w, ctrl_h);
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
            if st.draft.comfort_only { AMBER } else { BORDER_SUBTLE },
            1.0,
        );
        draw_text_simple(
            dc,
            gfx,
            "★ 顺手池",
            &f_center,
            hits.btn_comfort_filter,
            if st.draft.comfort_only { AMBER } else { TEXT_SECONDARY },
        );
    }

    // 5. Role-Gap Badges / Balance Summary Strip (y: 240..260)
    let gap_y = 240.0;
    if !is_ban_mode && !st.report.role_gaps.is_empty() {
        let mut cx = pad;
        for g in &st.report.role_gaps {
            let gw = 74.0f32;
            let gr = rect(cx, gap_y, gw, 18.0);
            fill_round_rect(dc, gr, 2.0, AMBER_BG);
            draw_text_simple(dc, gfx, g, &f_micro, gr, AMBER);
            cx += gw + 5.0;
        }
        draw_text_simple(
            dc,
            gfx,
            &st.report.balance.summary,
            &f_sm_right,
            rect(cx, gap_y, (pad + inner_w - cx).max(40.0), 18.0),
            TEXT_SECONDARY,
        );
    } else {
        draw_text_simple(
            dc,
            gfx,
            &st.report.balance.summary,
            &f_sm,
            rect(pad + 2.0, gap_y, 240.0, 18.0),
            TEXT_SECONDARY,
        );
        let ban_cnt = st.draft.radiant_ban_ids().len()
            + st.draft.dire_ban_ids().len()
            + st.draft.extra_bans.len();
        draw_text_simple(
            dc,
            gfx,
            &format!("已排除 {ban_cnt} 禁用英雄"),
            &f_sm_right,
            rect(pad + inner_w - 140.0, gap_y, 138.0, 18.0),
            TEXT_MUTED,
        );
    }

    // 6. Top 5 Recommendation Cards (y: 266..514, 5 rows x 47px + 2.5px gap)
    let list_y = 266.0;
    let row_h = 47.0;
    let row_gap = 2.5;

    if st.report.recommendations.is_empty() {
        let empty_r = rect(pad, list_y + 24.0, inner_w, 40.0);
        let msg = if st.draft.comfort_only {
            "顺手池为空 — 点击推荐英雄左侧 ★ 即可加入本地顺手池"
        } else {
            "暂无匹配候选英雄"
        };
        draw_text_simple(dc, gfx, msg, &f_center, empty_r, TEXT_MUTED);
    }

    for (idx, rec) in st.report.recommendations.iter().take(5).enumerate() {
        let ry = list_y + (row_h + row_gap) * (idx as f32);
        let rr = rect(pad, ry, inner_w, row_h);
        let star_r = rect(pad + 4.0, ry + 7.0, 24.0, 32.0);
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
            fill_rect(
                dc,
                rect(pad, ry, 3.0, row_h),
                if is_ban_mode { DIRE } else { RADIANT },
            );
        }

        // Left icon: Ban icon in Ban mode, Star toggle in Pick mode
        if is_ban_mode {
            draw_text_simple(
                dc,
                gfx,
                "⊘",
                &f_center,
                star_r,
                if idx == 0 { DIRE } else { AMBER },
            );
        } else {
            draw_text_simple(
                dc,
                gfx,
                if rec.is_comfort { "★" } else { "☆" },
                &f_center,
                star_r,
                if rec.is_comfort { AMBER } else { TEXT_MUTED },
            );
        }

        // Hero name + role pill
        draw_text_simple(
            dc,
            gfx,
            &rec.zh,
            &f_body_bold,
            rect(pad + 30.0, ry + 4.0, 112.0, 20.0),
            TEXT_PRIMARY,
        );
        let role_label = if is_ban_mode {
            format!("敌{}", ROLE_NAMES[rec.best_role])
        } else {
            ROLE_NAMES[rec.best_role].to_string()
        };
        let role_r = rect(pad + 144.0, ry + 6.0, 52.0, 16.0);
        fill_round_rect(dc, role_r, 2.0, BG_BASE);
        draw_text_simple(dc, gfx, &role_label, &f_micro, role_r, TEXT_SECONDARY);

        // Top 3 explanation badges
        let reasons_str = rec.reasons.join("  ·  ");
        draw_text_simple(
            dc,
            gfx,
            &reasons_str,
            &f_sm,
            rect(pad + 30.0, ry + 25.0, inner_w - 126.0, 18.0),
            TEXT_SECONDARY,
        );

        // Right metric + bar
        let (main_str, sub_str, metric_col) = if is_ban_mode {
            (
                format!("威胁 +{:.1}%", rec.delta_pct.max(0.1)),
                format!("敌胜率 {:.1}%", rec.win_prob * 100.0),
                if idx == 0 { DIRE } else { AMBER },
            )
        } else {
            let d = if rec.delta_pct >= 0.0 {
                format!("+{:.1}%", rec.delta_pct)
            } else {
                format!("{:.1}%", rec.delta_pct)
            };
            (
                format!("{:.1}%", rec.win_prob * 100.0),
                d,
                if rec.delta_pct >= 0.0 { WIN_POS } else { WIN_NEG },
            )
        };

        draw_text_simple(
            dc,
            gfx,
            &main_str,
            &f_right_bold,
            rect(pad + inner_w - 94.0, ry + 4.0, 88.0, 19.0),
            metric_col,
        );
        draw_text_simple(
            dc,
            gfx,
            &sub_str,
            &f_sm_right,
            rect(pad + inner_w - 94.0, ry + 21.0, 88.0, 14.0),
            TEXT_SECONDARY,
        );

        let bar_x = pad + inner_w - 86.0;
        let bar_y = ry + 38.0;
        let bar_w = 80.0;
        fill_rect(dc, rect(bar_x, bar_y, bar_w, 3.0), BG_BASE);
        let frac = ((rec.delta_pct + 6.0) / 14.0).clamp(0.10, 1.0) as f32;
        fill_rect(dc, rect(bar_x, bar_y, bar_w * frac, 3.0), metric_col);
    }

    // 7. Compact Footer Status Strip (y: 522..548)
    let foot_y = 522.0;
    let gsi_dot_col = if st.gsi_connected { WIN_POS } else { TEXT_MUTED };
    let vis_dot_col = if st.vision_active { CYAN } else { TEXT_MUTED };

    fill_round_rect(dc, rect(pad, foot_y + 9.0, 6.0, 6.0), 3.0, gsi_dot_col);
    let gsi_label = if st.gsi_connected {
        match st.gsi_phase {
            GamePhase::HeroSelection => "GSI 选人直连",
            GamePhase::StrategyTime => "GSI 策略阶段",
            GamePhase::InGame => "GSI 对局中",
            _ => "GSI 已连接",
        }
    } else if !st.has_gsi_launch_opt {
        "GSI 待机 (-gamestateintegration)"
    } else {
        "GSI 就绪"
    };
    draw_text_simple(dc, gfx, gsi_label, &f_sm, rect(pad + 10.0, foot_y, 175.0, 24.0), TEXT_SECONDARY);

    fill_round_rect(dc, rect(pad + 188.0, foot_y + 9.0, 6.0, 6.0), 3.0, vis_dot_col);
    let vis_label = if st.vision_active {
        "识图自动跟盘"
    } else if st.dota_found {
        "已见客户端"
    } else {
        "点击槽位可覆写"
    };
    draw_text_simple(dc, gfx, vis_label, &f_sm, rect(pad + 198.0, foot_y, 148.0, 24.0), TEXT_SECONDARY);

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

    // 8. Subtle Inline Click-to-Override Popover (ONLY rendered when user explicitly clicks a slot!)
    if st.search_active {
        if let Some(target) = st.active_slot {
            let anchor = match target {
                SlotTarget::RadiantPick(i) => hits.radiant_picks[i.min(4)],
                SlotTarget::DirePick(i) => hits.dire_picks[i.min(4)],
                SlotTarget::RadiantBan(i) => hits.radiant_bans[i.min(6)],
                SlotTarget::DireBan(i) => hits.dire_bans[i.min(6)],
            };
            let pop_w = 276.0f32;
            let item_h = 26.0f32;
            let count = st.search_hits.len().min(5);
            let pop_h = 34.0 + (count as f32) * item_h + 6.0;
            let pop_x = anchor.left.clamp(pad, EXPANDED_W - pad - pop_w);
            let pop_y = (anchor.bottom + 4.0).min(EXPANDED_H - pop_h - 8.0);
            let pop_r = rect(pop_x, pop_y, pop_w, pop_h);
            hits.popover_rect = pop_r;

            fill_round_rect(dc, pop_r, 3.0, BG_BASE);
            stroke_round_rect(dc, pop_r, 3.0, BORDER_ACTIVE, 1.5);

            let input_r = rect(pop_x + 6.0, pop_y + 5.0, pop_w - 12.0, 24.0);
            fill_round_rect(dc, input_r, 2.0, BG_SURFACE);
            let slot_tag = match target {
                SlotTarget::RadiantPick(i) => format!("覆写天辉{}选: ", i + 1),
                SlotTarget::DirePick(i) => format!("覆写夜魇{}选: ", i + 1),
                SlotTarget::RadiantBan(i) => format!("覆写天辉{}禁: ", i + 1),
                SlotTarget::DireBan(i) => format!("覆写夜魇{}禁: ", i + 1),
            };
            let q_txt = if st.search_query.is_empty() && st.ime_comp.is_empty() {
                format!("{slot_tag}拼音/简称 (Esc 关闭)")
            } else if st.ime_comp.is_empty() {
                format!("{slot_tag}{}|", st.search_query)
            } else {
                format!("{slot_tag}{}[{}]", st.search_query, st.ime_comp)
            };
            draw_text_simple(
                dc,
                gfx,
                &q_txt,
                &f_body,
                rect(input_r.left + 6.0, input_r.top, input_r.right - input_r.left - 12.0, 24.0),
                if st.search_query.is_empty() && st.ime_comp.is_empty() {
                    TEXT_MUTED
                } else {
                    TEXT_PRIMARY
                },
            );
            hits.caret_pos = (input_r.left + 8.0, input_r.bottom);

            for (i, hit) in st.search_hits.iter().take(5).enumerate() {
                let hr = rect(pop_x + 6.0, pop_y + 33.0 + item_h * (i as f32), pop_w - 12.0, item_h);
                hits.search_hits.push((hr, hit.hero_id));
                if i == st.selected_hit_idx || hovered(hr, st.hover_pos) {
                    fill_round_rect(dc, hr, 2.0, BG_HOVER);
                }
                draw_text_simple(dc, gfx, &hit.zh, &f_body_bold, rect(hr.left + 6.0, hr.top, 118.0, item_h), TEXT_PRIMARY);
                draw_text_simple(dc, gfx, &hit.en, &f_sm, rect(hr.left + 126.0, hr.top, 98.0, item_h), TEXT_SECONDARY);
                if i == st.selected_hit_idx {
                    draw_text_simple(dc, gfx, "↵", &f_sm_right, rect(hr.right - 26.0, hr.top, 20.0, item_h), RADIANT);
                }
            }
        }
    }

    hits
}
