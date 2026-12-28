use crate::core::engine::DraftReport;
use crate::core::gsi::GamePhase;
use crate::core::i18n::{Language, LanguagePref};
use crate::core::model::{
    role_name, AppMode, DraftAction, DraftMode, DraftState, HeroDb, OpacityPreset, Side,
    SlotTarget, SyncSource,
};
use crate::core::search::SearchHit;
use crate::core::ui_nav::{
    should_show_gsi_launch_banner, AboutModalLayout, HoverTone, SettingsPopoverLayout,
    TopBarLayout, GSI_LAUNCH_OPTION,
};
use crate::core::updater::UpdateState;
use crate::platform::d2d::{
    draw_hero_portrait, draw_line, draw_text_simple, fill_chamfer_rect, fill_diamond,
    fill_linear_gradient_v, fill_rect, rgba, stroke_chamfer_rect, stroke_rect, GraphicsEngine,
};
use crate::platform::ui_chrome::{
    self, hovered, nav_to_d2d, rect, theme::*, truncate_chars, with_alpha, TopBarProps,
};
pub use crate::platform::ui_chrome::{COLLAPSED_H, COLLAPSED_W, EXPANDED_H, EXPANDED_W};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING,
};

const ROMAN_SLOTS: [&str; 5] = ["I", "II", "III", "IV", "V"];

#[derive(Debug, Default, Clone)]
pub struct UiHitMap {
    pub top_bar: TopBarLayout,
    pub drag_bar: D2D_RECT_F,
    pub btn_update: D2D_RECT_F,
    pub btn_draft_mode: D2D_RECT_F,
    pub btn_click_through: D2D_RECT_F,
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
    pub btn_copy_gsi_opt: D2D_RECT_F,
    pub btn_refresh: D2D_RECT_F,
    pub settings_popover: Option<SettingsPopoverLayout>,
    pub about_modal: Option<AboutModalLayout>,
    pub caret_pos: (f32, f32),
}

pub struct UiRenderState<'a> {
    pub db: &'a HeroDb,
    pub draft: &'a DraftState,
    pub report: &'a DraftReport,
    pub lang: Language,
    pub lang_pref: LanguagePref,
    pub collapsed: bool,
    pub pinned_topmost: bool,
    pub click_through: bool,
    pub settings_open: bool,
    pub about_open: bool,
    pub combat_auto_collapse: bool,
    pub opacity_preset: OpacityPreset,
    pub active_slot: Option<SlotTarget>,
    pub search_active: bool,
    pub search_query: &'a str,
    pub ime_comp: &'a str,
    pub search_hits: &'a [SearchHit],
    pub selected_hit_idx: usize,
    pub gsi_connected: bool,
    pub gsi_phase: GamePhase,
    pub has_gsi_launch_opt: bool,
    pub gsi_opt_copied: bool,
    pub dota_found: bool,
    pub vision_active: bool,
    pub status_toast: Option<&'a str>,
    pub update_state: &'a UpdateState,
    pub hover_pos: Option<(f32, f32)>,
}

