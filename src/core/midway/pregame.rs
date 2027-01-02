//! Pre-game overlays & HUD skill icon geometry for Mode 2 (Midway of Madness):
//! 1. 31-Hero Pick Grid direct overlay (auto-skipping locked padlock & picked greyed-out slots)
//! 2. 8×8 Strange Exchange upgrade tree lit-node detector + archetype-aware deterministic solver
//! 3. In-game bottom HUD Q/W/E/R skill icon direct highlight geometry (4/5/6 skill layouts)
//!
//! All coordinates use 16:9 normalized coordinates mapped through `Place::mid_norm_to_screen`
//! for exact parity across 1080p, 2K, 4K, 16:10, 21:9, and windowed clients.

use crate::core::midway::augment::{evaluate_placement, AugmentCtx, AugmentPlacement};
use crate::core::midway::data::{Archetype, MidwayDb};
use crate::core::midway::mom::read::Line;
use crate::core::midway::mom_place::{PixelRect, Place, Shot};
use crate::core::midway::recommend::RecommendationBoard;
use crate::core::midway::shop::NormRect;
use std::collections::HashSet;

// ============================================================================
// 1. 31-Hero Pick Grid (4 Attribute Groups: Str 8 / Agi 7 / Int 8 / Uni 8)
// ============================================================================

/// Vertical bounds of the bottom hero selection portrait row in 16:9 normalized coords
/// (calibrated on 3836×2156 real 4K ZH capture `pregame-heropick-ref.png`).
pub const HERO_PICK_ROW_Y: f64 = 0.7968;
pub const HERO_PICK_ROW_H: f64 = 0.0737;
/// Exact portrait slot width across all client languages (`48.04px` at 1080p).
pub const HERO_PICK_SLOT_W: f64 = 0.02502;
pub const HERO_PICK_SLOT_PITCH: f64 = 0.02918;

const GROUP_X0_STR: f64 = 0.01825;
const GROUP_X0_AGI: f64 = 0.26069;
const GROUP_X0_INT: f64 = 0.47341;
const GROUP_X0_UNI: f64 = 0.71533;

/// English client hero selection bottom row geometry:
/// Panorama centers the bottom strip; wider English `RANDOM` button shifts all 31 portraits left
/// by `-16.5..-17.4px` at 1080p (`x = 19.5, 483.5, 891.5, 1355.5`) and Latin header line height
/// shifts `ROW_Y` down by `+4.4px`.
pub const HERO_PICK_ROW_Y_EN: f64 = 0.8009;
pub const HERO_PICK_ROW_H_EN: f64 = 0.0741;

const GROUP_X0_STR_EN: f64 = 0.01016;
const GROUP_X0_AGI_EN: f64 = 0.25182;
const GROUP_X0_INT_EN: f64 = 0.46432;
const GROUP_X0_UNI_EN: f64 = 0.70600;

/// Fixed 31-hero order in the Midway of Madness bottom selection grid (English client X origins).
pub const HERO_PICK_SLOTS_EN: [(&str, f64); 31] = [
    // STRENGTH (8)
    ("npc_dota_hero_axe", GROUP_X0_STR_EN + 0.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_dawnbreaker", GROUP_X0_STR_EN + 1.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_kunkka", GROUP_X0_STR_EN + 2.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_largo", GROUP_X0_STR_EN + 3.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_legion_commander", GROUP_X0_STR_EN + 4.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_mars", GROUP_X0_STR_EN + 5.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_shredder", GROUP_X0_STR_EN + 6.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_spirit_breaker", GROUP_X0_STR_EN + 7.0 * HERO_PICK_SLOT_PITCH),
    // AGILITY (7)
    ("npc_dota_hero_gyrocopter", GROUP_X0_AGI_EN + 0.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_hoodwink", GROUP_X0_AGI_EN + 1.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_kez", GROUP_X0_AGI_EN + 2.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_mirana", GROUP_X0_AGI_EN + 3.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_sniper", GROUP_X0_AGI_EN + 4.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_troll_warlord", GROUP_X0_AGI_EN + 5.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_ursa", GROUP_X0_AGI_EN + 6.0 * HERO_PICK_SLOT_PITCH),
    // INTELLIGENCE (8)
    ("npc_dota_hero_bex", GROUP_X0_INT_EN + 0.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_crystal_maiden", GROUP_X0_INT_EN + 1.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_dark_seer", GROUP_X0_INT_EN + 2.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_invoker", GROUP_X0_INT_EN + 3.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_keeper_of_the_light", GROUP_X0_INT_EN + 4.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_lina", GROUP_X0_INT_EN + 5.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_muerta", GROUP_X0_INT_EN + 6.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_oracle", GROUP_X0_INT_EN + 7.0 * HERO_PICK_SLOT_PITCH),
    // UNIVERSAL (8)
    ("npc_dota_hero_arc_warden", GROUP_X0_UNI_EN + 0.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_dazzle", GROUP_X0_UNI_EN + 1.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_marci", GROUP_X0_UNI_EN + 2.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_snapfire", GROUP_X0_UNI_EN + 3.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_techies", GROUP_X0_UNI_EN + 4.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_venomancer", GROUP_X0_UNI_EN + 5.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_void_spirit", GROUP_X0_UNI_EN + 6.0 * HERO_PICK_SLOT_PITCH),
    ("npc_dota_hero_windrunner", GROUP_X0_UNI_EN + 7.0 * HERO_PICK_SLOT_PITCH),
];

/// Return `(row_y, row_h, slots)` for the detected client language (`is_en`).
#[inline]
pub fn hero_pick_grid_geometry(is_en: bool) -> (f64, f64, &'static [(&'static str, f64); 31]) {
    if is_en {
        (HERO_PICK_ROW_Y_EN, HERO_PICK_ROW_H_EN, &HERO_PICK_SLOTS_EN)
    } else {
        (HERO_PICK_ROW_Y, HERO_PICK_ROW_H, &HERO_PICK_SLOTS)
    }
}

