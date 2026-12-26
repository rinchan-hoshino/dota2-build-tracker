use crate::core::engine::DraftReport;
use crate::core::gsi::GamePhase;
use crate::core::model::{
    AppMode, DraftAction, DraftMode, DraftState, HeroDb, OpacityPreset, Side, SlotTarget,
    SyncSource, ROLE_NAMES,
};
use crate::core::search::SearchHit;
use crate::core::ui_nav::{
    should_show_gsi_launch_banner, NavRect, TopBarLayout, GSI_LAUNCH_OPTION,
};
use crate::core::updater::UpdateState;
use crate::platform::d2d::{
    draw_hero_portrait, draw_line, draw_text_simple, fill_chamfer_rect, fill_diamond,
    fill_linear_gradient_v, fill_rect, rgba, stroke_chamfer_rect, stroke_rect, GraphicsEngine,
};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING,
};

pub const EXPANDED_W: f32 = 460.0;
pub const EXPANDED_H: f32 = 600.0;
pub const COLLAPSED_W: f32 = 324.0;
pub const COLLAPSED_H: f32 = 40.0;

// Dota 2 Forged Obsidian Iron, Brushed Slate & Weathered Bronze Palette
const BG_OBSIDIAN: D2D1_COLOR_F = rgba(11, 13, 16, 0.98);
const BG_SLATE_1: D2D1_COLOR_F = rgba(19, 22, 28, 1.0);
const BG_SLATE_2: D2D1_COLOR_F = rgba(27, 31, 39, 1.0);
const BG_SLATE_HOVER: D2D1_COLOR_F = rgba(35, 41, 52, 1.0);
const BG_BAN_WELL: D2D1_COLOR_F = rgba(15, 17, 21, 1.0);
const BG_EMPTY_SLOT: D2D1_COLOR_F = rgba(15, 18, 24, 1.0);

const BRONZE_GOLD: D2D1_COLOR_F = rgba(184, 151, 88, 1.0);
const BRONZE_DIM: D2D1_COLOR_F = rgba(111, 90, 53, 1.0);
const BRONZE_DARK: D2D1_COLOR_F = rgba(59, 49, 32, 1.0);
const BRONZE_WELL: D2D1_COLOR_F = rgba(34, 29, 20, 0.96);

const RADIANT: D2D1_COLOR_F = rgba(62, 142, 99, 1.0);
const RADIANT_GLOW: D2D1_COLOR_F = rgba(62, 142, 99, 0.18);
const RADIANT_WELL: D2D1_COLOR_F = rgba(18, 35, 27, 0.96);

const DIRE: D2D1_COLOR_F = rgba(158, 50, 45, 1.0);
const DIRE_GLOW: D2D1_COLOR_F = rgba(158, 50, 45, 0.20);
const DIRE_WELL: D2D1_COLOR_F = rgba(36, 18, 19, 0.96);
const DIRE_BORDER: D2D1_COLOR_F = rgba(110, 38, 35, 0.90);

const TEXT_IVORY: D2D1_COLOR_F = rgba(230, 223, 209, 1.0);
const TEXT_ASH: D2D1_COLOR_F = rgba(156, 150, 137, 1.0);
const TEXT_IRON: D2D1_COLOR_F = rgba(100, 97, 91, 1.0);

const WIN_POS: D2D1_COLOR_F = rgba(78, 168, 116, 1.0);
const WIN_NEG: D2D1_COLOR_F = rgba(196, 85, 78, 1.0);

const ROMAN_SLOTS: [&str; 5] = ["I", "II", "III", "IV", "V"];

#[derive(Debug, Default, Clone)]
pub struct UiHitMap {
    pub top_bar: TopBarLayout,
    pub drag_bar: D2D_RECT_F,
    pub btn_app_bp: D2D_RECT_F,
    pub btn_app_rpg: D2D_RECT_F,
    pub btn_update: D2D_RECT_F,
    pub btn_mode: D2D_RECT_F,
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
    pub caret_pos: (f32, f32),
}

pub struct UiRenderState<'a> {
    pub db: &'a HeroDb,
    pub draft: &'a DraftState,
    pub report: &'a DraftReport,
    pub collapsed: bool,
    pub pinned_topmost: bool,
    pub click_through: bool,
    pub alt_temp_interactive: bool,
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