/// Distill engine explanation strings into at most 2 ultra-short tactical tags
/// using official Dota 2 Simplified Chinese hero names (zero community nicknames).
fn compact_tactical_tags(
    reasons: &[String],
    is_comfort: bool,
    is_ban_mode: bool,
    lang: Language,
) -> Vec<String> {
    let mut tags: Vec<String> = Vec::with_capacity(2);
    for raw in reasons {
        if tags.len() >= 2 {
            break;
        }
        let tag = if !lang.is_zh() {
            if let Some(rest) = raw.strip_prefix("Counters ") {
                let hero = rest.split(" +").next().unwrap_or(rest);
                format!("vs {}", truncate_chars(hero, 10))
            } else if let Some(rest) = raw.strip_prefix("Synergy ") {
                let hero = rest.split(" +").next().unwrap_or(rest);
                format!("w/ {}", truncate_chars(hero, 10))
            } else if raw.starts_with("Strong Meta") || raw.starts_with("High Meta") {
                "Strong Meta".into()
            } else if raw.starts_with("Denies ") {
                raw.clone()
            } else {
                truncate_chars(raw, 12)
            }
        } else {
            if let Some(rest) = raw.strip_prefix("克制 ") {
                    let hero = rest.split_whitespace().next().unwrap_or("");
                    format!("克制 {}", truncate_chars(hero, 4))
                } else if let Some(rest) = raw.strip_prefix("配合 ") {
                    let hero = rest.split_whitespace().next().unwrap_or("");
                    format!("配合 {}", truncate_chars(hero, 4))
                } else if let Some(rest) = raw.strip_prefix("克己方") {
                    let hero = rest.split_whitespace().next().unwrap_or("");
                    format!("克制 {}", truncate_chars(hero, 4))
                } else if let Some(rest) = raw.strip_prefix("搭敌方") {
                    let hero = rest.split_whitespace().next().unwrap_or("");
                    format!("配合 {}", truncate_chars(hero, 4))
                } else if let Some(rest) = raw.strip_prefix("克制") {
                    let hero = rest.split_whitespace().next().unwrap_or("");
                    format!("克制 {}", truncate_chars(hero, 4))
                } else if let Some(rest) = raw.strip_prefix("配合") {
                    let hero = rest.split_whitespace().next().unwrap_or("");
                    format!("配合 {}", truncate_chars(hero, 4))
                } else if raw.contains("先手") {
                    "先手控制".into()
                } else if raw.contains("前排") {
                    "前排承伤".into()
                } else if raw.contains("推塔") || raw.contains("推进") {
                    "推进能力".into()
                } else if raw.contains("爆发") {
                    "法术爆发".into()
                } else if raw.contains("物理") || raw.contains("肉山") {
                    "物理输出".into()
                } else if raw.contains("线优") {
                    "对线优势".into()
                } else if raw.contains("敌方缺少") {
                    "限制敌方阵容".into()
                } else if raw.contains("高胜率") || raw.contains("版本") {
                    "版本强势".into()
                } else if raw.contains("高危") {
                    "高威胁".into()
                } else {
                    truncate_chars(raw.split_whitespace().next().unwrap_or(raw), 5)
                }
        };
        if !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    if is_comfort && !is_ban_mode && tags.len() < 2 {
        tags.push(lang.pick("常用英雄", "Starred").into());
    }
    tags.truncate(2);
    tags
}

fn short_gap_label(gap: &str, lang: Language) -> String {
    if lang.is_en() {
        return truncate_chars(gap.strip_prefix("Needs ").unwrap_or(gap), 10);
    }
    if gap.contains("先手") {
        "缺少先手控制".into()
    } else if gap.contains("前排") {
        "缺少前排承伤".into()
    } else if gap.contains("推塔") || gap.contains("物理") {
        "缺少物理输出".into()
    } else if gap.contains("辅助") || gap.contains("支援") {
        "缺少支援辅助".into()
    } else {
        truncate_chars(gap, 6)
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
    let alpha = st.opacity_preset.surface_alphas(st.click_through);
    let top_bar =
        ui_chrome::render_collapsed_strip(dc, gfx, st.lang, st.click_through, alpha, st.hover_pos);
    hits.btn_collapse = nav_to_d2d(top_bar.btn_collapse);
    if let Some(ctr) = top_bar.btn_click_through {
        hits.btn_click_through = nav_to_d2d(ctr);
    }
    if let Some(&seg) = top_bar.drag_segments.first() {
        hits.drag_bar = nav_to_d2d(seg);
    }
    hits.top_bar = top_bar;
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
    let alpha = st.opacity_preset.surface_alphas(st.click_through);
    let bg_slate_1 = with_alpha(BG_SLATE_1, alpha.card_alpha);
    let bg_slate_2 = with_alpha(BG_SLATE_2, alpha.card_alpha);
    let bronze_well = with_alpha(BRONZE_WELL, alpha.well_alpha);
    let topbar_hover = if st.about_open { None } else { st.hover_pos };
    let content_hover = if st.settings_open || st.about_open || st.search_active {
        None
    } else {
        st.hover_pos
    };

    // Unified Forged-Iron window shell
    ui_chrome::draw_window_shell(dc, gfx, alpha);

    let Ok(f_brand) = gfx.create_text_format(
        12.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_hero) = gfx.create_text_format(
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
        10.0,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };
    let Ok(f_sm_right) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };

    // 1. Unified Pixel-Identical Top Bar (`ui_chrome::render_top_bar`)
    let lang = st.lang;
    let (sync_label, sync_dot, sync_fg, sync_bg, sync_bdr) = match st.draft.sync_source {
        SyncSource::GsiSpectator => (
            lang.pick("观战同步", "Spectator"),
            WIN_POS,
            WIN_POS,
            RADIANT_WELL,
            RADIANT,
        ),
        SyncSource::VisionAuto => (
            lang.pick("自动识别", "Auto Vision"),
            BRONZE_GOLD,
            BRONZE_GOLD,
            BRONZE_WELL,
            BRONZE_DIM,
        ),
        SyncSource::GsiPlayer => (
            lang.pick("选人同步", "Draft Sync"),
            WIN_POS,
            WIN_POS,
            RADIANT_WELL,
            RADIANT,
        ),
        SyncSource::Waiting => (
            lang.pick("等待选人", "Waiting"),
            TEXT_IRON,
            TEXT_ASH,
            BG_SLATE_2,
            BRONZE_DARK,
        ),
    };
    let top_bar = ui_chrome::render_top_bar(
        dc,
        gfx,
        &TopBarProps {
            app_mode: AppMode::DraftBp,
            lang,
            status_label: sync_label,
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
    if let Some(ur) = top_bar.btn_update {
        hits.btn_update = nav_to_d2d(ur);
    }
    hits.btn_close = nav_to_d2d(top_bar.btn_close.unwrap());
    hits.btn_collapse = nav_to_d2d(top_bar.btn_collapse);
    hits.btn_pin = nav_to_d2d(top_bar.btn_pin.unwrap());
    hits.btn_click_through = nav_to_d2d(top_bar.btn_click_through.unwrap());
    if let Some(&seg) = top_bar.drag_segments.first() {
        hits.drag_bar = nav_to_d2d(seg);
    }
    hits.top_bar = top_bar;

    // 2. Subheader: Mode label + Relocated `[AP | CM]` segmented switcher + Turn/Side status + `[重置]` (y: 40..58)
    let is_cm = st.draft.mode == DraftMode::CaptainsMode;
    let meta_y = 40.0;
    let clear_r = rect(EXPANDED_W - pad - 38.0, meta_y, 38.0, 18.0);
    hits.btn_clear = clear_r;
    ui_chrome::draw_chip(
        dc,
        gfx,
        clear_r,
        lang.pick("重置", "Reset"),
        false,
        BRONZE_GOLD,
        BRONZE_WELL,
        alpha,
        content_hover,
        if lang.is_en() { 8.6 } else { 9.2 },
    );
    let mode_lbl_r = rect(pad, meta_y, 60.0, 18.0);
    fill_chamfer_rect(dc, gfx, mode_lbl_r, 3.0, BG_SLATE_1);
    stroke_chamfer_rect(dc, gfx, mode_lbl_r, 3.0, BRONZE_DARK, 0.8);
    draw_text_simple(
        dc,
        gfx,
        if is_cm {
            lang.pick("队长模式", "Captains")
        } else {
            lang.pick("排位全选", "All Pick")
        },
        &f_center,
        mode_lbl_r,
        TEXT_ASH,
    );

    // Relocated `[AP | CM]` segmented bar directly next to `排位全选` / `队长模式` (`x=76, y=40, w=64, h=18`)
    let draft_mode_r = rect(76.0, meta_y, 64.0, 18.0);
    let _ = ui_chrome::draw_segmented_bar(
        dc,
        gfx,
        draft_mode_r,
        &["AP", "CM"],
        if is_cm { 1 } else { 0 },
        alpha,
        content_hover,
        9.2,
    );
    hits.btn_draft_mode = draft_mode_r;

    if is_cm {
        let turn = st.draft.current_turn();
        let (step_text, badge_col, badge_bg, badge_bdr) = match turn {
            Some(t) => {
                let act_lbl = match t.action {
                    DraftAction::Ban => lang.pick("禁用", "Ban"),
                    DraftAction::Pick => lang.pick("选用", "Pick"),
                };
                let step_s = t
                    .step_num
                    .map(|n| if lang.is_zh() { format!("第{n}手") } else { format!("#{n}") })
                    .unwrap_or_else(|| lang.pick("进行中", "Live").into());
                let clk = t
                    .time_remaining
                    .map(|s| format!(" · 0:{s:02}"))
                    .unwrap_or_default();
                let (fg, bg, bdr) = match t.action {
                    DraftAction::Ban => (WIN_NEG, DIRE_WELL, DIRE),
                    DraftAction::Pick => (WIN_POS, RADIANT_WELL, RADIANT),
                };
                let text = if lang.is_zh() {
                    format!("{step_s} · {}{act_lbl}{clk}", t.side.label(lang))
                } else {
                    format!("{step_s} · {} {act_lbl}{clk}", t.side.label(lang))
                };
                (text, fg, bg, bdr)
            }
            None => (
                lang.pick("已完赛", "Complete").to_string(),
                TEXT_ASH,
                BG_SLATE_2,
                BRONZE_DARK,
            ),
        };
        let step_r = rect(144.0, meta_y, 134.0, 18.0);
        fill_chamfer_rect(dc, gfx, step_r, 3.0, badge_bg);
        stroke_chamfer_rect(dc, gfx, step_r, 3.0, badge_bdr, 0.8);
        draw_text_simple(dc, gfx, &step_text, &f_center, step_r, badge_col);

        // 24-step forged iron/bronze progress timeline (ends before `[重置]` at x=410)
        let done_steps = st.draft.total_picks_and_bans().min(24);
        let cur_step = turn.and_then(|t| t.step_num).unwrap_or(done_steps as u8);
        let tl_x = 284.0;
        let tl_w = clear_r.left - 6.0 - tl_x;
        let seg_gap = 1.5f32;
        let seg_w = (tl_w - seg_gap * 23.0) / 24.0;
        for i in 0..24 {
            let sx = tl_x + (seg_w + seg_gap) * (i as f32);
            let step_idx = (i + 1) as u8;
            let col = if step_idx < cur_step {
                BRONZE_DIM
            } else if step_idx == cur_step {
                if st.report.action_mode == DraftAction::Ban {
                    WIN_NEG
                } else {
                    BRONZE_GOLD
                }
            } else {
                BG_SLATE_2
            };
            fill_rect(dc, rect(sx, meta_y + 6.0, seg_w.max(2.0), 6.0), col);
        }
    } else {
        let (side_txt, side_col, side_bg, side_bdr) = match st.draft.my_side {
            Some(Side::Radiant) => (
                lang.pick("己方 · 天辉", "Radiant"),
                WIN_POS,
                RADIANT_WELL,
                RADIANT,
            ),
            Some(Side::Dire) => (lang.pick("己方 · 夜魇", "Dire"), WIN_NEG, DIRE_WELL, DIRE),
            None => (
                lang.pick("观战 · 天辉", "Spectate"),
                BRONZE_GOLD,
                BRONZE_WELL,
                BRONZE_DIM,
            ),
        };
        let side_r = rect(clear_r.left - 6.0 - 82.0, meta_y, 82.0, 18.0);
        fill_chamfer_rect(dc, gfx, side_r, 3.0, side_bg);
        stroke_chamfer_rect(dc, gfx, side_r, 3.0, side_bdr, 0.8);
        draw_text_simple(dc, gfx, side_txt, &f_center, side_r, side_col);
    }

    // Draft Win-Rate Balance Bar (y: 62..84)
    let bal_y = 62.0;
    let bal_r = rect(pad, bal_y, inner_w, 22.0);
    fill_chamfer_rect(dc, gfx, bal_r, 3.0, BG_SLATE_1);
    stroke_chamfer_rect(dc, gfx, bal_r, 3.0, BRONZE_DARK, 0.8);

    let rad_p = (st.report.balance.radiant_win_prob * 100.0).clamp(5.0, 95.0);
    let dire_p = 100.0 - rad_p;
    draw_text_simple(
        dc,
        gfx,
        &format!("{} {rad_p:.1}%", Side::Radiant.label(lang)),
        &f_brand,
        rect(pad + 8.0, bal_y, 86.0, 22.0),
        WIN_POS,
    );
    draw_text_simple(
        dc,
        gfx,
        &format!("{dire_p:.1}% {}", Side::Dire.label(lang)),
        &f_right_bold,
        rect(pad + inner_w - 94.0, bal_y, 86.0, 22.0),
        WIN_NEG,
    );

    let bar_x = pad + 92.0;
    let bar_w = inner_w - 184.0;
    let bar_cy = bal_y + 11.0;
    let split = bar_w * (rad_p as f32 / 100.0);
    fill_rect(dc, rect(bar_x, bar_cy - 2.5, split.max(4.0), 5.0), RADIANT);
    fill_rect(
        dc,
        rect(bar_x + split, bar_cy - 2.5, (bar_w - split).max(4.0), 5.0),
        DIRE,
    );
    draw_line(
        dc,
        bar_x + bar_w * 0.5,
        bar_cy - 6.0,
        bar_x + bar_w * 0.5,
        bar_cy + 6.0,
        BRONZE_DIM,
        1.0,
    );
    fill_diamond(dc, gfx, bar_x + split, bar_cy, 4.2, TEXT_IVORY);

    // 3. Portrait-First 5v5 Picks + 7v7 Bans Board (y: 90..256)
    let slot_gap = 5.0f32;
    let slot_w = (inner_w - slot_gap * 4.0) / 5.0; // 83.2 DIP
    let pick_h = 46.8f32; // Exact 16:9 aspect ratio!
    let mut hovered_tooltip: Option<(D2D_RECT_F, String)> = None;

    // 3a. Radiant 5v5 Picks (y: 90..136.8)
    let rp_y = 90.0;
    for i in 0..5 {
        let sx = pad + (slot_w + slot_gap) * (i as f32);
        let sr = rect(sx, rp_y, slot_w, pick_h);
        hits.radiant_picks[i] = sr;
        let is_active = st.active_slot == Some(SlotTarget::RadiantPick(i));
        let is_hov = hovered(sr, content_hover);
        let hero = st.draft.radiant_picks[i].and_then(|id| st.db.hero(id));
        let slot_st = ui_chrome::resolve_interactive_style(
            if is_active { HoverTone::Active } else { HoverTone::CardRow },
            is_active,
            is_hov,
            alpha,
            BG_EMPTY_SLOT,
            if is_active { BRONZE_GOLD } else if hero.is_some() { BRONZE_DIM } else { BRONZE_DARK },
            TEXT_IRON,
        );

        fill_rect(dc, sr, slot_st.bg);
        if let Some(h) = hero {
            let drawn = draw_hero_portrait(dc, gfx, h.id, sr, false);
            if !drawn {
                draw_text_simple(dc, gfx, &h.zh, &f_center, sr, TEXT_IVORY);
            }
            // Subtle bottom depth scrim so portrait sits cleanly in iron frame
            fill_linear_gradient_v(
                dc,
                rect(sx, rp_y + pick_h - 12.0, slot_w, 12.0),
                rgba(11, 13, 16, 0.0),
                rgba(11, 13, 16, 0.55),
            );
            if is_hov {
                hovered_tooltip = Some((sr, h.zh.clone()));
            }
        } else {
            draw_text_simple(dc, gfx, ROMAN_SLOTS[i], &f_center, sr, if is_hov { TEXT_ASH } else { TEXT_IRON });
        }
        // 2px Radiant emerald crown bar
        fill_rect(dc, rect(sx, rp_y, slot_w, 2.2), RADIANT);
        stroke_rect(
            dc,
            sr,
            slot_st.border,
            if is_active { 1.6 } else { slot_st.stroke_w.max(1.0) },
        );
    }

    // 3b. Radiant 7v7 Bans (y: 141..171)
    let rb_y = 141.0;
    let ban_lbl_w = 18.0f32;
    let ban_gap = 4.0f32;
    let ban_w = (inner_w - ban_lbl_w - ban_gap * 6.0) / 7.0; // ~56.3 DIP
    let ban_h = 30.0f32;
    draw_text_simple(dc, gfx, "禁", &f_micro, rect(pad, rb_y, ban_lbl_w, ban_h), TEXT_IRON);
    for i in 0..7 {
        let bx = pad + ban_lbl_w + (ban_w + ban_gap) * (i as f32);
        let br = rect(bx, rb_y, ban_w, ban_h);
        hits.radiant_bans[i] = br;
        let is_active = st.active_slot == Some(SlotTarget::RadiantBan(i));
        let is_hov = hovered(br, content_hover);
        let hero = st.draft.radiant_bans[i].and_then(|id| st.db.hero(id));
        let slot_st = ui_chrome::resolve_interactive_style(
            if is_active { HoverTone::Active } else { HoverTone::CardRow },
            is_active,
            is_hov,
            alpha,
            BG_BAN_WELL,
            if is_active { BRONZE_GOLD } else if hero.is_some() { DIRE_BORDER } else { BRONZE_DARK },
            BRONZE_DARK,
        );

        fill_rect(dc, br, slot_st.bg);
        if let Some(h) = hero {
            let drawn = draw_hero_portrait(dc, gfx, h.id, br, true);
            if !drawn {
                draw_text_simple(dc, gfx, &truncate_chars(&h.zh, 2), &f_micro, br, TEXT_ASH);
            }
            if is_hov {
                hovered_tooltip = Some((br, format!("禁 · {}", h.zh)));
            }
        } else {
            draw_text_simple(dc, gfx, "·", &f_micro, br, if is_hov { TEXT_ASH } else { BRONZE_DARK });
        }
        stroke_rect(
            dc,
            br,
            slot_st.border,
            if is_active { 1.4 } else { slot_st.stroke_w.max(0.9) },
        );
    }

    // 3c. Dire 5v5 Picks (y: 177..223.8)
    let dp_y = 177.0;
    for i in 0..5 {
        let sx = pad + (slot_w + slot_gap) * (i as f32);
        let sr = rect(sx, dp_y, slot_w, pick_h);
        hits.dire_picks[i] = sr;
        let is_active = st.active_slot == Some(SlotTarget::DirePick(i));
        let is_hov = hovered(sr, content_hover);
        let hero = st.draft.dire_picks[i].and_then(|id| st.db.hero(id));
        let slot_st = ui_chrome::resolve_interactive_style(
            if is_active { HoverTone::Active } else { HoverTone::CardRow },
            is_active,
            is_hov,
            alpha,
            BG_EMPTY_SLOT,
            if is_active { BRONZE_GOLD } else if hero.is_some() { BRONZE_DIM } else { BRONZE_DARK },
            TEXT_IRON,
        );

        fill_rect(dc, sr, slot_st.bg);
        if let Some(h) = hero {
            let drawn = draw_hero_portrait(dc, gfx, h.id, sr, false);
            if !drawn {
                draw_text_simple(dc, gfx, &h.zh, &f_center, sr, TEXT_IVORY);
            }
            fill_linear_gradient_v(
                dc,
                rect(sx, dp_y + pick_h - 12.0, slot_w, 12.0),
                rgba(11, 13, 16, 0.0),
                rgba(11, 13, 16, 0.55),
            );
            if is_hov {
                hovered_tooltip = Some((sr, h.zh.clone()));
            }
        } else {
            draw_text_simple(dc, gfx, ROMAN_SLOTS[i], &f_center, sr, if is_hov { TEXT_ASH } else { TEXT_IRON });
        }
        fill_rect(dc, rect(sx, dp_y, slot_w, 2.2), DIRE);
        stroke_rect(
            dc,
            sr,
            slot_st.border,
            if is_active { 1.6 } else { slot_st.stroke_w.max(1.0) },
        );
    }

    // 3d. Dire 7v7 Bans (y: 228..258)
    let db_y = 228.0;
    draw_text_simple(dc, gfx, "禁", &f_micro, rect(pad, db_y, ban_lbl_w, ban_h), TEXT_IRON);
    for i in 0..7 {
        let bx = pad + ban_lbl_w + (ban_w + ban_gap) * (i as f32);
        let br = rect(bx, db_y, ban_w, ban_h);
        hits.dire_bans[i] = br;
        let is_active = st.active_slot == Some(SlotTarget::DireBan(i));
        let is_hov = hovered(br, content_hover);
        let hero = st.draft.dire_bans[i].and_then(|id| st.db.hero(id));
        let slot_st = ui_chrome::resolve_interactive_style(
            if is_active { HoverTone::Active } else { HoverTone::CardRow },
            is_active,
            is_hov,
            alpha,
            BG_BAN_WELL,
            if is_active { BRONZE_GOLD } else if hero.is_some() { DIRE_BORDER } else { BRONZE_DARK },
            BRONZE_DARK,
        );

        fill_rect(dc, br, slot_st.bg);
        if let Some(h) = hero {
            let drawn = draw_hero_portrait(dc, gfx, h.id, br, true);
            if !drawn {
                draw_text_simple(dc, gfx, &truncate_chars(&h.zh, 2), &f_micro, br, TEXT_ASH);
            }
            if is_hov {
                hovered_tooltip = Some((br, format!("禁 · {}", h.zh)));
            }
        } else {
            draw_text_simple(dc, gfx, "·", &f_micro, br, if is_hov { TEXT_ASH } else { BRONZE_DARK });
        }
        stroke_rect(
            dc,
            br,
            slot_st.border,
            if is_active { 1.4 } else { slot_st.stroke_w.max(0.9) },
        );
    }

    // 4. Recommendation Control Strip (y: 266..290)
    let ctrl_y = 266.0;
    let ctrl_h = 23.0;
    let is_ban_mode = st.report.action_mode == DraftAction::Ban;

    if is_ban_mode {
        let badge_r = rect(pad, ctrl_y, 122.0, ctrl_h);
        fill_chamfer_rect(dc, gfx, badge_r, 3.0, DIRE_WELL);
        stroke_chamfer_rect(dc, gfx, badge_r, 3.0, DIRE, 1.0);
        draw_text_simple(
            dc,
            gfx,
            lang.pick("⊘ 推荐禁用 TOP 5", "⊘ Top 5 Bans"),
            &f_center,
            badge_r,
            WIN_NEG,
        );

        let target_enemy = st.report.perspective.opposite().label(lang);
        let sub_txt = if lang.is_zh() {
            format!("封锁{target_enemy}核心威胁")
        } else {
            format!("Deny {target_enemy} threats")
        };
        draw_text_simple(
            dc,
            gfx,
            &sub_txt,
            &f_sm,
            rect(pad + 130.0, ctrl_y, 200.0, ctrl_h),
            TEXT_ASH,
        );

        hits.btn_switch_side = rect(pad + inner_w - 88.0, ctrl_y, 88.0, ctrl_h);
        let switch_lbl = if lang.is_zh() {
            format!("切{target_enemy}视角")
        } else {
            format!("View {target_enemy}")
        };
        ui_chrome::draw_chip(
            dc,
            gfx,
            hits.btn_switch_side,
            &switch_lbl,
            false,
            BRONZE_GOLD,
            BRONZE_WELL,
            alpha,
            content_hover,
            10.0,
        );
    } else {
        let badge_w = 74.0;
        let badge_r = rect(pad, ctrl_y, badge_w, ctrl_h);
        fill_chamfer_rect(dc, gfx, badge_r, 3.0, RADIANT_WELL);
        stroke_chamfer_rect(dc, gfx, badge_r, 3.0, RADIANT, 1.0);
        draw_text_simple(
            dc,
            gfx,
            lang.pick("推荐选用", "Top Picks"),
            &f_center,
            badge_r,
            WIN_POS,
        );

        let comfort_w = 64.0;
        let tabs_x = pad + badge_w + 6.0;
        let tabs_total_w = inner_w - badge_w - comfort_w - 12.0;
        let tab_w = tabs_total_w / 6.0;
        let tab_labels = [lang.pick("自动", "Auto"), "1", "2", "3", "4", "5"];

        for i in 0..6 {
            let tr = rect(tabs_x + tab_w * (i as f32), ctrl_y, tab_w - 3.0, ctrl_h);
            hits.role_tabs[i] = tr;
            let selected = match (i, st.draft.role_filter) {
                (0, None) => true,
                (k, Some(r)) if k == r + 1 => true,
                _ => false,
            };
            ui_chrome::draw_chip(
                dc,
                gfx,
                tr,
                tab_labels[i],
                selected,
                BRONZE_GOLD,
                BRONZE_WELL,
                alpha,
                content_hover,
                10.0,
            );
        }

        hits.btn_comfort_filter = rect(pad + inner_w - comfort_w, ctrl_y, comfort_w, ctrl_h);
        ui_chrome::draw_chip(
            dc,
            gfx,
            hits.btn_comfort_filter,
            lang.pick("★ 常用", "★ Pool"),
            st.draft.comfort_only,
            BRONZE_GOLD,
            BRONZE_WELL,
            alpha,
            content_hover,
            10.0,
        );
    }

    // 5. Role-Gap / Summary Micro-Strip (y: 294..310)
    let gap_y = 294.0;
    if !is_ban_mode && !st.report.role_gaps.is_empty() {
        let mut cx = pad;
        for g in st.report.role_gaps.iter().take(3) {
            let short_g = short_gap_label(g, lang);
            let gw = if lang.is_en() { 58.0f32 } else { 50.0f32 };
            let gr = rect(cx, gap_y, gw, 16.0);
            fill_chamfer_rect(dc, gfx, gr, 2.0, BRONZE_WELL);
            stroke_chamfer_rect(dc, gfx, gr, 2.0, BRONZE_DIM, 0.7);
            draw_text_simple(dc, gfx, &short_g, &f_micro, gr, BRONZE_GOLD);
            cx += gw + 4.0;
        }
        draw_text_simple(
            dc,
            gfx,
            &st.report.balance.summary,
            &f_sm_right,
            rect(cx, gap_y, (pad + inner_w - cx).max(40.0), 16.0),
            TEXT_ASH,
        );
    } else {
        draw_text_simple(
            dc,
            gfx,
            &st.report.balance.summary,
            &f_sm,
            rect(pad + 2.0, gap_y, 260.0, 16.0),
            TEXT_ASH,
        );
        let ban_cnt = st.draft.radiant_ban_ids().len()
            + st.draft.dire_ban_ids().len()
            + st.draft.extra_bans.len();
        draw_text_simple(
            dc,
            gfx,
            &if lang.is_zh() {
                format!("已排除 {ban_cnt} 禁")
            } else {
                format!("{ban_cnt} Banned")
            },
            &f_sm_right,
            rect(pad + inner_w - 110.0, gap_y, 108.0, 16.0),
            TEXT_IRON,
        );
    }

    // 6. Portrait-First Top 5 Recommendation Rows
    let show_gsi_banner = should_show_gsi_launch_banner(st.gsi_connected, st.has_gsi_launch_opt);
    let list_y = 315.0;
    let row_h = if show_gsi_banner { 43.0 } else { 48.0 };
    let row_gap = if show_gsi_banner { 2.0 } else { 3.0 };

    if st.report.recommendations.is_empty() {
        let empty_r = rect(pad, list_y + 24.0, inner_w, 40.0);
        let msg = if st.draft.comfort_only {
            lang.pick("暂无常用英雄", "No starred heroes")
        } else {
            lang.pick("暂无匹配候选英雄", "No matching heroes")
        };
        draw_text_simple(dc, gfx, msg, &f_center, empty_r, TEXT_IRON);
    }

    for (idx, rec) in st.report.recommendations.iter().take(5).enumerate() {
        let ry = list_y + (row_h + row_gap) * (idx as f32);
        let rr = rect(pad, ry, inner_w, row_h);
        let star_r = rect(pad + 4.0, ry + 6.0, 20.0, row_h - 12.0);
        hits.rec_rows.push((rr, star_r, rec.hero_id));

        let is_hov = hovered(rr, content_hover);
        let star_hov = !is_ban_mode && hovered(star_r, content_hover);
        let row_base_bdr = if idx == 0 {
            if is_ban_mode { DIRE } else { BRONZE_GOLD }
        } else {
            BRONZE_DARK
        };
        let row_style = ui_chrome::resolve_interactive_style(
            HoverTone::CardRow,
            false,
            is_hov,
            alpha,
            if idx == 0 { bg_slate_2 } else { bg_slate_1 },
            row_base_bdr,
            TEXT_IVORY,
        );
        fill_chamfer_rect(dc, gfx, rr, 4.0, row_style.bg);
        stroke_chamfer_rect(
            dc,
            gfx,
            rr,
            4.0,
            if idx == 0 && !is_hov {
                row_base_bdr
            } else {
                row_style.border
            },
            if idx == 0 { 1.1 } else { row_style.stroke_w },
        );
        if idx == 0 {
            fill_rect(
                dc,
                rect(pad + 0.5, ry + 4.0, 3.0, row_h - 8.0),
                if is_ban_mode { DIRE } else { BRONZE_GOLD },
            );
        }

        // Left star / ban sigil
        if is_ban_mode {
            draw_text_simple(
                dc,
                gfx,
                "⊘",
                &f_center,
                star_r,
                if idx == 0 { WIN_NEG } else { BRONZE_GOLD },
            );
        } else {
            let star_st = ui_chrome::resolve_interactive_style(
                if rec.is_comfort {
                    HoverTone::Active
                } else {
                    HoverTone::Standard
                },
                rec.is_comfort,
                star_hov,
                alpha,
                if rec.is_comfort { BRONZE_WELL } else { BG_SLATE_2 },
                if rec.is_comfort { BRONZE_GOLD } else { BRONZE_DARK },
                if rec.is_comfort { BRONZE_GOLD } else { TEXT_IRON },
            );
            if star_hov {
                fill_chamfer_rect(dc, gfx, star_r, 2.5, star_st.bg);
                stroke_chamfer_rect(dc, gfx, star_r, 2.5, star_st.border, star_st.stroke_w);
            }
            draw_text_simple(
                dc,
                gfx,
                if rec.is_comfort { "★" } else { "☆" },
                &f_center,
                star_r,
                star_st.fg,
            );
        }

        // Large 16:9 Hero Portrait
        let pr_h = (row_h - 8.0).min(40.0);
        let pr_w = (pr_h * 1.8).round();
        let pr = rect(pad + 26.0, ry + 4.0, pr_w, pr_h);
        if !draw_hero_portrait(dc, gfx, rec.hero_id, pr, false) {
            fill_rect(dc, pr, BG_OBSIDIAN);
        }
        stroke_rect(
            dc,
            pr,
            if idx == 0 {
                if is_ban_mode { DIRE } else { BRONZE_GOLD }
            } else {
                BRONZE_DIM
            },
            1.0,
        );

        // Middle Column: Hero Name + Metallic 1-5 Position Badge (top), <=2 short tags (bottom)
        let mid_x = pad + 106.0;
        let rec_name = if lang.is_en() { &rec.en } else { &rec.zh };
        let (name_w, _) = gfx.measure_text(rec_name, &f_hero, 130.0);
        let clamped_name_w = name_w.clamp(30.0, 128.0);
        draw_text_simple(
            dc,
            gfx,
            rec_name,
            &f_hero,
            rect(mid_x, ry + 5.0, clamped_name_w + 4.0, 19.0),
            TEXT_IVORY,
        );

        // Metallic 1-5 Position Badge
        let rname = role_name(rec.best_role, lang);
        let role_label = if is_ban_mode && lang.is_zh() {
            format!("敌{rname}")
        } else {
            rname.to_string()
        };
        let role_w = if is_ban_mode && !lang.is_en() { 48.0 } else { 42.0 };
        let role_r = rect(mid_x + clamped_name_w + 8.0, ry + 7.0, role_w, 15.0);
        fill_chamfer_rect(dc, gfx, role_r, 2.0, BRONZE_WELL);
        stroke_chamfer_rect(dc, gfx, role_r, 2.0, BRONZE_DIM, 0.8);
        draw_text_simple(dc, gfx, &role_label, &f_micro, role_r, BRONZE_GOLD);

        // At most 2 ultra-short tactical tags
        let tags = compact_tactical_tags(&rec.reasons, rec.is_comfort, is_ban_mode, lang);
        let mut tx = mid_x;
        for tag in &tags {
            let (tw, _) = gfx.measure_text(tag, &f_micro, 80.0);
            let chip_w = (tw + 12.0).clamp(42.0, 82.0);
            let chip_r = rect(tx, ry + 27.0, chip_w, 16.0);
            fill_chamfer_rect(dc, gfx, chip_r, 2.0, BG_OBSIDIAN);
            stroke_chamfer_rect(dc, gfx, chip_r, 2.0, BRONZE_DARK, 0.7);
            draw_text_simple(dc, gfx, tag, &f_micro, chip_r, TEXT_ASH);
            tx += chip_w + 5.0;
        }

        // Right Column: Winrate / Threat + Delta + Horizontal Bar
        let (main_str, sub_str, metric_col) = if is_ban_mode {
            (
                format!("+{:.1}%", rec.delta_pct.max(0.1)),
                if lang.is_zh() {
                    format!("敌胜 {:.1}%", rec.win_prob * 100.0)
                } else {
                    format!("Threat {:.1}%", rec.win_prob * 100.0)
                },
                if idx == 0 { WIN_NEG } else { BRONZE_GOLD },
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
            rect(pad + inner_w - 94.0, ry + 4.0, 86.0, 18.0),
            metric_col,
        );
        draw_text_simple(
            dc,
            gfx,
            &sub_str,
            &f_sm_right,
            rect(pad + inner_w - 94.0, ry + 21.0, 86.0, 14.0),
            TEXT_ASH,
        );

        let bar_x = pad + inner_w - 92.0;
        let bar_y = ry + row_h - 8.5;
        let bar_w = 84.0;
        fill_rect(dc, rect(bar_x, bar_y, bar_w, 3.5), BG_OBSIDIAN);
        let frac = ((rec.delta_pct + 5.0) / 12.0).clamp(0.12, 1.0) as f32;
        fill_rect(dc, rect(bar_x, bar_y, bar_w * frac, 3.5), metric_col);
    }

    // 6b. Unified `-gamestateintegration` Launch Option Banner (auto-hides once connected or configured)
    if show_gsi_banner {
        let banner_r = rect(pad, 543.0, inner_w, 24.0);
        fill_chamfer_rect(dc, gfx, banner_r, 3.0, bronze_well);
        stroke_chamfer_rect(dc, gfx, banner_r, 3.0, BRONZE_DIM, 0.9);
        let msg = if lang.is_zh() {
            format!("在 Steam 启动选项中添加 {GSI_LAUNCH_OPTION} 以自动同步选人")
        } else {
            format!("Add {GSI_LAUNCH_OPTION} to Dota 2 launch options")
        };
        draw_text_simple(
            dc,
            gfx,
            &msg,
            &f_sm,
            rect(banner_r.left + 8.0, banner_r.top, inner_w - 78.0, 24.0),
            TEXT_IVORY,
        );
        let copy_r = rect(banner_r.right - 64.0, banner_r.top + 3.0, 58.0, 18.0);
        hits.btn_copy_gsi_opt = copy_r;
        ui_chrome::draw_chip(
            dc,
            gfx,
            copy_r,
            if st.gsi_opt_copied {
                lang.pick("已复制", "Copied")
            } else {
                lang.pick("复制参数", "Copy")
            },
            st.gsi_opt_copied,
            if st.gsi_opt_copied { WIN_POS } else { BRONZE_GOLD },
            if st.gsi_opt_copied { RADIANT_WELL } else { BRONZE_WELL },
            alpha,
            content_hover,
            9.2,
        );
    }

    // 7. Compact Footer Status Strip (y: 572..594)
    let foot_y = 572.0;
    draw_line(dc, pad, foot_y - 2.0, pad + inner_w, foot_y - 2.0, BRONZE_DARK, 0.8);

    let gsi_dot_col = if st.gsi_connected { WIN_POS } else { TEXT_IRON };
    let vis_dot_col = if st.vision_active { BRONZE_GOLD } else { TEXT_IRON };

    fill_diamond(dc, gfx, pad + 4.0, foot_y + 11.0, 3.0, gsi_dot_col);
    let gsi_label = if st.gsi_connected {
        match st.gsi_phase {
            GamePhase::HeroSelection => lang.pick("选人同步已连接", "GSI Draft Live"),
            GamePhase::StrategyTime => lang.pick("策略阶段已连接", "GSI Strategy"),
            GamePhase::InGame => lang.pick("对局中已连接", "GSI In-Game"),
            _ => lang.pick("已连接", "GSI Connected"),
        }
    } else if !st.has_gsi_launch_opt {
        lang.pick("未检测到启动选项", "Missing Launch Opt")
    } else {
        lang.pick("连接就绪", "GSI Ready")
    };
    draw_text_simple(
        dc,
        gfx,
        gsi_label,
        &f_sm,
        rect(pad + 12.0, foot_y, 178.0, 22.0),
        TEXT_ASH,
    );

    fill_diamond(dc, gfx, pad + 198.0, foot_y + 11.0, 3.0, vis_dot_col);
    let vis_label = if st.vision_active {
        lang.pick("识别自动同步", "Vision Active")
    } else if st.dota_found {
        lang.pick("已检测到客户端", "Dota 2 Found")
    } else {
        lang.pick("等待客户端", "Waiting for Dota 2")
    };
    draw_text_simple(
        dc,
        gfx,
        vis_label,
        &f_sm,
        rect(pad + 206.0, foot_y, 148.0, 22.0),
        TEXT_ASH,
    );

    hits.btn_refresh = rect(pad + inner_w - 56.0, foot_y + 2.0, 56.0, 18.0);
    let ref_label = st.status_toast.unwrap_or(lang.pick("刷新数据", "Refresh"));
    ui_chrome::draw_chip(
        dc,
        gfx,
        hits.btn_refresh,
        ref_label,
        false,
        BRONZE_GOLD,
        BRONZE_WELL,
        alpha,
        content_hover,
        9.2,
    );

    // 8. Hover Portrait Nameplate Tooltip (only when hovering a 5v5 pick or 7v7 ban portrait)
    if let Some((anchor, label)) = hovered_tooltip {
        let (tw, _) = gfx.measure_text(&label, &f_center, 150.0);
        let tip_w = (tw + 16.0).clamp(48.0, 156.0);
        let tip_h = 20.0;
        let tip_x = ((anchor.left + anchor.right - tip_w) * 0.5)
            .clamp(pad, EXPANDED_W - pad - tip_w);
        let tip_y = (anchor.bottom + 3.0).min(EXPANDED_H - tip_h - 6.0);
        let tip_r = rect(tip_x, tip_y, tip_w, tip_h);
        fill_chamfer_rect(dc, gfx, tip_r, 3.0, BG_OBSIDIAN);
        stroke_chamfer_rect(dc, gfx, tip_r, 3.0, BRONZE_GOLD, 1.0);
        draw_text_simple(dc, gfx, &label, &f_center, tip_r, TEXT_IVORY);
    }

    // 9. Subtle Inline Click-to-Override Popover (only when user explicitly clicks a slot)
    if st.search_active {
        if let Some(target) = st.active_slot {
            let anchor = match target {
                SlotTarget::RadiantPick(i) => hits.radiant_picks[i.min(4)],
                SlotTarget::DirePick(i) => hits.dire_picks[i.min(4)],
                SlotTarget::RadiantBan(i) => hits.radiant_bans[i.min(6)],
                SlotTarget::DireBan(i) => hits.dire_bans[i.min(6)],
            };
            let pop_w = 280.0f32;
            let item_h = 28.0f32;
            let count = st.search_hits.len().min(5);
            let pop_h = 36.0 + (count as f32) * item_h + 6.0;
            let pop_x = anchor.left.clamp(pad, EXPANDED_W - pad - pop_w);
            let pop_y = (anchor.bottom + 4.0).min(EXPANDED_H - pop_h - 8.0);
            let pop_r = rect(pop_x, pop_y, pop_w, pop_h);
            hits.popover_rect = pop_r;

            fill_chamfer_rect(dc, gfx, pop_r, 4.0, BG_OBSIDIAN);
            stroke_chamfer_rect(dc, gfx, pop_r, 4.0, BRONZE_GOLD, 1.4);

            let input_r = rect(pop_x + 6.0, pop_y + 6.0, pop_w - 12.0, 24.0);
            fill_chamfer_rect(dc, gfx, input_r, 2.5, BG_SLATE_1);
            stroke_chamfer_rect(dc, gfx, input_r, 2.5, BRONZE_DIM, 0.8);
            let slot_tag = match target {
                SlotTarget::RadiantPick(i) => format!("天辉{}选: ", i + 1),
                SlotTarget::DirePick(i) => format!("夜魇{}选: ", i + 1),
                SlotTarget::RadiantBan(i) => format!("天辉{}禁: ", i + 1),
                SlotTarget::DireBan(i) => format!("夜魇{}禁: ", i + 1),
            };
            let q_txt = if st.search_query.is_empty() && st.ime_comp.is_empty() {
                format!("{slot_tag}搜英雄")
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
                rect(
                    input_r.left + 6.0,
                    input_r.top,
                    input_r.right - input_r.left - 12.0,
                    24.0,
                ),
                if st.search_query.is_empty() && st.ime_comp.is_empty() {
                    TEXT_IRON
                } else {
                    TEXT_IVORY
                },
            );
            hits.caret_pos = (input_r.left + 8.0, input_r.bottom);

            for (i, hit) in st.search_hits.iter().take(5).enumerate() {
                let hr = rect(
                    pop_x + 6.0,
                    pop_y + 34.0 + item_h * (i as f32),
                    pop_w - 12.0,
                    item_h,
                );
                hits.search_hits.push((hr, hit.hero_id));
                let is_sel = i == st.selected_hit_idx;
                let is_hov = !st.settings_open && !st.about_open && hovered(hr, st.hover_pos);
                if is_sel || is_hov {
                    let st_row = ui_chrome::resolve_interactive_style(
                        if is_sel { HoverTone::Active } else { HoverTone::CardRow },
                        is_sel,
                        is_hov,
                        alpha,
                        if is_sel { BRONZE_WELL } else { BG_SLATE_1 },
                        if is_sel { BRONZE_GOLD } else { BRONZE_DARK },
                        TEXT_IVORY,
                    );
                    fill_chamfer_rect(dc, gfx, hr, 2.5, st_row.bg);
                    stroke_chamfer_rect(dc, gfx, hr, 2.5, st_row.border, st_row.stroke_w);
                }
                let mini_pr = rect(hr.left + 4.0, hr.top + 4.0, 35.0, 20.0);
                if !draw_hero_portrait(dc, gfx, hit.hero_id, mini_pr, false) {
                    fill_rect(dc, mini_pr, BG_SLATE_2);
                }
                stroke_rect(dc, mini_pr, BRONZE_DARK, 0.8);
                draw_text_simple(
                    dc,
                    gfx,
                    &hit.zh,
                    &f_brand,
                    rect(hr.left + 44.0, hr.top, 110.0, item_h),
                    TEXT_IVORY,
                );
                draw_text_simple(
                    dc,
                    gfx,
                    &hit.en,
                    &f_sm,
                    rect(hr.left + 156.0, hr.top, 88.0, item_h),
                    TEXT_ASH,
                );
                if i == st.selected_hit_idx {
                    draw_text_simple(
                        dc,
                        gfx,
                        "↵",
                        &f_sm_right,
                        rect(hr.right - 22.0, hr.top, 18.0, item_h),
                        BRONZE_GOLD,
                    );
                }
            }
        }
    }

    // In-app `[⚙]` Settings Popover drawn on top when open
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

    // Minimalist open-source About & Update modal drawn on top when open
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

    // Outer bronze chamfered frame stroke drawn last so edges are razor-clean
    ui_chrome::draw_window_shell_border(dc, gfx);
    hits
}