/// True when OCR lines on the hero selection screen contain English headers or hero-pick UI labels.
pub fn is_hero_pick_screen_en(lines: &[Line]) -> bool {
    let en_hits = lines
        .iter()
        .filter(|l| {
            l.y >= 0.68 && l.y <= 0.90 && {
                let up = l.s.to_uppercase();
                up.contains("STRENGTH")
                    || up.contains("AGILITY")
                    || up.contains("INTELLIGENCE")
                    || up.contains("UNIVERSAL")
                    || up.contains("SELECT HERO")
                    || up.contains("CHOOSE HERO")
                    || (l.x >= 0.90 && up.contains("RANDOM"))
            }
        })
        .count();
    let zh_hits = lines
        .iter()
        .filter(|l| {
            l.y >= 0.68 && l.y <= 0.90 && {
                l.raw.contains("力量")
                    || l.raw.contains("敏捷")
                    || l.raw.contains("智力")
                    || l.raw.contains("全才")
                    || l.raw.contains("选择英雄")
                    || (l.x >= 0.90 && l.raw.contains("随机"))
            }
        })
        .count();
    en_hits > 0 && en_hits >= zh_hits
}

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
    /// ASCII badge text e.g. `#1 +12%`
    pub badge_text: String,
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

    // Genuine locked padlock slots are desaturated gray; high-saturation colored portraits
    // (e.g. Legion Commander armor highlights) must never be misclassified as Locked.
    let status = if center_white >= 0.065 && mean_sat < 0.35 {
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
/// Automatically selects EN vs ZH portrait row geometry via vertical-edge contrast when `is_en`
/// is not explicitly supplied.
pub fn scan_hero_pick_grid(
    shot: &Shot,
    place: &Place,
    db: &MidwayDb,
    teammates: &[String],
    max_badges: usize,
) -> HeroPickGridOverlay {
    // Compare portrait vertical edge contrast between ZH and EN baselines so standalone callers
    // without OCR lines still lock onto the exact client language layout.
    let edge_score = |slots: &[(&str, f64); 31], row_y: f64, row_h: f64| -> f64 {
        let eff_w = place.full.min(place.w()).max(1.0);
        let y0 = ((row_y + row_h * 0.2) * shot.h as f64).round() as i32;
        let y1 = ((row_y + row_h * 0.8) * shot.h as f64).round() as i32;
        let step_y = ((y1 - y0) / 12).max(1) as usize;
        let mut s = 0.0f64;
        for idx in [0, 7, 8, 14, 15, 22, 23, 30] {
            let x_norm = slots[idx].1;
            let mid_x = shot.w as f64 * 0.5;
            let lx = (mid_x + (x_norm - 0.5) * eff_w).round() as i32;
            let rx = (mid_x + (x_norm + HERO_PICK_SLOT_W - 0.5) * eff_w).round() as i32;
            if lx < 3 || rx >= shot.w - 3 {
                continue;
            }
            for yy in (y0..y1).step_by(step_y) {
                let (r0, g0, b0) = shot.px(lx - 2, yy);
                let (r1, g1, b1) = shot.px(lx + 2, yy);
                let (r2, g2, b2) = shot.px(rx - 2, yy);
                let (r3, g3, b3) = shot.px(rx + 2, yy);
                let l0 = 0.299 * r0 + 0.587 * g0 + 0.114 * b0;
                let l1 = 0.299 * r1 + 0.587 * g1 + 0.114 * b1;
                let l2 = 0.299 * r2 + 0.587 * g2 + 0.114 * b2;
                let l3 = 0.299 * r3 + 0.587 * g3 + 0.114 * b3;
                s += (l1 - l0) as f64 + (l2 - l3) as f64;
            }
        }
        s
    };
    let is_en = edge_score(&HERO_PICK_SLOTS_EN, HERO_PICK_ROW_Y_EN, HERO_PICK_ROW_H_EN)
        > edge_score(&HERO_PICK_SLOTS, HERO_PICK_ROW_Y, HERO_PICK_ROW_H);
    scan_hero_pick_grid_for_lang(shot, place, db, teammates, max_badges, is_en)
}

/// Scan the 31-hero pick grid on `shot` using explicit client language (`is_en`)
/// plus `[-6..+6px]` local portrait vertical-edge micro-snap.
pub fn scan_hero_pick_grid_for_lang(
    shot: &Shot,
    place: &Place,
    db: &MidwayDb,
    teammates: &[String],
    max_badges: usize,
    is_en: bool,
) -> HeroPickGridOverlay {
    let (row_y, row_h, slots) = hero_pick_grid_geometry(is_en);
    let dx_snap = crate::core::midway::shop_card_snap::snap_hero_pick_x_offset(
        shot,
        place,
        slots,
        row_y,
        HERO_PICK_SLOT_W,
        row_h,
    );
    let teammate_set: HashSet<&str> = teammates.iter().map(|s| s.as_str()).collect();
    let mut available_npcs = HashSet::new();
    let mut slot_rects = std::collections::HashMap::with_capacity(31);
    let mut locked_count = 0usize;
    let mut picked_count = 0usize;

    for &(npc, x_norm) in slots {
        let r = pick_row_norm_rect(place, x_norm + dx_snap, row_y, HERO_PICK_SLOT_W, row_h);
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

    // Score ONLY truly available heroes with the synergy-aware engine.
    let avail_vec: Vec<String> = available_npcs.iter().map(|s| (*s).to_string()).collect();
    let all_recs = crate::core::midway::recommend::recommend_hero_picks_with_ids(
        db,
        teammates,
        &avail_vec,
        |_| 0,
    );
    let mut badges = Vec::new();
    for rec in all_recs {
        let Some(&rect) = slot_rects.get(rec.hero_npc.as_str()) else {
            continue;
        };
        let rank = (badges.len() + 1) as u8;
        let badge_text = format!("#{rank} · {:+.1}%", rec.score);
        badges.push(HeroPickSlotBadge {
            rank,
            hero_npc: rec.hero_npc,
            hero_zh: rec.zh,
            score_delta: rec.score,
            badge_text,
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

/// Calibrated 16:9 normalized circle centers for the in-game 8×8 Strange Exchange modal
/// (measured to <0.05px on real 4K 3836×2156 `B_ingame` and verified on 1600×900 `pregame-perk-ref.png`).
/// Row pitch = 144/2156 = 0.066790 (exact 72px @ 1080p); Col pitch = 136px normal / 150px around milestone cols 3 & 7.
pub const PERK_ROW_Y: [f64; 8] = [
    0.23609, 0.30288, 0.36967, 0.43646, 0.50325, 0.57004, 0.63683, 0.70362,
];
pub const PERK_COL_X: [f64; 8] = [
    0.37878, 0.41423, 0.44969, 0.48879, 0.52789, 0.56335, 0.59880, 0.63790,
];
/// Outer ring diameter (as fraction of 16:9 height): normal = 90/2156, milestone (cols 3 & 7) = 114/2156.
pub const PERK_NODE_DIAM_H: f64 = 0.0418;
pub const PERK_MILESTONE_DIAM_H: f64 = 0.0528;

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

/// Detect whether OCR lines contain Dota 2 main-menu lobby chrome (`迷乱大厅`, top nav bar,
/// left achievement/gear panel, or matchmaking queue button) rather than an in-game match screen.
pub fn has_lobby_ocr_cues(lines: &[Line]) -> bool {
    lines.iter().any(|l| {
        let raw = l.raw.trim();
        let up = l.s.to_ascii_uppercase();
        if l.y < 0.17
            && (raw.contains("迷乱大厅")
                || raw.contains("兵器库")
                || raw.contains("观战")
                || raw.contains("游廊")
                || raw.contains("主世界")
                || raw.contains("糖果车")
                || up.contains("ARMORY")
                || up.contains("WATCH")
                || up.contains("ARCADE")
                || up.contains("MIDWAY LOBBY"))
        {
            return true;
        }
        if l.x < 0.28
            && (raw.contains("可用齿轮")
                || raw.contains("解锁英雄")
                || raw.contains("成就")
                || up.contains("ACHIEVEMENT")
                || up.contains("UNLOCK HERO"))
        {
            return true;
        }
        if l.y > 0.85
            && l.x > 0.70
            && (raw.contains("寻找比赛中")
                || raw.contains("开始游戏")
                || up.contains("FINDING MATCH")
                || up.contains("PLAY DOTA"))
        {
            return true;
        }
        false
    })
}

/// Deterministic pixel check for the centered dark bronze-bordered in-game Strange Exchange modal
/// (`left` border at 16:9 norm `x ≈ 0.214`, `top` border at `y ≈ 0.147`).
/// Real in-game modals (`Image B` 4K & `pregame-perk-ref.png` 900p) measure `left >= 0.78`,
/// `top >= 0.71`; the Main Menu Lobby (`Image A`) has no modal frame (`left <= 0.11`, `top <= 0.30`).
pub fn has_in_game_perk_modal_border(shot: &Shot, place: &Place) -> bool {
    let is_bronze = |r: f32, g: f32, b: f32| -> bool {
        r > 80.0 && g > 60.0 && r > g && (r - b) > 18.0
    };

    // 1. Left vertical bronze border: x in [0.210..0.218], y in [0.25..0.75]
    let (lx0_n, ly0_n) = place.mid_norm_to_screen(0.210, 0.25);
    let (lx1_n, ly1_n) = place.mid_norm_to_screen(0.218, 0.75);
    let lx0 = (lx0_n as f64 * shot.w as f64).round().max(0.0) as i32;
    let lx1 = (lx1_n as f64 * shot.w as f64).round().min((shot.w - 1) as f64) as i32;
    let ly0 = (ly0_n as f64 * shot.h as f64).round().max(0.0) as i32;
    let ly1 = (ly1_n as f64 * shot.h as f64).round().min((shot.h - 1) as f64) as i32;
    let y_step = (((ly1 - ly0) / 180).max(1)) as usize;
    let mut best_left = 0.0f64;
    for xx in lx0..=lx1 {
        let mut hits = 0u64;
        let mut tot = 0u64;
        for yy in (ly0..=ly1).step_by(y_step) {
            let (r, g, b) = shot.px(xx, yy);
            if is_bronze(r, g, b) {
                hits += 1;
            }
            tot += 1;
        }
        let frac = hits as f64 / tot.max(1) as f64;
        if frac > best_left {
            best_left = frac;
        }
    }
    if best_left < 0.45 {
        return false;
    }

    // 2. Top horizontal bronze border: y in [0.142..0.153], x in [0.25..0.55]
    let (tx0_n, ty0_n) = place.mid_norm_to_screen(0.25, 0.142);
    let (tx1_n, ty1_n) = place.mid_norm_to_screen(0.55, 0.153);
    let tx0 = (tx0_n as f64 * shot.w as f64).round().max(0.0) as i32;
    let tx1 = (tx1_n as f64 * shot.w as f64).round().min((shot.w - 1) as f64) as i32;
    let ty0 = (ty0_n as f64 * shot.h as f64).round().max(0.0) as i32;
    let ty1 = (ty1_n as f64 * shot.h as f64).round().min((shot.h - 1) as f64) as i32;
    let x_step = (((tx1 - tx0) / 180).max(1)) as usize;
    let mut best_top = 0.0f64;
    for yy in ty0..=ty1 {
        let mut hits = 0u64;
        let mut tot = 0u64;
        for xx in (tx0..=tx1).step_by(x_step) {
            let (r, g, b) = shot.px(xx, yy);
            if is_bronze(r, g, b) {
                hits += 1;
            }
            tot += 1;
        }
        let frac = hits as f64 / tot.max(1) as f64;
        if frac > best_top {
            best_top = frac;
        }
    }
    best_top >= 0.45
}

/// Detect whether the 8×8 Strange Exchange perk text is present in OCR lines.
pub fn is_perk_modal_by_lines(lines: &[Line]) -> bool {
    if has_lobby_ocr_cues(lines) {
        return false;
    }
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

/// Strict in-game 8×8 Strange Exchange modal detector combining OCR text, negative lobby cues,
/// and deterministic bronze modal border verification (0 false triggers on the Main Menu Lobby).
pub fn is_in_game_perk_modal(shot: &Shot, place: &Place, lines: &[Line]) -> bool {
    is_perk_modal_by_lines(lines) && has_in_game_perk_modal_border(shot, place)
}

/// Clean screen-normalized `(left_x, center_y)` anchor for the perk summary pill inside the
/// empty dark left header of the in-game modal (left of `在每场比赛开始前...`, clear of border & Row 0).
pub fn perk_summary_pill_anchor(place: &Place) -> (f32, f32) {
    place.mid_norm_to_screen(0.226, 0.181)
}

/// Sample gold-ring fraction at each `(row, col)` node to detect which nodes are already lit (gold)
/// vs unlit (purple). On real captures, lit gold nodes measure `0.31..0.46` and unlit purple nodes
/// measure `0.00..0.06`. Enforces prefix monotonicity while tolerating a single hovered/occluded
/// node if the immediately following column is clearly lit gold.
pub fn scan_perk_lit_matrix(shot: &Shot, place: &Place) -> [u8; 8] {
    let mut lit_per_row = [0u8; 8];
    let rad_y = (0.017 * shot.h as f64).round().max(4.0) as i32;
    let rad_x = rad_y;
    let step = ((rad_y / 8).max(1)) as usize;

    for (r, &ry) in PERK_ROW_Y.iter().enumerate() {
        let mut gold_fracs = [0.0f64; 8];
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
            gold_fracs[c] = gold_cnt as f64 / total_cnt.max(1) as f64;
        }
        let mut lit_len = 0u8;
        let mut c = 0usize;
        while c < 8 {
            if gold_fracs[c] >= 0.14 {
                lit_len = (c + 1) as u8;
                c += 1;
            } else if c + 1 < 8 && gold_fracs[c + 1] >= 0.18 {
                // Single-node hover/cursor occlusion bridge: prerequisite chain guarantees `c` is lit
                // whenever `c + 1` is clearly lit gold.
                lit_len = (c + 2) as u8;
                c += 2;
            } else {
                break;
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
            let r_h = if is_milestone {
                PERK_MILESTONE_DIAM_H
            } else {
                PERK_NODE_DIAM_H
            };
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
#[allow(clippy::too_many_arguments)]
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
    let cols = (roi_w as usize).div_ceil(step);
    let rows = (roi_h as usize).div_ceil(step);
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
/// - When `plus_buttons` are detected from the live HUD frame:
///   1) Runs full multi-slot pitch fitting across `n in [4, 5, 6]` (minimizing residual sum of squares
///      against `nom_cxs(n) + dx`, naturally handling non-adjacent combinations like `[Q, E]` 2× pitch
///      or `[Q, R]` 3× pitch, tie-broken by `med_bw_16_9` width and GSI `total_slots`).
///   2) Strictly requires a real detected gold `+` button at `target_cx`; if none exists (e.g.
///      target skill cannot be upgraded right now), returns `None` to refuse blind drawing.
/// - Only falls back to calibrated `hud_skill_slot_rect` geometry when `plus_buttons` is empty
///   (offline/synthetic callers).
pub fn resolve_hud_skill_rects(
    place: &Place,
    slot_index: u8,
    total_slots: u8,
    is_ultimate: bool,
    plus_buttons: &[NormRect],
) -> Option<(NormRect, NormRect)> {
    let screen_w = place.w().max(1.0) as f32;
    let screen_h = place.h().max(1.0) as f32;
    let aspect = screen_w / screen_h;

    if !plus_buttons.is_empty() {
        let eff_16_9_w = place.full.min(place.w()).max(1.0) as f32;
        let to_16_9 = screen_w / eff_16_9_w;

        // Width-based slot preference for tie-breaking (e.g. when only 1 `+` button is visible).
        let mut ws: Vec<f32> = plus_buttons.iter().map(|b| b.w * to_16_9).collect();
        ws.sort_by(f32::total_cmp);
        let med_bw_16_9 = ws[ws.len() / 2];
        let width_pref: u8 = if med_bw_16_9 >= 0.0290 {
            4
        } else if med_bw_16_9 >= 0.0256 {
            5
        } else {
            6
        };

        // Full multi-slot pitch fitting across n in [4, 5, 6].
        // Evaluates candidate rigid shifts `dx = bcx - nom_cxs[k]` (within ±0.015 in 16:9 norm)
        // so arbitrary subsets like `[Q, E]` (2× pitch) or `[Q, R]` (3× pitch) fit their exact slot count.
        let max_dx = 0.015 / to_16_9;
        let mut best_fit: Option<(u8, usize, f32, f32, Vec<f32>, f32)> = None; // (n, matched, rss_16_9, dx, nom_cxs, nom_pitch)

        for n in [4u8, 5, 6] {
            let nom_cxs: Vec<f32> = (0..n)
                .map(|i| {
                    let r = hud_skill_slot_rect(place, i, n);
                    r.x + r.w * 0.5
                })
                .collect();
            let nom_pitch = (nom_cxs[1] - nom_cxs[0]).abs().max(0.01);
            let match_tol = nom_pitch * 0.28;

            // Gather candidate rigid horizontal shifts `dx`
            let mut cand_dxs: Vec<f32> = vec![0.0];
            for b in plus_buttons {
                let bcx = b.x + b.w * 0.5;
                for &ncx in &nom_cxs {
                    let d = bcx - ncx;
                    if d.abs() <= max_dx {
                        cand_dxs.push(d);
                    }
                }
            }

            let mut best_n_dx = (0usize, f32::INFINITY, 0.0f32);
            for dx in cand_dxs {
                let mut used_slots = [false; 6];
                let mut matched = 0usize;
                let mut rss_16_9 = 0.0f32;
                let mut sum_err = 0.0f32;
                let mut pairs: Vec<(usize, f32)> = Vec::new();
                for b in plus_buttons {
                    let bcx = b.x + b.w * 0.5;
                    if let Some((slot_i, err)) = nom_cxs
                        .iter()
                        .enumerate()
                        .filter(|&(si, _)| !used_slots[si])
                        .map(|(si, &ncx)| (si, bcx - (ncx + dx)))
                        .min_by(|a, c| a.1.abs().total_cmp(&c.1.abs()))
                    {
                        if err.abs() <= match_tol {
                            used_slots[slot_i] = true;
                            matched += 1;
                            sum_err += err;
                            pairs.push((slot_i, bcx));
                        }
                    }
                }
                if matched == 0 {
                    continue;
                }
                // Refine `dx` to exact least-squares mean shift for this assignment
                let refined_dx = (dx + sum_err / matched as f32).clamp(-max_dx, max_dx);
                for (si, bcx) in pairs {
                    let e16 = (bcx - (nom_cxs[si] + refined_dx)) * to_16_9;
                    rss_16_9 += e16 * e16;
                }
                if matched > best_n_dx.0
                    || (matched == best_n_dx.0 && rss_16_9 < best_n_dx.1 - 1e-9)
                {
                    best_n_dx = (matched, rss_16_9, refined_dx);
                }
            }

            let (matched, rss_16_9, dx) = best_n_dx;
            if matched == 0 {
                continue;
            }
            let replace = match &best_fit {
                None => true,
                Some((bn, bm, brss, _, _, _)) => {
                    let (bn, bm, brss) = (*bn, *bm, *brss);
                    if matched != bm {
                        matched > bm
                    } else if (rss_16_9 - brss).abs() > 1e-6 {
                        rss_16_9 < brss
                    } else {
                        // Tie-break (e.g. single `+` button where rss ≈ 0 for all n):
                        // prefer width_pref, then GSI total_slots.
                        let cur_key = (n == width_pref, n == total_slots);
                        let best_key = (bn == width_pref, bn == total_slots);
                        cur_key > best_key
                    }
                }
            };
            if replace {
                best_fit = Some((n, matched, rss_16_9, dx, nom_cxs, nom_pitch));
            }
        }

        let (eff_slots, _, _, dx, nom_cxs, nom_pitch) = best_fit?;
        let idx = if is_ultimate {
            eff_slots as usize - 1
        } else {
            (slot_index as usize).min(eff_slots as usize - 1)
        };
        let target_cx = nom_cxs[idx] + dx;

        // Hard anti-blind-draw invariant: when live `+` buttons are present, ONLY draw if a real
        // detected gold `+` button sits directly on the target slot!
        let matched_btn = plus_buttons
            .iter()
            .min_by(|a, b| {
                ((a.x + a.w * 0.5) - target_cx)
                    .abs()
                    .total_cmp(&((b.x + b.w * 0.5) - target_cx).abs())
            })
            .filter(|b| ((b.x + b.w * 0.5) - target_cx).abs() <= nom_pitch * 0.35)?;

        let bcx = matched_btn.x + matched_btn.w * 0.5;
        let icon_w = matched_btn.w * 0.883;
        let icon_h = icon_w * aspect;
        let gap_y = matched_btn.h * 0.39;
        let icon_rect = NormRect {
            x: (bcx - icon_w * 0.5).clamp(0.0, 1.0 - icon_w),
            y: (matched_btn.y + matched_btn.h + gap_y).clamp(0.0, 1.0 - icon_h),
            w: icon_w,
            h: icon_h,
        };
        return Some((icon_rect, *matched_btn));
    }

    // Fallback: calibrated pure-GSI geometry (offline/synthetic callers with empty `plus_buttons`)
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
    Some((icon_rect, plus_rect))
}

// ============================================================================
// 4. In-Game 3×3 Augment Socket-Picker Modal (`选择槽孔应用这个强化至`)
// ============================================================================

/// Active 3×3 modal family detected from the modal title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SocketPickerMode {
    /// `选择槽孔应用这个强化至` / `SELECT A SOCKET TO APPLY THIS AUGMENT TO` (has preview card above).
    #[default]
    Apply,
    /// `选择强化来升级` / `SELECT AN AUGMENT TO UPGRADE` (no preview card; pick one `<T4` filled socket).
    Upgrade,
    /// `选择强化来净化` / `SELECT AN AUGMENT TO CLEANSE` (no preview card; pick one cursed filled socket).
    Cleanse,
}

/// Visual highlight style for the 3×3 socket-picker modal overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketPickerKind {
    /// Bright gold/green frame on the single best item slot.
    BestItem,
    /// Bright green frame on the best finished/starred item with a free socket.
    AnySocket,
    /// Amber/neutral frame on a disposable non-core transition item (sellable to clear weight pollution).
    TransitionCarrier,
    /// Tight gold frame on a single `<T4` filled socket gear inside `选择强化来升级`.
    UpgradeSocket,
    /// Tight highlight frame on a single cursed socket gear inside `选择强化来净化`.
    CleanseSocket,
    /// Tight highlight frame on a single clean socket gear to overwrite inside `选择槽孔应用这个强化至`.
    ReplaceSocket,
    /// Close `[×]` guide frame; soft muted or amber pill left of `[×]`.
    Unusable,
}

/// Strongly typed 3×3 socket-picker modal tag (zero raw CJK strings in core).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocketHintTag {
    Socket {
        reason: crate::core::midway::augment::PlacementReason,
    },
    /// Overwrite an existing clean low-tier socket on a full high-value host (`替换` / `REPLACE`).
    ReplaceSocket,
    InheritTo {
        final_item_id: String,
    },
    /// Positive-lock CoreSkill / positive SupportSkill in R1..=R12 locked into core / core component.
    CoreLockWeight {
        is_component: bool,
    },
    /// Off-build / non-positive affix in R1..=R12 routed to a disposable transition item (`过渡装·可卖清池`).
    TransitionSellClear,
    /// Off-build / non-positive affix in R1..=R12 when all open sockets are core items (`点×暂存·勿污核心池`).
    HoldAvoidPollution,
    InheritAny,
    SocketAny,
    /// Single-socket upgrade recommendation (`升阶 T{from_tier}→T{from_tier+1}`).
    UpgradeSocket {
        from_tier: u8,
    },
    /// Single-socket Eldritch curse cleanse recommendation.
    CleanseSocket,
    /// No positive `<T4` upgrade target worth spending the Upgrader on right now (`点×留工具`).
    NoUpgradeTarget,
    /// No cursed socket worth spending the Cleanser on right now (`点×留工具`).
    NoCleanseTarget,
    HoldFor {
        item_id: String,
    },
    FullHold,
    Unusable(crate::core::midway::augment::UnusableReason),
}

/// Direct overlay state for Dota 2's 3×3 augment socket-picker modal.
#[derive(Debug, Clone, PartialEq)]
pub struct SocketPickerOverlay {
    pub affix_id: String,
    pub kind: SocketPickerKind,
    /// Highlighted `0..9` inventory/backpack slot index (`None` when `kind == Unusable`).
    pub target_slot: Option<u8>,
    /// Highlighted `0..4` socket gear index within `target_slot` for `UpgradeSocket` / `CleanseSocket`.
    pub target_socket_k: Option<u8>,
    /// Target item ID when `target_slot` is `Some`.
    pub target_item_id: Option<String>,
    /// Screen-normalized `[0, 1]` rect of the highlighted 3×3 cell, single socket gear, or `[×]` button.
    pub rect: NormRect,
    /// Screen-normalized `[0, 1]` rect of the enclosing 3×3 cell when `target_slot` is `Some`.
    pub cell_rect: Option<NormRect>,
    /// True when a native Dota 2 hover Tooltip panel currently occludes the target cell/badge area.
    pub tooltip_occluded: bool,
    /// Strongly typed overlay corner tag formatted by `i18n::format_socket_hint_tag`.
    pub tag: SocketHintTag,
    /// True when the offered augment matches a user-starred augment or `"skill:<id>"`.
    pub is_starred: bool,
}

/// Detailed visual scan of one filled augment socket gear inside a 3×3 modal cell.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScannedSocketGear {
    /// Socket index `0..7` left-to-right inside the cell.
    pub socket_k: u8,
    /// Rarity tier (`1=Common/Green, 2=Uncommon/Blue, 3=Rare/Purple, 4=Legendary/Orange`; `0` = pure Eldritch).
    pub tier: u8,
    /// True for standalone pure Eldritch curse (giant red eye, no rarity gear; cleansable, NOT upgradeable).
    pub is_pure_eldritch: bool,
    /// True if cursed (either `is_pure_eldritch` OR top-left red Eldritch eye badge on a positive augment).
    pub is_cursed: bool,
    /// Visually matched icon ID in `assets/midway_aug_icons.bin` (`None` for pure Eldritch or low-confidence).
    pub matched_icon_id: Option<u16>,
}

/// Visual socket-gear scan result for one cell of Dota 2's 3×3 augment socket-picker modal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SocketSlotVisual {
    pub filled: u8,
    pub empty: u8,
}

impl SocketSlotVisual {
    #[inline]
    pub fn total(self) -> u8 {
        self.filled.saturating_add(self.empty)
    }
}

/// Per-socket occupancy state scanned from a single circular socket inside a 3×3 cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawSocketSlotState {
    None,
    Empty,
    Filled,
}

/// Classify all 7 candidate socket positions `k = 0..7` inside a single 3×3 modal cell rect
/// into `Filled`, `Empty`, or `None` (past the item's socket count).
/// Preserves exact per-socket index `k` even when an earlier socket (e.g. `k = 0`) was extracted.
fn classify_socket_picker_cell_slots(shot: &Shot, rect: PixelRect) -> [RawSocketSlotState; 7] {
    let mut states = [RawSocketSlotState::None; 7];
    if shot.w <= 0 || shot.h <= 0 {
        return states;
    }
    let rw = rect.right - rect.left;
    let rh = rect.bottom - rect.top;
    if rw <= 0 || rh <= 0 {
        return states;
    }
    let cw = rw as f64;
    let ch = rh as f64;
    const REL_RX: f64 = 0.030;
    const MAX_REL_RIGHT: f64 = 0.945;
    let rx = (REL_RX * cw).max(1.0);
    let ry = (0.22f64 * ch).max(1.0);
    let cy = rect.top as f64 + 0.50 * ch;
    // Measure this cell's own blank right-edge interior luminance (`x_rel ≈ 0.94`) so empty
    // sockets are distinguished accurately across both main-bag rows, darker backpack row 2,
    // and dimmed Upgrade/Cleanse modals without a single fragile fixed threshold.
    let bg_x = (rect.left as f64 + 0.94 * cw)
        .round()
        .clamp(0.0, (shot.w - 1) as f64) as i32;
    let bg_y = cy.round().clamp(0.0, (shot.h - 1) as f64) as i32;
    let (bgr, bgg, bgb) = shot.px(bg_x, bg_y);
    let cell_bg_lum = 0.299 * bgr as f64 + 0.587 * bgg as f64 + 0.114 * bgb as f64;
    let empty_lum_thresh = (cell_bg_lum - 3.5).clamp(13.0, 24.0);

    for (k, slot_state) in states.iter_mut().enumerate() {
        let rel_cx = SOCKET_PICKER_GEAR_REL_X0 + k as f64 * SOCKET_PICKER_GEAR_REL_STEP_X;
        // Stop before the sampling disc touches the cell's dark right border (`x_rel > 0.945`).
        if rel_cx + REL_RX > MAX_REL_RIGHT {
            break;
        }
        let cx = rect.left as f64 + rel_cx * cw;
        let x0 = ((cx - rx).floor() as i32).clamp(0, shot.w - 1);
        let x1 = ((cx + rx).ceil() as i32).clamp(0, shot.w - 1);
        let y0 = ((cy - ry).floor() as i32).clamp(0, shot.h - 1);
        let y1 = ((cy + ry).ceil() as i32).clamp(0, shot.h - 1);

        let mut total = 0u32;
        let mut black_cnt = 0u32;
        let mut filled_cnt = 0u32;
        let mut lum_sum = 0.0f64;

        for yy in y0..=y1 {
            let dy = (yy as f64 - cy) / ry;
            let dy2 = dy * dy;
            if dy2 > 1.0 {
                continue;
            }
            for xx in x0..=x1 {
                let dx = (xx as f64 - cx) / rx;
                if dx * dx + dy2 > 1.0 {
                    continue;
                }
                let (r, g, b) = shot.px(xx, yy);
                let rf = r as f64;
                let gf = g as f64;
                let bf = b as f64;
                let lum = 0.299 * rf + 0.587 * gf + 0.114 * bf;
                let sat = rf.max(gf).max(bf) - rf.min(gf).min(bf);
                total += 1;
                lum_sum += lum;
                if lum < empty_lum_thresh && sat < 12.0 {
                    black_cnt += 1;
                }
                if lum > 55.0 || sat > 32.0 || (rf - bf) > 18.0 {
                    filled_cnt += 1;
                }
            }
        }
        if total == 0 {
            continue;
        }
        let total_f = total as f64;
        let black_frac = black_cnt as f64 / total_f;
        let filled_frac = filled_cnt as f64 / total_f;
        let mean_lum = lum_sum / total_f;
        if filled_frac >= 0.19
            || mean_lum > 56.0
            || (mean_lum >= 36.0 && filled_frac >= 0.14 && black_frac < 0.55)
        {
            *slot_state = RawSocketSlotState::Filled;
        } else if black_frac >= 0.40 && filled_frac < 0.15 {
            *slot_state = RawSocketSlotState::Empty;
        } else {
            // Sockets are packed contiguously from k = 0 left-to-right (extracted sockets remain
            // `Empty`, never `None`), so the first absent slot terminates the row.
            break;
        }
    }
    states
}

/// Scan the 7 candidate augment gear slots inside each of the 9 given pixel cell rects of Dota 2's
/// 3×3 socket-picker modal, distinguishing visually filled gears from empty black sockets.
///
/// Calibrated on both 4K (`3836×2156`) and cropped (`1936×1078`) real Chinese Dota 2 screenshots:
/// - 7 candidate gear centers per cell: `x_rel = 0.298 + k * 0.106` (`k = 0..7`), `y_rel = 0.50`
/// - Inner disc sampling radii: `rx = 0.030 * cw`, `ry = 0.22 * ch`
/// - Filled: `filled_frac = mean(lum > 55 || sat > 32 || (r - b) > 18) >= 0.28 || mean_lum > 56.0`
/// - Empty:  `black_frac = mean(lum < 13 && sat < 12) >= 0.40 && filled_frac < 0.15`
pub fn scan_socket_picker_gears_in_rects(
    shot: &Shot,
    rects: &[PixelRect; 9],
) -> [SocketSlotVisual; 9] {
    let mut out = [SocketSlotVisual::default(); 9];
    if shot.w <= 0 || shot.h <= 0 {
        return out;
    }
    for (idx, rect) in rects.iter().enumerate() {
        let states = classify_socket_picker_cell_slots(shot, *rect);
        let mut filled: u8 = 0;
        let mut empty: u8 = 0;
        for st in states {
            match st {
                RawSocketSlotState::Filled => filled = filled.saturating_add(1),
                RawSocketSlotState::Empty => empty = empty.saturating_add(1),
                RawSocketSlotState::None => {}
            }
        }
        out[idx] = SocketSlotVisual { filled, empty };
    }
    out
}

/// Detect horizontal pixel offset of cell 0's left inner border on 3×3 socket modals.
fn detect_socket_picker_x_shift(shot: &Shot, place: &Place) -> i32 {
    let nr0 = socket_picker_cell_rect(place, 0);
    let default_x0 = (nr0.x as f64 * shot.w as f64).round() as i32;
    let probe_y = (((nr0.y + nr0.h * 0.14) as f64) * shot.h as f64)
        .round()
        .clamp(0.0, (shot.h - 1).max(0) as f64) as i32;
    let search_lo = (default_x0 - (0.015 * shot.w as f64) as i32).max(1);
    let search_hi = (default_x0 + (0.025 * shot.w as f64) as i32).min(shot.w - 8);
    if shot.w > 200 && shot.h > 200 && search_lo < search_hi {
        let is_black = |x: i32| {
            let (r, g, b) = shot.px(x, probe_y);
            r < 10.0 && g < 10.0 && b < 10.0
        };
        let is_cell_bg = |x: i32| {
            let (r, g, b) = shot.px(x, probe_y);
            let sat = r.max(g).max(b) - r.min(g).min(b);
            (18.0..=36.0).contains(&r)
                && (18.0..=36.0).contains(&g)
                && (18.0..=38.0).contains(&b)
                && sat <= 8.0
        };
        for x in search_lo..search_hi {
            if is_black(x - 1) && is_cell_bg(x) && is_cell_bg(x + 2) && is_cell_bg(x + 5) {
                return x - default_x0;
            }
        }
    }
    0
}

/// Detect horizontal normalized screen-width offset of cell 0's left inner border on 3×3 socket modals.
pub fn detect_socket_picker_x_shift_norm(shot: &Shot, place: &Place) -> f32 {
    if shot.w <= 0 {
        return 0.0;
    }
    detect_socket_picker_x_shift(shot, place) as f32 / shot.w as f32
}

/// Scan all 9 cells of Dota 2's full-screen 3×3 socket-picker modal using `socket_picker_cell_rect`.
/// Auto-detects small horizontal modal offsets by locating cell 0's left inner border.
pub fn scan_socket_picker_gears(shot: &Shot, place: &Place) -> [SocketSlotVisual; 9] {
    let x_shift = detect_socket_picker_x_shift(shot, place);
    let mut rects = [PixelRect::new(0, 0, 0, 0); 9];
    for (idx, slot_rect) in rects.iter_mut().enumerate() {
        let nr = socket_picker_cell_rect(place, idx);
        let x = ((nr.x as f64 * shot.w as f64).round() as i32 + x_shift).clamp(0, shot.w - 1);
        let y = (nr.y as f64 * shot.h as f64).round() as i32;
        let w = (nr.w as f64 * shot.w as f64).round().max(0.0) as i32;
        let h = (nr.h as f64 * shot.h as f64).round().max(0.0) as i32;
        *slot_rect = PixelRect::new(x, y, (x + w).min(shot.w), (y + h).min(shot.h));
    }
    scan_socket_picker_gears_in_rects(shot, &rects)
}

/// Detailed per-socket visual scan for 3×3 augment tool modals (`选择强化来升级` / `选择强化来净化` /
/// `选择槽孔应用这个强化至`). Classifies each filled socket gear's rarity tier (`1..4`), standalone
/// pure Eldritch curse vs top-left Eldritch eye badge (`is_cursed`), and matches the inner icon
/// against `assets/midway_aug_icons.bin` filtered to legal candidate icons for `(hero_npc, souvenirs)`.
pub fn scan_socket_picker_detailed(
    shot: &Shot,
    place: &Place,
    db: &MidwayDb,
    hero_npc: &str,
    souvenirs: &[String],
) -> ([SocketSlotVisual; 9], [Vec<ScannedSocketGear>; 9]) {
    let summary = scan_socket_picker_gears(shot, place);
    let mut detailed: [Vec<ScannedSocketGear>; 9] = Default::default();
    if shot.w <= 200 || shot.h <= 200 {
        return (summary, detailed);
    }

    // Build deduplicated legal candidate icon IDs for this hero + Item pool + owned souvenirs.
    let owned_souv_ids: HashSet<&str> = souvenirs
        .iter()
        .filter_map(|s| db.souvenir(s).map(|sv| sv.id.as_str()))
        .collect();
    let mut cand_set: HashSet<u16> = HashSet::new();
    for af in &db.raw.affixes {
        if af.pool == "EventNPC" || af.pool == "Eldritch" {
            continue;
        }
        if !af.hero.is_empty() && !hero_npc.is_empty() && af.hero != hero_npc {
            continue;
        }
        if af.pool == "Souvenir" && !owned_souv_ids.contains(af.target.as_str()) {
            continue;
        }
        if let Some(iid) = db
            .aug_icon_id(&af.id, &af.target)
            .or_else(|| db.aug_icon_id(&af.short, ""))
        {
            cand_set.insert(iid);
        }
    }
    let candidate_icon_ids: Vec<u16> = cand_set.into_iter().collect();

    let x_shift_i = detect_socket_picker_x_shift(shot, place);
    let x_shift = x_shift_i as f64;
    let sw = shot.w as f64;
    let sh = shot.h as f64;

    for (slot_idx, slot_gears_out) in detailed.iter_mut().enumerate() {
        let nr = socket_picker_cell_rect(place, slot_idx);
        let cx0 = ((nr.x as f64 * sw).round() as i32 + x_shift_i).clamp(0, shot.w - 1);
        let cy0 = (nr.y as f64 * sh).round() as i32;
        let cw = (nr.w as f64 * sw).round().max(0.0) as i32;
        let ch = (nr.h as f64 * sh).round().max(0.0) as i32;
        let cell_rect = PixelRect::new(cx0, cy0, (cx0 + cw).min(shot.w), (cy0 + ch).min(shot.h));
        let slot_states = classify_socket_picker_cell_slots(shot, cell_rect);

        for (k, &st) in slot_states.iter().enumerate() {
            if st != RawSocketSlotState::Filled {
                continue;
            }
            let gr = socket_picker_gear_rect(place, slot_idx, k);
            let cx = (gr.x as f64 + gr.w as f64 * 0.5) * sw + x_shift;
            let cy = (gr.y as f64 + gr.h as f64 * 0.5) * sh;
            let rx = (gr.w as f64 * sw * 0.5).max(4.0);
            let ry = (gr.h as f64 * sh * 0.5).max(4.0);

            // 1. Sample unoccluded outer gear rim (right half + bottom-left quadrant, skipping top-left
            //    where the small red Eldritch eye badge sits on cursed positive augments) AND inner disc.
            //    Calibrated on real 4K Dota 2 Midway of Madness captures:
            //    - T1 Common:    Green  (e.g. RGB ~ 68, 172, 38)
            //    - T2 Uncommon:  Blue   (e.g. RGB ~ 87, 139, 209 or cursed 63, 91, 132)
            //    - T3 Rare:      Purple (e.g. RGB ~ 118, 51, 86 or bright magenta)
            //    - T4 Legendary: Orange (e.g. RGB ~ 246, 86, 34)
            let x0 = ((cx - rx * 1.10).floor() as i32).clamp(0, shot.w - 1);
            let x1 = ((cx + rx * 1.10).ceil() as i32).clamp(0, shot.w - 1);
            let y0 = ((cy - ry * 1.10).floor() as i32).clamp(0, shot.h - 1);
            let y1 = ((cy + ry * 1.10).ceil() as i32).clamp(0, shot.h - 1);

            let (mut rim_n, mut grn_n, mut blu_n, mut pur_n, mut org_n, mut eld_rim_n) =
                (0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
            let (mut rim_sat_n, mut tb_rim_n, mut tb_tier_n) = (0u32, 0u32, 0u32);
            let (mut inner_n, mut inner_red_n) = (0u32, 0u32);
            let (mut tl_n, mut tl_red_n) = (0u32, 0u32);

            for yy in y0..=y1 {
                let ny = (yy as f64 - cy) / ry;
                for xx in x0..=x1 {
                    let nx = (xx as f64 - cx) / rx;
                    let dist = (nx * nx + ny * ny).sqrt();
                    let (r, g, b) = shot.px(xx, yy);

                    if dist <= 0.55 {
                        inner_n += 1;
                        if r > 95.0 && (r - g) > 45.0 && (r - b) > 35.0 {
                            inner_red_n += 1;
                        }
                    }

                    // Top-left Eldritch eye badge zone: require crimson hue so clean T4 Legendary
                    // orange gear teeth (high G relative to R, G - B >= R - G) never false-positive.
                    if (-0.95..=-0.02).contains(&nx) && (-1.05..=-0.05).contains(&ny) {
                        tl_n += 1;
                        if r > 95.0
                            && (r - g) > 45.0
                            && (r - b) > 40.0
                            && (r - g) > (g - b) + 10.0
                            && g * 100.0 < r * 62.0
                        {
                            tl_red_n += 1;
                        }
                    }

                    // Unoccluded outer rarity gear rim (exclude top-left quadrant and horizontal
                    // flanks beyond r_norm > 0.86 so adjacent left/right sockets cannot bleed teeth).
                    let in_inner_rim = (0.70..=0.86).contains(&dist) && !(nx < 0.0 && ny < 0.0);
                    let in_outer_tb_rim = dist > 0.86
                        && dist <= 1.08
                        && !(nx < 0.0 && ny < 0.0)
                        && nx.abs() <= 0.68 * dist
                        && ny.abs() >= 0.55 * dist;
                    if in_inner_rim || in_outer_tb_rim {
                        rim_n += 1;
                        let sat = r.max(g).max(b) - r.min(g).min(b);
                        if sat > 20.0 {
                            rim_sat_n += 1;
                        }
                        let is_tb = ny.abs() >= 0.55 * dist;
                        if is_tb {
                            tb_rim_n += 1;
                        }
                        let mut is_tier_vote = false;
                        if g > 95.0 && (g - r) >= 25.0 && (g - b) > 25.0 {
                            grn_n += 1;
                            is_tier_vote = true;
                        } else if b > 110.0 && (b - r) > 25.0 && (b - g) > 15.0 {
                            blu_n += 1;
                            is_tier_vote = true;
                        } else if (r > 165.0
                            && g > 50.0
                            && b < 80.0
                            && (r - b) > 95.0
                            && (r - g) > 35.0)
                            || (r > 110.0
                                && g > 65.0
                                && b < 80.0
                                && (r - g) >= -25.0
                                && (r - g) <= 50.0
                                && (g - b) >= 30.0
                                && (r - b) >= 60.0)
                        {
                            org_n += 1;
                            is_tier_vote = true;
                        } else if r > 95.0
                            && b > 70.0
                            && g < 85.0
                            && (r - g) > 35.0
                            && (b - g) > 20.0
                        {
                            pur_n += 1;
                            is_tier_vote = true;
                        } else if (r > 55.0 && b > 55.0 && g < 55.0 && (r + b) > g * 2.1)
                            || (r > 115.0 && (r - g) > 50.0 && (r - b) > 40.0)
                        {
                            eld_rim_n += 1;
                        }
                        if is_tb && is_tier_vote {
                            tb_tier_n += 1;
                        }
                    }
                }
            }

            let rim_f = rim_n.max(1) as f64;
            let inner_f = inner_n.max(1) as f64;
            let tl_f = tl_n.max(1) as f64;
            let tb_rim_f = tb_rim_n.max(1) as f64;

            let max_tier_votes = grn_n.max(blu_n).max(pur_n).max(org_n);
            let inner_red_frac = inner_red_n as f64 / inner_f;
            let eld_rim_frac = eld_rim_n as f64 / rim_f;
            let tl_red_frac = tl_red_n as f64 / tl_f;
            let rim_sat_frac = rim_sat_n as f64 / rim_f;
            let tb_tier_frac = tb_tier_n as f64 / tb_rim_f;

            // Desaturated greyscale filled socket (e.g. backpack row `slot_idx >= 6` rendered in
            // greyscale by Dota 2): never pretend it is a verified clean overwritable T1 socket.
            let is_desaturated_greyscale = max_tier_votes == 0 && rim_sat_frac < 0.03;
            let is_pure_eldritch = is_desaturated_greyscale
                || ((max_tier_votes as f64 / rim_f) < 0.08
                    && (inner_red_frac >= 0.25 || eld_rim_frac >= 0.14))
                || (inner_red_frac >= 0.45 && tb_tier_frac < 0.05);

            let (tier, is_cursed, matched_icon_id) = if is_pure_eldritch {
                (0u8, true, None)
            } else {
                let min_votes = (rim_f * 0.06) as u32;
                let tier = if org_n == max_tier_votes && org_n >= min_votes {
                    4
                } else if pur_n == max_tier_votes && pur_n >= min_votes {
                    3
                } else if blu_n == max_tier_votes && blu_n >= min_votes {
                    2
                } else {
                    1
                };
                let is_cursed = tl_red_frac >= 0.08;
                let icon_rad = (0.0116 * sh).max(8.0);
                let matched_icon_id = crate::core::midway::mom_icons::match_socket_aug_icon(
                    shot,
                    cx,
                    cy,
                    icon_rad,
                    is_cursed,
                    &candidate_icon_ids,
                );
                (tier, is_cursed, matched_icon_id)
            };

            slot_gears_out.push(ScannedSocketGear {
                socket_k: k as u8,
                tier,
                is_pure_eldritch,
                is_cursed,
                matched_icon_id,
            });
        }
    }

    (summary, detailed)
}

/// Detect which 3×3 augment modal family is open from OCR lines, returning `(mode, title_y)`.
/// Covers:
/// - `SocketPickerMode::Apply`: `选择槽孔应用这个强化至` / `SELECT A SOCKET TO APPLY THIS AUGMENT TO`
/// - `SocketPickerMode::Upgrade`: `选择强化来升级` / `SELECT AN AUGMENT TO UPGRADE`
/// - `SocketPickerMode::Cleanse`: `选择强化来净化` / `SELECT AN AUGMENT TO CLEANSE`
pub fn detect_socket_picker_modal(lines: &[Line]) -> Option<(SocketPickerMode, f64)> {
    lines.iter().find_map(|l| {
        if !(0.35..=0.98).contains(&l.x) || !(0.35..=0.76).contains(&l.y) {
            return None;
        }
        let raw = l.raw.trim();
        let low = l.s.to_ascii_lowercase();
        if raw.contains("选择强化来升级")
            || raw.contains("選擇強化來升級")
            || low.contains("select an augment to upgrade")
            || low.contains("augment to upgrade")
        {
            return Some((SocketPickerMode::Upgrade, l.y));
        }
        if raw.contains("选择强化来净化")
            || raw.contains("選擇強化來淨化")
            || low.contains("select an augment to cleanse")
            || low.contains("augment to cleanse")
        {
            return Some((SocketPickerMode::Cleanse, l.y));
        }
        if raw.contains("选择槽孔")
            || raw.contains("应用这个强化")
            || raw.contains("選擇槽孔")
            || low.contains("select a socket")
            || low.contains("apply this augment")
            || low.contains("socket to apply")
        {
            return Some((SocketPickerMode::Apply, l.y));
        }
        None
    })
}

/// Find the normalized Y coordinate of Dota 2's 3×3 augment socket-picker modal title line.
/// Covers both closed-shop and shop-overlaid positions across 16:9 / 16:10 / 21:9 aspect ratios.
pub fn find_socket_picker_title_y(lines: &[Line]) -> Option<f64> {
    detect_socket_picker_modal(lines).map(|(_, y)| y)
}

/// Detect whether Dota 2's 3×3 augment socket-picker modal is currently open from OCR lines.
pub fn is_socket_picker_modal_by_lines(lines: &[Line]) -> bool {
    detect_socket_picker_modal(lines).is_some()
}

const SOCKET_PICKER_CELL_X0: f64 = 0.4703;
const SOCKET_PICKER_CELL_W: f64 = 0.1554;
const SOCKET_PICKER_CELL_STEP_X: f64 = 0.1585;
const SOCKET_PICKER_GEAR_CX0: f64 = 0.5188;
const SOCKET_PICKER_GEAR_STEP_X: f64 = 0.01695;
const SOCKET_PICKER_GEAR_REL_X0: f64 =
    (SOCKET_PICKER_GEAR_CX0 - SOCKET_PICKER_CELL_X0) / SOCKET_PICKER_CELL_W;
const SOCKET_PICKER_GEAR_REL_STEP_X: f64 = SOCKET_PICKER_GEAR_STEP_X / SOCKET_PICKER_CELL_W;

#[inline]
fn shift_norm_rect_x(mut rect: NormRect, x_shift: f32) -> NormRect {
    if x_shift != 0.0 && x_shift.is_finite() {
        rect.x = (rect.x + x_shift).clamp(0.0, (1.0 - rect.w).max(0.0));
    }
    rect
}

/// Exact screen-normalized bounding box of cell `slot_index` (`0..9`) inside Dota 2's 3×3
/// augment socket-picker modal (`slot0..slot5` main bag + `slot6..slot8` backpack).
/// Calibrated directly on real 4K capture (`3836×2156`):
/// - Cols 0..2: `x0 = 0.4703 + col * 0.1585`, `w = 0.1554`
/// - Rows 0..2: `y = [0.6656, 0.7250, 0.7913]`, `h = [0.0538, 0.0538, 0.0441]`
pub fn socket_picker_cell_rect(place: &Place, slot_index: usize) -> NormRect {
    let idx = slot_index.min(8);
    let row = idx / 3;
    let col = idx % 3;
    const ROW_Y: [f64; 3] = [0.6656, 0.7250, 0.7913];
    const ROW_H: [f64; 3] = [0.0538, 0.0538, 0.0441];
    let x = SOCKET_PICKER_CELL_X0 + col as f64 * SOCKET_PICKER_CELL_STEP_X;
    mid_norm_rect(place, x, ROW_Y[row], SOCKET_PICKER_CELL_W, ROW_H[row])
}

/// `socket_picker_cell_rect` shifted horizontally by live-detected `x_shift` (normalized screen width).
pub fn socket_picker_cell_rect_shifted(place: &Place, slot_index: usize, x_shift: f32) -> NormRect {
    shift_norm_rect_x(socket_picker_cell_rect(place, slot_index), x_shift)
}

/// Exact screen-normalized bounding box of the `socket_k`-th (`0..4`) circular augment gear inside
/// cell `slot_index` (`0..9`) of Dota 2's 3×3 augment tool modal.
/// Calibrated directly on real 4K capture (`3836×2156`):
/// - Center: `cx(col, k) = 0.5188 + col * 0.1585 + k * 0.01695`, `cy = [0.6925, 0.7518, 0.8133][row]`
/// - Box: `w = 0.0206, h = 0.0278` (tightly frames the single gear without occluding neighbors).
pub fn socket_picker_gear_rect(place: &Place, slot_index: usize, socket_k: usize) -> NormRect {
    let idx = slot_index.min(8);
    let row = idx / 3;
    let col = idx % 3;
    let k = socket_k.min(6);
    const ROW_CY: [f64; 3] = [0.6925, 0.7518, 0.8133];
    const GEAR_W: f64 = 0.0206;
    const GEAR_H: f64 = 0.0278;
    let cx = SOCKET_PICKER_GEAR_CX0
        + col as f64 * SOCKET_PICKER_CELL_STEP_X
        + k as f64 * SOCKET_PICKER_GEAR_STEP_X;
    let cy = ROW_CY[row];
    mid_norm_rect(place, cx - GEAR_W * 0.5, cy - GEAR_H * 0.5, GEAR_W, GEAR_H)
}

/// `socket_picker_gear_rect` shifted horizontally by live-detected `x_shift` (normalized screen width).
pub fn socket_picker_gear_rect_shifted(
    place: &Place,
    slot_index: usize,
    socket_k: usize,
    x_shift: f32,
) -> NormRect {
    shift_norm_rect_x(socket_picker_gear_rect(place, slot_index, socket_k), x_shift)
}

/// Exact screen-normalized bounding box of the 3×3 augment socket-picker modal `[×]` close button.
/// Calibrated directly on 4K (`3840×2160`) real capture (`cx=0.9529, cy=0.6075, r=43.5px`).
pub fn socket_picker_close_btn_rect(place: &Place) -> NormRect {
    mid_norm_rect(place, 0.9414, 0.5872, 0.0229, 0.0407)
}

/// `socket_picker_close_btn_rect` shifted horizontally by live-detected `x_shift` (normalized screen width).
pub fn socket_picker_close_btn_rect_shifted(place: &Place, x_shift: f32) -> NormRect {
    shift_norm_rect_x(socket_picker_close_btn_rect(place), x_shift)
}

/// Cross-platform DIP rectangle for Window 1 badge anchoring & geometric regression tests.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayDipRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl OverlayDipRect {
    #[inline]
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    #[inline]
    pub fn width(self) -> f32 {
        (self.right - self.left).max(0.0)
    }

    #[inline]
    pub fn height(self) -> f32 {
        (self.bottom - self.top).max(0.0)
    }

    #[inline]
    pub fn intersection_area(self, other: Self) -> f32 {
        let ix = (self.right.min(other.right) - self.left.max(other.left)).max(0.0);
        let iy = (self.bottom.min(other.bottom) - self.top.max(other.top)).max(0.0);
        ix * iy
    }
}

/// Shop card action badge geometry (`DIVERGE_DESIGN.md` §4.5):
/// - Height `18.0 DIP`, right-aligned (`right = card.right - 2.0`), straddling the top edge
///   (`top = card.top - 9.0, bottom = card.top + 9.0`).
/// - Max width strictly `<= card.width() * 0.70`, guaranteeing `0.0 px²` overlap with the
///   left `30%` item icon zone (`x < card.left + card.width() * 0.30`).
/// - When `has_top_right_ribbon == true` (LTO cards or discounted parts with native `-20%` ribbon
///   occupying the top-right ~28% of the card), shift `right` leftward so the badge sits cleanly
///   to the left of the discount ribbon without overlapping it.
pub fn shop_card_straddle_badge_rect(
    card: OverlayDipRect,
    desired_w: f32,
    screen_w: f32,
    has_top_right_ribbon: bool,
) -> OverlayDipRect {
    let badge_h = 18.0_f32;
    let card_w = card.width();
    let max_w = (card_w * 0.70).max(24.0);
    let (right, min_left) = if has_top_right_ribbon {
        let ribbon_pad = (card_w * 0.29).max(48.0);
        let ml = card.left + 4.0;
        let r = (card.right - ribbon_pad).clamp(ml + 24.0, (screen_w - 4.0).max(ml + 24.0));
        (r, ml)
    } else {
        let r = (card.right - 2.0).clamp(4.0 + 24.0, (screen_w - 4.0).max(28.0));
        let ml = card.left + card_w * 0.30;
        (r, ml)
    };
    let w = desired_w.min(max_w).min((right - min_left).max(0.0));
    let left = (right - w).max(min_left);
    // For cards with a top-right discount ribbon (`-20% OFF`) or narrow component rows
    // (`height < width * 0.50`), inset the badge inside the card top (`card.top + 3.0`)
    // so it never straddles upward into the `TOTAL` row or overlaps the discount ribbon.
    let is_narrow_part = card.height() < card_w * 0.50;
    let top = if has_top_right_ribbon || is_narrow_part {
        (card.top + 3.0).max(4.0)
    } else {
        (card.top - badge_h * 0.5).max(4.0)
    };
    OverlayDipRect::new(left, top, right, top + badge_h)
}

/// Shop pin/unpin short badge anchored flush right (`+4.0 DIP`) of the column `📌` pin button,
/// vertically centered on the pin button (falling back to top-right straddle when no pin rect exists).
pub fn shop_pin_badge_rect(
    target: OverlayDipRect,
    pin_btn: Option<OverlayDipRect>,
    desired_w: f32,
    screen_w: f32,
) -> OverlayDipRect {
    if let Some(pin) = pin_btn {
        let badge_h = 18.0_f32;
        let w = desired_w.clamp(36.0, 140.0);
        let left = (pin.right + 4.0).clamp(4.0, (screen_w - w - 4.0).max(4.0));
        let cy = (pin.top + pin.bottom) * 0.5;
        let top = (cy - badge_h * 0.5).max(4.0);
        OverlayDipRect::new(left, top, left + w, top + badge_h)
    } else {
        shop_card_straddle_badge_rect(target, desired_w, screen_w, false)
    }
}

/// 0-star empty guidance banner strictly centered above the shop wood frame (`bottom = frame_top - 6.0`).
pub fn shop_empty_star_banner_rect(
    shop_frame_top_y: f32,
    shop_cx: f32,
    pill_w: f32,
    pill_h: f32,
    screen_w: f32,
) -> OverlayDipRect {
    let left = (shop_cx - pill_w * 0.5).clamp(8.0, (screen_w - pill_w - 8.0).max(8.0));
    let bottom = (shop_frame_top_y - 6.0).max(8.0 + pill_h);
    OverlayDipRect::new(left, bottom - pill_h, left + pill_w, bottom)
}

/// 3×3 socket-picker cell action badge (`DIVERGE_DESIGN.md` §4.5):
/// strictly inside the target cell's bottom-right region
/// (`right = cell.right - 4.0, bottom = cell.bottom - 3.0, h = 18.0`),
/// allowing up to 78% of cell width (clearing the left 22% item icon) so English phrases
/// like `"TEMP · SELL CLEAR"` fit without ellipsis truncation.
pub fn socket_picker_cell_badge_rect(cell: OverlayDipRect, desired_w: f32) -> OverlayDipRect {
    let badge_h = 18.0_f32.min((cell.height() - 4.0).max(12.0));
    let right = (cell.right - 4.0).max(cell.left + 4.0);
    let min_left = (cell.left + cell.width() * 0.22).min(right);
    let max_w = (right - min_left).max(0.0);
    let w = desired_w.min(max_w);
    let bottom = (cell.bottom - 3.0).max(cell.top + badge_h);
    OverlayDipRect::new(right - w, bottom - badge_h, right, bottom)
}

/// 3×3 socket-picker Hold/Unusable pill right-aligned flush left (`-6.0 DIP`) of the `[×]` close button.
pub fn socket_picker_hold_badge_rect(
    close_btn: OverlayDipRect,
    desired_w: f32,
    screen_w: f32,
    screen_h: f32,
) -> OverlayDipRect {
    let badge_h = 20.0_f32;
    let right = (close_btn.left - 6.0).clamp(4.0 + 48.0, (screen_w - 4.0).max(52.0));
    let w = desired_w.min((right - 4.0).max(48.0));
    let cy = (close_btn.top + close_btn.bottom) * 0.5;
    let top = (cy - badge_h * 0.5).clamp(4.0, (screen_h - badge_h - 4.0).max(4.0));
    OverlayDipRect::new(right - w, top, right, top + badge_h)
}

/// Resolve the single recommended highlight for Dota 2's 3×3 socket-picker modal.
/// Strictly reuses `augment::evaluate_placement` (zero duplicate placement rules).
#[allow(clippy::too_many_arguments)]
pub fn resolve_socket_picker_overlay(
    place: &Place,
    db: &MidwayDb,
    board: &RecommendationBoard,
    hero_npc: &str,
    round: i32,
    item_slots: &[Option<String>; 9],
    bag_fallback: &[String],
    has_shard: bool,
    has_scepter: bool,
    souvenirs: &[String],
    used_sockets: &[(String, i32)],
    slot_gears: Option<&[SocketSlotVisual; 9]>,
    affix_id: &str,
    affix_hint: &str,
) -> SocketPickerOverlay {
    resolve_socket_picker_overlay_with_stars(
        place,
        db,
        board,
        hero_npc,
        round,
        item_slots,
        bag_fallback,
        has_shard,
        has_scepter,
        souvenirs,
        used_sockets,
        slot_gears,
        affix_id,
        affix_hint,
        &[],
    )
}

/// Star-aware 3×3 socket-picker resolver (`§2.2 ②`):
/// preserves starred preference without mutating `AugmentGoldValue`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_socket_picker_overlay_with_stars(
    place: &Place,
    db: &MidwayDb,
    board: &RecommendationBoard,
    hero_npc: &str,
    round: i32,
    item_slots: &[Option<String>; 9],
    bag_fallback: &[String],
    has_shard: bool,
    has_scepter: bool,
    souvenirs: &[String],
    used_sockets: &[(String, i32)],
    slot_gears: Option<&[SocketSlotVisual; 9]>,
    affix_id: &str,
    affix_hint: &str,
    starred_augments: &[String],
) -> SocketPickerOverlay {
    resolve_socket_picker_overlay_with_stacks(
        place,
        db,
        board,
        hero_npc,
        round,
        item_slots,
        bag_fallback,
        has_shard,
        has_scepter,
        souvenirs,
        used_sockets,
        slot_gears,
        affix_id,
        affix_hint,
        starred_augments,
        &[],
    )
}

/// Full stack-aware 3×3 socket-picker resolver passing live `owned_skill_stacks`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_socket_picker_overlay_with_stacks(
    place: &Place,
    db: &MidwayDb,
    board: &RecommendationBoard,
    hero_npc: &str,
    round: i32,
    item_slots: &[Option<String>; 9],
    bag_fallback: &[String],
    has_shard: bool,
    has_scepter: bool,
    souvenirs: &[String],
    used_sockets: &[(String, i32)],
    slot_gears: Option<&[SocketSlotVisual; 9]>,
    affix_id: &str,
    affix_hint: &str,
    starred_augments: &[String],
    owned_skill_stacks: &[(String, u32)],
) -> SocketPickerOverlay {
    resolve_socket_picker_overlay_full(
        place,
        db,
        board,
        hero_npc,
        round,
        item_slots,
        bag_fallback,
        has_shard,
        has_scepter,
        souvenirs,
        used_sockets,
        slot_gears,
        None,
        &[],
        affix_id,
        3,
        affix_hint,
        starred_augments,
        owned_skill_stacks,
        0.0,
    )
}

/// Full visual-gear & tracked-augment 3×3 `Apply` resolver:
/// passes `detailed_gears`, `owned_augs`, and `affix_tier` so `support_all` evaluates the real
/// excess WR lift of every socketed augment + remaining-round fillable empty sockets, and
/// `support_adjacent` enumerates each empty socket `k` to highlight the exact single circular
/// socket `socket_picker_gear_rect(place, best_slot, best_k)`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_socket_picker_overlay_full(
    place: &Place,
    db: &MidwayDb,
    board: &RecommendationBoard,
    hero_npc: &str,
    round: i32,
    item_slots: &[Option<String>; 9],
    bag_fallback: &[String],
    has_shard: bool,
    has_scepter: bool,
    souvenirs: &[String],
    used_sockets: &[(String, i32)],
    slot_gears: Option<&[SocketSlotVisual; 9]>,
    detailed_gears: Option<&[Vec<ScannedSocketGear>; 9]>,
    owned_augs: &[crate::core::midway::OwnAug],
    affix_id: &str,
    affix_tier: u8,
    _affix_hint: &str,
    starred_augments: &[String],
    owned_skill_stacks: &[(String, u32)],
    x_shift: f32,
) -> SocketPickerOverlay {
    // Prefer authoritative GSI `slot0..slot8`; fall back to `bag_fallback[0..9]` only when all 9 slots are None.
    let mut eff_slots: [Option<String>; 9] = item_slots.clone();
    if eff_slots.iter().all(|s| s.is_none()) {
        for (i, id) in bag_fallback.iter().take(9).enumerate() {
            eff_slots[i] = Some(id.clone());
        }
    }
    let eff_bag: Vec<String> = eff_slots.iter().flatten().cloned().collect();

    // Build visual `(item_id, filled, empty)` table from `slot_gears` when present.
    let visual_slot_counts: Option<Vec<(String, u8, u8)>> = slot_gears.map(|gears| {
        eff_slots
            .iter()
            .enumerate()
            .filter_map(|(i, opt)| {
                let id = opt.as_ref()?;
                let g = gears[i];
                Some((id.clone(), g.filled, g.empty))
            })
            .collect()
    });

    // Collect target pool for 3×3 socket placement:
    // - Always include any explicitly starred items first.
    // - Whenever explicit stars are empty OR contain no legal host for this affix (e.g. `item_extra_charge`
    //   when the user is running in Kit mode without manual per-item stars), include `board.active_kit().slots`
    //   so ALL pools (both `Item` pool via `augment_item_synergy` + recipe tree AND Ability/Souvenir pool via
    //   weight-aware placement) see the active 6-item build!
    let mut starred_targets: Vec<String> = Vec::new();
    let mut seen_star: HashSet<String> = HashSet::new();
    for k in &board.kits {
        for s in &k.slots {
            if s.starred && seen_star.insert(s.item_id.clone()) {
                starred_targets.push(s.item_id.clone());
            }
        }
    }
    for r in board
        .core
        .iter()
        .chain(board.utility.iter())
        .chain(board.other.iter())
    {
        if r.starred && seen_star.insert(r.item_id.clone()) {
            starred_targets.push(r.item_id.clone());
        }
    }
    let aff_short = db
        .affix(affix_id)
        .map(|a| a.short.as_str())
        .unwrap_or_else(|| affix_id.trim_start_matches("item_dark_carnival_affix_"));
    let explicit_has_legal_host = starred_targets
        .iter()
        .filter_map(|id| db.item(id))
        .any(|it| it.sockets > 0 && it.is_legal_for_affix(aff_short));
    if starred_targets.is_empty() || !explicit_has_legal_host {
        if let Some(active_kit) = board.active_kit() {
            for s in &active_kit.slots {
                if seen_star.insert(s.item_id.clone()) {
                    starred_targets.push(s.item_id.clone());
                }
            }
        }
    }

    let aug_ctx = AugmentCtx {
        hero_npc,
        archetype_id: &board.archetype_id,
        round,
        bag: &eff_bag,
        starred_targets: &starred_targets,
        starred_augments,
        has_shard,
        has_scepter,
        souvenirs,
        used_sockets,
        slot_filled_counts: visual_slot_counts.as_deref(),
        owned_skill_stacks,
        owned_augs,
        detailed_gears,
        item_slots: Some(&eff_slots),
        slot_visuals: slot_gears,
    };
    let is_starred =
        crate::core::midway::augment::is_augment_starred(db, affix_id, starred_augments);

    let eff_tier = if affix_tier >= 5 {
        5
    } else {
        affix_tier.clamp(1, 4)
    };
    let slot_has_free_socket = |slot_idx: usize, item_id: &str| -> bool {
        if let Some(gears) = slot_gears {
            return gears[slot_idx].empty > 0;
        }
        let Some(it) = db.item(item_id) else {
            return false;
        };
        let used: i32 = used_sockets
            .iter()
            .filter(|(k, _)| k == item_id)
            .map(|(_, c)| *c)
            .sum();
        it.sockets - used > 0
    };

    // 1) Check hard precondition gates & non-item weight-pollution interception first.
    let placement = evaluate_placement(db, &aug_ctx, affix_id);
    match &placement {
        AugmentPlacement::Unusable(reason)
            if !matches!(
                reason,
                crate::core::midway::augment::UnusableReason::NoEmptySocket
                    | crate::core::midway::augment::UnusableReason::NoCompatibleTarget
            ) =>
        {
            return SocketPickerOverlay {
                affix_id: affix_id.to_string(),
                kind: SocketPickerKind::Unusable,
                target_slot: None,
                target_socket_k: None,
                target_item_id: None,
                rect: socket_picker_close_btn_rect_shifted(place, x_shift),
                cell_rect: None,
                tooltip_occluded: false,
                tag: SocketHintTag::Unusable(*reason),
                is_starred,
            };
        }
        AugmentPlacement::DisposableTransition { item_id } => {
            let slot_idx = eff_slots
                .iter()
                .enumerate()
                .filter(|&(i, s)| {
                    s.as_deref() == Some(item_id.as_str()) && slot_has_free_socket(i, item_id)
                })
                .max_by_key(|&(i, _)| (i >= 6, std::cmp::Reverse(i)))
                .map(|(i, _)| i);
            return if let Some(slot_idx) = slot_idx {
                let cell_r = socket_picker_cell_rect_shifted(place, slot_idx, x_shift);
                SocketPickerOverlay {
                    affix_id: affix_id.to_string(),
                    kind: SocketPickerKind::TransitionCarrier,
                    target_slot: Some(slot_idx as u8),
                    target_socket_k: None,
                    target_item_id: Some(item_id.clone()),
                    rect: cell_r,
                    cell_rect: Some(cell_r),
                    tooltip_occluded: false,
                    tag: SocketHintTag::TransitionSellClear,
                    is_starred,
                }
            } else {
                SocketPickerOverlay {
                    affix_id: affix_id.to_string(),
                    kind: SocketPickerKind::Unusable,
                    target_slot: None,
                    target_socket_k: None,
                    target_item_id: None,
                    rect: socket_picker_close_btn_rect_shifted(place, x_shift),
                    cell_rect: None,
                    tooltip_occluded: false,
                    tag: SocketHintTag::HoldAvoidPollution,
                    is_starred,
                }
            };
        }
        AugmentPlacement::HoldAvoidPollution => {
            return SocketPickerOverlay {
                affix_id: affix_id.to_string(),
                kind: SocketPickerKind::Unusable,
                target_slot: None,
                target_socket_k: None,
                target_item_id: None,
                rect: socket_picker_close_btn_rect_shifted(place, x_shift),
                cell_rect: None,
                tooltip_occluded: false,
                tag: SocketHintTag::HoldAvoidPollution,
                is_starred,
            };
        }
        _ => {}
    }

    // 2) Unified orthogonal gold-EV comparison across all 4 actions:
    //    ApplyComponent, ApplyEmpty, ReplaceSocket, and HoldFor(H_future).
    let aff_opt = db.affix(affix_id);
    let is_item_pool = aff_opt.is_some_and(|a| a.pool == "Item");
    let positive_weight_lock = if !is_item_pool {
        let short = aff_opt.map(|a| a.short.as_str()).unwrap_or(aff_short);
        let profile = db.classify_arch_skills(hero_npc, &board.archetype_id);
        let (affinity, _) =
            db.classify_affix_affinity(hero_npc, &board.archetype_id, &profile, short);
        let delta = db.arch_aug_excess_utility(hero_npc, &board.archetype_id, short);
        round < 13
            && (affinity == crate::core::midway::data::SkillAffinity::CoreSkill
                || (affinity == crate::core::midway::data::SkillAffinity::SupportSkill
                    && delta > 0.0))
    } else {
        false
    };

    let item_reason_for = |target_id: &str| -> crate::core::midway::augment::PlacementReason {
        match aff_short {
            "item_stat_bonus" => crate::core::midway::augment::PlacementReason::StatBonus,
            "support_all" | "support_adjacent" => {
                crate::core::midway::augment::PlacementReason::AmplifyExisting
            }
            "item_active_bonus" => crate::core::midway::augment::PlacementReason::ActiveBonus,
            "item_extra_charge" => {
                if crate::core::midway::augment::is_passive_charge_synergy_item(target_id) {
                    crate::core::midway::augment::PlacementReason::PassiveCharge
                } else {
                    crate::core::midway::augment::PlacementReason::ExtraCharge
                }
            }
            _ => crate::core::midway::augment::PlacementReason::Synergy,
        }
    };

    if let Some(ev) = crate::core::midway::socket_ev::evaluate_best_socket_action(
        db, &aug_ctx, affix_id, eff_tier, 0, 6, 1.0,
    ) {
        return match ev.kind {
            crate::core::midway::socket_ev::SocketActionKind::ApplyComponent {
                slot_idx,
                item_id,
                target_item_id,
                target_socket_k,
            } => {
                let cell_r = socket_picker_cell_rect_shifted(place, slot_idx, x_shift);
                let rect = if let Some(k) = target_socket_k {
                    socket_picker_gear_rect_shifted(place, slot_idx, k as usize, x_shift)
                } else {
                    cell_r
                };
                if is_item_pool {
                    SocketPickerOverlay {
                        affix_id: affix_id.to_string(),
                        kind: SocketPickerKind::BestItem,
                        target_slot: Some(slot_idx as u8),
                        target_socket_k,
                        target_item_id: Some(item_id),
                        rect,
                        cell_rect: Some(cell_r),
                        tooltip_occluded: false,
                        tag: SocketHintTag::InheritTo {
                            final_item_id: target_item_id,
                        },
                        is_starred,
                    }
                } else {
                    let tag = if positive_weight_lock {
                        SocketHintTag::CoreLockWeight { is_component: true }
                    } else {
                        SocketHintTag::InheritAny
                    };
                    SocketPickerOverlay {
                        affix_id: affix_id.to_string(),
                        kind: SocketPickerKind::AnySocket,
                        target_slot: Some(slot_idx as u8),
                        target_socket_k,
                        target_item_id: Some(item_id),
                        rect,
                        cell_rect: Some(cell_r),
                        tooltip_occluded: false,
                        tag,
                        is_starred,
                    }
                }
            }
            crate::core::midway::socket_ev::SocketActionKind::ApplyEmpty {
                slot_idx,
                item_id,
                target_socket_k,
                is_permanent,
            } => {
                let cell_r = socket_picker_cell_rect_shifted(place, slot_idx, x_shift);
                let rect = if let Some(k) = target_socket_k {
                    socket_picker_gear_rect_shifted(place, slot_idx, k as usize, x_shift)
                } else {
                    cell_r
                };
                if is_item_pool {
                    let reason = item_reason_for(&item_id);
                    SocketPickerOverlay {
                        affix_id: affix_id.to_string(),
                        kind: SocketPickerKind::BestItem,
                        target_slot: Some(slot_idx as u8),
                        target_socket_k,
                        target_item_id: Some(item_id),
                        rect,
                        cell_rect: Some(cell_r),
                        tooltip_occluded: false,
                        tag: SocketHintTag::Socket { reason },
                        is_starred,
                    }
                } else {
                    let tag = if positive_weight_lock && is_permanent {
                        SocketHintTag::CoreLockWeight {
                            is_component: false,
                        }
                    } else {
                        SocketHintTag::SocketAny
                    };
                    SocketPickerOverlay {
                        affix_id: affix_id.to_string(),
                        kind: SocketPickerKind::AnySocket,
                        target_slot: Some(slot_idx as u8),
                        target_socket_k,
                        target_item_id: Some(item_id),
                        rect,
                        cell_rect: Some(cell_r),
                        tooltip_occluded: false,
                        tag,
                        is_starred,
                    }
                }
            }
            crate::core::midway::socket_ev::SocketActionKind::ReplaceSocket {
                slot_idx,
                socket_k,
                item_id,
                ..
            } => SocketPickerOverlay {
                affix_id: affix_id.to_string(),
                kind: SocketPickerKind::ReplaceSocket,
                target_slot: Some(slot_idx as u8),
                target_socket_k: Some(socket_k),
                target_item_id: Some(item_id),
                rect: socket_picker_gear_rect_shifted(place, slot_idx, socket_k as usize, x_shift),
                cell_rect: Some(socket_picker_cell_rect_shifted(place, slot_idx, x_shift)),
                tooltip_occluded: false,
                tag: SocketHintTag::ReplaceSocket,
                is_starred,
            },
            crate::core::midway::socket_ev::SocketActionKind::HoldFor { item_id } => {
                SocketPickerOverlay {
                    affix_id: affix_id.to_string(),
                    kind: SocketPickerKind::Unusable,
                    target_slot: None,
                    target_socket_k: None,
                    target_item_id: None,
                    rect: socket_picker_close_btn_rect_shifted(place, x_shift),
                    cell_rect: None,
                    tooltip_occluded: false,
                    tag: SocketHintTag::HoldFor { item_id },
                    is_starred,
                }
            }
        };
    }

    let fallback_tag = if !is_item_pool && !starred_targets.is_empty() {
        SocketHintTag::FullHold
    } else if is_item_pool {
        SocketHintTag::Unusable(crate::core::midway::augment::UnusableReason::NoCompatibleTarget)
    } else {
        SocketHintTag::Unusable(crate::core::midway::augment::UnusableReason::NoEmptySocket)
    };
    SocketPickerOverlay {
        affix_id: affix_id.to_string(),
        kind: SocketPickerKind::Unusable,
        target_slot: None,
        target_socket_k: None,
        target_item_id: None,
        rect: socket_picker_close_btn_rect_shifted(place, x_shift),
        cell_rect: None,
        tooltip_occluded: false,
        tag: fallback_tag,
        is_starred,
    }
}

/// Real relative marginal stat gain `(v_{t+1} - v_t) / v_t` of upgrading `affix_id` from
/// `from_tier` (`1..=3`) to `from_tier + 1`, read directly from `mom_data/affixes.json`.
/// Returns `0.0` if the affix does not exist at `from_tier` or does not improve at `from_tier + 1`.
pub(crate) fn affix_marginal_tier_gain(
    mom: &crate::core::midway::mom::data::Data,
    affix_id: &str,
    from_tier: u8,
) -> f32 {
    if !(1..=3).contains(&from_tier) {
        return 0.0;
    }
    let t = from_tier as usize;
    let Some(aff) = mom.affix(affix_id) else {
        return 0.0;
    };
    let mut sum = 0.0f64;
    let mut cnt = 0u32;
    for st in &aff.stats {
        let v_cur = st.tiers[t].abs();
        let v_next = st.tiers[t + 1].abs();
        if v_cur > 0.0 && v_next > v_cur {
            sum += (v_next - v_cur) / v_cur;
            cnt += 1;
        }
    }
    if cnt == 0 {
        0.0
    } else {
        (sum / cnt as f64) as f32
    }
}

/// Remaining survival fraction `∈ [0.0, 1.0]` of `item_id` inside the active kit/archetype
/// at `round` (`1..=15`), derived strictly from recipe inheritance + `midway_data.json` empirical
/// end-of-run retention (`arch_item_clear_share`):
/// - Active kit / starred target OR recursive component of an active kit item: `1.0` (100% retained to endgame).
/// - Non-kit transition item: empirical end-of-run cleared share `clear_share / 100.0` (`0.0` for
///   purely disposable stepping stones like `item_boots_of_elves` that are sold before endgame;
///   at R13+ final rounds, bounded below by remaining-round retention since items are no longer replaced).
pub(crate) fn host_remaining_survival_weight(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    kit_items: &HashSet<&str>,
    kit_components: &HashSet<String>,
    item_id: &str,
    round: i32,
) -> f32 {
    let canon = db.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);
    if kit_items.contains(canon) || kit_components.contains(canon) {
        return 1.0;
    }
    let end_prob = db
        .arch_item_clear_share(hero_npc, arch_id, canon)
        .map(|(s, _)| (s / 100.0).clamp(0.0, 1.0))
        .unwrap_or(0.0);
    if round >= 13 {
        end_prob.max(1.0)
    } else {
        end_prob
    }
}

