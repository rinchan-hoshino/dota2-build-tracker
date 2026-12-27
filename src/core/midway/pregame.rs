//! Pre-game overlays & HUD skill icon geometry for Mode 2 (Midway of Madness):
//! 1. 31-Hero Pick Grid direct overlay (auto-skipping locked padlock & picked greyed-out slots)
//! 2. 8×8 Strange Exchange upgrade tree lit-node detector + archetype-aware deterministic solver
//! 3. In-game bottom HUD Q/W/E/R skill icon direct highlight geometry (4/5/6 skill layouts)
//!
//! All coordinates use 16:9 normalized coordinates mapped through `Place::mid_norm_to_screen`
//! for exact parity across 1080p, 2K, 4K, 16:10, 21:9, and windowed clients.

use crate::core::midway::data::{Archetype, MidwayDb};
use crate::core::midway::mom::read::Line;
use crate::core::midway::mom_place::{Place, Shot};
use crate::core::midway::recommend::recommend_hero_picks;
use crate::core::midway::shop::NormRect;
use std::collections::HashSet;

// ============================================================================
// 1. 31-Hero Pick Grid (4 Attribute Groups: Str 8 / Agi 7 / Int 8 / Uni 8)
// ============================================================================

/// Vertical bounds of the bottom hero selection portrait row in 16:9 normalized coords
/// (calibrated on 3836×2156 real 4K capture `pregame-heropick-ref.png`).
pub const HERO_PICK_ROW_Y: f64 = 0.7968;
pub const HERO_PICK_ROW_H: f64 = 0.0737;
pub const HERO_PICK_SLOT_W: f64 = 0.02607;
pub const HERO_PICK_SLOT_PITCH: f64 = 0.029197;

const GROUP_X0_STR: f64 = 0.01825;
const GROUP_X0_AGI: f64 = 0.26069;
const GROUP_X0_INT: f64 = 0.47341;
const GROUP_X0_UNI: f64 = 0.71533;