fn short_hero_nickname(zh: &str) -> &str {
    match zh {
        "敌法师" => "敌法",
        "水晶室女" => "冰女",
        "风暴之灵" => "蓝猫",
        "马格纳斯" => "猛犸",
        "虚空假面" => "虚空",
        "冥魂大帝" => "骷髅王",
        "破晓辰星" => "大锤",
        "暗夜魔王" => "夜魔",
        "幻影刺客" => "幻刺",
        "幻影长矛手" => "猴子",
        "痛苦女王" => "女王",
        "圣堂刺客" => "圣堂",
        "半人马战行者" => "人马",
        "食人魔魔法师" => "蓝胖",
        "卓尔游侠" => "小黑",
        "变体精灵" => "水人",
        "潮汐猎人" => "潮汐",
        "齐天大圣" => "大圣",
        "恐怖利刃" => "魂守",
        "矮人直升机" => "飞机",
        "暗影萨满" => "小Y",
        "黑暗贤者" => "黑贤",
        "远古冰魄" => "冰魂",
        "寒冬飞龙" => "冰龙",
        "司夜刺客" => "小强",
        "军团指挥官" => "军团",
        "灰烬之灵" => "火猫",
        "大地之灵" => "土猫",
        "虚无之灵" => "紫猫",
        "森海飞霞" => "松鼠",
        "电炎绝手" => "奶奶",
        "琼英碧灵" => "奶绿",
        "不朽尸王" => "尸王",
        "石鳞剑士" => "滚滚",
        "死亡先知" => "DP",
        "天怒法师" => "天怒",
        "天穹守望者" => "电狗",
        "殁境神蚀者" => "黑鸟",
        "祸乱之源" => "祸乱",
        "复仇之魂" => "VS",
        _ => zh,
    }
}