/// Pure-data resolver for Dota 2's 3×3 augment tool modals without a preview card:
/// - `SocketPickerMode::Upgrade` (`选择强化来升级` / `SELECT AN AUGMENT TO UPGRADE`)
/// - `SocketPickerMode::Cleanse` (`选择强化来净化` / `SELECT AN AUGMENT TO CLEANSE`)
///
/// Highlights the exact single circular socket gear `(target_slot, target_socket_k)` with calibrated
/// 4K geometry `socket_picker_gear_rect`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_socket_picker_tool_overlay(
    place: &Place,
    db: &MidwayDb,
    board: &RecommendationBoard,
    mode: SocketPickerMode,
    hero_npc: &str,
    round: i32,
    item_slots: &[Option<String>; 9],
    bag_fallback: &[String],
    has_shard: bool,
    has_scepter: bool,
    souvenirs: &[String],
    detailed_gears: &[Vec<ScannedSocketGear>; 9],
    owned_augs: &[crate::core::midway::OwnAug],
    starred_augments: &[String],
    x_shift: f32,
) -> SocketPickerOverlay {
    let mut eff_slots: [Option<String>; 9] = item_slots.clone();
    if eff_slots.iter().all(|s| s.is_none()) {
        for (i, id) in bag_fallback.iter().take(9).enumerate() {
            eff_slots[i] = Some(id.clone());
        }
    }

    // Active kit + explicitly starred items define the permanent endgame equipment set.
    let mut kit_targets: Vec<String> = Vec::new();
    let mut seen_kit: HashSet<String> = HashSet::new();
    for k in &board.kits {
        for s in &k.slots {
            if s.starred && seen_kit.insert(s.item_id.clone()) {
                kit_targets.push(s.item_id.clone());
            }
        }
    }
    for r in board
        .core
        .iter()
        .chain(board.utility.iter())
        .chain(board.other.iter())
    {
        if r.starred && seen_kit.insert(r.item_id.clone()) {
            kit_targets.push(r.item_id.clone());
        }
    }
    if kit_targets.is_empty() {
        if let Some(active_kit) = board.active_kit() {
            for s in &active_kit.slots {
                if seen_kit.insert(s.item_id.clone()) {
                    kit_targets.push(s.item_id.clone());
                }
            }
        }
    }
    let kit_items: HashSet<&str> = kit_targets
        .iter()
        .map(|s| db.item(s).map(|i| i.id.as_str()).unwrap_or(s.as_str()))
        .collect();
    let mut kit_components: HashSet<String> = HashSet::new();
    for tid in &kit_targets {
        crate::core::midway::augment::collect_recipe_components(db, tid, &mut kit_components);
    }

    match mode {
        SocketPickerMode::Cleanse => {
            if let Some(ev) = crate::core::midway::socket_ev::evaluate_best_cleanse_target(
                db,
                hero_npc,
                &board.archetype_id,
                round,
                &eff_slots,
                &kit_items,
                &kit_components,
                detailed_gears,
                owned_augs,
                true,
            ) {
                return SocketPickerOverlay {
                    affix_id: ev.affix_id,
                    kind: SocketPickerKind::CleanseSocket,
                    target_slot: Some(ev.slot_idx as u8),
                    target_socket_k: Some(ev.socket_k),
                    target_item_id: Some(ev.item_id),
                    rect: socket_picker_gear_rect_shifted(
                        place,
                        ev.slot_idx,
                        ev.socket_k as usize,
                        x_shift,
                    ),
                    cell_rect: Some(socket_picker_cell_rect_shifted(place, ev.slot_idx, x_shift)),
                    tooltip_occluded: false,
                    tag: SocketHintTag::CleanseSocket,
                    is_starred: false,
                };
            }
            SocketPickerOverlay {
                affix_id: String::new(),
                kind: SocketPickerKind::Unusable,
                target_slot: None,
                target_socket_k: None,
                target_item_id: None,
                rect: socket_picker_close_btn_rect_shifted(place, x_shift),
                cell_rect: None,
                tooltip_occluded: false,
                tag: SocketHintTag::NoCleanseTarget,
                is_starred: false,
            }
        }
        SocketPickerMode::Upgrade | SocketPickerMode::Apply => {
            if let Some(ev) = crate::core::midway::socket_ev::evaluate_best_upgrade_target(
                db,
                hero_npc,
                &board.archetype_id,
                round,
                &eff_slots,
                &kit_items,
                &kit_components,
                has_shard,
                has_scepter,
                souvenirs,
                detailed_gears,
                owned_augs,
                starred_augments,
                true,
            ) {
                SocketPickerOverlay {
                    affix_id: ev.affix_id,
                    kind: SocketPickerKind::UpgradeSocket,
                    target_slot: Some(ev.slot_idx as u8),
                    target_socket_k: Some(ev.socket_k),
                    target_item_id: Some(ev.item_id),
                    rect: socket_picker_gear_rect_shifted(
                        place,
                        ev.slot_idx,
                        ev.socket_k as usize,
                        x_shift,
                    ),
                    cell_rect: Some(socket_picker_cell_rect_shifted(place, ev.slot_idx, x_shift)),
                    tooltip_occluded: false,
                    tag: SocketHintTag::UpgradeSocket {
                        from_tier: ev.from_tier,
                    },
                    is_starred: ev.is_starred,
                }
            } else {
                SocketPickerOverlay {
                    affix_id: String::new(),
                    kind: SocketPickerKind::Unusable,
                    target_slot: None,
                    target_socket_k: None,
                    target_item_id: None,
                    rect: socket_picker_close_btn_rect_shifted(place, x_shift),
                    cell_rect: None,
                    tooltip_occluded: false,
                    tag: SocketHintTag::NoUpgradeTarget,
                    is_starred: false,
                }
            }
        }
    }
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
        // Real 4-slot gold `+` buttons on Q (0.4258), W (0.4597), and R (0.5275)
        let bw = 0.0313f32;
        let bh = 0.0297f32;
        let by = 0.8358f32;
        let plus_buttons = vec![
            NormRect { x: 0.4258 - bw * 0.5, y: by, w: bw, h: bh },
            NormRect { x: 0.4597 - bw * 0.5, y: by, w: bw, h: bh },
            NormRect { x: 0.5275 - bw * 0.5, y: by, w: bw, h: bh },
        ];

        // Even when GSI falsely reports `total_slots = 6` and ultimate `slot_index = 5`,
        // pixel-inferred `eff_slots = 4` locks W (`slot 1`) -> 0.4597 and R (`is_ultimate = true`) -> 0.5275.
        let (w_icon, _) = resolve_hud_skill_rects(&place, 1, 6, false, &plus_buttons)
            .expect("W has matching '+' button");
        let w_cx = w_icon.x + w_icon.w * 0.5;
        assert!(
            (w_cx - 0.4597).abs() < 0.001,
            "W center should lock to 4-slot 0.4597 even with GSI total_slots=6, got {w_cx:.4}"
        );

        let (r_icon, _) = resolve_hud_skill_rects(&place, 5, 6, true, &plus_buttons)
            .expect("R has matching '+' button");
        let r_cx = r_icon.x + r_icon.w * 0.5;
        assert!(
            (r_cx - 0.5275).abs() < 0.001,
            "R center should lock to 4-slot 0.5275 even with GSI total_slots=6/slot=5, got {r_cx:.4}"
        );

        // Single-button width inference (when only 1 `+` button is visible on R) must also lock 4 slots!
        let (r_single, _) = resolve_hud_skill_rects(&place, 5, 6, true, &plus_buttons[2..3])
            .expect("R single button matches");
        let r_single_cx = r_single.x + r_single.w * 0.5;
        assert!(
            (r_single_cx - 0.5275).abs() < 0.001,
            "R center should lock to 4-slot 0.5275 from single-button width, got {r_single_cx:.4}"
        );
    }

    #[test]
    fn resolve_hud_skill_rects_fits_snapfire_lv2_qe_double_pitch_and_refuses_blind_draw_on_missing_plus() {
        let place = Place::of(PixelRect::new(0, 0, 3840, 2160));
        // Real Snapfire Lv2 scenario: W is already learned (no `+`), only Q (0.4260) and E (0.4939)
        // show gold `+` buttons (2× pitch = 0.0679). Even with a slightly narrower button width
        // (0.0298, which would fool width-only heuristics into 5 slots!), multi-slot pitch fitting
        // MUST infer eff_slots = 4 and lock squarely onto E (0.4939).
        let bw = 0.0298f32;
        let bh = 0.0290f32;
        let by = 0.8360f32;
        let qe_buttons = vec![
            NormRect { x: 0.4260 - bw * 0.5, y: by, w: bw, h: bh },
            NormRect { x: 0.4939 - bw * 0.5, y: by, w: bw, h: bh },
        ];

        let (e_icon, e_plus) = resolve_hud_skill_rects(&place, 2, 4, false, &qe_buttons)
            .expect("E (slot 2) must match the detected E '+' button at 0.4939");
        let e_icon_cx = e_icon.x + e_icon.w * 0.5;
        let e_plus_cx = e_plus.x + e_plus.w * 0.5;
        assert!(
            (e_icon_cx - 0.4939).abs() < 0.0005 && (e_plus_cx - 0.4939).abs() < 0.0005,
            "Snapfire Lv2 E must lock to 0.4939, got icon_cx={e_icon_cx:.4} plus_cx={e_plus_cx:.4}"
        );

        // Hard anti-blind-draw invariant: targeting W (slot 1) when ONLY Q & E have `+` buttons
        // MUST return `None` instead of blind-drawing onto the already-learned W slot!
        assert!(
            resolve_hud_skill_rects(&place, 1, 4, false, &qe_buttons).is_none(),
            "Target W with no matching '+' button must return None"
        );
        // Targeting R (is_ultimate = true) when only Q & E have `+` buttons MUST also return `None`!
        assert!(
            resolve_hud_skill_rects(&place, 3, 4, true, &qe_buttons).is_none(),
            "Target R with no matching '+' button must return None"
        );
    }

    #[test]
    fn resolve_hud_skill_rects_fits_oracle_5slot_with_innate_gap_at_slot3() {
        let place = Place::of(PixelRect::new(0, 0, 3836, 2156));
        // Real 4K Oracle Lv1 detected gold `+` buttons on 5-slot HUD `[Q=0, W=1, E=2, gap=3, R=4]`
        let oracle_btns = vec![
            NormRect { x: 0.4033, y: 0.8381, w: 0.0266, h: 0.0288 },
            NormRect { x: 0.4335, y: 0.8381, w: 0.0266, h: 0.0288 },
            NormRect { x: 0.4638, y: 0.8381, w: 0.0334, h: 0.0288 },
            NormRect { x: 0.5242, y: 0.8381, w: 0.0271, h: 0.0288 },
        ];
        // Even when GSI reports `total_slots = 4` (passive innate excluded), multi-slot pitch fit
        // MUST infer 5-slot layout and align Q/W/E/R onto their exact gold `+` buttons!
        let (q_icon, q_plus) = resolve_hud_skill_rects(&place, 0, 4, false, &oracle_btns)
            .expect("Oracle Q must resolve");
        assert!((q_plus.x - 0.4033).abs() < 0.002);
        assert!(((q_icon.x + q_icon.w * 0.5) - (q_plus.x + q_plus.w * 0.5)).abs() < 0.001);

        let (r_icon, r_plus) = resolve_hud_skill_rects(&place, 3, 4, true, &oracle_btns)
            .expect("Oracle R must resolve to slot 4");
        assert!((r_plus.x - 0.5242).abs() < 0.002);
        assert!(((r_icon.x + r_icon.w * 0.5) - (r_plus.x + r_plus.w * 0.5)).abs() < 0.001);

        // Single-`+` button on 5-slot Oracle (`w = 0.0266`) must still classify as 5-slot (not 6-slot!)
        let (_, r_single_plus) = resolve_hud_skill_rects(&place, 3, 4, true, &oracle_btns[3..4])
            .expect("Single R + button on 5-slot Oracle must resolve");
        assert!((r_single_plus.x - 0.5242).abs() < 0.002);
    }

    #[test]
    fn socket_picker_gsi_slots_and_placement_matrix() {
        use crate::core::midway::mom::game::parse as parse_mom_game;
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::HashMap;

        // 1. GSI `slot0..slot8` exact 1:1 mapping (matches 1586733606103941122 screenshot!)
        let gsi_json = serde_json::json!({
            "map": { "customgamename": "dark_carnival", "game_state": "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS", "matchid": "999" },
            "hero": { "name": "npc_dota_hero_windrunner", "level": 26, "alive": true },
            "player": { "gold": 3520 },
            "items": {
                "slot0": { "name": "item_dc_boots_of_amok" },
                "slot1": { "name": "item_dc_eye_of_the_guardian" },
                "slot2": { "name": "item_satanic" },
                "slot3": { "name": "item_yasha" },
                "slot4": { "name": "empty" },
                "slot5": { "name": "item_dc_ballista" },
                "slot6": { "name": "empty" },
                "slot7": { "name": "empty" },
                "slot8": { "name": "empty" }
            }
        });
        let game = parse_mom_game(&gsi_json);
        assert_eq!(game.item_slots[0].as_deref(), Some("item_dc_boots_of_amok"));
        assert_eq!(game.item_slots[1].as_deref(), Some("item_dc_eye_of_the_guardian"));
        assert_eq!(game.item_slots[2].as_deref(), Some("item_satanic"));
        assert_eq!(game.item_slots[3].as_deref(), Some("item_yasha"));
        assert_eq!(game.item_slots[4], None);
        assert_eq!(game.item_slots[5].as_deref(), Some("item_dc_ballista"));
        assert_eq!(game.item_slots[6], None);

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        let place = Place::of(PixelRect::new(0, 0, 3836, 2156));
        let bag: Vec<String> = game.item_slots.iter().flatten().cloned().collect();
        let stars: HashSet<String> = [
            "item_dc_ballista".to_string(),
            "item_dc_eye_of_the_guardian".to_string(),
            "item_satanic".to_string(),
        ]
        .into_iter()
        .collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_windrunner",
            Archetype::Physical,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );

        // 2. `item_extra_charge` on real 1586733606103941122 inventory -> BestItem `slot5` Ballista (`必选充能`)
        let ov_charge = resolve_socket_picker_overlay(
            &place,
            &db,
            &board,
            "npc_dota_hero_windrunner",
            14,
            &game.item_slots,
            &bag,
            false,
            false,
            &[],
            &[],
            None,
            "item_dark_carnival_affix_item_extra_charge",
            "物品额外充能",
        );
        assert_eq!(ov_charge.kind, SocketPickerKind::BestItem);
        assert_eq!(ov_charge.target_slot, Some(5));
        assert_eq!(ov_charge.target_item_id.as_deref(), Some("item_dc_ballista"));
        assert_eq!(
            ov_charge.tag,
            SocketHintTag::Socket {
                reason: crate::core::midway::augment::PlacementReason::PassiveCharge
            }
        );
        // Verify cell rect lands squarely on Row 1 Col 2 (`x ≈ 0.7873`, `y ≈ 0.7250`)
        assert!((ov_charge.rect.x - 0.7873).abs() < 0.002);
        assert!((ov_charge.rect.y - 0.7250).abs() < 0.002);

        // 3. `item_active_bonus` -> BestItem on active item (Satanic `slot2`)
        let active_slots: [Option<String>; 9] = [
            None,
            None,
            Some("item_satanic".to_string()),
            Some("item_yasha".to_string()),
            None,
            None,
            None,
            None,
            None,
        ];
        let ov_active = resolve_socket_picker_overlay(
            &place,
            &db,
            &board,
            "npc_dota_hero_windrunner",
            10,
            &active_slots,
            &[],
            false,
            false,
            &[],
            &[],
            None,
            "item_dark_carnival_affix_item_active_bonus",
            "物品主动效果加成",
        );
        assert_eq!(ov_active.kind, SocketPickerKind::BestItem);
        assert_eq!(ov_active.target_slot, Some(2));
        assert_eq!(
            ov_active.tag,
            SocketHintTag::Socket {
                reason: crate::core::midway::augment::PlacementReason::ActiveBonus
            }
        );

        // 4. `item_stat_bonus`:
        //    - When multiple starred high-stat items are within `< 1.25x` (`NAMED_ITEM_LEAD`), stays `AnySocket`
        //      (Slice 1.5: do not force a single slot on tied generic stat augments).
        //    - When only Ballista is starred (clear >= 1.25x lead), highlights `BestItem` on Ballista (`slot5`).
        let stat_slots: [Option<String>; 9] = [
            None,
            None,
            None,
            Some("item_yasha".to_string()),
            None,
            Some("item_dc_ballista".to_string()),
            None,
            None,
            None,
        ];
        let ov_stat_tied = resolve_socket_picker_overlay(
            &place,
            &db,
            &board,
            "npc_dota_hero_windrunner",
            10,
            &stat_slots,
            &[],
            false,
            false,
            &[],
            &[],
            None,
            "item_dark_carnival_affix_item_stat_bonus",
            "物品属性加成",
        );
        assert_eq!(ov_stat_tied.kind, SocketPickerKind::BestItem);
        assert_eq!(ov_stat_tied.target_item_id.as_deref(), Some("item_dc_ballista"));

        let single_stat_stars: HashSet<String> = ["item_dc_ballista".to_string()].into_iter().collect();
        let single_stat_board = build_recommendation_board(
            &db,
            "npc_dota_hero_windrunner",
            Archetype::Physical,
            &[],
            &single_stat_stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let ov_stat = resolve_socket_picker_overlay(
            &place,
            &db,
            &single_stat_board,
            "npc_dota_hero_windrunner",
            10,
            &stat_slots,
            &[],
            false,
            false,
            &[],
            &[],
            None,
            "item_dark_carnival_affix_item_stat_bonus",
            "物品属性加成",
        );
        assert_eq!(ov_stat.kind, SocketPickerKind::BestItem);
        assert_eq!(ov_stat.target_slot, Some(5));
        assert_eq!(
            ov_stat.tag,
            SocketHintTag::Socket {
                reason: crate::core::midway::augment::PlacementReason::StatBonus
            }
        );

        // 5. `AnySocket` (skill augment) -> Teal frame on starred/highest-cost finished item
        let skill_affix = db
            .raw
            .affixes
            .iter()
            .find(|a| a.hero == "npc_dota_hero_windrunner" && a.pool != "Shard" && a.pool != "Scepter")
            .expect("windrunner skill affix exists");
        let ov_any = resolve_socket_picker_overlay(
            &place,
            &db,
            &board,
            "npc_dota_hero_windrunner",
            14,
            &game.item_slots,
            &bag,
            false,
            false,
            &[],
            &[],
            None,
            &skill_affix.id,
            &skill_affix.zh,
        );
        assert_eq!(ov_any.kind, SocketPickerKind::AnySocket);
        assert!(ov_any.target_slot.is_some());
        assert_eq!(ov_any.tag, SocketHintTag::SocketAny);

        // 6. `Unusable` (Shard augment without Shard) -> zero cell frame, title hint pill
        let shard_affix = db
            .raw
            .affixes
            .iter()
            .find(|a| a.pool == "Shard")
            .expect("shard affix exists");
        let ov_unusable = resolve_socket_picker_overlay(
            &place,
            &db,
            &board,
            "npc_dota_hero_windrunner",
            10,
            &game.item_slots,
            &bag,
            false,
            false,
            &[],
            &[],
            None,
            &shard_affix.id,
            &shard_affix.zh,
        );
        assert_eq!(ov_unusable.kind, SocketPickerKind::Unusable);
        assert_eq!(ov_unusable.target_slot, None);
        assert!(matches!(ov_unusable.tag, SocketHintTag::Unusable(_)));

        // 7. Modal detection: real title matches, normal gameplay does not
        let modal_lines = vec![Line {
            s: "SELECT A SOCKET TO APPLY THIS AUGMENT TO".into(),
            raw: "选择槽孔应用这个强化至".into(),
            x: 0.67,
            y: 0.635,
            w: 0.14,
            h: 0.02,
        }];
        assert!(is_socket_picker_modal_by_lines(&modal_lines));
        let non_modal_lines = vec![Line {
            s: "BACKSTAGE".into(),
            raw: "后台".into(),
            x: 0.48,
            y: 0.03,
            w: 0.05,
            h: 0.02,
        }];
        assert!(!is_socket_picker_modal_by_lines(&non_modal_lines));
        // Secondary visitor modals containing both "槽孔" and "强化" must NOT false-trigger socket picker
        let false_secondary = vec![Line {
            s: "FILL AUGMENT SLOTS".into(),
            raw: "选择槽孔重随强化".into(),
            x: 0.67,
            y: 0.635,
            w: 0.14,
            h: 0.02,
        }];
        let false_shifty = vec![Line {
            s: "FILL AUGMENT SLOTS".into(),
            raw: "填满强化槽孔".into(),
            x: 0.67,
            y: 0.635,
            w: 0.14,
            h: 0.02,
        }];
        assert!(is_socket_picker_modal_by_lines(&false_secondary)); // contains explicit "选择槽孔"
        assert!(!is_socket_picker_modal_by_lines(&false_shifty));
    }

    #[test]
    fn v035_socket_picker_visual_gear_scan_and_support_all_full_slot_filter() {
        use crate::core::midway::data::MidwayDb;
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::{HashMap, HashSet};

        // 1. Deterministic synthetic 1936×1078 9-cell frame mirroring `1587092882651619597`:
        //    slot0(动力鞋)=3/3, slot1(神杖)=4/4, slot2(红锤)=2/3, slot3(祭品)=2/4,
        //    slot4(玲珑心)=4/4, slot5(法术棱镜)=2/3, slot6(风杖)=3/3, slot7/8=0/0.
        let expected = [
            SocketSlotVisual { filled: 3, empty: 0 },
            SocketSlotVisual { filled: 4, empty: 0 },
            SocketSlotVisual { filled: 2, empty: 1 },
            SocketSlotVisual { filled: 2, empty: 2 },
            SocketSlotVisual { filled: 4, empty: 0 },
            SocketSlotVisual { filled: 2, empty: 1 },
            SocketSlotVisual { filled: 3, empty: 0 },
            SocketSlotVisual { filled: 0, empty: 0 },
            SocketSlotVisual { filled: 0, empty: 0 },
        ];
        let (w, h) = (1936i32, 1078i32);
        // Dark grey card background (lum ≈ 28, sat = 0 -> neither empty-black nor filled)
        let mut bgra = vec![28u8; (w * h * 4) as usize];
        for i in (3..bgra.len()).step_by(4) {
            bgra[i] = 255;
        }
        let mut rects = [PixelRect::new(0, 0, 0, 0); 9];
        for idx in 0..9 {
            let row = (idx / 3) as i32;
            let col = (idx % 3) as i32;
            let x0 = 28 + col * 611;
            let y0 = 553 + row * 128;
            let r = PixelRect::new(x0, y0, x0 + 603, y0 + 116);
            rects[idx] = r;
            let vis = expected[idx];
            let cw = (r.right - r.left) as f64;
            let ch = (r.bottom - r.top) as f64;
            let rx = 0.030 * cw;
            let ry = 0.22 * ch;
            let cy = r.top as f64 + 0.50 * ch;
            for k in 0..(vis.total() as usize) {
                let cx = r.left as f64 + (0.298 + k as f64 * 0.106) * cw;
                let (cr, cg, cb) = if (k as u8) < vis.filled {
                    (195u8, 150u8, 60u8) // gold/colored filled gear
                } else {
                    (4u8, 4u8, 4u8) // pure dark empty socket hole
                };
                for yy in ((cy - ry) as i32)..=((cy + ry) as i32) {
                    for xx in ((cx - rx) as i32)..=((cx + rx) as i32) {
                        let o = ((yy * w + xx) * 4) as usize;
                        bgra[o] = cb;
                        bgra[o + 1] = cg;
                        bgra[o + 2] = cr;
                    }
                }
            }
        }
        let shot = Shot::from_bgra(w, h, bgra);
        let gears = scan_socket_picker_gears_in_rects(&shot, &rects);
        assert_eq!(gears, expected, "9/9 socket picker gear scan must match expected counts");

        // 2. Archetype-aware `support_all` placement on that exact 9-slot state:
        //    Power Treads / Scepter / Octarine / Eul's (empty==0) are hard-filtered out,
        //    and Spell Prism (slot5) or Vladmir's (slot3) wins cleanly!
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded db");
        let place = Place::of(PixelRect::new(0, 0, 3840, 2160));
        let slots: [Option<String>; 9] = [
            Some("item_power_treads".into()),
            Some("item_ultimate_scepter".into()),
            Some("item_basher".into()),
            Some("item_vladmir".into()),
            Some("item_octarine_core".into()),
            Some("item_dc_spell_prism".into()),
            Some("item_cyclone".into()),
            None,
            None,
        ];
        let bag: Vec<String> = slots.iter().flatten().cloned().collect();
        let stars: HashSet<String> = [
            "item_octarine_core".to_string(),
            "item_dc_spell_prism".to_string(),
            "item_vladmir".to_string(),
        ]
        .into_iter()
        .collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_lina",
            Archetype::Magic,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let ov = resolve_socket_picker_overlay(
            &place,
            &db,
            &board,
            "npc_dota_hero_lina",
            11,
            &slots,
            &bag,
            true,
            true,
            &[],
            &[],
            Some(&gears),
            "support_all",
            "强化全部槽位",
        );
        assert_eq!(ov.kind, SocketPickerKind::BestItem);
        assert!(
            matches!(ov.target_slot, Some(5) | Some(3)),
            "support_all must pick open-socket caster item (Spell Prism slot5 or Vladmir slot3), NEVER full-socket Treads/Scepter/Octarine; got: {:?}",
            ov
        );
        assert_ne!(
            ov.target_slot,
            Some(0),
            "full-socket Power Treads must be hard-filtered"
        );
    }

    #[test]
    fn baked_199_items_and_r14_kez_stat_bonus_picks_daedalus_over_watchers_gaze() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded db");
        assert_eq!(db.raw.items.len(), 199);

        // 1. All 4 PASSIVE socket tools must have active == false
        for tool_id in [
            "item_dark_carnival_socket_tool_extract",
            "item_dark_carnival_socket_tool_cleanse",
            "item_dark_carnival_socket_tool_upgrade",
            "item_dark_carnival_socket_tool_duplicate",
        ] {
            let it = db.item(tool_id).expect("socket tool exists");
            assert!(!it.active, "{tool_id} is PASSIVE and must not have active=true");
        }
        assert!(db.item("item_echo_sabre").unwrap().has_passive_cd);
        assert!(db.item("item_dc_ballista").unwrap().has_passive_cd);
        assert!(db.item("item_radiance").unwrap().is_aoe_scalable);

        // 2. Real stat+passive valuation strips Scepter/Refresher/BKB active premiums;
        //    Daedalus crushes Watchers Gaze, Scepter, Satanic, Echo Sabre, Power Treads on Physical role.
        let phys = |id: &str| {
            db.item(id)
                .unwrap()
                .stat_passive_gold_value_for_role(Archetype::Physical)
        };
        assert!(phys("item_greater_crit") > phys("item_watchers_gaze"));
        assert!(phys("item_greater_crit") > phys("item_satanic"));
        assert!(phys("item_greater_crit") > phys("item_ultimate_scepter") * 3.0);
        assert!(phys("item_desolator") > phys("item_refresher"));
        assert!(phys("item_echo_sabre") > phys("item_ultimate_scepter"));
        assert!(phys("item_satanic") > phys("item_black_king_bar"));

        // 3. R14 Kez bag + visual gear state (matches real 4K screenshot 1588416592927260885)
        let slots: [Option<String>; 9] = [
            Some("item_power_treads".into()),
            Some("item_echo_sabre".into()),
            Some("item_satanic".into()),
            Some("item_greater_crit".into()),
            Some("item_watchers_gaze".into()),
            Some("item_ultimate_scepter".into()),
            None,
            None,
            None,
        ];
        let bag: Vec<String> = slots.iter().flatten().cloned().collect();
        let stars: HashSet<String> = bag.iter().cloned().collect();
        let board = crate::core::midway::recommend::build_recommendation_board(
            &db,
            "npc_dota_hero_kez",
            Archetype::Physical,
            &bag,
            &stars,
            &HashSet::new(),
            &std::collections::HashMap::new(),
        );
        let place = Place::of(PixelRect::new(0, 0, 3836, 2156));
        let gears = [
            SocketSlotVisual { filled: 2, empty: 1 },
            SocketSlotVisual { filled: 3, empty: 1 },
            SocketSlotVisual { filled: 3, empty: 0 },
            SocketSlotVisual { filled: 2, empty: 1 },
            SocketSlotVisual { filled: 0, empty: 4 },
            SocketSlotVisual { filled: 2, empty: 1 },
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
        ];

        // Path A: item_stat_bonus (+50% Stats & Passives) -> strictly slot 3 (Daedalus)
        let ov_stat = resolve_socket_picker_overlay(
            &place,
            &db,
            &board,
            "npc_dota_hero_kez",
            14,
            &slots,
            &bag,
            true,
            true,
            &[],
            &[],
            Some(&gears),
            "item_stat_bonus",
            "+50% 属性和被动加成",
        );
        assert_eq!(ov_stat.kind, SocketPickerKind::BestItem);
        assert_eq!(
            ov_stat.target_slot,
            Some(3),
            "R14 item_stat_bonus MUST pick Daedalus (slot 3), NOT Watchers Gaze (slot 4); got {:?}",
            ov_stat
        );
        assert_eq!(ov_stat.target_item_id.as_deref(), Some("item_greater_crit"));

        // Path B: AnySocket fallback (skill augment) -> ALSO ranks Daedalus > Watchers Gaze by real stat value
        let ov_any = resolve_socket_picker_overlay(
            &place,
            &db,
            &board,
            "npc_dota_hero_kez",
            14,
            &slots,
            &bag,
            true,
            true,
            &[],
            &[],
            Some(&gears),
            "kez_echo_slash_katana_strikes",
            "回音斩连击次数",
        );
        assert_eq!(ov_any.kind, SocketPickerKind::AnySocket);
        assert_eq!(
            ov_any.target_slot,
            Some(3),
            "AnySocket fallback on Physical Kez MUST prefer Daedalus (slot 3) over Watchers Gaze (slot 4); got {:?}",
            ov_any
        );
    }

    #[test]
    fn v070_weight_aware_socket_placement_host_binding_and_skill_mode_isolation() {
        use crate::core::i18n::{format_socket_hint, Language};
        use crate::core::midway::data::{MidwayDb, SkillAffinity};
        use crate::core::midway::mom::read::ShopRead;
        use crate::core::midway::mom_engine::{
            CombatSignal, MomFrameAnalysis, RawSocketPickerScan,
        };
        use crate::core::midway::recommend::build_recommendation_board_for_archetype_with_kit;
        use crate::core::midway::MidwaySession;
        use crate::core::model::MidwaySectionMode;

        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");
        let place = Place::with(PixelRect::new(0, 0, 1920, 1080), false);

        let hero = "npc_dota_hero_lina";
        let arch = "lina_phys_fiery";
        let board = crate::core::midway::build_recommendation_board_for_archetype_with_kit(
            &db,
            hero,
            crate::core::midway::data::Archetype::Physical,
            arch,
            &[],
            &std::collections::HashSet::new(),
            &std::collections::HashSet::new(),
            &std::collections::HashMap::new(),
            0,
        );
        let core_item = board
            .active_kit()
            .expect("active kit")
            .slots
            .iter()
            .find(|s| db.item(&s.item_id).is_some_and(|i| i.sockets > 0))
            .expect("core socketed item")
            .item_id
            .clone();

        let kit_set: std::collections::HashSet<&str> = board
            .active_kit()
            .unwrap()
            .slots
            .iter()
            .map(|s| s.item_id.as_str())
            .collect();
        let mut kit_comps = std::collections::HashSet::new();
        for tid in &kit_set {
            crate::core::midway::augment::collect_recipe_components(&db, tid, &mut kit_comps);
        }
        let transition_item = db
            .raw
            .items
            .iter()
            .find(|it| {
                it.sockets > 0
                    && it.cost > 0
                    && it.cost <= 2500
                    && !kit_set.contains(it.id.as_str())
                    && !kit_comps.contains(&it.id)
            })
            .expect("disposable transition socketed item")
            .id
            .clone();

        let profile = db.classify_arch_skills(hero, arch);
        let (offbuild_af, offbuild_is_shard, offbuild_is_scepter) = db
            .raw
            .affixes
            .iter()
            .find(|a| {
                a.hero == hero
                    && matches!(a.pool.as_str(), "Ability" | "Shard" | "Scepter")
                    && db.classify_affix_affinity(hero, arch, &profile, &a.short).0
                        == SkillAffinity::OffBuildSkill
            })
            .map(|a| (a.short.clone(), a.pool == "Shard", a.pool == "Scepter"))
            .expect("offbuild affix");
        let core_af = db
            .raw
            .affixes
            .iter()
            .find(|a| {
                a.hero == hero
                    && a.pool == "Ability"
                    && db.classify_affix_affinity(hero, arch, &profile, &a.short).0
                        == SkillAffinity::CoreSkill
            })
            .expect("core affix")
            .short
            .clone();

        // 1. R1..R12 OffBuildSkill with core + transition item -> routes to transition item (`过渡装·可卖清池`)!
        let mut slots_with_trans: [Option<String>; 9] = Default::default();
        slots_with_trans[0] = Some(core_item.clone());
        slots_with_trans[1] = Some(transition_item.clone());
        let ov_trans = resolve_socket_picker_overlay_with_stacks(
            &place,
            &db,
            &board,
            hero,
            5,
            &slots_with_trans,
            &[],
            offbuild_is_shard,
            offbuild_is_scepter,
            &[],
            &[],
            None,
            &offbuild_af,
            "",
            &[],
            &[],
        );
        assert_eq!(ov_trans.kind, SocketPickerKind::TransitionCarrier);
        assert_eq!(
            ov_trans.target_item_id.as_deref(),
            Some(transition_item.as_str())
        );
        assert_eq!(ov_trans.tag, SocketHintTag::TransitionSellClear);
        assert_eq!(
            format_socket_hint(Language::ZhCn, &ov_trans.tag),
            "过渡装·可卖清池"
        );

        // 2. R1..R12 OffBuildSkill with ONLY core item -> routes to [×] (`点×暂存·勿污核心池`)!
        let mut slots_only_core: [Option<String>; 9] = Default::default();
        slots_only_core[0] = Some(core_item.clone());
        let ov_hold = resolve_socket_picker_overlay_with_stacks(
            &place,
            &db,
            &board,
            hero,
            5,
            &slots_only_core,
            &[],
            offbuild_is_shard,
            offbuild_is_scepter,
            &[],
            &[],
            None,
            &offbuild_af,
            "",
            &[],
            &[],
        );
        assert_eq!(ov_hold.kind, SocketPickerKind::Unusable);
        assert_eq!(ov_hold.target_slot, None);
        assert_eq!(ov_hold.tag, SocketHintTag::HoldAvoidPollution);
        assert_eq!(
            format_socket_hint(Language::ZhCn, &ov_hold.tag),
            "点×暂存·勿污核心池"
        );

        // 3. R1..R12 CoreSkill -> routes to core item with positive weight lock!
        let ov_core = resolve_socket_picker_overlay_with_stacks(
            &place,
            &db,
            &board,
            hero,
            5,
            &slots_with_trans,
            &[],
            false,
            false,
            &[],
            &[],
            None,
            &core_af,
            "",
            &[],
            &[],
        );
        assert_eq!(ov_core.kind, SocketPickerKind::AnySocket);
        assert_eq!(ov_core.target_item_id.as_deref(), Some(core_item.as_str()));
        assert_eq!(
            ov_core.tag,
            SocketHintTag::CoreLockWeight {
                is_component: false
            }
        );

        // 4. R13+ endgame OffBuildSkill with only core item -> normal open-socket fill!
        let ov_endgame = resolve_socket_picker_overlay_with_stacks(
            &place,
            &db,
            &board,
            hero,
            13,
            &slots_only_core,
            &[],
            offbuild_is_shard,
            offbuild_is_scepter,
            &[],
            &[],
            None,
            &offbuild_af,
            "",
            &[],
            &[],
        );
        assert_eq!(ov_endgame.kind, SocketPickerKind::AnySocket);
        assert_eq!(
            ov_endgame.target_item_id.as_deref(),
            Some(core_item.as_str())
        );

        // 5. Augments Custom mode disables 3×3 socket picker completely, AND
        //    3×3 close binds `OwnAug.on` to transition host so selling it clears `owned_skill_stacks`!
        let mut sess = MidwaySession::new(&db, Default::default(), false);
        sess.select_hero(&db, hero);
        sess.select_archetype_id(&db, arch);
        sess.bag = vec![core_item.clone(), transition_item.clone()];
        sess.item_slots = slots_with_trans.clone();
        sess.set_augments_mode(&db, MidwaySectionMode::Custom);

        let mut gears_before = [SocketSlotVisual::default(); 9];
        gears_before[0] = SocketSlotVisual { filled: 0, empty: 2 };
        gears_before[1] = SocketSlotVisual { filled: 0, empty: 1 };
        let mk_analysis = |slots: [Option<String>; 9],
                           sp: Option<RawSocketPickerScan>,
                           bar: Vec<(String, u8, u8)>| MomFrameAnalysis {
            shop: ShopRead::default(),
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: sp,
            item_slots: slots,
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: Vec::new(),
            souvenirs_high_conf: Vec::new(),
            mates: Vec::new(),
            lives: Some(2),
            teammate_inv: Vec::new(),
            bar_item_sockets: bar,
            bar_slot_dots: [(0, 0); 6],
            round: Some((5, false)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: Vec::new(),
            hud_plus_buttons: Vec::new(),
        };
        let open_analysis = mk_analysis(
            slots_with_trans.clone(),
            Some(RawSocketPickerScan {
                mode: SocketPickerMode::Apply,
                affix_id: offbuild_af.clone(),
                affix_zh: String::new(),
                tier: 1,
                frame_rect: PixelRect::new(0, 0, 1920, 1080),
                x_shift: 0.0,
                slot_gears: Some(gears_before),
                detailed_gears: None,
                tooltip_occluded_slots: [false; 9],
            }),
            Vec::new(),
        );
        sess.apply_mom_analysis(&db, open_analysis, 100);
        assert!(
            sess.overlay.socket_picker.is_none(),
            "Augments Custom mode must completely turn off 3×3 socket placement hints"
        );

        let close_analysis = mk_analysis(
            slots_with_trans.clone(),
            None,
            vec![(core_item.clone(), 0, 2), (transition_item.clone(), 1, 0)],
        );
        sess.apply_mom_analysis(&db, close_analysis, 200);
        assert_eq!(
            sess.tracked_augs.last().and_then(|a| a.on.as_deref()),
            Some(transition_item.as_str()),
            "3×3 close must bind OwnAug.on to the real host item"
        );
        assert!(
            sess.owned_skill_stacks(&db)
                .iter()
                .any(|(k, c)| k == &offbuild_af && *c == 1),
            "owned_skill_stacks must track socketed transition augment before selling"
        );

        // Sell transition item -> owned_skill_stacks clears to 0 immediately!
        sess.bag = vec![core_item.clone()];
        sess.item_slots = slots_only_core;
        assert!(
            !sess
                .owned_skill_stacks(&db)
                .iter()
                .any(|(k, _)| k == &offbuild_af),
            "selling transition host must immediately clear owned_skill_stacks to 0"
        );

        // 6. Skill Route Kit | Custom isolation: Kit mode ignores saved custom `skill_prio`
        sess.set_skill_prio(&db, vec!["W".into(), "Q".into(), "E".into(), "R".into()]);
        assert_eq!(sess.skill_mode(), MidwaySectionMode::Custom);
        assert_eq!(
            sess.active_custom_skill_prio(&db),
            vec!["W", "Q", "E", "R"]
        );
        sess.set_skill_mode(&db, MidwaySectionMode::Kit);
        assert!(
            sess.active_custom_skill_prio(&db).is_empty(),
            "Kit skill mode must strictly ignore custom skill_prio and use baked skill_order"
        );
        sess.set_skill_mode(&db, MidwaySectionMode::Custom);
        assert_eq!(
            sess.active_custom_skill_prio(&db),
            vec!["W", "Q", "E", "R"],
            "Switching back to Custom restores saved skill_prio draft losslessly"
        );

        // 7. Real Gyrocopter capture regression (#591):
        //    Bag holds `[treads_of_ermacor, talisman_of_evasion, monsters_claw(full), eagle(full),
        //    ultimate_scepter, lifesteal(1 open), blades_of_attack(full), ultimate_orb, quarterstaff(full)]`,
        //    active physical kit contains `item_satanic`, offered `item_extra_charge` ->
        //    MUST target Slot 5 `item_lifesteal` (`继承→撒旦之邪力`), NEVER `Unusable(NoCompatibleTarget)`!
        let gyro = "npc_dota_hero_gyrocopter";
        let gyro_arch = db
            .default_build_archetype(gyro)
            .expect("gyro default arch")
            .id
            .clone();
        let gyro_kit_idx = db
            .arch_kits(gyro, &gyro_arch)
            .iter()
            .position(|k| k.items.iter().any(|id| id == "item_satanic"))
            .unwrap_or(0);
        let gyro_board = build_recommendation_board_for_archetype_with_kit(
            &db,
            gyro,
            crate::core::midway::data::Archetype::Physical,
            &gyro_arch,
            &[],
            &std::collections::HashSet::new(),
            &std::collections::HashSet::new(),
            &std::collections::HashMap::new(),
            gyro_kit_idx,
        );
        let gyro_slots: [Option<String>; 9] = [
            Some("item_treads_of_ermacor".into()),
            Some("item_talisman_of_evasion".into()),
            Some("item_monsters_claw".into()),
            Some("item_eagle".into()),
            Some("item_ultimate_scepter".into()),
            Some("item_lifesteal".into()),
            Some("item_blades_of_attack".into()),
            Some("item_ultimate_orb".into()),
            Some("item_quarterstaff".into()),
        ];
        let gyro_gears: [SocketSlotVisual; 9] = [
            SocketSlotVisual { filled: 0, empty: 1 }, // Slot 0: Treads of Ermacor (0s CD)
            SocketSlotVisual { filled: 0, empty: 1 }, // Slot 1: Talisman of Evasion
            SocketSlotVisual { filled: 2, empty: 0 }, // Slot 2: Monster's Claw (full)
            SocketSlotVisual { filled: 1, empty: 0 }, // Slot 3: Eaglesong (full)
            SocketSlotVisual { filled: 0, empty: 2 }, // Slot 4: Aghanim's Scepter
            SocketSlotVisual { filled: 0, empty: 1 }, // Slot 5: Morbid Mask (1 open -> Satanic!)
            SocketSlotVisual { filled: 1, empty: 0 }, // Slot 6: Blades of Attack (full)
            SocketSlotVisual { filled: 0, empty: 1 }, // Slot 7: Ultimate Orb
            SocketSlotVisual { filled: 1, empty: 0 }, // Slot 8: Quarterstaff (full)
        ];
        let ov_gyro = resolve_socket_picker_overlay_with_stacks(
            &place,
            &db,
            &gyro_board,
            gyro,
            10,
            &gyro_slots,
            &[],
            false,
            true,
            &[],
            &[],
            Some(&gyro_gears),
            "item_extra_charge",
            "额外充能次数",
            &[],
            &[],
        );
        assert_eq!(ov_gyro.kind, SocketPickerKind::BestItem);
        assert_eq!(ov_gyro.target_slot, Some(5));
        assert_eq!(ov_gyro.target_item_id.as_deref(), Some("item_lifesteal"));
        assert_eq!(
            ov_gyro.tag,
            SocketHintTag::InheritTo {
                final_item_id: "item_satanic".into()
            }
        );

        // 8. 4K calibrated close button rect coordinates (#591)
        let close_r = socket_picker_close_btn_rect(&place);
        assert!((close_r.x - 0.9414).abs() < 0.002, "close_r.x={}", close_r.x);
        assert!((close_r.y - 0.5872).abs() < 0.002, "close_r.y={}", close_r.y);
    }

    #[test]
    fn v074_fix5_socket_picker_x_shift_propagation_for_tool_and_apply_overlays() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let place = Place::of(PixelRect::new(0, 0, 3840, 2160));
        let hero = "npc_dota_hero_gyrocopter";
        let arch = db
            .default_build_archetype(hero)
            .expect("gyro default arch")
            .id
            .clone();
        let kit_idx = db
            .arch_kits(hero, &arch)
            .iter()
            .position(|k| k.items.iter().any(|id| id == "item_satanic"))
            .unwrap_or(0);
        let board = crate::core::midway::build_recommendation_board_for_archetype_with_kit(
            &db,
            hero,
            crate::core::midway::data::Archetype::Physical,
            &arch,
            &[],
            &std::collections::HashSet::new(),
            &std::collections::HashSet::new(),
            &std::collections::HashMap::new(),
            kit_idx,
        );

        let mut slots: [Option<String>; 9] = Default::default();
        slots[0] = Some("item_satanic".into());
        let bag = vec!["item_satanic".to_string()];
        let stat_icon = db
            .aug_icon_id("item_dark_carnival_affix_item_stat_bonus", "")
            .expect("item_stat_bonus icon id");

        // 1) Upgrade tool overlay (`选择强化来升级`): T1 green gear at (slot_idx=0, socket_k=2) on Satanic
        let mut det_upgrade: [Vec<ScannedSocketGear>; 9] = Default::default();
        det_upgrade[0] = vec![
            ScannedSocketGear {
                socket_k: 0,
                tier: 4,
                is_pure_eldritch: false,
                is_cursed: false,
                matched_icon_id: Some(stat_icon),
            },
            ScannedSocketGear {
                socket_k: 1,
                tier: 4,
                is_pure_eldritch: false,
                is_cursed: false,
                matched_icon_id: Some(stat_icon),
            },
            ScannedSocketGear {
                socket_k: 2,
                tier: 1,
                is_pure_eldritch: false,
                is_cursed: false,
                matched_icon_id: Some(stat_icon),
            },
        ];
        let x_shift = 0.0075f32;
        let ov_base = resolve_socket_picker_tool_overlay(
            &place,
            &db,
            &board,
            SocketPickerMode::Upgrade,
            hero,
            10,
            &slots,
            &bag,
            false,
            false,
            &[],
            &det_upgrade,
            &[],
            &[],
            0.0,
        );
        let ov_shifted = resolve_socket_picker_tool_overlay(
            &place,
            &db,
            &board,
            SocketPickerMode::Upgrade,
            hero,
            10,
            &slots,
            &bag,
            false,
            false,
            &[],
            &det_upgrade,
            &[],
            &[],
            x_shift,
        );
        assert_eq!(ov_shifted.kind, SocketPickerKind::UpgradeSocket);
        assert_eq!(ov_shifted.target_slot, Some(0));
        assert_eq!(ov_shifted.target_socket_k, Some(2));
        assert_eq!(ov_shifted.tag, SocketHintTag::UpgradeSocket { from_tier: 1 });
        let base_cx = ov_base.rect.x + ov_base.rect.w * 0.5;
        let shifted_cx = ov_shifted.rect.x + ov_shifted.rect.w * 0.5;
        let delta_norm = shifted_cx - base_cx;
        let delta_px_4k = (delta_norm - x_shift).abs() * 3840.0;
        assert!(
            delta_px_4k < 1.5,
            "Upgrade T1->T2 highlight cx must shift right by +0.0075 (+28.8px at 4K): base_cx={base_cx}, shifted_cx={shifted_cx}, delta_norm={delta_norm}"
        );

        // 2) Apply overlay (`support_adjacent`): empty socket k=2 flanked by T4 gears at k=1 & k=3
        let mut vis_apply = [SocketSlotVisual::default(); 9];
        vis_apply[0] = SocketSlotVisual { filled: 2, empty: 2 };
        let mut det_apply: [Vec<ScannedSocketGear>; 9] = Default::default();
        det_apply[0] = vec![
            ScannedSocketGear {
                socket_k: 1,
                tier: 4,
                is_pure_eldritch: false,
                is_cursed: false,
                matched_icon_id: Some(stat_icon),
            },
            ScannedSocketGear {
                socket_k: 3,
                tier: 4,
                is_pure_eldritch: false,
                is_cursed: false,
                matched_icon_id: Some(stat_icon),
            },
        ];
        let tracked = vec![
            crate::core::midway::OwnAug {
                id: "item_dark_carnival_affix_item_stat_bonus".into(),
                tier: 4,
                on: Some("item_satanic".into()),
            },
            crate::core::midway::OwnAug {
                id: "item_dark_carnival_affix_item_stat_bonus".into(),
                tier: 4,
                on: Some("item_satanic".into()),
            },
        ];
        let apply_base = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            10,
            &slots,
            &bag,
            false,
            false,
            &[],
            &[],
            Some(&vis_apply),
            Some(&det_apply),
            &tracked,
            "item_dark_carnival_affix_support_adjacent",
            4,
            "相邻增幅",
            &[],
            &[],
            0.0,
        );
        let apply_shifted = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            10,
            &slots,
            &bag,
            false,
            false,
            &[],
            &[],
            Some(&vis_apply),
            Some(&det_apply),
            &tracked,
            "item_dark_carnival_affix_support_adjacent",
            4,
            "相邻增幅",
            &[],
            &[],
            x_shift,
        );
        assert_eq!(apply_shifted.kind, SocketPickerKind::BestItem);
        assert_eq!(apply_shifted.target_slot, Some(0));
        assert_eq!(apply_shifted.target_socket_k, Some(2));
        let apply_base_cx = apply_base.rect.x + apply_base.rect.w * 0.5;
        let apply_shifted_cx = apply_shifted.rect.x + apply_shifted.rect.w * 0.5;
        let apply_err_px = ((apply_shifted_cx - apply_base_cx) - x_shift).abs() * 3840.0;
        assert!(
            apply_err_px < 1.5,
            "Apply support_adjacent highlight cx must shift right by +0.0075 (+28.8px at 4K): base_cx={apply_base_cx}, shifted_cx={apply_shifted_cx}"
        );
    }

    #[test]
    fn v076_socket_picker_cursed_t4_rim_and_oracle_full_socket_replace() {
        let db = crate::core::midway::data::MidwayDb::from_json(include_bytes!(
            "../../../assets/midway_data.json"
        ))
        .expect("embedded midway_data.json");

        // 1. Synthetic 4K Shot verifying calibrated rim & cursed red-eye thresholds:
        //    - slot 5 k=0: darkened T4 orange-gold rim RGB=(123,124,60) + top-left dark red eye RGB=(127,37,38)
        //      -> must classify as tier=4, is_cursed=true, !is_pure_eldritch
        //    - slot 5 k=1: clean T1 green rim RGB=(97,191,88) -> must classify as tier=1, is_cursed=false
        let w = 3840usize;
        let h = 2160usize;
        let mut rgba = vec![12u8; w * h * 4];
        for px in rgba.as_chunks_mut::<4>().0 {
            px[0] = 12;
            px[1] = 14;
            px[2] = 18;
            px[3] = 255;
        }
        let place = crate::core::midway::mom_place::Place::of(
            crate::core::midway::mom_place::PixelRect::new(0, 0, w as i32, h as i32),
        );
        let draw_gear = |buf: &mut [u8],
                         slot_idx: usize,
                         k: usize,
                         rim_rgb: (u8, u8, u8),
                         cursed_eye: Option<(u8, u8, u8)>| {
            let gr = socket_picker_gear_rect(&place, slot_idx, k);
            let cx = (gr.x as f64 + gr.w as f64 * 0.5) * w as f64;
            let cy = (gr.y as f64 + gr.h as f64 * 0.5) * h as f64;
            let rx = gr.w as f64 * w as f64 * 0.5;
            let ry = gr.h as f64 * h as f64 * 0.5;
            let x0 = ((cx - rx * 1.15).floor() as i32).max(0) as usize;
            let x1 = ((cx + rx * 1.15).ceil() as i32).min(w as i32 - 1) as usize;
            let y0 = ((cy - ry * 1.15).floor() as i32).max(0) as usize;
            let y1 = ((cy + ry * 1.15).ceil() as i32).min(h as i32 - 1) as usize;
            for yy in y0..=y1 {
                let ny = (yy as f64 - cy) / ry;
                for xx in x0..=x1 {
                    let nx = (xx as f64 - cx) / rx;
                    let dist = (nx * nx + ny * ny).sqrt();
                    let off = (yy * w + xx) * 4;
                    if let Some((er, eg, eb)) = cursed_eye {
                        if (-1.0..=-0.10).contains(&nx)
                            && (-1.0..=-0.10).contains(&ny)
                            && (0.35..=1.0).contains(&dist)
                        {
                            buf[off] = er;
                            buf[off + 1] = eg;
                            buf[off + 2] = eb;
                            continue;
                        }
                    }
                    if (0.58..=0.98).contains(&dist) {
                        buf[off] = rim_rgb.0;
                        buf[off + 1] = rim_rgb.1;
                        buf[off + 2] = rim_rgb.2;
                    } else if dist < 0.58 {
                        // Neutral bright icon interior so slot is detected as Filled (not dark Empty)
                        buf[off] = 110;
                        buf[off + 1] = 115;
                        buf[off + 2] = 125;
                    }
                }
            }
        };
        draw_gear(&mut rgba, 5, 0, (123, 124, 60), Some((127, 37, 38)));
        draw_gear(&mut rgba, 5, 1, (97, 191, 88), None);
        let shot = crate::core::midway::mom_place::Shot::from_rgba_scaled(
            w as u32,
            h as u32,
            &rgba,
            0,
        );
        let (_sum, det) = scan_socket_picker_detailed(&shot, &place, &db, "npc_dota_hero_oracle", &[]);
        assert_eq!(det[5].len(), 2, "slot 5 must scan 2 filled gears: {:?}", det[5]);
        assert!(
            det[5][0].tier == 4 && det[5][0].is_cursed && !det[5][0].is_pure_eldritch,
            "darkened T4 cursed rim (123,124,60) + red eye (127,37,38) must be T4 cursed: {:?}",
            det[5][0]
        );
        assert!(
            det[5][1].tier == 1 && !det[5][1].is_cursed && !det[5][1].is_pure_eldritch,
            "clean T1 green rim (97,191,88) must be T1 clean: {:?}",
            det[5][1]
        );

        // 2. Oracle `oracle_oracle_purifying_flames` R14 Rare (+75%) `item_stat_bonus`:
        //    slot0: Guardian Greaves (full, 2 cursed)
        //    slot1: Ristul's Devotion (full, 1 pure eldritch) -> irreplaceable
        //    slot2: Spell Prism (full, [T2 clean, T1 clean, T2 clean]) -> #2 (replace k=1)
        //    slot3: Wind Waker (open empty=1) -> #3
        //    slot4: Ultimate Scepter (open empty=1) -> #4
        //    slot5: Octarine Core (full, [T4 cursed, T1 clean, T1 clean, T2 clean]) -> #1 (replace k=1)
        let hero = "npc_dota_hero_oracle";
        let board = crate::core::midway::recommend::build_recommendation_board_for_archetype(
            &db,
            hero,
            crate::core::midway::data::Archetype::Frontline,
            "oracle_oracle_purifying_flames",
            &[],
            &std::collections::HashSet::new(),
            &std::collections::HashSet::new(),
            &std::collections::HashMap::new(),
        );
        let slots: [Option<String>; 9] = [
            Some("item_guardian_greaves".into()),
            Some("item_ristuls_devotion".into()),
            Some("item_dc_spell_prism".into()),
            Some("item_wind_waker".into()),
            Some("item_ultimate_scepter".into()),
            Some("item_octarine_core".into()),
            None,
            None,
            None,
        ];
        let bag: Vec<String> = slots.iter().flatten().cloned().collect();
        let vis: [SocketSlotVisual; 9] = [
            SocketSlotVisual { filled: 2, empty: 0 },
            SocketSlotVisual { filled: 1, empty: 0 },
            SocketSlotVisual { filled: 3, empty: 0 },
            SocketSlotVisual { filled: 2, empty: 1 },
            SocketSlotVisual { filled: 2, empty: 1 },
            SocketSlotVisual { filled: 4, empty: 0 },
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
        ];
        let mk = |k: u8, tier: u8, pure: bool, cursed: bool| ScannedSocketGear {
            socket_k: k,
            tier,
            is_pure_eldritch: pure,
            is_cursed: cursed,
            matched_icon_id: None,
        };
        let det_oracle: [Vec<ScannedSocketGear>; 9] = [
            vec![mk(0, 1, false, true), mk(1, 2, false, true)],
            vec![mk(0, 0, true, true)],
            vec![mk(0, 2, false, false), mk(1, 1, false, false), mk(2, 2, false, false)],
            vec![mk(0, 2, false, false), mk(1, 1, false, false)],
            vec![mk(0, 2, false, false), mk(1, 1, false, false)],
            vec![
                mk(0, 4, false, true),
                mk(1, 1, false, false),
                mk(2, 1, false, false),
                mk(3, 2, false, false),
            ],
            vec![],
            vec![],
            vec![],
        ];
        let rec1 = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            14,
            &slots,
            &bag,
            false,
            false,
            &[],
            &[],
            Some(&vis),
            Some(&det_oracle),
            &[],
            "item_dark_carnival_affix_item_stat_bonus",
            3, // Rare +75%
            "物品属性加成",
            &[],
            &[],
            0.0,
        );
        assert_eq!(rec1.kind, SocketPickerKind::ReplaceSocket);
        assert_eq!(
            rec1.target_slot,
            Some(5),
            "Oracle R14 Rare +75% item_stat_bonus must rank full-socket Octarine Core (slot 5) #1: {rec1:?}"
        );
        assert_eq!(rec1.target_socket_k, Some(1), "Must target lowest clean socket k=1 (T1): {rec1:?}");
        assert_eq!(rec1.tag, SocketHintTag::ReplaceSocket);
        assert_eq!(
            crate::core::i18n::format_socket_hint(crate::core::i18n::Language::ZhCn, &rec1.tag),
            "替换"
        );
        assert_eq!(
            crate::core::i18n::format_socket_hint(crate::core::i18n::Language::EnUs, &rec1.tag),
            "REPLACE"
        );

        // Remove Octarine Core -> Spell Prism (slot 2, replace k=1) must rank #2 ahead of open Wind Waker & Scepter
        let mut slots_no5 = slots.clone();
        slots_no5[5] = None;
        let bag_no5: Vec<String> = slots_no5.iter().flatten().cloned().collect();
        let rec2 = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            14,
            &slots_no5,
            &bag_no5,
            false,
            false,
            &[],
            &[],
            Some(&vis),
            Some(&det_oracle),
            &[],
            "item_dark_carnival_affix_item_stat_bonus",
            3,
            "物品属性加成",
            &[],
            &[],
            0.0,
        );
        assert_eq!(rec2.kind, SocketPickerKind::ReplaceSocket);
        assert_eq!(
            rec2.target_slot,
            Some(2),
            "Without Octarine Core, full-socket Spell Prism (slot 2) must rank #2 ahead of open Wind Waker & Scepter: {rec2:?}"
        );
        assert_eq!(rec2.target_socket_k, Some(1));

        // Remove both Octarine & Spell Prism -> open Wind Waker (slot 3) must beat open Scepter (slot 4)
        let mut slots_no52 = slots_no5.clone();
        slots_no52[2] = None;
        let bag_no52: Vec<String> = slots_no52.iter().flatten().cloned().collect();
        let rec3 = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            14,
            &slots_no52,
            &bag_no52,
            false,
            false,
            &[],
            &[],
            Some(&vis),
            Some(&det_oracle),
            &[],
            "item_dark_carnival_affix_item_stat_bonus",
            3,
            "物品属性加成",
            &[],
            &[],
            0.0,
        );
        assert_eq!(rec3.kind, SocketPickerKind::BestItem);
        assert_eq!(
            rec3.target_slot,
            Some(3),
            "Wind Waker (slot 3) must outrank Scepter (slot 4) for Magic-classified Oracle: {rec3:?}"
        );

        // 3. Endgame all-6-full fallback for non-host-bound generic T3 augment:
        //    replaces lowest clean T1 socket instead of emitting NoEmptySocket.
        let mut vis_all_full = vis;
        vis_all_full[3].empty = 0;
        vis_all_full[4].empty = 0;
        let rec_all_full = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            14,
            &slots,
            &bag,
            false,
            false,
            &[],
            &[],
            Some(&vis_all_full),
            Some(&det_oracle),
            &[],
            "item_dark_carnival_affix_oracle_purifying_flames_dc_AbilityCooldown_AbilityManaCost",
            3, // Rare > T1 clean socket
            "涤罪之焰冷却",
            &[],
            &[],
            0.0,
        );
        assert_eq!(
            rec_all_full.kind,
            SocketPickerKind::ReplaceSocket,
            "When all 6 items are full and incoming tier (3) > min clean tier (1), must emit ReplaceSocket instead of NoEmptySocket: {rec_all_full:?}"
        );
        assert!(rec_all_full.target_socket_k.is_some());
    }

    #[test]
    fn v076_socket_scanner_four_pixel_calibrations() {
        let w = 1920i32;
        let h = 1080i32;
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        let place = Place::of(PixelRect::new(0, 0, w, h));

        let set_px = |buf: &mut [u8], x: i32, y: i32, r: u8, g: u8, b: u8| {
            if x >= 0 && x < w && y >= 0 && y < h {
                let idx = ((y * w + x) * 4) as usize;
                buf[idx] = r;
                buf[idx + 1] = g;
                buf[idx + 2] = b;
                buf[idx + 3] = 255;
            }
        };

        // Fill all 9 cells with realistic modal card background (row 0..1 RGB 27, row 2 RGB 19)
        for slot_idx in 0..9 {
            let nr = socket_picker_cell_rect(&place, slot_idx);
            let x0 = (nr.x as f64 * w as f64).round() as i32;
            let y0 = (nr.y as f64 * h as f64).round() as i32;
            let x1 = ((nr.x + nr.w) as f64 * w as f64).round() as i32;
            let y1 = ((nr.y + nr.h) as f64 * h as f64).round() as i32;
            let bg = if slot_idx >= 6 { 19u8 } else { 27u8 };
            for yy in y0..y1 {
                for xx in x0..x1 {
                    set_px(&mut rgba, xx, yy, bg, bg, bg);
                }
            }
        }

        let draw_gear = |buf: &mut [u8],
                         slot_idx: usize,
                         k: usize,
                         rim_rgb: (u8, u8, u8),
                         inner_rgb: (u8, u8, u8),
                         tl_rgb: Option<(u8, u8, u8)>,
                         rim_r_max: f64| {
            let gr = socket_picker_gear_rect(&place, slot_idx, k);
            let cx = (gr.x as f64 + gr.w as f64 * 0.5) * w as f64;
            let cy = (gr.y as f64 + gr.h as f64 * 0.5) * h as f64;
            let rx = gr.w as f64 * w as f64 * 0.5;
            let ry = gr.h as f64 * h as f64 * 0.5;
            for yy in (cy - ry * 1.15).floor() as i32..=(cy + ry * 1.15).ceil() as i32 {
                let ny = (yy as f64 - cy) / ry;
                for xx in (cx - rx * 1.15).floor() as i32..=(cx + rx * 1.15).ceil() as i32 {
                    let nx = (xx as f64 - cx) / rx;
                    let d = (nx * nx + ny * ny).sqrt();
                    if d <= 0.65 {
                        set_px(buf, xx, yy, inner_rgb.0, inner_rgb.1, inner_rgb.2);
                    } else if d <= rim_r_max {
                        set_px(buf, xx, yy, rim_rgb.0, rim_rgb.1, rim_rgb.2);
                    }
                    if let Some(tl) = tl_rgb {
                        if (-0.85..=-0.10).contains(&nx) && (-0.95..=-0.15).contains(&ny) {
                            set_px(buf, xx, yy, tl.0, tl.1, tl.2);
                        }
                    }
                }
            }
        };

        let draw_empty_hole = |buf: &mut [u8], slot_idx: usize, k: usize| {
            let gr = socket_picker_gear_rect(&place, slot_idx, k);
            let cx = (gr.x as f64 + gr.w as f64 * 0.5) * w as f64;
            let cy = (gr.y as f64 + gr.h as f64 * 0.5) * h as f64;
            let rx = gr.w as f64 * w as f64 * 0.5;
            let ry = gr.h as f64 * h as f64 * 0.5;
            for yy in (cy - ry).floor() as i32..=(cy + ry).ceil() as i32 {
                let ny = (yy as f64 - cy) / ry;
                for xx in (cx - rx).floor() as i32..=(cx + rx).ceil() as i32 {
                    let nx = (xx as f64 - cx) / rx;
                    if nx * nx + ny * ny <= 0.85 {
                        set_px(buf, xx, yy, 8, 8, 8);
                    }
                }
            }
        };

        // Case D1 (slot 0): dark cursed T3 purple gear (`k=0`) with ~27% filled pixels + empty `k=1`
        // Inner disc mostly dark (35, 35, 35) with small bright patch so filled_frac ~ 0.25, mean_lum ~ 42
        draw_gear(&mut rgba, 0, 0, (120, 50, 95), (38, 38, 38), Some((185, 35, 35)), 1.0);
        // Add a small bright center strip to simulate dark inner icon (~26% filled)
        {
            let gr = socket_picker_gear_rect(&place, 0, 0);
            let cx = (gr.x as f64 + gr.w as f64 * 0.5) * w as f64;
            let cy = (gr.y as f64 + gr.h as f64 * 0.5) * h as f64;
            let rx = gr.w as f64 * w as f64 * 0.5;
            let ry = gr.h as f64 * h as f64 * 0.5;
            for yy in (cy - ry * 0.25) as i32..=(cy + ry * 0.25) as i32 {
                for xx in (cx - rx * 0.35) as i32..=(cx + rx * 0.35) as i32 {
                    set_px(&mut rgba, xx, yy, 70, 55, 75);
                }
            }
        }
        draw_empty_hole(&mut rgba, 0, 1);

        // Case D2 (slot 1): pure Eldritch red eye at `k=1` flanked by bright green gears at `k=0` and `k=2`
        draw_gear(&mut rgba, 1, 0, (68, 175, 40), (90, 90, 90), None, 1.12);
        draw_gear(&mut rgba, 1, 1, (35, 25, 30), (190, 35, 35), None, 0.95);
        draw_gear(&mut rgba, 1, 2, (68, 175, 40), (90, 90, 90), None, 1.12);

        // Case D3 (slot 2): clean T4 Legendary orange gear with orange teeth [193, 138, 60] in top-left
        draw_gear(&mut rgba, 2, 0, (193, 138, 60), (110, 110, 110), Some((193, 138, 60)), 1.0);

        // Case D4 (slot 6 & 7): desaturated greyscale backpack row
        // slot 6 k=0: greyscale filled socket (must NOT be clean overwritable T1)
        draw_gear(&mut rgba, 6, 0, (82, 80, 80), (95, 95, 95), None, 1.0);
        // slot 7 k=0: empty dark hole in backpack (must still scan as empty == 1)
        draw_empty_hole(&mut rgba, 7, 0);

        let shot = Shot::from_rgba_scaled(w as u32, h as u32, &rgba, 0);
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway_data.json");
        let (summary, detailed) = scan_socket_picker_detailed(&shot, &place, &db, "", &[]);

        // D1: slot 0 must detect both k=0 (filled, T3 cursed) and k=1 (empty) without premature break
        assert_eq!(summary[0].filled, 1, "D1 slot0 filled: {:?}", summary[0]);
        assert_eq!(summary[0].empty, 1, "D1 slot0 empty: {:?}", summary[0]);
        assert_eq!(detailed[0].len(), 1);
        assert!(detailed[0][0].tier == 3 && detailed[0][0].is_cursed, "D1 k0: {:?}", detailed[0][0]);

        // D2: slot 1 k=1 must stay pure_eldritch despite adjacent green gears at k=0 and k=2
        assert_eq!(detailed[1].len(), 3);
        assert!(
            detailed[1][1].is_pure_eldritch && detailed[1][1].tier == 0,
            "D2 middle pure Eldritch must resist green flank bleed: {:?}",
            detailed[1][1]
        );

        // D3: slot 2 k=0 clean T4 orange [193, 138, 60] in top-left must NOT false-positive as cursed
        assert_eq!(detailed[2].len(), 1);
        assert_eq!(detailed[2][0].tier, 4, "D3 tier: {:?}", detailed[2][0]);
        assert!(
            !detailed[2][0].is_cursed,
            "D3 clean T4 orange teeth must NOT trigger is_cursed: {:?}",
            detailed[2][0]
        );

        // D4: slot 6 desaturated filled backpack socket must NOT be clean overwritable T1;
        //     slot 7 empty backpack socket must remain empty == 1.
        assert_eq!(summary[6].filled, 1);
        assert_eq!(detailed[6].len(), 1);
        assert!(
            detailed[6][0].is_pure_eldritch || detailed[6][0].is_cursed,
            "D4 desaturated backpack filled socket must be non-overwritable: {:?}",
            detailed[6][0]
        );
        assert_eq!(summary[7].filled, 0);
        assert_eq!(summary[7].empty, 1, "D4 empty backpack hole must still scan as empty=1");
    }
}