/// Fixed 31-hero order in the Midway of Madness bottom selection grid
/// (strict alphabetical order by internal NPC name inside each attribute group).
pub const HERO_PICK_SLOTS: [(&str, f64); 31] = [
    // 力量 (8)
    ("npc_dota_hero_axe", GROUP_X0_STR + 0.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_dawnbreaker", GROUP_X0_STR + 1.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_kunkka", GROUP_X0_STR + 2.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_largo", GROUP_X0_STR + 3.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_legion_commander", GROUP_X0_STR + 4.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_mars", GROUP_X0_STR + 5.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_shredder", GROUP_X0_STR + 6.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_spirit_breaker", GROUP_X0_STR + 7.0 * HERO_PICK_SLOT_PITCH),
    // 敏捷 (7)
    ("npc_dota_hero_gyrocopter", GROUP_X0_AGI + 0.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_hoodwink", GROUP_X0_AGI + 1.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_kez", GROUP_X0_AGI + 2.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_mirana", GROUP_X0_AGI + 3.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_sniper", GROUP_X0_AGI + 4.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_troll_warlord", GROUP_X0_AGI + 5.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_ursa", GROUP_X0_AGI + 6.0 * HERO_PICK_SLOT_PITCH),
    // 智力 (8)
    ("npc_dota_hero_bex", GROUP_X0_INT + 0.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_crystal_maiden", GROUP_X0_INT + 1.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_dark_seer", GROUP_X0_INT + 2.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_invoker", GROUP_X0_INT + 3.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_keeper_of_the_light", GROUP_X0_INT + 4.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_lina", GROUP_X0_INT + 5.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_muerta", GROUP_X0_INT + 6.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_oracle", GROUP_X0_INT + 7.0 * HERO_PICK_SLOT_PITCH),
    // 全才 (8)
    ("npc_dota_hero_arc_warden", GROUP_X0_UNI + 0.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_dazzle", GROUP_X0_UNI + 1.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_marci", GROUP_X0_UNI + 2.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_snapfire", GROUP_X0_UNI + 3.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_techies", GROUP_X0_UNI + 4.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_venomancer", GROUP_X0_UNI + 5.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_void_spirit", GROUP_X0_UNI + 6.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_windrunner", GROUP_X0_UNI + 7.0 * HERO_PICK_SLOT_PITCH),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeroSlotAvailability {
    Available,
    Locked,
    Picked,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HeroPickSlotBadge {
    pub rank: u8, // 1..=5
    pub hero_npc: String,
    pub hero_zh: String,
    pub score_delta: f32,
    /// Badge text e.g. `#1 +12%`
    pub badge_zh: String,
    /// Full-screen normalized rect (already mapped through `Place::mid_norm_to_screen`).
    pub rect: NormRect,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HeroPickGridOverlay {
    pub badges: Vec<HeroPickSlotBadge>,
    pub available_count: usize,
    pub locked_count: usize,
    pub picked_count: usize,
}

/// Map a 16:9 normalized rect `(x, y, w, h)` to screen normalized coords via `Place::mid_norm_to_screen`.
pub fn mid_norm_rect(place: &Place, x: f64, y: f64, w: f64, h: f64) -> NormRect {
    let (x0, y0) = place.mid_norm_to_screen(x, y);
    let (x1, y1) = place.mid_norm_to_screen(x + w, y + h);
    NormRect {
        x: x0.clamp(0.0, 1.0),
        y: y0.clamp(0.0, 1.0),
        w: (x1 - x0).clamp(0.0, 1.0),
        h: (y1 - y0).clamp(0.0, 1.0),
    }
}

/// Map a 16:9 normalized rect `(x, y, w, h)` for the full-width bottom hero-pick row.
/// Uses `eff_w = place.full.min(place.w())` so 16:9 & ultrawide preserve exact 16:9 centered width,
/// while 16:10 (e.g. `1920×1200` where `place.full > place.w()`) fits cleanly inside `[0, 1]`.
pub fn pick_row_norm_rect(place: &Place, x: f64, y: f64, w: f64, h: f64) -> NormRect {
    let eff_w = place.full.min(place.w()).max(1.0);
    let screen_w = place.w().max(1.0);
    let mid_x = screen_w * 0.5;
    let x0 = ((mid_x + (x - 0.5) * eff_w) / screen_w) as f32;
    let x1 = ((mid_x + (x + w - 0.5) * eff_w) / screen_w) as f32;
    let y0 = y as f32;
    let y1 = (y + h) as f32;
    NormRect {
        x: x0.clamp(0.0, 1.0),
        y: y0.clamp(0.0, 1.0),
        w: (x1 - x0).clamp(0.0, 1.0),
        h: (y1 - y0).clamp(0.0, 1.0),
    }
}

/// Check if OCR lines indicate the Midway hero selection grid screen is open.
pub fn is_hero_pick_screen_by_lines(lines: &[Line]) -> bool {
    let has_select_hero = lines.iter().any(|l| {
        l.y >= 0.68
            && l.y <= 0.79
            && (l.raw.contains("选择英雄")
                || l.s.contains("选择英雄")
                || l.s.to_uppercase().contains("SELECT HERO")
                || l.s.to_uppercase().contains("CHOOSE HERO"))
    });
    let has_random = lines.iter().any(|l| {
        l.x >= 0.92
            && l.y >= 0.78
            && (l.raw.contains("随机") || l.s.contains("随机") || l.s.to_uppercase().contains("RANDOM"))
    });
    let has_attr_headers = lines
        .iter()
        .filter(|l| {
            l.y >= 0.74
                && l.y <= 0.81
                && (l.raw.contains("力量")
                    || l.raw.contains("敏捷")
                    || l.raw.contains("智力")
                    || l.raw.contains("全才")
                    || l.s.to_uppercase().contains("STRENGTH")
                    || l.s.to_uppercase().contains("AGILITY")
                    || l.s.to_uppercase().contains("INTELLIGENCE")
                    || l.s.to_uppercase().contains("UNIVERSAL"))
        })
        .count()
        >= 2;
    has_select_hero || (has_random && has_attr_headers)
}

/// Deterministic per-slot pixel feature classifier for the 31 hero portraits:
/// - Locked padlock: center white-pixel ratio >= 0.065 (real locked: 0.103..0.105; available: 0.000..0.022)
/// - Picked / dimmed: mean HSV saturation < 0.30 (real picked: ~0.235; available: 0.389..0.793)
pub fn classify_hero_pick_slot(shot: &Shot, rect: NormRect) -> (HeroSlotAvailability, f32, f32) {
    let x0 = (rect.x * shot.w as f32).round().max(0.0) as i32;
    let y0 = (rect.y * shot.h as f32).round().max(0.0) as i32;
    let x1 = ((rect.x + rect.w) * shot.w as f32)
        .round()
        .min(shot.w as f32) as i32;
    let y1 = ((rect.y + rect.h) * shot.h as f32)
        .round()
        .min(shot.h as f32) as i32;
    let w = (x1 - x0).max(1);
    let h = (y1 - y0).max(1);
    let step = ((h / 48).max(1)) as usize;

    let mut sat_sum = 0.0f64;
    let mut sat_cnt = 0u64;
    for yy in (y0..y1).step_by(step) {
        for xx in (x0..x1).step_by(step) {
            let (r, g, b) = shot.px(xx, yy);
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            let sat = if mx > 1.0 { (mx - mn) / mx } else { 0.0 };
            sat_sum += sat as f64;
            sat_cnt += 1;
        }
    }
    let mean_sat = (sat_sum / sat_cnt.max(1) as f64) as f32;

    // Center padlock region: 30..70% X, 34..66% Y
    let cx0 = x0 + (w as f32 * 0.30) as i32;
    let cx1 = x0 + (w as f32 * 0.70) as i32;
    let cy0 = y0 + (h as f32 * 0.34) as i32;
    let cy1 = y0 + (h as f32 * 0.66) as i32;
    let mut white_cnt = 0u64;
    let mut center_cnt = 0u64;
    for yy in (cy0..cy1).step_by(step) {
        for xx in (cx0..cx1).step_by(step) {
            let (r, g, b) = shot.px(xx, yy);
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            if r > 185.0 && g > 185.0 && b > 185.0 && (mx - mn) < 25.0 {
                white_cnt += 1;
            }
            center_cnt += 1;
        }
    }
    let center_white = (white_cnt as f64 / center_cnt.max(1) as f64) as f32;

    let status = if center_white >= 0.065 {
        HeroSlotAvailability::Locked
    } else if mean_sat < 0.30 {
        HeroSlotAvailability::Picked
    } else {
        HeroSlotAvailability::Available
    };
    (status, mean_sat, center_white)
}

/// Scan the 31-hero pick grid on `shot`, filter out locked & already-picked heroes,
/// and return Top `max_badges` (default 5) directly mapped to their portrait rectangles.
pub fn scan_hero_pick_grid(
    shot: &Shot,
    place: &Place,
    db: &MidwayDb,
    teammates: &[String],
    max_badges: usize,
) -> HeroPickGridOverlay {
    let teammate_set: HashSet<&str> = teammates.iter().map(|s| s.as_str()).collect();
    let mut available_npcs = HashSet::new();
    let mut slot_rects = std::collections::HashMap::with_capacity(31);
    let mut locked_count = 0usize;
    let mut picked_count = 0usize;

    for &(npc, x_norm) in &HERO_PICK_SLOTS {
        let r = pick_row_norm_rect(place, x_norm, HERO_PICK_ROW_Y, HERO_PICK_SLOT_W, HERO_PICK_ROW_H);
        let (status, _sat, _white) = classify_hero_pick_slot(shot, r);
        match status {
            HeroSlotAvailability::Locked => locked_count += 1,
            HeroSlotAvailability::Picked => picked_count += 1,
            HeroSlotAvailability::Available => {
                if teammate_set.contains(npc) {
                    picked_count += 1;
                } else {
                    available_npcs.insert(npc);
                    slot_rects.insert(npc, r);
                }
            }
        }
    }

    if available_npcs.is_empty() {
        return HeroPickGridOverlay {
            badges: Vec::new(),
            available_count: 0,
            locked_count,
            picked_count,
        };
    }

    // Score ONLY truly available heroes with the existing synergy-aware engine!
    let avail_vec: Vec<String> = available_npcs.iter().map(|s| (*s).to_string()).collect();
    let all_recs = recommend_hero_picks(db, teammates, &avail_vec);
    let mut badges = Vec::new();
    for rec in all_recs {
        let Some(&rect) = slot_rects.get(rec.hero_npc.as_str()) else {
            continue;
        };
        let rank = (badges.len() + 1) as u8;
        let pct = rec.score.round() as i32;
        let badge_zh = if pct >= 0 {
            format!("#{rank} +{pct}%")
        } else {
            format!("#{rank} {pct}%")
        };
        badges.push(HeroPickSlotBadge {
            rank,
            hero_npc: rec.hero_npc,
            hero_zh: rec.zh,
            score_delta: rec.score,
            badge_zh,
            rect,
        });
        if badges.len() >= max_badges.clamp(1, 5) {
            break;
        }
    }

    HeroPickGridOverlay {
        badges,
        available_count: available_npcs.len(),
        locked_count,
        picked_count,
    }
}

// ============================================================================
// 2. 8×8 Strange Exchange Upgrade Tree (64 Nodes, 146 Total Points)
// ============================================================================

/// 8 upgrade paths top-to-bottom in the Strange Exchange modal.
pub const PERK_ROW_NAMES_ZH: [&str; 8] = [
    "强化",     // 0: Power (attributes + starting augment + rarity)
    "相关资源", // 1: Resources (HP/MP + potions + extra starting life + max life)
    "进攻",     // 2: Attack (damage + AS + attack range + 8% lifesteal)
    "技能",     // 3: Spells (cast range + spell amp + CDR + AoE + 8% spell lifesteal)
    "生存",     // 4: Survival (armor + magic resist + move speed + evasion)
    "商店",     // 5: Shop (starting gold + reroll discount + free reroll + extra slot)
    "折扣",     // 6: Discounts (sale discount + augment/life discount)
    "运气",     // 7: Luck (bonus gold + 2x legendary augment odds + extra aug component)
];

/// Exact point cost for each of the 64 nodes (Row 3 Col 5 is 4 pts; all others follow 1,1,1,3,2,2,2,6).
pub const PERK_COSTS: [[u8; 8]; 8] = [
    [1, 1, 1, 3, 2, 2, 2, 6], // 0: 强化 (18)
    [1, 1, 1, 3, 2, 2, 2, 6], // 1: 相关资源 (18)
    [1, 1, 1, 3, 2, 2, 2, 6], // 2: 进攻 (18)
    [1, 1, 1, 3, 2, 4, 2, 6], // 3: 技能 (20)
    [1, 1, 1, 3, 2, 2, 2, 6], // 4: 生存 (18)
    [1, 1, 1, 3, 2, 2, 2, 6], // 5: 商店 (18)
    [1, 1, 1, 3, 2, 2, 2, 6], // 6: 折扣 (18)
    [1, 1, 1, 3, 2, 2, 2, 6], // 7: 运气 (18)
];

/// Calibrated 16:9 normalized centers for the 8×8 perk modal (`pregame-perk-ref.png`).
pub const PERK_ROW_Y: [f64; 8] = [
    0.2289, 0.2940, 0.3591, 0.4242, 0.4893, 0.5544, 0.6195, 0.6844,
];
pub const PERK_COL_X: [f64; 8] = [
    0.3794, 0.4144, 0.4500, 0.4894, 0.5281, 0.5644, 0.5994, 0.6388,
];

#[derive(Debug, Clone, PartialEq)]
pub struct PerkStepHighlight {
    pub order: u8, // 1, 2, 3, ...
    pub row: u8,   // 0..8
    pub col: u8,   // 0..8
    pub cost: u8,
    /// Full-screen normalized circle bounding box (mapped via `Place::mid_norm_to_screen`).
    pub rect: NormRect,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PerkTreeOverlay {
    pub available_points: i32,
    pub total_points: Option<i32>,
    pub spent_points: i32,
    pub lit_per_row: [u8; 8],
    pub steps: Vec<PerkStepHighlight>,
}

/// Detect whether the 8×8 Strange Exchange perk modal is open from OCR lines.
pub fn is_perk_modal_by_lines(lines: &[Line]) -> bool {
    let has_title = lines.iter().any(|l| {
        l.y >= 0.14
            && l.y <= 0.23
            && (l.raw.contains("解锁升级")
                || l.raw.contains("消耗点数")
                || l.s.contains("解锁升级")
                || l.s.to_uppercase().contains("UPGRADE EFFECTS")
                || l.s.to_uppercase().contains("SPEND POINTS"))
    });
    let has_points_bar = lines.iter().any(|l| {
        l.y >= 0.72
            && l.y <= 0.92
            && (l.raw.contains("升级点数")
                || l.s.contains("升级点数")
                || l.s.to_uppercase().contains("UPGRADE POINTS"))
    });
    has_title || has_points_bar
}

/// Sample gold-ring fraction at each `(row, col)` node to detect which nodes are already lit (gold)
/// vs unlit (purple). On `pregame-perk-ref.png`, lit gold nodes measure `0.32..0.46` and unlit
/// purple nodes measure `0.00`. Enforces prefix monotonicity per row.
pub fn scan_perk_lit_matrix(shot: &Shot, place: &Place) -> [u8; 8] {
    let mut lit_per_row = [0u8; 8];
    let rad_y = (0.017 * shot.h as f64).round().max(4.0) as i32;
    let rad_x = rad_y;
    let step = ((rad_y / 8).max(1)) as usize;

    for (r, &ry) in PERK_ROW_Y.iter().enumerate() {
        let mut lit_len = 0u8;
        for (c, &cx) in PERK_COL_X.iter().enumerate() {
            let (nx, ny) = place.mid_norm_to_screen(cx, ry);
            let px = (nx as f64 * shot.w as f64).round() as i32;
            let py = (ny as f64 * shot.h as f64).round() as i32;
            let x0 = (px - rad_x).max(0);
            let x1 = (px + rad_x).min(shot.w - 1);
            let y0 = (py - rad_y).max(0);
            let y1 = (py + rad_y).min(shot.h - 1);
            let mut gold_cnt = 0u64;
            let mut total_cnt = 0u64;
            for yy in (y0..=y1).step_by(step) {
                for xx in (x0..=x1).step_by(step) {
                    let (cr, cg, cb) = shot.px(xx, yy);
                    if cr > 140.0 && cg > 110.0 && (cr - cb) > 35.0 {
                        gold_cnt += 1;
                    }
                    total_cnt += 1;
                }
            }
            let gold_frac = gold_cnt as f64 / total_cnt.max(1) as f64;
            if gold_frac >= 0.14 {
                lit_len = (c + 1) as u8;
            } else {
                break; // Linear prerequisite chain: stop at first unlit node
            }
        }
        lit_per_row[r] = lit_len;
    }
    lit_per_row
}

/// Extract `(available_points, total_points)` from OCR lines near the bottom of the perk modal,
/// cross-checked against `spent_points` from the lit matrix.
pub fn parse_perk_points_from_lines(lines: &[Line], lit_per_row: &[u8; 8]) -> (i32, Option<i32>, i32) {
    let spent: i32 = lit_per_row
        .iter()
        .enumerate()
        .map(|(r, &cnt)| {
            (0..(cnt as usize).min(8))
                .map(|c| PERK_COSTS[r][c] as i32)
                .sum::<i32>()
        })
        .sum();

    let mut total_pts: Option<i32> = None;
    let mut avail_pts: Option<i32> = None;

    for l in lines {
        if l.y < 0.70 || l.y > 0.94 {
            continue;
        }
        let text = if !l.raw.is_empty() { &l.raw } else { &l.s };
        // Look for `共39点` or `(共39点)`
        if let Some(pos) = text.find('共') {
            let digits: String = text[pos + '共'.len_utf8()..]
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(v) = digits.parse::<i32>() {
                if (1..=146).contains(&v) {
                    total_pts = Some(v);
                }
            }
        }
        // Look for standalone available points number in box around x=0.40..0.47, y=0.73..0.90
        if l.x >= 0.39 && l.x <= 0.47 {
            let trimmed = text.trim();
            if !trimmed.is_empty() && trimmed.chars().all(|c| c.is_ascii_digit()) {
                if let Ok(v) = trimmed.parse::<i32>() {
                    if (0..=146).contains(&v) {
                        avail_pts = Some(v);
                    }
                }
            }
        }
    }

    // Cross-check: if total_pts is known, `total_pts - spent` is exact!
    let final_avail = match (avail_pts, total_pts) {
        (Some(a), Some(t)) if a + spent == t => a,
        (_, Some(t)) => (t - spent).max(0),
        (Some(a), None) => a,
        (None, None) => 0,
    };
    (final_avail, total_pts, spent)
}

/// Archetype-aware deterministic priority plan for the 8×8 Strange Exchange tree.
/// Returns an ordered sequence of `(row, target_col_count)` milestones.
fn archetype_perk_milestones(role: Archetype) -> &'static [(u8, u8)] {
    match role {
        Archetype::Physical => &[
            (0, 4), // 强化 0..3: 属性 + 开局免费强化 (6pt)
            (1, 4), // 相关资源 0..3: 血蓝 + 药水 + 额外1条命 (6pt)
            (2, 4), // 进攻 0..3: 攻击/攻速 + 80射程 (6pt)
            (7, 4), // 运气 0..3: 双倍传说强化概率 (6pt)
            (2, 8), // 进攻 4..7: 满攻速 + 8%物理吸血 (12pt)
            (4, 4), // 生存 0..3: 护甲/魔抗/移速/闪避 (6pt)
            (5, 4), // 商店 0..3: 开局金币 + 免费刷新 (6pt)
            (6, 4), // 折扣 0..3: 商品与强化折扣 (6pt)
            (0, 8), // 强化 4..7: 开局强化升级稀有度 (12pt)
            (7, 8), // 运气 4..7: 额外附魔散件 (12pt)
            (4, 8), // 生存 4..7: 满防御 (12pt)
            (5, 8), // 商店 4..7: 额外商店栏位 (12pt)
            (6, 8), // 折扣 4..7: 满折扣 (12pt)
            (1, 8), // 相关资源 4..7: 生命上限+1 (12pt)
            (3, 8), // 技能 0..7 (20pt)
        ],
        Archetype::Magic => &[
            (0, 4), // 强化 0..3: 属性 + 开局强化 (6pt)
            (1, 4), // 相关资源 0..3: 额外1条命 (6pt)
            (3, 4), // 技能 0..3: 施法距离/法强/冷却缩减 (6pt)
            (7, 4), // 运气 0..3: 双倍传说强化概率 (6pt)
            (3, 6), // 技能 4..5: +50作用范围 (6pt)
            (3, 8), // 技能 6..7: 8%法术吸血 (8pt)
            (5, 4), // 商店 0..3: 开局金币 + 刷新 (6pt)
            (6, 4), // 折扣 0..3: 折扣 (6pt)
            (0, 8), // 强化 4..7: 开局强化升品质 (12pt)
            (4, 4), // 生存 0..3: 基础双抗移速 (6pt)
            (7, 8), // 运气 4..7 (12pt)
            (5, 8), // 商店 4..7 (12pt)
            (6, 8), // 折扣 4..7 (12pt)
            (4, 8), // 生存 4..7 (12pt)
            (1, 8), // 相关资源 4..7 (12pt)
            (2, 8), // 进攻 0..7 (18pt)
        ],
        Archetype::Frontline => &[
            (0, 4), // 强化 0..3 (6pt)
            (1, 4), // 相关资源 0..3: 额外1条命 (6pt)
            (4, 4), // 生存 0..3: 护甲/魔抗/移速/闪避 (6pt)
            (2, 4), // 进攻 0..3: 攻击/攻速/距离 (6pt)
            (7, 4), // 运气 0..3: 双倍传说强化 (6pt)
            (4, 8), // 生存 4..7: 满生存 (12pt)
            (2, 8), // 进攻 4..7: 8%物理吸血 (12pt)
            (5, 4), // 商店 0..3 (6pt)
            (6, 4), // 折扣 0..3 (6pt)
            (0, 8), // 强化 4..7 (12pt)
            (1, 8), // 相关资源 4..7: 生命上限+1 (12pt)
            (7, 8), // 运气 4..7 (12pt)
            (5, 8), // 商店 4..7 (12pt)
            (6, 8), // 折扣 4..7 (12pt)
            (3, 8), // 技能 0..7 (20pt)
        ],
        Archetype::Support => &[
            (0, 4), // 强化 0..3 (6pt)
            (1, 4), // 相关资源 0..3: 额外1条命 (6pt)
            (3, 4), // 技能 0..3: 施法距离/冷却缩减 (6pt)
            (4, 4), // 生存 0..3: 护甲/魔抗/移速 (6pt)
            (7, 4), // 运气 0..3: 双倍传说强化 (6pt)
            (5, 4), // 商店 0..3: 经济/刷新 (6pt)
            (6, 4), // 折扣 0..3: 折扣 (6pt)
            (3, 8), // 技能 4..7: AoE + 法术吸血 (14pt)
            (0, 8), // 强化 4..7 (12pt)
            (4, 8), // 生存 4..7 (12pt)
            (7, 8), // 运气 4..7 (12pt)
            (5, 8), // 商店 4..7 (12pt)
            (6, 8), // 折扣 4..7 (12pt)
            (1, 8), // 相关资源 4..7 (12pt)
            (2, 8), // 进攻 0..7 (18pt)
        ],
    }
}

/// Solve the optimal ordered list of nodes to click next given `lit_per_row`, `available_points`,
/// and the active hero's `role`. Respects linear prerequisites and never exceeds `available_points`.
pub fn solve_perk_tree(
    place: &Place,
    lit_per_row: [u8; 8],
    available_points: i32,
    total_points: Option<i32>,
    role: Archetype,
) -> PerkTreeOverlay {
    let spent: i32 = lit_per_row
        .iter()
        .enumerate()
        .map(|(r, &cnt)| {
            (0..(cnt as usize).min(8))
                .map(|c| PERK_COSTS[r][c] as i32)
                .sum::<i32>()
        })
        .sum();

    let mut cur = lit_per_row;
    let mut rem = available_points.max(0);
    let mut steps = Vec::new();

    for &(row, target_cnt) in archetype_perk_milestones(role) {
        let r = row as usize;
        let goal = target_cnt.min(8);
        while cur[r] < goal {
            let c = cur[r] as usize;
            let cost = PERK_COSTS[r][c] as i32;
            if cost > rem {
                break;
            }
            rem -= cost;
            cur[r] += 1;
            let is_milestone = c == 3 || c == 7;
            let r_h = if is_milestone { 0.048 } else { 0.040 };
            let r_w = r_h * 9.0 / 16.0;
            let rect = mid_norm_rect(
                place,
                PERK_COL_X[c] - r_w * 0.5,
                PERK_ROW_Y[r] - r_h * 0.5,
                r_w,
                r_h,
            );
            steps.push(PerkStepHighlight {
                order: (steps.len() + 1) as u8,
                row,
                col: c as u8,
                cost: cost as u8,
                rect,
            });
        }
    }

    // If any leftover points remain (e.g. 1-2 pts unable to buy a 3pt milestone), fill cheapest
    // high-priority unlockable nodes so zero points go wasted.
    if rem > 0 {
        'fill: loop {
            let mut bought = false;
            for &(row, _) in archetype_perk_milestones(role) {
                let r = row as usize;
                if cur[r] < 8 {
                    let c = cur[r] as usize;
                    let cost = PERK_COSTS[r][c] as i32;
                    if cost <= rem {
                        rem -= cost;
                        cur[r] += 1;
                        let is_milestone = c == 3 || c == 7;
                        let r_h = if is_milestone { 0.048 } else { 0.040 };
                        let r_w = r_h * 9.0 / 16.0;
                        let rect = mid_norm_rect(
                            place,
                            PERK_COL_X[c] - r_w * 0.5,
                            PERK_ROW_Y[r] - r_h * 0.5,
                            r_w,
                            r_h,
                        );
                        steps.push(PerkStepHighlight {
                            order: (steps.len() + 1) as u8,
                            row,
                            col: c as u8,
                            cost: cost as u8,
                            rect,
                        });
                        bought = true;
                        break;
                    }
                }
            }
            if !bought || rem <= 0 {
                break 'fill;
            }
        }
    }

    PerkTreeOverlay {
        available_points,
        total_points,
        spent_points: spent,
        lit_per_row,
        steps,
    }
}

// ============================================================================
// 3. In-Game Bottom HUD Q/W/E/R Skill Icon Direct Overlay Geometry
// ============================================================================

/// Compute the exact screen-normalized bounding box of a bottom HUD skill icon
/// (`slot_index` in `0..total_slots`, `total_slots` in `4..=6`), mapped through
/// `Place::mid_norm_to_screen` for 1080p / 2K / 4K / 21:9 / 16:10 parity.
///
/// Calibrated directly on real 4K captures (`3836×2156` 4-skill Windranger/Timbersaw + 5-skill Windranger):
/// - 4-skill layout: `cx = [0.4258, 0.4597, 0.4936, 0.5275]`, `w = 0.0276`, `h = 0.0492`, `y = 0.8771`
/// - 5-skill layout: centered at `0.4767`, `pitch = 0.03024`, `w = 0.0261`, `h = 0.0464`, `y = 0.8766`
/// - 6-skill layout: centered at `0.4767`, `pitch = 0.0274`, `w = 0.0226`, `h = 0.0402`, `y = 0.8820`
pub fn hud_skill_slot_rect(place: &Place, slot_index: u8, total_slots: u8) -> NormRect {
    let n = total_slots.clamp(4, 6) as usize;
    let idx = (slot_index as usize).min(n - 1);
    let (cx, y, w, h) = match n {
        4 => {
            const CX4: [f64; 4] = [0.4258, 0.4597, 0.4936, 0.5275];
            (CX4[idx], 0.8771, 0.0276, 0.0492)
        }
        5 => {
            let pitch = 0.03024;
            let cx0 = 0.4767 - 2.0 * pitch;
            (cx0 + idx as f64 * pitch, 0.8766, 0.0261, 0.0464)
        }
        _ => {
            let pitch = 0.0274;
            let cx0 = 0.4767 - 2.5 * pitch;
            (cx0 + idx as f64 * pitch, 0.8820, 0.0226, 0.0402)
        }
    };
    mid_norm_rect(place, cx - w * 0.5, y, w, h)
}

#[inline]
fn is_hud_gold_plus_pixel(r: f32, g: f32, b: f32) -> bool {
    r > 135.0 && g > 112.0 && b < 175.0 && (r - b) > 38.0 && (g - b) > 22.0 && r >= g * 0.92
}

/// Dark brown-gold `+` cross pixel inside Dota 2's gold skill-upgrade button
/// (prevents the vertical bar of `+` from splitting one button into two halves).
#[inline]
fn is_hud_dark_plus_cross_pixel(r: f32, g: f32, b: f32) -> bool {
    r > 25.0 && r < 145.0 && g > 15.0 && g < 115.0 && b < 55.0 && (r - b) > 20.0 && r >= g * 1.05
}

/// Core deterministic pixel detector for Dota 2's bright gold `+` skill-upgrade buttons inside
/// an arbitrary pixel ROI `(rx0..rx1, ry0..ry1)`.
/// Returns detected button bounding boxes in `shot`-normalized `[0, 1]` coords sorted left-to-right.
/// Runs in `< 0.2ms` at 4K.
pub fn scan_hud_plus_buttons_in_roi(
    shot: &Shot,
    rx0: i32,
    ry0: i32,
    rx1: i32,
    ry1: i32,
    min_btn_w_px: i32,
    max_btn_w_px: i32,
    min_btn_h_px: i32,
) -> Vec<NormRect> {
    let x0 = rx0.clamp(0, shot.w.saturating_sub(1));
    let x1 = rx1.clamp(x0, shot.w);
    let y0 = ry0.clamp(0, shot.h.saturating_sub(1));
    let y1 = ry1.clamp(y0, shot.h);
    let roi_w = x1 - x0;
    let roi_h = y1 - y0;
    if roi_w < min_btn_w_px.max(8) || roi_h < min_btn_h_px.max(6) {
        return Vec::new();
    }

    let step = ((roi_h / 48).max(1)) as usize;
    let cols = ((roi_w as usize) + step - 1) / step;
    let rows = ((roi_h as usize) + step - 1) / step;
    if cols == 0 || rows == 0 {
        return Vec::new();
    }

    // 1. Find the vertical gold band [band_r0..=band_r1] where gold `+` buttons live.
    let mut row_gold_cols = vec![0usize; rows];
    for (ri, yy) in (y0..y1).step_by(step).enumerate() {
        let mut cnt = 0usize;
        for xx in (x0..x1).step_by(step) {
            let (r, g, b) = shot.px(xx, yy);
            if is_hud_gold_plus_pixel(r, g, b) {
                cnt += 1;
            }
        }
        row_gold_cols[ri] = cnt;
    }

    let min_row_cols = ((min_btn_w_px as f32 / step as f32) * 0.55).ceil() as usize;
    let mut best_r0 = 0usize;
    let mut best_r1 = 0usize;
    let mut best_len = 0usize;
    let mut cur_start: Option<usize> = None;
    for (ri, &cnt) in row_gold_cols.iter().enumerate() {
        if cnt >= min_row_cols {
            if cur_start.is_none() {
                cur_start = Some(ri);
            }
        } else if let Some(s) = cur_start.take() {
            let len = ri - s;
            if len > best_len {
                best_len = len;
                best_r0 = s;
                best_r1 = ri - 1;
            }
        }
    }
    if let Some(s) = cur_start {
        let len = rows - s;
        if len > best_len {
            best_len = len;
            best_r0 = s;
            best_r1 = rows - 1;
        }
    }
    let band_h_px = (best_len * step) as i32;
    if best_len < 3 || band_h_px < min_btn_h_px {
        return Vec::new();
    }

    // 2. Within the vertical gold band, compute per-column button fraction (gold fill OR dark `+`
    //    cross) so the center vertical stroke of `+` never splits one button into two halves.
    let mut col_active = vec![false; cols];
    for (ci, xx) in (x0..x1).step_by(step).enumerate() {
        let mut b_cnt = 0usize;
        for ri in best_r0..=best_r1 {
            let yy = y0 + (ri * step) as i32;
            let (r, g, b) = shot.px(xx, yy);
            if is_hud_gold_plus_pixel(r, g, b) || is_hud_dark_plus_cross_pixel(r, g, b) {
                b_cnt += 1;
            }
        }
        col_active[ci] = (b_cnt as f32 / best_len as f32) >= 0.45;
    }

    // Extract contiguous horizontal spans (allowing a 1-step gap for thin anti-aliased seams)
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut ci = 0usize;
    while ci < cols {
        if !col_active[ci] {
            ci += 1;
            continue;
        }
        let s = ci;
        let mut e = ci;
        ci += 1;
        while ci < cols {
            if col_active[ci] {
                e = ci;
                ci += 1;
            } else if ci + 1 < cols && col_active[ci + 1] {
                e = ci + 1;
                ci += 2;
            } else {
                break;
            }
        }
        spans.push((s, e));
    }

    let by0 = y0 + (best_r0 * step) as i32;
    let by1 = (y0 + ((best_r1 + 1) * step) as i32).min(y1);
    let bh = (by1 - by0).max(1);

    let mut out = Vec::new();
    for (s, e) in spans {
        let bx0 = x0 + (s * step) as i32;
        let bx1 = (x0 + ((e + 1) * step) as i32).min(x1);
        let bw = bx1 - bx0;
        if bw < min_btn_w_px || bw > max_btn_w_px {
            continue;
        }
        // Verify both gold left/right flanks AND dark `+` cross center inside the button
        // (rejects both dark brown background spans and solid yellow spell VFX).
        let flank_w = (bw / 3).max(2);
        let (mut fl_gold, mut fl_tot) = (0usize, 0usize);
        let (mut fr_gold, mut fr_tot) = (0usize, 0usize);
        for ri in best_r0..=best_r1 {
            let yy = y0 + (ri * step) as i32;
            for xx in (bx0..(bx0 + flank_w).min(bx1)).step_by(step) {
                let (r, g, b) = shot.px(xx, yy);
                if is_hud_gold_plus_pixel(r, g, b) {
                    fl_gold += 1;
                }
                fl_tot += 1;
            }
            for xx in ((bx1 - flank_w).max(bx0)..bx1).step_by(step) {
                let (r, g, b) = shot.px(xx, yy);
                if is_hud_gold_plus_pixel(r, g, b) {
                    fr_gold += 1;
                }
                fr_tot += 1;
            }
        }
        if fl_tot == 0
            || fr_tot == 0
            || (fl_gold as f32 / fl_tot as f32) < 0.45
            || (fr_gold as f32 / fr_tot as f32) < 0.45
        {
            continue;
        }
        let cx = (bx0 + bx1) / 2;
        let cy = (by0 + by1) / 2;
        let (cr, cg, cb) = shot.px(cx, cy);
        let center_dark = (0.299 * cr + 0.587 * cg + 0.114 * cb) < 125.0;
        if !center_dark {
            continue;
        }
        out.push(NormRect {
            x: bx0 as f32 / shot.w.max(1) as f32,
            y: by0 as f32 / shot.h.max(1) as f32,
            w: bw as f32 / shot.w.max(1) as f32,
            h: bh as f32 / shot.h.max(1) as f32,
        });
    }
    out
}

/// Fast `< 0.2ms` bottom-HUD pixel anchor detecting Dota 2's bright gold `+` upgrade buttons
/// on a full-screen capture (`1080p / 2K / 4K / 16:10 / 21:9`).
pub fn scan_hud_plus_buttons(shot: &Shot, place: &Place) -> Vec<NormRect> {
    let roi = mid_norm_rect(place, 0.35, 0.815, 0.27, 0.060);
    let rx0 = (roi.x * shot.w as f32).round() as i32;
    let ry0 = (roi.y * shot.h as f32).round() as i32;
    let rx1 = ((roi.x + roi.w) * shot.w as f32).round() as i32;
    let ry1 = ((roi.y + roi.h) * shot.h as f32).round() as i32;
    let eff_w = place.full.min(place.w()).max(1.0);
    let min_w = (0.019 * eff_w).round().max(12.0) as i32;
    let max_w = (0.038 * eff_w).round().max(24.0) as i32;
    let min_h = (0.020 * shot.h as f64).round().max(8.0) as i32;
    scan_hud_plus_buttons_in_roi(shot, rx0, ry0, rx1, ry1, min_w, max_w, min_h)
}

/// Resolve the exact `(icon_rect, plus_button_rect)` in screen-normalized `[0, 1]` coords
/// for the recommended skill slot:
/// - When `plus_buttons` are detected from the live HUD frame, infers true visible slot count (4/5/6)
///   directly from detected gold `+` button spacing/width and snaps to the real `+` button grid
///   (100% invariant to innate orbs, GSI slot misreports, 4/5/6 skill counts, or aspect-ratio shifts).
/// - Only falls back to GSI `total_slots` and calibrated `hud_skill_slot_rect` geometry when
///   `plus_buttons` is empty.
pub fn resolve_hud_skill_rects(
    place: &Place,
    slot_index: u8,
    total_slots: u8,
    is_ultimate: bool,
    plus_buttons: &[NormRect],
) -> (NormRect, NormRect) {
    let screen_w = place.w().max(1.0) as f32;
    let screen_h = place.h().max(1.0) as f32;
    let aspect = screen_w / screen_h;

    if !plus_buttons.is_empty() {
        // 1. Infer true visible slot count (4/5/6) directly from detected gold `+` pixels in 16:9 norm:
        //    - Prefer adjacent center-to-center pitch `min_gap_16_9` when >= 2 buttons are detected
        //      and the minimum adjacent gap falls in `0.024..=0.038`
        //      (4-slot ≈ 0.0339, 5-slot ≈ 0.0302, 6-slot ≈ 0.0274).
        //    - Otherwise fall back to median button width `med_bw_16_9`
        //      (4-slot ≈ 0.0313, 5-slot ≈ 0.0295, 6-slot ≈ 0.0256).
        let eff_16_9_w = place.full.min(place.w()).max(1.0) as f32;
        let inferred_from_gap = if plus_buttons.len() >= 2 {
            let mut cxs: Vec<f32> = plus_buttons
                .iter()
                .map(|b| (b.x + b.w * 0.5) * screen_w / eff_16_9_w)
                .collect();
            cxs.sort_by(f32::total_cmp);
            let min_gap_16_9 = cxs
                .windows(2)
                .map(|w| w[1] - w[0])
                .fold(f32::INFINITY, f32::min);
            if (0.024..=0.038).contains(&min_gap_16_9) {
                Some(if min_gap_16_9 >= 0.0320 {
                    4
                } else if min_gap_16_9 >= 0.0288 {
                    5
                } else {
                    6
                })
            } else {
                None
            }
        } else {
            None
        };

        let inferred_slots: u8 = inferred_from_gap.unwrap_or_else(|| {
            let mut ws: Vec<f32> = plus_buttons
                .iter()
                .map(|b| b.w * screen_w / eff_16_9_w)
                .collect();
            ws.sort_by(f32::total_cmp);
            let med_bw_16_9 = ws[ws.len() / 2];
            if med_bw_16_9 >= 0.0304 {
                4
            } else if med_bw_16_9 >= 0.0275 {
                5
            } else {
                6
            }
        });
        let eff_slots = inferred_slots.clamp(4, 6);
        let idx = if is_ultimate {
            eff_slots as usize - 1
        } else {
            (slot_index as usize).min(eff_slots as usize - 1)
        };

        // Nominal centers for `eff_slots` in screen-normalized coords
        let nom_rects: Vec<NormRect> = (0..eff_slots)
            .map(|i| hud_skill_slot_rect(place, i, eff_slots))
            .collect();
        let nom_cxs: Vec<f32> = nom_rects.iter().map(|r| r.x + r.w * 0.5).collect();
        let nom_pitch = if nom_cxs.len() >= 2 {
            (nom_cxs[1] - nom_cxs[0]).abs().max(0.01)
        } else {
            0.0339 * eff_16_9_w / screen_w
        };

        // Compute best rigid horizontal shift `dx` from nominal slot centers to detected `+` buttons
        let mut dxs: Vec<f32> = Vec::new();
        for b in plus_buttons {
            let bcx = b.x + b.w * 0.5;
            if let Some(&nearest_nom) = nom_cxs
                .iter()
                .min_by(|a, c| (bcx - **a).abs().total_cmp(&(bcx - **c).abs()))
            {
                let d = bcx - nearest_nom;
                if d.abs() <= nom_pitch * 0.58 {
                    dxs.push(d);
                }
            }
        }
        dxs.sort_by(f32::total_cmp);
        let dx = if dxs.is_empty() {
            0.0
        } else {
            dxs[dxs.len() / 2]
        };

        let target_cx = nom_cxs[idx] + dx;

        // If a detected gold `+` button sits directly at `target_cx`, use its EXACT pixel geometry!
        let matched_btn = plus_buttons
            .iter()
            .min_by(|a, b| {
                ((a.x + a.w * 0.5) - target_cx)
                    .abs()
                    .total_cmp(&((b.x + b.w * 0.5) - target_cx).abs())
            })
            .filter(|b| ((b.x + b.w * 0.5) - target_cx).abs() <= nom_pitch * 0.38);

        if let Some(btn) = matched_btn {
            let bcx = btn.x + btn.w * 0.5;
            let icon_w = btn.w * 0.883;
            let icon_h = icon_w * aspect;
            let gap_y = btn.h * 0.39;
            let icon_rect = NormRect {
                x: (bcx - icon_w * 0.5).clamp(0.0, 1.0 - icon_w),
                y: (btn.y + btn.h + gap_y).clamp(0.0, 1.0 - icon_h),
                w: icon_w,
                h: icon_h,
            };
            return (icon_rect, *btn);
        }

        // Otherwise shift the nominal slot by `dx` and align vertically to the detected `+` band
        let ref_btn = plus_buttons[0];
        let icon_w = ref_btn.w * 0.883;
        let icon_h = icon_w * aspect;
        let gap_y = ref_btn.h * 0.39;
        let plus_rect = NormRect {
            x: (target_cx - ref_btn.w * 0.5).clamp(0.0, 1.0 - ref_btn.w),
            y: ref_btn.y,
            w: ref_btn.w,
            h: ref_btn.h,
        };
        let icon_rect = NormRect {
            x: (target_cx - icon_w * 0.5).clamp(0.0, 1.0 - icon_w),
            y: (ref_btn.y + ref_btn.h + gap_y).clamp(0.0, 1.0 - icon_h),
            w: icon_w,
            h: icon_h,
        };
        return (icon_rect, plus_rect);
    }

    // Fallback: calibrated pure-GSI geometry
    let eff_slots = total_slots.clamp(4, 6);
    let idx = if is_ultimate {
        eff_slots - 1
    } else {
        slot_index.min(eff_slots - 1)
    };
    let icon_rect = hud_skill_slot_rect(place, idx, eff_slots);
    let plus_w = icon_rect.w * 1.132;
    let plus_h = icon_rect.h * 0.604;
    let gap_y = plus_h * 0.39;
    let cx = icon_rect.x + icon_rect.w * 0.5;
    let plus_rect = NormRect {
        x: (cx - plus_w * 0.5).clamp(0.0, 1.0 - plus_w),
        y: (icon_rect.y - gap_y - plus_h).max(0.0),
        w: plus_w,
        h: plus_h,
    };
    (icon_rect, plus_rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::mom_place::PixelRect;

    #[test]
    fn perk_costs_sum_to_146_and_row3_col5_is_4() {
        let total: u32 = PERK_COSTS
            .iter()
            .flat_map(|row| row.iter())
            .map(|&c| c as u32)
            .sum();
        assert_eq!(total, 146);
        assert_eq!(PERK_COSTS[3][5], 4);
    }

    #[test]
    fn perk_solver_spends_27_points_respecting_prerequisites() {
        let place = Place::with(PixelRect::new(0, 0, 1920, 1080), false);
        // Matches pregame-perk-ref.png: Row 0 (4 lit = 6pt) + Row 1 (4 lit = 6pt) = 12pt spent, 27pt left
        let lit = [4, 4, 0, 0, 0, 0, 0, 0];
        let res = solve_perk_tree(&place, lit, 27, Some(39), Archetype::Physical);
        assert_eq!(res.spent_points, 12);
        assert_eq!(res.available_points, 27);
        let spent_steps: i32 = res.steps.iter().map(|s| s.cost as i32).sum();
        assert!(spent_steps <= 27, "exceeded budget: {spent_steps}");
        assert!(spent_steps >= 25, "under-utilized 27pt budget: {spent_steps}");
        // Verify strict prerequisite ordering
        let mut sim = lit;
        for step in &res.steps {
            assert_eq!(step.col, sim[step.row as usize], "prerequisite violated at {step:?}");
            sim[step.row as usize] += 1;
        }
        // Physical should complete Attack 0..3 and Luck 0..3 early
        assert!(sim[2] >= 4, "Physical should unlock Attack milestone");
        assert!(sim[7] >= 4, "Physical should unlock Luck milestone");
    }

    #[test]
    fn cross_resolution_scaling_preserves_center_and_aspect() {
        for (w, h) in [
            (1920, 1080), // 1080p
            (2560, 1440), // 2K
            (3840, 2160), // 4K
            (3440, 1440), // 21:9 ultrawide
            (1920, 1200), // 16:10
        ] {
            let place = Place::with(PixelRect::new(0, 0, w, h), false);
            for total in [4u8, 5, 6] {
                for slot in 0..total {
                    let r = hud_skill_slot_rect(&place, slot, total);
                    assert!(r.x > 0.25 && r.x + r.w < 0.75, "{w}x{h} slot {slot}/{total}: {r:?}");
                    assert!(r.y > 0.84 && r.y + r.h < 0.96, "{w}x{h} slot {slot}/{total}: {r:?}");
                    // Pixel aspect ratio of skill icon must stay ~1:1 square across all resolutions!
                    let px_w = r.w * w as f32;
                    let px_h = r.h * h as f32;
                    let ratio = px_w / px_h.max(1.0);
                    assert!(
                        (ratio - 1.0).abs() < 0.04,
                        "{w}x{h} skill icon not square: {px_w:.1}x{px_h:.1} (ratio={ratio:.3})"
                    );
                }
            }
            // All 31 hero pick slots must stay strictly ordered left-to-right inside [0, 1]
            let mut prev_x = -1.0f32;
            for &(_, x0) in &HERO_PICK_SLOTS {
                let r = pick_row_norm_rect(&place, x0, HERO_PICK_ROW_Y, HERO_PICK_SLOT_W, HERO_PICK_ROW_H);
                assert!(r.x > prev_x, "hero slots out of order at {w}x{h}");
                assert!(r.x >= 0.0 && r.x + r.w <= 1.0);
                prev_x = r.x;
            }
        }
    }

    #[test]
    fn resolve_hud_skill_rects_prefers_pixel_inferred_4_slots_over_misreported_gsi_6_slots() {
        let place = Place::of(PixelRect::new(0, 0, 3840, 2160));
        // Real 4-slot gold `+` buttons on Q (0.4258) & W (0.4597): pitch = 0.0339, width = 0.0313
        let bw = 0.0313f32;
        let bh = 0.0297f32;
        let by = 0.8358f32;
        let plus_buttons = vec![
            NormRect { x: 0.4258 - bw * 0.5, y: by, w: bw, h: bh },
            NormRect { x: 0.4597 - bw * 0.5, y: by, w: bw, h: bh },
        ];

        // Even when GSI falsely reports `total_slots = 6` and ultimate `slot_index = 5`,
        // pixel-inferred `eff_slots = 4` locks W (`slot 1`) -> 0.4597 and R (`is_ultimate = true`) -> 0.5275.
        let (w_icon, _) = resolve_hud_skill_rects(&place, 1, 6, false, &plus_buttons);
        let w_cx = w_icon.x + w_icon.w * 0.5;
        assert!(
            (w_cx - 0.4597).abs() < 0.001,
            "W center should lock to 4-slot 0.4597 even with GSI total_slots=6, got {w_cx:.4}"
        );

        let (r_icon, _) = resolve_hud_skill_rects(&place, 5, 6, true, &plus_buttons);
        let r_cx = r_icon.x + r_icon.w * 0.5;
        assert!(
            (r_cx - 0.5275).abs() < 0.001,
            "R center should lock to 4-slot 0.5275 even with GSI total_slots=6/slot=5, got {r_cx:.4}"
        );

        // Single-button width inference (when only 1 `+` button is visible on W) must also lock 4 slots!
        let (r_single, _) = resolve_hud_skill_rects(&place, 5, 6, true, &plus_buttons[1..2]);
        let r_single_cx = r_single.x + r_single.w * 0.5;
        assert!(
            (r_single_cx - 0.5275).abs() < 0.001,
            "R center should lock to 4-slot 0.5275 from single-button width, got {r_single_cx:.4}"
        );
    }
}