/// Distill engine explanation strings into at most 2 ultra-short tactical tags (2-4 chars each)
/// so Top-5 cards stay crisp, scannable, and free of text walls.
fn compact_tactical_tags(reasons: &[String], is_comfort: bool, is_ban_mode: bool) -> Vec<String> {
    let mut tags: Vec<String> = Vec::with_capacity(2);
    for raw in reasons {
        if tags.len() >= 2 {
            break;
        }
        let tag = if let Some(rest) = raw.strip_prefix("克己方") {
            let hero = rest.split_whitespace().next().unwrap_or("");
            format!("克{}", truncate_chars(short_hero_nickname(hero), 3))
        } else if let Some(rest) = raw.strip_prefix("搭敌方") {
            let hero = rest.split_whitespace().next().unwrap_or("");
            format!("搭{}", truncate_chars(short_hero_nickname(hero), 3))
        } else if let Some(rest) = raw.strip_prefix("克制") {
            let hero = rest.split_whitespace().next().unwrap_or("");
            format!("克{}", truncate_chars(short_hero_nickname(hero), 3))
        } else if let Some(rest) = raw.strip_prefix("配合") {
            let hero = rest.split_whitespace().next().unwrap_or("");
            format!("搭{}", truncate_chars(short_hero_nickname(hero), 3))
        } else if raw.contains("先手") {
            "补先手".into()
        } else if raw.contains("前排") {
            "补前排".into()
        } else if raw.contains("推塔") || raw.contains("推进") {
            "补推进".into()
        } else if raw.contains("爆发") {
            "强爆发".into()
        } else if raw.contains("物理") || raw.contains("肉山") {
            "补物理".into()
        } else if raw.contains("线优") {
            "线优强".into()
        } else if raw.contains("补敌方") {
            "补敌位".into()
        } else if raw.contains("高胜率") || raw.contains("版本") {
            "版本强".into()
        } else if raw.contains("高危") {
            "高威胁".into()
        } else {
            truncate_chars(raw.split_whitespace().next().unwrap_or(raw), 4)
        };
        if !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    if is_comfort && !is_ban_mode && tags.len() < 2 {
        tags.push("顺手池".into());
    }
    tags.truncate(2);
    tags
}

fn short_gap_label(gap: &str) -> String {
    if gap.contains("先手") {
        "缺先手".into()
    } else if gap.contains("前排") {
        "缺前排".into()
    } else if gap.contains("推塔") || gap.contains("物理") {
        "缺推塔".into()
    } else if gap.contains("辅助") || gap.contains("救人") {
        "缺救人".into()
    } else {
        truncate_chars(gap, 4)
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
    let alpha = st
        .opacity_preset
        .surface_alphas(st.click_through, st.alt_temp_interactive);
    let top_bar = TopBarLayout::collapsed(AppMode::DraftBp);
    hits.top_bar = top_bar.clone();
    let bounds = rect(0.5, 0.5, COLLAPSED_W - 1.0, COLLAPSED_H - 1.0);
    fill_chamfer_rect(dc, gfx, bounds, 5.0, with_alpha(BG_OBSIDIAN, alpha.bg_alpha));
    // Subtle top ambient Radiant/Dire tint
    fill_linear_gradient_v(
        dc,
        rect(6.0, 1.0, (COLLAPSED_W - 12.0) * 0.5, 10.0),
        RADIANT_GLOW,
        rgba(62, 142, 99, 0.0),
    );
    fill_linear_gradient_v(
        dc,
        rect(6.0 + (COLLAPSED_W - 12.0) * 0.5, 1.0, (COLLAPSED_W - 12.0) * 0.5, 10.0),
        DIRE_GLOW,
        rgba(158, 50, 45, 0.0),
    );
    stroke_chamfer_rect(dc, gfx, bounds, 5.0, BRONZE_GOLD, 1.0);

    // Dual-faction forged bevel stripe on left edge
    fill_rect(dc, rect(1.5, 6.0, 3.0, (COLLAPSED_H - 12.0) * 0.5), RADIANT);
    fill_rect(
        dc,
        rect(1.5, 6.0 + (COLLAPSED_H - 12.0) * 0.5, 3.0, (COLLAPSED_H - 12.0) * 0.5),
        DIRE,
    );

    let Ok(f_bold) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_BOLD,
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
    let Ok(f_lead) = gfx.create_text_format(
        10.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return hits;
    };

    // Lead side winrate plate
    let rad_pct = (st.report.balance.radiant_win_prob * 100.0).round() as i32;
    let dire_pct = 100 - rad_pct;
    let (lead_txt, lead_col, lead_bg, lead_bdr) = if rad_pct >= 50 {
        (format!("天辉 {rad_pct}%"), WIN_POS, RADIANT_WELL, RADIANT)
    } else {
        (format!("夜魇 {dire_pct}%"), WIN_NEG, DIRE_WELL, DIRE)
    };
    let pill_r = rect(10.0, 8.0, 68.0, 24.0);
    fill_chamfer_rect(dc, gfx, pill_r, 3.0, lead_bg);
    stroke_chamfer_rect(dc, gfx, pill_r, 3.0, lead_bdr, 0.8);
    draw_text_simple(dc, gfx, &lead_txt, &f_bold, pill_r, lead_col);

    // Mode mini plate (`禁` or `选`)
    let is_ban = st.report.action_mode == DraftAction::Ban;
    let mode_r = rect(84.0, 10.0, 22.0, 20.0);
    fill_chamfer_rect(dc, gfx, mode_r, 2.0, if is_ban { DIRE_WELL } else { BRONZE_WELL });
    stroke_chamfer_rect(dc, gfx, mode_r, 2.0, if is_ban { DIRE } else { BRONZE_DIM }, 0.8);
    draw_text_simple(
        dc,
        gfx,
        if is_ban { "禁" } else { "选" },
        &f_micro,
        mode_r,
        if is_ban { WIN_NEG } else { BRONZE_GOLD },
    );

    // Top 2 Hero Mini 16:9 Portraits + short names
    let top2: Vec<_> = st.report.recommendations.iter().take(2).collect();
    if top2.is_empty() {
        draw_text_simple(
            dc,
            gfx,
            "等待选人阶段...",
            &f_lead,
            rect(112.0, 0.0, 160.0, COLLAPSED_H),
            TEXT_ASH,
        );
    } else {
        let mut x = 112.0f32;
        for rec in top2 {
            let pr = rect(x, 9.0, 39.0, 22.0);
            if !draw_hero_portrait(dc, gfx, rec.hero_id, pr, false) {
                fill_rect(dc, pr, BG_SLATE_2);
            }
            stroke_rect(dc, pr, if is_ban { DIRE } else { BRONZE_DIM }, 1.0);
            let short_zh = truncate_chars(short_hero_nickname(&rec.zh), 4);
            draw_text_simple(
                dc,
                gfx,
                &short_zh,
                &f_lead,
                rect(x + 42.0, 0.0, 46.0, COLLAPSED_H),
                TEXT_IVORY,
            );
            x += 92.0;
        }
    }

    // Expand chevron button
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

fn render_expanded(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    st: &UiRenderState<'_>,
) -> UiHitMap {
    let mut hits = UiHitMap::default();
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
    let dire_well = with_alpha(DIRE_WELL, alpha.well_alpha);

    // Outer forged-iron chamfered chassis
    let frame = rect(0.5, 0.5, EXPANDED_W - 1.0, EXPANDED_H - 1.0);
    fill_chamfer_rect(dc, gfx, frame, 8.0, bg_obsidian);

    // Subtle top Radiant emerald / Dire crimson ambient wash clipped cleanly inside 8px chamfer
    fill_chamfer_rect(dc, gfx, rect(1.0, 1.0, EXPANDED_W - 2.0, 34.0), 8.0, bg_slate_1);
    fill_rect(dc, rect(1.0, 10.0, EXPANDED_W - 2.0, 24.5), bg_slate_1);
    fill_linear_gradient_v(
        dc,
        rect(8.0, 1.0, (EXPANDED_W - 16.0) * 0.5, 24.0),
        RADIANT_GLOW,
        rgba(62, 142, 99, 0.0),
    );
    fill_linear_gradient_v(
        dc,
        rect(8.0 + (EXPANDED_W - 16.0) * 0.5, 1.0, (EXPANDED_W - 16.0) * 0.5, 24.0),
        DIRE_GLOW,
        rgba(158, 50, 45, 0.0),
    );
    // Crisp 2px dual-faction crown hairline at very top
    fill_rect(dc, rect(9.0, 1.0, (EXPANDED_W - 18.0) * 0.5, 1.8), RADIANT);
    fill_rect(
        dc,
        rect(9.0 + (EXPANDED_W - 18.0) * 0.5, 1.0, (EXPANDED_W - 18.0) * 0.5, 1.8),
        DIRE,
    );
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

    // 1. Top Header Bar (y: 0..34) driven by unified `TopBarLayout`
    let update_badge = st.update_state.short_badge_label();
    let top_bar = TopBarLayout::expanded(AppMode::DraftBp, update_badge.is_some());
    hits.top_bar = top_bar.clone();

    // Forged bronze balance mini-emblem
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
        rect(pad + 18.0, 2.0, 72.0, 32.0),
        TEXT_IVORY,
    );

    // Compact AppMode dual-mode toggle
    hits.btn_app_bp = nav_to_d2d(top_bar.btn_app_bp.unwrap());
    hits.btn_app_rpg = nav_to_d2d(top_bar.btn_app_rpg.unwrap());
    fill_chamfer_rect(dc, gfx, hits.btn_app_bp, 2.5, bronze_well);
    stroke_chamfer_rect(dc, gfx, hits.btn_app_bp, 2.5, BRONZE_GOLD, 0.8);
    draw_text_simple(dc, gfx, "BP", &f_micro, hits.btn_app_bp, BRONZE_GOLD);

    let rpg_bg = if hovered(hits.btn_app_rpg, st.hover_pos) {
        bg_slate_hover
    } else {
        bg_obsidian
    };
    fill_chamfer_rect(dc, gfx, hits.btn_app_rpg, 2.5, rpg_bg);
    stroke_chamfer_rect(dc, gfx, hits.btn_app_rpg, 2.5, BRONZE_DARK, 0.8);
    draw_text_simple(dc, gfx, "迷乱", &f_micro, hits.btn_app_rpg, TEXT_ASH);

    // Compact live sync chamfered indicator (tightens slightly only when update micro-badge is lit)
    let (sync_label, sync_short, sync_dot, sync_fg, sync_bg, sync_bdr) = match st.draft.sync_source {
        SyncSource::GsiSpectator => ("GSI 观战直连", "直连", WIN_POS, WIN_POS, radiant_well, RADIANT),
        SyncSource::VisionAuto => ("实况视觉跟盘", "视觉", BRONZE_GOLD, BRONZE_GOLD, bronze_well, BRONZE_DIM),
        SyncSource::GsiPlayer => ("GSI 选人直连", "直连", WIN_POS, WIN_POS, radiant_well, RADIANT),
        SyncSource::Waiting => ("等待选人", "等待", TEXT_IRON, TEXT_ASH, bg_slate_2, BRONZE_DARK),
    };
    if let Some(sr) = top_bar.sync_rect {
        let sync_r = nav_to_d2d(sr);
        fill_chamfer_rect(dc, gfx, sync_r, 3.0, sync_bg);
        stroke_chamfer_rect(dc, gfx, sync_r, 3.0, sync_bdr, 0.8);
        fill_diamond(dc, gfx, sync_r.left + 9.0, sync_r.top + 9.5, 2.8, sync_dot);
        draw_text_simple(
            dc,
            gfx,
            if update_badge.is_some() { sync_short } else { sync_label },
            &f_sm,
            rect(sync_r.left + 15.0, sync_r.top, sr.width() - 17.0, 19.0),
            sync_fg,
        );
    }

    // Restrained bronze update micro-badge (zero-footprint when no update is available)
    if let (Some(ref lbl), Some(ur)) = (&update_badge, top_bar.btn_update) {
        let upd_r = nav_to_d2d(ur);
        hits.btn_update = upd_r;
        let bg = if hovered(upd_r, st.hover_pos) {
            bg_slate_hover
        } else {
            bronze_well
        };
        fill_chamfer_rect(dc, gfx, upd_r, 3.0, bg);
        stroke_chamfer_rect(dc, gfx, upd_r, 3.0, BRONZE_GOLD, 1.0);
        draw_text_simple(dc, gfx, lbl, &f_center, upd_r, BRONZE_GOLD);
    }

    // Right window controls (strictly aligned to `TopBarLayout`)
    hits.btn_close = nav_to_d2d(top_bar.btn_close.unwrap());
    hits.btn_collapse = nav_to_d2d(top_bar.btn_collapse);
    hits.btn_clear = nav_to_d2d(top_bar.btn_clear.unwrap());
    hits.btn_pin = nav_to_d2d(top_bar.btn_pin.unwrap());
    hits.btn_click_through = nav_to_d2d(top_bar.btn_click_through.unwrap());
    hits.btn_mode = nav_to_d2d(top_bar.btn_draft_mode.unwrap());
    if let Some(&seg) = top_bar.drag_segments.first() {
        hits.drag_bar = nav_to_d2d(seg);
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
            bg_obsidian
        };
        fill_chamfer_rect(dc, gfx, r, 2.5, bg);
        stroke_chamfer_rect(
            dc,
            gfx,
            r,
            2.5,
            if active { accent } else { BRONZE_DARK },
            0.8,
        );
        draw_text_simple(
            dc,
            gfx,
            label,
            &f_center,
            r,
            if active { accent } else { TEXT_ASH },
        );
    };
    let is_cm = st.draft.mode == DraftMode::CaptainsMode;
    draw_hdr_btn(
        hits.btn_mode,
        if is_cm { "CM" } else { "AP" },
        is_cm,
        BRONZE_GOLD,
        bronze_well,
    );
    draw_hdr_btn(
        hits.btn_click_through,
        "透",
        st.click_through,
        BRONZE_GOLD,
        bronze_well,
    );
    draw_hdr_btn(
        hits.btn_pin,
        if st.pinned_topmost { "顶" } else { "浮" },
        st.pinned_topmost,
        RADIANT,
        radiant_well,
    );
    draw_hdr_btn(hits.btn_clear, "清空", false, BRONZE_GOLD, bronze_well);
    draw_hdr_btn(hits.btn_collapse, "—", false, BRONZE_GOLD, bronze_well);
    draw_hdr_btn(hits.btn_close, "×", false, DIRE, dire_well);

    // 2. Turn Status & Balance Bar (y: 40..84)
    let meta_y = 40.0;
    if is_cm {
        let turn = st.draft.current_turn();
        let (step_text, badge_col, badge_bg, badge_bdr) = match turn {
            Some(t) => {
                let act_zh = match t.action {
                    DraftAction::Ban => "禁用",
                    DraftAction::Pick => "选用",
                };
                let step_s = t
                    .step_num
                    .map(|n| format!("第{n}手"))
                    .unwrap_or_else(|| "进行中".into());
                let clk = t
                    .time_remaining
                    .map(|s| format!(" · 0:{s:02}"))
                    .unwrap_or_default();
                let (fg, bg, bdr) = match t.action {
                    DraftAction::Ban => (WIN_NEG, DIRE_WELL, DIRE),
                    DraftAction::Pick => (WIN_POS, RADIANT_WELL, RADIANT),
                };
                (format!("CM {step_s} · {}{act_zh}{clk}", t.side.zh()), fg, bg, bdr)
            }
            None => (
                "CM 队长模式 · 已完赛".to_string(),
                TEXT_ASH,
                BG_SLATE_2,
                BRONZE_DARK,
            ),
        };
        let step_r = rect(pad, meta_y, 204.0, 18.0);
        fill_chamfer_rect(dc, gfx, step_r, 3.0, badge_bg);
        stroke_chamfer_rect(dc, gfx, step_r, 3.0, badge_bdr, 0.8);
        draw_text_simple(dc, gfx, &step_text, &f_center, step_r, badge_col);

        // 24-step forged iron/bronze progress timeline
        let done_steps = st.draft.total_picks_and_bans().min(24);
        let cur_step = turn.and_then(|t| t.step_num).unwrap_or(done_steps as u8);
        let tl_x = pad + 212.0;
        let tl_w = inner_w - 212.0;
        let seg_gap = 2.0f32;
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
        let ap_r = rect(pad, meta_y, 200.0, 18.0);
        fill_chamfer_rect(dc, gfx, ap_r, 3.0, BG_SLATE_1);
        stroke_chamfer_rect(dc, gfx, ap_r, 3.0, BRONZE_DARK, 0.8);
        draw_text_simple(
            dc,
            gfx,
            "排位全选 · 自动识别选人与禁选",
            &f_sm,
            rect(pad + 8.0, meta_y, 188.0, 18.0),
            TEXT_ASH,
        );

        let (side_txt, side_col, side_bg, side_bdr) = match st.draft.my_side {
            Some(Side::Radiant) => ("己方 · 天辉", WIN_POS, RADIANT_WELL, RADIANT),
            Some(Side::Dire) => ("己方 · 夜魇", WIN_NEG, DIRE_WELL, DIRE),
            None => ("观战 · 天辉", BRONZE_GOLD, BRONZE_WELL, BRONZE_DIM),
        };
        let side_r = rect(pad + inner_w - 86.0, meta_y, 86.0, 18.0);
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
        &format!("天辉 {rad_p:.1}%"),
        &f_brand,
        rect(pad + 8.0, bal_y, 80.0, 22.0),
        WIN_POS,
    );
    draw_text_simple(
        dc,
        gfx,
        &format!("{dire_p:.1}% 夜魇"),
        &f_right_bold,
        rect(pad + inner_w - 88.0, bal_y, 80.0, 22.0),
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
        let is_hov = hovered(sr, st.hover_pos);
        let hero = st.draft.radiant_picks[i].and_then(|id| st.db.hero(id));

        fill_rect(dc, sr, if is_hov { BG_SLATE_HOVER } else { BG_EMPTY_SLOT });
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
            if is_hov && !st.search_active {
                hovered_tooltip = Some((sr, h.zh.clone()));
            }
        } else {
            draw_text_simple(dc, gfx, ROMAN_SLOTS[i], &f_center, sr, TEXT_IRON);
        }
        // 2px Radiant emerald crown bar
        fill_rect(dc, rect(sx, rp_y, slot_w, 2.2), RADIANT);
        stroke_rect(
            dc,
            sr,
            if is_active || is_hov {
                BRONZE_GOLD
            } else if hero.is_some() {
                BRONZE_DIM
            } else {
                BRONZE_DARK
            },
            if is_active { 1.6 } else { 1.0 },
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
        let is_hov = hovered(br, st.hover_pos);
        let hero = st.draft.radiant_bans[i].and_then(|id| st.db.hero(id));

        fill_rect(dc, br, if is_hov { BG_SLATE_HOVER } else { BG_BAN_WELL });
        if let Some(h) = hero {
            let drawn = draw_hero_portrait(dc, gfx, h.id, br, true);
            if !drawn {
                draw_text_simple(dc, gfx, &truncate_chars(&h.zh, 2), &f_micro, br, TEXT_ASH);
            }
            if is_hov && !st.search_active {
                hovered_tooltip = Some((br, format!("禁 · {}", h.zh)));
            }
        } else {
            draw_text_simple(dc, gfx, "·", &f_micro, br, BRONZE_DARK);
        }
        stroke_rect(
            dc,
            br,
            if is_active || is_hov {
                BRONZE_GOLD
            } else if hero.is_some() {
                DIRE_BORDER
            } else {
                BRONZE_DARK
            },
            if is_active { 1.4 } else { 0.9 },
        );
    }

    // 3c. Dire 5v5 Picks (y: 177..223.8)
    let dp_y = 177.0;
    for i in 0..5 {
        let sx = pad + (slot_w + slot_gap) * (i as f32);
        let sr = rect(sx, dp_y, slot_w, pick_h);
        hits.dire_picks[i] = sr;
        let is_active = st.active_slot == Some(SlotTarget::DirePick(i));
        let is_hov = hovered(sr, st.hover_pos);
        let hero = st.draft.dire_picks[i].and_then(|id| st.db.hero(id));

        fill_rect(dc, sr, if is_hov { BG_SLATE_HOVER } else { BG_EMPTY_SLOT });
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
            if is_hov && !st.search_active {
                hovered_tooltip = Some((sr, h.zh.clone()));
            }
        } else {
            draw_text_simple(dc, gfx, ROMAN_SLOTS[i], &f_center, sr, TEXT_IRON);
        }
        fill_rect(dc, rect(sx, dp_y, slot_w, 2.2), DIRE);
        stroke_rect(
            dc,
            sr,
            if is_active || is_hov {
                BRONZE_GOLD
            } else if hero.is_some() {
                BRONZE_DIM
            } else {
                BRONZE_DARK
            },
            if is_active { 1.6 } else { 1.0 },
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
        let is_hov = hovered(br, st.hover_pos);
        let hero = st.draft.dire_bans[i].and_then(|id| st.db.hero(id));

        fill_rect(dc, br, if is_hov { BG_SLATE_HOVER } else { BG_BAN_WELL });
        if let Some(h) = hero {
            let drawn = draw_hero_portrait(dc, gfx, h.id, br, true);
            if !drawn {
                draw_text_simple(dc, gfx, &truncate_chars(&h.zh, 2), &f_micro, br, TEXT_ASH);
            }
            if is_hov && !st.search_active {
                hovered_tooltip = Some((br, format!("禁 · {}", h.zh)));
            }
        } else {
            draw_text_simple(dc, gfx, "·", &f_micro, br, BRONZE_DARK);
        }
        stroke_rect(
            dc,
            br,
            if is_active || is_hov {
                BRONZE_GOLD
            } else if hero.is_some() {
                DIRE_BORDER
            } else {
                BRONZE_DARK
            },
            if is_active { 1.4 } else { 0.9 },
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
        draw_text_simple(dc, gfx, "⊘ 推荐禁用 TOP 5", &f_center, badge_r, WIN_NEG);

        let target_enemy = st.report.perspective.opposite().zh();
        let sub_txt = format!("封锁{}核心威胁", target_enemy);
        draw_text_simple(
            dc,
            gfx,
            &sub_txt,
            &f_sm,
            rect(pad + 130.0, ctrl_y, 200.0, ctrl_h),
            TEXT_ASH,
        );

        hits.btn_switch_side = rect(pad + inner_w - 88.0, ctrl_y, 88.0, ctrl_h);
        fill_chamfer_rect(
            dc,
            gfx,
            hits.btn_switch_side,
            3.0,
            if hovered(hits.btn_switch_side, st.hover_pos) {
                BG_SLATE_HOVER
            } else {
                BG_SLATE_1
            },
        );
        stroke_chamfer_rect(dc, gfx, hits.btn_switch_side, 3.0, BRONZE_DIM, 0.9);
        draw_text_simple(
            dc,
            gfx,
            &format!("切{}视角", target_enemy),
            &f_center,
            hits.btn_switch_side,
            TEXT_IVORY,
        );
    } else {
        let badge_w = 74.0;
        let badge_r = rect(pad, ctrl_y, badge_w, ctrl_h);
        fill_chamfer_rect(dc, gfx, badge_r, 3.0, RADIANT_WELL);
        stroke_chamfer_rect(dc, gfx, badge_r, 3.0, RADIANT, 1.0);
        draw_text_simple(dc, gfx, "推荐选用", &f_center, badge_r, WIN_POS);

        let comfort_w = 64.0;
        let tabs_x = pad + badge_w + 6.0;
        let tabs_total_w = inner_w - badge_w - comfort_w - 12.0;
        let tab_w = tabs_total_w / 6.0;
        let tab_labels = ["自动", "1", "2", "3", "4", "5"];

        for i in 0..6 {
            let tr = rect(tabs_x + tab_w * (i as f32), ctrl_y, tab_w - 3.0, ctrl_h);
            hits.role_tabs[i] = tr;
            let selected = match (i, st.draft.role_filter) {
                (0, None) => true,
                (k, Some(r)) if k == r + 1 => true,
                _ => false,
            };
            let bg = if selected {
                BRONZE_WELL
            } else if hovered(tr, st.hover_pos) {
                BG_SLATE_HOVER
            } else {
                BG_SLATE_1
            };
            fill_chamfer_rect(dc, gfx, tr, 2.5, bg);
            stroke_chamfer_rect(
                dc,
                gfx,
                tr,
                2.5,
                if selected { BRONZE_GOLD } else { BRONZE_DARK },
                0.9,
            );
            draw_text_simple(
                dc,
                gfx,
                tab_labels[i],
                &f_center,
                tr,
                if selected { BRONZE_GOLD } else { TEXT_ASH },
            );
        }

        hits.btn_comfort_filter = rect(pad + inner_w - comfort_w, ctrl_y, comfort_w, ctrl_h);
        fill_chamfer_rect(
            dc,
            gfx,
            hits.btn_comfort_filter,
            2.5,
            if st.draft.comfort_only {
                BRONZE_WELL
            } else if hovered(hits.btn_comfort_filter, st.hover_pos) {
                BG_SLATE_HOVER
            } else {
                BG_SLATE_1
            },
        );
        stroke_chamfer_rect(
            dc,
            gfx,
            hits.btn_comfort_filter,
            2.5,
            if st.draft.comfort_only {
                BRONZE_GOLD
            } else {
                BRONZE_DARK
            },
            0.9,
        );
        draw_text_simple(
            dc,
            gfx,
            "★ 顺手",
            &f_center,
            hits.btn_comfort_filter,
            if st.draft.comfort_only {
                BRONZE_GOLD
            } else {
                TEXT_ASH
            },
        );
    }

    // 5. Role-Gap / Summary Micro-Strip (y: 294..310)
    let gap_y = 294.0;
    if !is_ban_mode && !st.report.role_gaps.is_empty() {
        let mut cx = pad;
        for g in st.report.role_gaps.iter().take(3) {
            let short_g = short_gap_label(g);
            let gw = 50.0f32;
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
            &format!("已排除 {ban_cnt} 禁"),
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
            "顺手池为空，点击推荐行左侧 ★ 加入本地顺手池"
        } else {
            "暂无匹配候选英雄"
        };
        draw_text_simple(dc, gfx, msg, &f_center, empty_r, TEXT_IRON);
    }

    for (idx, rec) in st.report.recommendations.iter().take(5).enumerate() {
        let ry = list_y + (row_h + row_gap) * (idx as f32);
        let rr = rect(pad, ry, inner_w, row_h);
        let star_r = rect(pad + 4.0, ry + 6.0, 20.0, row_h - 12.0);
        hits.rec_rows.push((rr, star_r, rec.hero_id));

        let is_hov = hovered(rr, st.hover_pos) && !st.search_active;
        let row_bg = if is_hov {
            bg_slate_hover
        } else if idx == 0 {
            bg_slate_2
        } else {
            bg_slate_1
        };
        fill_chamfer_rect(dc, gfx, rr, 4.0, row_bg);
        stroke_chamfer_rect(
            dc,
            gfx,
            rr,
            4.0,
            if idx == 0 {
                if is_ban_mode { DIRE } else { BRONZE_GOLD }
            } else if is_hov {
                BRONZE_DIM
            } else {
                BRONZE_DARK
            },
            if idx == 0 { 1.1 } else { 0.8 },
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
            draw_text_simple(
                dc,
                gfx,
                if rec.is_comfort { "★" } else { "☆" },
                &f_center,
                star_r,
                if rec.is_comfort { BRONZE_GOLD } else { TEXT_IRON },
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
        let (name_w, _) = gfx.measure_text(&rec.zh, &f_hero, 130.0);
        let clamped_name_w = name_w.clamp(30.0, 128.0);
        draw_text_simple(
            dc,
            gfx,
            &rec.zh,
            &f_hero,
            rect(mid_x, ry + 5.0, clamped_name_w + 4.0, 19.0),
            TEXT_IVORY,
        );

        // Metallic 1-5 Position Badge
        let role_label = if is_ban_mode {
            format!("敌{}", ROLE_NAMES[rec.best_role])
        } else {
            ROLE_NAMES[rec.best_role].to_string()
        };
        let role_w = if is_ban_mode { 48.0 } else { 42.0 };
        let role_r = rect(mid_x + clamped_name_w + 8.0, ry + 7.0, role_w, 15.0);
        fill_chamfer_rect(dc, gfx, role_r, 2.0, BRONZE_WELL);
        stroke_chamfer_rect(dc, gfx, role_r, 2.0, BRONZE_DIM, 0.8);
        draw_text_simple(dc, gfx, &role_label, &f_micro, role_r, BRONZE_GOLD);

        // At most 2 ultra-short tactical tags (2-4 chars each)
        let tags = compact_tactical_tags(&rec.reasons, rec.is_comfort, is_ban_mode);
        let mut tx = mid_x;
        for tag in &tags {
            let (tw, _) = gfx.measure_text(tag, &f_micro, 80.0);
            let chip_w = (tw + 12.0).clamp(42.0, 78.0);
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
                format!("敌胜 {:.1}%", rec.win_prob * 100.0),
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
        let msg = format!("需在 Steam Dota 2 启动选项中添加 {GSI_LAUNCH_OPTION}");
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
        let copy_bg = if st.gsi_opt_copied {
            radiant_well
        } else if hovered(copy_r, st.hover_pos) {
            bg_slate_hover
        } else {
            bg_obsidian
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
            &f_micro,
            copy_r,
            if st.gsi_opt_copied { WIN_POS } else { BRONZE_GOLD },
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
        "识图自动跟盘"
    } else if st.dota_found {
        "已见客户端"
    } else {
        "点槽位可覆写"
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
    fill_chamfer_rect(
        dc,
        gfx,
        hits.btn_refresh,
        2.5,
        if hovered(hits.btn_refresh, st.hover_pos) {
            BG_SLATE_HOVER
        } else {
            BG_SLATE_1
        },
    );
    stroke_chamfer_rect(dc, gfx, hits.btn_refresh, 2.5, BRONZE_DARK, 0.8);
    let ref_label = st.status_toast.unwrap_or("刷新数据");
    draw_text_simple(dc, gfx, ref_label, &f_micro, hits.btn_refresh, TEXT_ASH);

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
                if i == st.selected_hit_idx || hovered(hr, st.hover_pos) {
                    fill_chamfer_rect(dc, gfx, hr, 2.0, BG_SLATE_HOVER);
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

    // Outer bronze chamfered frame stroke drawn last so edges are razor-clean
    stroke_chamfer_rect(dc, gfx, frame, 8.0, BRONZE_DIM, 1.1);
    hits
}
