//! Backstage special-visitor `CHOOSE AN ITEM` 3×3 item-picker sub-modal detector & EV recommender
//! covering **Ditto** (Augment Duplicator), **Smitty** (Augment Tuner), **Recycleseus** (Scrap Item),
//! and **Rubick** (Offer Idle Item).
//!
//! Geometry calibrated 1px-accurate on live 4K (`3836×2156`) capture (`0-image.png`):
//! - Left black inner frame: `[0.44656, 0.36596, 0.58603, 0.59647]`
//! - Title `CHOOSE AN ITEM` / `选择一件物品` / `选择物品`: `y ∈ [0.37, 0.405]`
//! - Bottom gold cost (e.g. `1,600`): `[0.494, 0.615, 0.540, 0.629]`
//! - 3×3 item grid (Row 0–1 main 6 slots, Row 2 backpack 3 slots):
//!   - `COL_X = [0.45777, 0.49844, 0.53910]`, `CELL_W = 0.03650`
//!   - `ROW_Y = [0.41095, 0.46475, 0.53061]`, `CELL_H = 0.04638`
//! - Right `LEAVE` card: `[0.58785, 0.31169, 0.71194, 0.64703]`
//! - Left visitor title (`x ∈ [0.28, 0.44], y ∈ [0.28, 0.40]`):
//!   `DITTO`, `RECYCLESEUS`, `SMITTY`, `RUBICK` (EN + ZH).

use crate::core::midway::data::{ItemCategory, MidwayDb};
use crate::core::midway::mom::read::Line;
use crate::core::midway::mom_icons::match_item_icon_in_rect;
use crate::core::midway::mom_place::{PixelRect, Place, Shot};
use crate::core::midway::pregame::mid_norm_rect;
use crate::core::midway::recommend::RecommendationBoard;
use crate::core::midway::shop::NormRect;
use crate::core::midway::OwnAug;

pub const VISITOR_GRID_COL_X: [f64; 3] = [0.45777, 0.49844, 0.53910];
pub const VISITOR_GRID_CELL_W: f64 = 0.03650;
pub const VISITOR_GRID_ROW_Y: [f64; 3] = [0.41095, 0.46475, 0.53061];
pub const VISITOR_GRID_CELL_H: f64 = 0.04638;

pub const VISITOR_LEAVE_X: f64 = 0.58785;
pub const VISITOR_LEAVE_Y: f64 = 0.31169;
pub const VISITOR_LEAVE_W: f64 = 0.71194 - 0.58785;
pub const VISITOR_LEAVE_H: f64 = 0.64703 - 0.31169;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VisitorItemModalKind {
    Ditto,
    Smitty,
    Recycleseus,
    Rubick,
}

impl VisitorItemModalKind {
    pub fn from_npc_name(npc: &str) -> Option<Self> {
        let low = npc.to_ascii_lowercase();
        if low.contains("ditto") || low.contains("duplicator") || npc.contains("强化复制") || npc.contains("迪托") || npc.contains("迪图") {
            Some(Self::Ditto)
        } else if low.contains("smitty") || low.contains("augmenttuner") || low.contains("tuner") || npc.contains("强化调校") || npc.contains("史密蒂") {
            Some(Self::Smitty)
        } else if low.contains("recycleseus") || low.contains("scrappy") || npc.contains("回收") || npc.contains("拆解") || npc.contains("废品") {
            Some(Self::Recycleseus)
        } else if low.contains("rubick") || npc.contains("拉比克") {
            Some(Self::Rubick)
        } else {
            None
        }
    }
}

/// Visual scan of one cell (`0..9`) inside the visitor `CHOOSE AN ITEM` 3×3 grid.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VisitorItemCellScan {
    pub slot_idx: usize,
    pub has_item_visual: bool,
    pub visual_item_id: Option<String>,
    pub filled_gears: u8,
    pub empty_sockets: u8,
    /// Highest rarity tier among bottom-left honeycomb hexagons:
    /// `0=none, 1=common(green/white), 2=uncommon(blue), 3=rare(magenta), 4=legendary(gold/orange)`.
    pub highest_tier: u8,
    /// Sum of tier weights (`T1=1, T2=2, T3=4, T4=6`) across all filled hexagons.
    pub tier_weight_sum: u16,
    pub has_curse: bool,
}

/// Raw per-frame scan result attached to `MomFrameAnalysis`.
#[derive(Debug, Clone, PartialEq)]
pub struct RawVisitorItemPickerScan {
    /// Visitor identity detected from left header (`None` if occluded -> session falls back to `last_visitor_npc`).
    pub kind: Option<VisitorItemModalKind>,
    /// Gold cost parsed from the bottom price tag (e.g. `Some(1600)` for Ditto).
    pub cost_gold: Option<i32>,
    pub frame_rect: PixelRect,
    pub cells: [VisitorItemCellScan; 9],
    pub tooltip_occluded_slots: [bool; 9],
}

/// One highlighted cell in the resolved `VisitorItemPickerOverlay`.
#[derive(Debug, Clone, PartialEq)]
pub struct VisitorItemPickMark {
    /// `1` = primary recommendation (`#1`), `2` = secondary alternative (`#2`).
    pub rank: u8,
    pub slot_idx: usize,
    pub item_id: String,
    pub rect: NormRect,
    pub tooltip_occluded: bool,
}

/// Resolved overlay state for Window 1 rendering.
#[derive(Debug, Clone, PartialEq)]
pub struct VisitorItemPickerOverlay {
    pub kind: VisitorItemModalKind,
    pub recommend_leave: bool,
    pub leave_rect: NormRect,
    pub picks: Vec<VisitorItemPickMark>,
}

/// Screen-normalized rect of cell `slot_index` (`0..9`) inside the `CHOOSE AN ITEM` 3×3 grid.
pub fn visitor_item_cell_rect(place: &Place, slot_index: usize) -> NormRect {
    let idx = slot_index.min(8);
    let row = idx / 3;
    let col = idx % 3;
    mid_norm_rect(
        place,
        VISITOR_GRID_COL_X[col],
        VISITOR_GRID_ROW_Y[row],
        VISITOR_GRID_CELL_W,
        VISITOR_GRID_CELL_H,
    )
}

/// Screen-normalized rect of the right-hand `LEAVE` card on the visitor `CHOOSE AN ITEM` modal.
pub fn visitor_item_leave_rect(place: &Place) -> NormRect {
    mid_norm_rect(
        place,
        VISITOR_LEAVE_X,
        VISITOR_LEAVE_Y,
        VISITOR_LEAVE_W,
        VISITOR_LEAVE_H,
    )
}

/// Detect whether the backstage visitor `CHOOSE AN ITEM` 3×3 sub-modal is open from OCR lines.
/// Returns `Some((detected_kind_opt, parsed_cost_opt))`.
pub fn detect_visitor_item_picker_modal(
    lines: &[Line],
) -> Option<(Option<VisitorItemModalKind>, Option<i32>)> {
    let has_title = lines.iter().any(|l| {
        if !(0.42..=0.61).contains(&l.x) || !(0.34..=0.435).contains(&l.y) {
            return false;
        }
        let raw = l.raw.trim();
        let low = l.s.to_ascii_lowercase();
        let compact: String = low.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        raw.contains("选择一件物品")
            || raw.contains("选择物品")
            || raw.contains("選擇一件物品")
            || raw.contains("選擇物品")
            || low.contains("choose an item")
            || low.contains("choose item")
            || compact.contains("chooseanitem")
            || compact.contains("ch00seanitem")
            || compact.contains("chooseanltem")
    });
    if !has_title {
        return None;
    }

    // Detect left visitor identity header (`x ∈ [0.24, 0.45], y ∈ [0.26, 0.42]`).
    let mut detected_kind = None;
    for l in lines {
        if (0.24..=0.45).contains(&l.x) && (0.26..=0.43).contains(&l.y) {
            if let Some(k) = VisitorItemModalKind::from_npc_name(&l.raw)
                .or_else(|| VisitorItemModalKind::from_npc_name(&l.s))
            {
                detected_kind = Some(k);
                break;
            }
        }
    }

    // Parse optional bottom gold cost (`x ∈ [0.46, 0.58], y ∈ [0.59, 0.65]`).
    let mut cost_gold = None;
    for l in lines {
        if (0.46..=0.58).contains(&l.x) && (0.59..=0.655).contains(&l.y) {
            let digits: String = l.raw.chars().filter(|c| c.is_ascii_digit()).collect();
            if let Ok(v) = digits.parse::<i32>() {
                if (100..=20000).contains(&v) {
                    cost_gold = Some(v);
                    break;
                }
            }
        }
    }

    Some((detected_kind, cost_gold))
}

/// Classify a single honeycomb socket hexagon sample `(r, g, b)` inside a `CHOOSE AN ITEM` cell.
/// Returns `Some((is_filled, tier, is_curse))`:
/// - Empty dark gray hexagon: `Some((false, 0, false))`
/// - Filled colored hexagon: `Some((true, tier 1..=4, is_curse))`
/// - Background / item art (not a hexagon): `None`
#[inline]
fn classify_honeycomb_hex(r: f32, g: f32, b: f32, spread: f32) -> Option<(bool, u8, bool)> {
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let sat = max_c - min_c;

    // Legendary Gold / Orange (e.g. RGB(255, 149, 0))
    if r >= 200.0 && (110.0..=225.0).contains(&g) && b <= 65.0 && sat >= 140.0 {
        return Some((true, 4, false));
    }
    // Rare Magenta / Purple (e.g. RGB(255, 0, 255))
    if r >= 170.0 && b >= 170.0 && g <= 95.0 && sat >= 110.0 {
        return Some((true, 3, false));
    }
    // Uncommon Blue (e.g. RGB(0, 120, 255))
    if b >= 175.0 && r <= 95.0 && g <= 175.0 && sat >= 100.0 {
        return Some((true, 2, false));
    }
    // Common Green (e.g. RGB(0, 255, 18))
    if g >= 185.0 && r <= 95.0 && b <= 95.0 && sat >= 110.0 {
        return Some((true, 1, false));
    }
    // Eldritch Red Curse
    if r >= 190.0 && g <= 70.0 && b <= 70.0 && sat >= 120.0 {
        return Some((true, 1, true));
    }
    // Pale pink / white Basic/Souvenir hexagon (uniform bright center inside dark hex rim)
    if r >= 185.0 && g >= 160.0 && b >= 160.0 && (r - b).abs() <= 45.0 && spread <= 12.0 {
        return Some((true, 1, false));
    }
    // Empty dark gray hexagon (exact RGB ~(41, 41, 41), very low spatial variance)
    if (32.0..=52.0).contains(&r)
        && (32.0..=52.0).contains(&g)
        && (32.0..=52.0).contains(&b)
        && sat <= 8.0
        && spread <= 4.5
    {
        return Some((false, 0, false));
    }
    None
}

/// Scan all 9 cells of the visitor `CHOOSE AN ITEM` 3×3 grid for item presence,
/// icon-matched fallback IDs, and bottom-left honeycomb augment hexagons.
pub fn scan_visitor_item_picker_cells(shot: &Shot, place: &Place) -> [VisitorItemCellScan; 9] {
    std::array::from_fn(|slot_idx| {
        let rect = visitor_item_cell_rect(place, slot_idx);
        let x0 = (rect.x as f64 * shot.w as f64).round() as i32;
        let y0 = (rect.y as f64 * shot.h as f64).round() as i32;
        let cw = (rect.w as f64 * shot.w as f64).round().max(1.0) as i32;
        let ch = (rect.h as f64 * shot.h as f64).round().max(1.0) as i32;

        // 1. Visual occupancy check (mean & std of luminance across inner cell)
        let mut sum = 0.0f64;
        let mut sum_sq = 0.0f64;
        let mut cnt = 0usize;
        for gy in 1..9 {
            for gx in 1..9 {
                let (r, g, b) = shot.px(x0 + (cw * gx) / 10, y0 + (ch * gy) / 10);
                let lum = 0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64;
                sum += lum;
                sum_sq += lum * lum;
                cnt += 1;
            }
        }
        let mean = if cnt > 0 { sum / cnt as f64 } else { 0.0 };
        let var = if cnt > 0 {
            (sum_sq / cnt as f64 - mean * mean).max(0.0)
        } else {
            0.0
        };
        let std_lum = var.sqrt();
        let has_item_visual = std_lum >= 14.0 && mean >= 22.0;

        if !has_item_visual {
            return VisitorItemCellScan {
                slot_idx,
                has_item_visual: false,
                ..Default::default()
            };
        }

        // 2. Fallback item icon match (used only if GSI item_slots is unavailable)
        let visual_item_id = match_item_icon_in_rect(shot, x0 as f64, y0 as f64, cw as f64, ch as f64);

        // 3. Scan bottom-left staggered honeycomb hexagons (`k = 0..7`):
        //    Even k: u = 0.095, Odd k: u = 0.185; v = 0.88 - k * 0.08.
        let mut filled_gears = 0u8;
        let mut empty_sockets = 0u8;
        let mut highest_tier = 0u8;
        let mut tier_weight_sum = 0u16;
        let mut has_curse = false;

        for k in 0..7usize {
            let u = if k % 2 == 0 { 0.095 } else { 0.185 };
            let v = 0.88 - k as f64 * 0.08;
            let cx = x0 + (u * cw as f64).round() as i32;
            let cy = y0 + (v * ch as f64).round() as i32;

            // Sample 5-point cross inside the hexagon interior to measure mean color & uniformity
            let pts = [
                shot.px(cx, cy),
                shot.px(cx - 1, cy),
                shot.px(cx + 1, cy),
                shot.px(cx, cy - 1),
                shot.px(cx, cy + 1),
            ];
            let mr = pts.iter().map(|p| p.0).sum::<f32>() / 5.0;
            let mg = pts.iter().map(|p| p.1).sum::<f32>() / 5.0;
            let mb = pts.iter().map(|p| p.2).sum::<f32>() / 5.0;
            let spread = pts
                .iter()
                .map(|p| (p.0 - mr).abs().max((p.1 - mg).abs()).max((p.2 - mb).abs()))
                .fold(0.0f32, f32::max);

            if let Some((is_filled, tier, is_curse)) = classify_honeycomb_hex(mr, mg, mb, spread) {
                if is_filled {
                    filled_gears = filled_gears.saturating_add(1);
                    if tier > highest_tier {
                        highest_tier = tier;
                    }
                    let w: u16 = match tier {
                        4 => 6,
                        3 => 4,
                        2 => 2,
                        _ => 1,
                    };
                    tier_weight_sum = tier_weight_sum.saturating_add(w);
                    if is_curse {
                        has_curse = true;
                    }
                } else {
                    empty_sockets = empty_sockets.saturating_add(1);
                }
            }
        }

        VisitorItemCellScan {
            slot_idx,
            has_item_visual: true,
            visual_item_id,
            filled_gears,
            empty_sockets,
            highest_tier,
            tier_weight_sum,
            has_curse,
        }
    })
}

/// Resolve the recommended cell(s) or `LEAVE` decision for a visitor `CHOOSE AN ITEM` 3×3 modal.
#[allow(clippy::too_many_arguments)]
pub fn resolve_visitor_item_picker_overlay(
    place: &Place,
    db: &MidwayDb,
    board: &RecommendationBoard,
    scan: &RawVisitorItemPickerScan,
    kind: VisitorItemModalKind,
    item_slots: &[Option<String>; 9],
    gold: i32,
    owned_augs: &[OwnAug],
) -> VisitorItemPickerOverlay {
    let leave_rect = visitor_item_leave_rect(place);
    let active_kit_ids: std::collections::HashSet<&str> = board
        .active_kit()
        .map(|k| k.slots.iter().map(|s| s.item_id.as_str()).collect())
        .unwrap_or_default();
    let core_ids: std::collections::HashSet<&str> =
        board.core.iter().map(|r| r.item_id.as_str()).collect();

    // Ditto hard gold gate (default 1600g)
    if kind == VisitorItemModalKind::Ditto {
        let ditto_cost = scan.cost_gold.unwrap_or(1600);
        if gold < ditto_cost {
            return VisitorItemPickerOverlay {
                kind,
                recommend_leave: true,
                leave_rect,
                picks: Vec::new(),
            };
        }
    }

    struct ScoredCell {
        slot_idx: usize,
        item_id: String,
        score: f32,
        filled_gears: u8,
        highest_tier: u8,
        is_active_kit: bool,
        item_cost: i32,
    }

    let mut cands: Vec<ScoredCell> = Vec::new();
    for idx in 0..9 {
        let cell = &scan.cells[idx];
        let gsi_id = item_slots[idx].as_deref();
        let occupied = gsi_id.is_some() || cell.has_item_visual;
        if !occupied {
            continue;
        }
        let item_id = gsi_id
            .map(|s| s.to_string())
            .or_else(|| cell.visual_item_id.clone())
            .unwrap_or_else(|| format!("slot_{idx}"));
        let item_meta = db.item(&item_id);
        let item_cost = item_meta.map(|i| i.cost).unwrap_or(0);
        let is_antique = item_meta.is_some_and(|i| i.category == ItemCategory::Antique);
        let is_active_kit = active_kit_ids.contains(item_id.as_str());
        let is_core = is_active_kit || core_ids.contains(item_id.as_str());
        let is_backpack = idx >= 6;

        // Combine visual honeycomb scan with tracked `OwnAug` data (for same host item)
        let tracked_for_item: Vec<&OwnAug> = owned_augs
            .iter()
            .filter(|a| a.on.as_deref() == Some(item_id.as_str()))
            .collect();
        let tracked_count = tracked_for_item.len() as u8;
        let tracked_max_tier = tracked_for_item
            .iter()
            .map(|a| (a.tier + 1).min(4) as u8)
            .max()
            .unwrap_or(0);
        let tracked_weight: u16 = tracked_for_item
            .iter()
            .map(|a| match a.tier {
                3.. => 6u16,
                2 => 4,
                1 => 2,
                _ => 1,
            })
            .sum();

        let filled_gears = cell.filled_gears.max(tracked_count);
        let highest_tier = cell.highest_tier.max(tracked_max_tier);
        let tier_weight_sum = cell.tier_weight_sum.max(tracked_weight);
        let has_curse = cell.has_curse;

        let score_opt: Option<f32> = match kind {
            VisitorItemModalKind::Ditto => {
                if filled_gears == 0 {
                    None
                } else {
                    let tier_pts = tier_weight_sum as f32 * 1.15
                        + match highest_tier {
                            4 => 4.5,
                            3 => 2.4,
                            2 => 0.8,
                            _ => 0.0,
                        };
                    let host_pts = if is_active_kit {
                        3.5
                    } else if is_core || item_cost >= 3500 {
                        2.0
                    } else if item_cost >= 2000 {
                        0.6
                    } else {
                        -0.8
                    };
                    let slot_pts = if is_backpack { -1.8 } else { 0.4 };
                    let curse_pts = if has_curse { -2.0 } else { 0.0 };
                    Some(tier_pts + host_pts + slot_pts + curse_pts)
                }
            }
            VisitorItemModalKind::Smitty => {
                if filled_gears == 0 {
                    None
                } else {
                    let avg_w = tier_weight_sum as f32 / (filled_gears.max(1) as f32);
                    // Already high-tier uncursed sockets -> skip tuning so we don't downgrade them
                    if !has_curse && highest_tier >= 3 && avg_w >= 3.5 {
                        None
                    } else {
                        let host_pts = if is_active_kit {
                            4.5
                        } else if is_core || item_cost >= 3500 {
                            2.8
                        } else {
                            0.4
                        };
                        let weak_pts = (4.5 - avg_w).max(0.0) * 1.6
                            + if has_curse { 4.5 } else { 0.0 }
                            + (filled_gears.min(4) as f32) * 0.5;
                        Some(host_pts + weak_pts)
                    }
                }
            }
            VisitorItemModalKind::Recycleseus => {
                // Never sacrifice active-kit, core/high-cost (>= 3000g), or antique items
                if is_active_kit
                    || is_antique
                    || item_cost >= 3000
                    || (is_core && item_cost >= 2400)
                    || filled_gears == 0
                {
                    None
                } else {
                    let bp_pts = if is_backpack { 4.5 } else { 0.5 };
                    let low_cost_pts = ((3000 - item_cost).max(0) as f32) / 600.0;
                    let salvage_pts = (filled_gears.min(5) as f32) * 1.2;
                    Some(bp_pts + low_cost_pts + salvage_pts)
                }
            }
            VisitorItemModalKind::Rubick => {
                // Never give active-kit, core/high-cost, or antique items
                if is_active_kit
                    || is_antique
                    || item_cost >= 2800
                    || (is_core && item_cost >= 2200)
                    || (!is_backpack && item_cost >= 2600)
                {
                    None
                } else {
                    let bp_pts = if is_backpack { 5.0 } else { 1.0 };
                    let cheap_pts = ((3000 - item_cost).max(0) as f32) / 500.0;
                    let socket_penalty = (tier_weight_sum as f32) * 0.4;
                    Some(bp_pts + cheap_pts - socket_penalty)
                }
            }
        };

        if let Some(score) = score_opt {
            cands.push(ScoredCell {
                slot_idx: idx,
                item_id,
                score,
                filled_gears,
                highest_tier,
                is_active_kit,
                item_cost,
            });
        }
    }

    cands.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.slot_idx.cmp(&b.slot_idx))
    });

    // Ditto anti-waste guard: don't spend 1600g duplicating a single T1 white/green on cheap non-core trash
    if kind == VisitorItemModalKind::Ditto {
        if let Some(top) = cands.first() {
            if top.highest_tier <= 1
                && top.filled_gears <= 1
                && !top.is_active_kit
                && top.item_cost < 2400
            {
                return VisitorItemPickerOverlay {
                    kind,
                    recommend_leave: true,
                    leave_rect,
                    picks: Vec::new(),
                };
            }
        }
    }

    if cands.is_empty() {
        return VisitorItemPickerOverlay {
            kind,
            recommend_leave: true,
            leave_rect,
            picks: Vec::new(),
        };
    }

    let mut picks = Vec::new();
    let top = &cands[0];
    picks.push(VisitorItemPickMark {
        rank: 1,
        slot_idx: top.slot_idx,
        item_id: top.item_id.clone(),
        rect: visitor_item_cell_rect(place, top.slot_idx),
        tooltip_occluded: scan.tooltip_occluded_slots[top.slot_idx],
    });

    // Optional `#2` runner-up for Ditto when a second meaningfully socketed item exists
    if kind == VisitorItemModalKind::Ditto {
        if let Some(alt) = cands.get(1) {
            if alt.filled_gears >= 1 && alt.score >= 3.0 {
                picks.push(VisitorItemPickMark {
                    rank: 2,
                    slot_idx: alt.slot_idx,
                    item_id: alt.item_id.clone(),
                    rect: visitor_item_cell_rect(place, alt.slot_idx),
                    tooltip_occluded: scan.tooltip_occluded_slots[alt.slot_idx],
                });
            }
        }
    }

    VisitorItemPickerOverlay {
        kind,
        recommend_leave: false,
        leave_rect,
        picks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::mom_engine::{MidwayCaptureCtx, MomFrameAnalysis, MomVisionEngine};
    use crate::core::midway::MidwaySession;

    fn test_db() -> MidwayDb {
        MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway_data.json")
    }

    fn mk_line(raw: &str, x: f64, y: f64) -> Line {
        Line {
            x,
            y,
            w: 0.10,
            h: 0.02,
            s: raw.to_ascii_lowercase(),
            raw: raw.to_string(),
        }
    }

    #[test]
    fn detect_visitor_choose_an_item_en_and_zh() {
        let lines_en = vec![
            mk_line("DITTO", 0.34, 0.32),
            mk_line("Augment Duplicator", 0.33, 0.35),
            mk_line("CHOOSE AN ITEM", 0.48, 0.385),
            mk_line("1,600", 0.50, 0.62),
        ];
        let got = detect_visitor_item_picker_modal(&lines_en);
        assert_eq!(got, Some((Some(VisitorItemModalKind::Ditto), Some(1600))));

        let lines_zh = vec![
            mk_line("强化调校师 史密蒂", 0.33, 0.33),
            mk_line("选择一件物品", 0.49, 0.39),
        ];
        let got_zh = detect_visitor_item_picker_modal(&lines_zh);
        assert_eq!(got_zh, Some((Some(VisitorItemModalKind::Smitty), None)));

        let lines_rec = vec![
            mk_line("RECYCLESEUS", 0.33, 0.33),
            mk_line("CHOOSE AN ITEM", 0.48, 0.39),
        ];
        assert_eq!(
            detect_visitor_item_picker_modal(&lines_rec),
            Some((Some(VisitorItemModalKind::Recycleseus), None))
        );
    }

    #[test]
    fn visitor_ev_ditto_smitty_recycleseus_rubick_and_leave_gates() {
        let db = test_db();
        let mut sess = MidwaySession::new(&db, Default::default(), false);
        sess.select_hero(&db, "npc_dota_hero_keeper_of_the_light");
        let place = Place::of(PixelRect::new(0, 0, 3836, 2156));

        let mut cells: [VisitorItemCellScan; 9] = std::array::from_fn(|i| VisitorItemCellScan {
            slot_idx: i,
            ..Default::default()
        });
        // Slot 0: Boots of Bearing (active kit) with 2x Legendary T4 + 2x Rare T3 + 1x Common T1
        cells[0] = VisitorItemCellScan {
            slot_idx: 0,
            has_item_visual: true,
            visual_item_id: Some("item_boots_of_bearing".into()),
            filled_gears: 5,
            empty_sockets: 2,
            highest_tier: 4,
            tier_weight_sum: 21,
            has_curse: false,
        };
        // Slot 1: Wind Waker (active kit) with 1x Common T1
        cells[1] = VisitorItemCellScan {
            slot_idx: 1,
            has_item_visual: true,
            visual_item_id: Some("item_wind_waker".into()),
            filled_gears: 1,
            empty_sockets: 3,
            highest_tier: 1,
            tier_weight_sum: 1,
            has_curse: false,
        };
        // Slot 6 (backpack): cheap off-build Bracer with 1x T1 socket
        cells[6] = VisitorItemCellScan {
            slot_idx: 6,
            has_item_visual: true,
            visual_item_id: Some("item_bracer".into()),
            filled_gears: 1,
            empty_sockets: 0,
            highest_tier: 1,
            tier_weight_sum: 1,
            has_curse: false,
        };

        let slots: [Option<String>; 9] = [
            Some("item_boots_of_bearing".into()),
            Some("item_wind_waker".into()),
            None,
            None,
            None,
            None,
            Some("item_bracer".into()),
            None,
            None,
        ];
        let scan = RawVisitorItemPickerScan {
            kind: Some(VisitorItemModalKind::Ditto),
            cost_gold: Some(1600),
            frame_rect: PixelRect::new(0, 0, 3836, 2156),
            cells: cells.clone(),
            tooltip_occluded_slots: [false; 9],
        };

        // 1. Ditto with 3615g -> picks Slot 0 as #1
        let ov_ditto = resolve_visitor_item_picker_overlay(
            &place,
            &db,
            &sess.board,
            &scan,
            VisitorItemModalKind::Ditto,
            &slots,
            3615,
            &[],
        );
        assert!(!ov_ditto.recommend_leave);
        assert_eq!(ov_ditto.picks[0].slot_idx, 0);
        assert_eq!(ov_ditto.picks[0].rank, 1);

        // 2. Ditto with < 1600g -> recommends LEAVE
        let ov_broke = resolve_visitor_item_picker_overlay(
            &place,
            &db,
            &sess.board,
            &scan,
            VisitorItemModalKind::Ditto,
            &slots,
            1200,
            &[],
        );
        assert!(ov_broke.recommend_leave);
        assert!(ov_broke.picks.is_empty());

        // 3. Smitty -> skips Slot 0 (already T4/T3!) and recommends tuning Slot 1 (core with weak T1)
        let ov_smitty = resolve_visitor_item_picker_overlay(
            &place,
            &db,
            &sess.board,
            &scan,
            VisitorItemModalKind::Smitty,
            &slots,
            3615,
            &[],
        );
        assert!(!ov_smitty.recommend_leave);
        assert_eq!(ov_smitty.picks[0].slot_idx, 1);

        // 4. Recycleseus -> protects active-kit Slots 0 & 1, recommends backpack Slot 6 (Bracer)
        let ov_rec = resolve_visitor_item_picker_overlay(
            &place,
            &db,
            &sess.board,
            &scan,
            VisitorItemModalKind::Recycleseus,
            &slots,
            3615,
            &[],
        );
        assert!(!ov_rec.recommend_leave);
        assert_eq!(ov_rec.picks[0].slot_idx, 6);

        // 5. Recycleseus / Rubick when ONLY active-kit core items exist -> recommends LEAVE
        let core_only_slots: [Option<String>; 9] = [
            Some("item_boots_of_bearing".into()),
            Some("item_wind_waker".into()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        let mut core_only_cells = cells.clone();
        core_only_cells[6] = VisitorItemCellScan {
            slot_idx: 6,
            ..Default::default()
        };
        let core_scan = RawVisitorItemPickerScan {
            cells: core_only_cells,
            ..scan.clone()
        };
        let ov_rec_leave = resolve_visitor_item_picker_overlay(
            &place,
            &db,
            &sess.board,
            &core_scan,
            VisitorItemModalKind::Recycleseus,
            &core_only_slots,
            3615,
            &[],
        );
        assert!(ov_rec_leave.recommend_leave);

        // 6. Session modal latch stability under hover tooltip occlusion & 1-frame OCR dropout
        let mut a1 = MomFrameAnalysis {
            shop: Default::default(),
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            visitor_item_picker_scan: Some(scan.clone()),
            hud_buff_auras: vec![],
            item_slots: slots.clone(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: true,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            bar_item_sockets: vec![],
            bar_slot_dots: [(0, 0); 6],
            round: Some((10, true)),
            in_combat: false,
            combat_signal: crate::core::midway::mom_engine::CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };
        sess.gold = 3615;
        sess.item_slots = slots.clone();
        sess.apply_mom_analysis(&db, a1.clone(), 1000);
        let first_ov = sess
            .overlay
            .visitor_item_picker
            .clone()
            .expect("visitor modal latched");
        assert_eq!(first_ov.picks[0].slot_idx, 0);
        assert!(!first_ov.picks[0].tooltip_occluded);

        // Frame 2: hover tooltip occludes Slot 0 -> stays locked on Slot 0, only updates tooltip_occluded!
        let mut scan_occ = scan.clone();
        scan_occ.tooltip_occluded_slots[0] = true;
        scan_occ.cells[0].filled_gears = 0; // simulated visual occlusion
        a1.visitor_item_picker_scan = Some(scan_occ);
        sess.apply_mom_analysis(&db, a1.clone(), 1100);
        let occ_ov = sess
            .overlay
            .visitor_item_picker
            .clone()
            .expect("still latched under tooltip");
        assert_eq!(occ_ov.picks[0].slot_idx, 0);
        assert!(occ_ov.picks[0].tooltip_occluded);

        // Frame 3: 1-frame OCR miss -> stays latched (no flicker)
        a1.visitor_item_picker_scan = None;
        sess.apply_mom_analysis(&db, a1, 1200);
        assert!(sess.overlay.visitor_item_picker.is_some());
    }

    #[test]
    fn real_4k_live_ditto_screenshot_detects_cells_and_exports_verify_png() {
        let Ok(img_path) = std::env::var("FULCRUM_LIVE_DITTO_IMG") else {
            return;
        };
        if !std::path::Path::new(&img_path).exists() {
            return;
        }
        // Load PNG via python helper into raw RGB bytes (zero extra crate dep in main crate)
        let py_dump = "import sys; from PIL import Image; im=Image.open(sys.argv[1]).convert('RGBA'); sys.stdout.buffer.write(im.width.to_bytes(4,'little')+im.height.to_bytes(4,'little')+im.tobytes())";
        let out = std::process::Command::new("python3")
            .args(["-c", py_dump, &img_path])
            .output()
            .expect("python3 PIL load");
        assert!(out.status.success() && out.stdout.len() > 8);
        let w = u32::from_le_bytes(out.stdout[0..4].try_into().unwrap());
        let h = u32::from_le_bytes(out.stdout[4..8].try_into().unwrap());
        let rgba = &out.stdout[8..];
        let shot = Shot::from_rgba_scaled(w, h, rgba, 0);

        let place = Place::of(PixelRect::new(0, 0, shot.w, shot.h));
        let cells = scan_visitor_item_picker_cells(&shot, &place);
        // On 0-image.png: slots 0, 1, 2, 3, 5 are occupied; 4, 6, 7, 8 are empty
        assert!(cells[0].has_item_visual, "slot 0 (Boots of Bearing) occupied");
        assert!(cells[1].has_item_visual, "slot 1 occupied");
        assert!(cells[2].has_item_visual, "slot 2 occupied");
        assert!(cells[3].has_item_visual, "slot 3 occupied");
        assert!(!cells[4].has_item_visual, "slot 4 empty");
        assert!(cells[5].has_item_visual, "slot 5 occupied");
        assert!(!cells[6].has_item_visual && !cells[7].has_item_visual && !cells[8].has_item_visual);

        // Slot 0 (Boots of Bearing) has 5 filled gears (2 gold T4 + 2 magenta T3 + 1 green T1)
        assert!(
            cells[0].filled_gears >= 4 && cells[0].highest_tier == 4,
            "slot 0 expected >=4 gears and T4 legendary, got: {:?}",
            cells[0]
        );

        // Run real MomEngine if OCR models are installed locally; otherwise verify directly with live cells
        let db = test_db();
        let mut sess = MidwaySession::new(&db, Default::default(), false);
        sess.select_hero(&db, "npc_dota_hero_keeper_of_the_light");
        sess.gold = 3615;
        sess.round = 10;
        let gsi_slots: [Option<String>; 9] = [
            Some("item_boots_of_bearing".into()),
            Some("item_wind_waker".into()),
            Some("item_staff_of_wizardry".into()),
            Some("item_cloak".into()),
            None,
            Some("item_dc_spell_prism".into()),
            None,
            None,
            None,
        ];
        sess.item_slots = gsi_slots.clone();

        let ov = if let Ok(engine) = MomVisionEngine::load_auto() {
            let ctx = MidwayCaptureCtx {
                hero: "npc_dota_hero_keeper_of_the_light".into(),
                round: 10,
                gold: 3615,
                gsi_gold_active: true,
                ..Default::default()
            };
            let mut analysis = engine
                .analyze_shot(&shot, &ctx.to_mom_ctx(), 1.0)
                .expect("analyze_shot on live Ditto 4K frame");
            assert!(
                analysis.visitor_item_picker_scan.is_some(),
                "real MomEngine OCR must detect Ditto CHOOSE AN ITEM modal! lines: {:?}",
                analysis
                    .screen_lines
                    .iter()
                    .map(|l| (&l.raw, l.x, l.y))
                    .collect::<Vec<_>>()
            );
            assert!(
                analysis.reward.is_none(),
                "CHOOSE AN ITEM modal must suppress 1-card reward fallback"
            );
            analysis.item_slots = gsi_slots.clone();
            sess.apply_mom_analysis(&db, analysis, 1000);
            sess.overlay
                .visitor_item_picker
                .clone()
                .expect("resolved Ditto overlay from real engine")
        } else {
            let scan = RawVisitorItemPickerScan {
                kind: Some(VisitorItemModalKind::Ditto),
                cost_gold: Some(1600),
                frame_rect: PixelRect::new(0, 0, shot.w, shot.h),
                cells,
                tooltip_occluded_slots: [false; 9],
            };
            resolve_visitor_item_picker_overlay(
                &place,
                &db,
                &sess.board,
                &scan,
                VisitorItemModalKind::Ditto,
                &gsi_slots,
                3615,
                &[],
            )
        };

        assert!(!ov.recommend_leave);
        assert_eq!(ov.kind, VisitorItemModalKind::Ditto);
        assert_eq!(ov.picks[0].slot_idx, 0, "Boots of Bearing must be #1");

        // Export verification image if FULCRUM_VERIFY_OUT_DIR is set and exists
        if let Ok(verify_dir_str) = std::env::var("FULCRUM_VERIFY_OUT_DIR") {
            let verify_dir = std::path::Path::new(&verify_dir_str);
            if verify_dir.exists() {
                let out_png = verify_dir.join("01_live_ditto_v0710_aligned.png");
                let out_png_str = out_png.to_string_lossy().to_string();
            let mut rects_spec = Vec::new();
            for s in 0..9 {
                let r = visitor_item_cell_rect(&place, s);
                rects_spec.push(format!("grid,{:.5},{:.5},{:.5},{:.5},S{}", r.x, r.y, r.w, r.h, s));
            }
            rects_spec.push(format!(
                "leave,{:.5},{:.5},{:.5},{:.5},LEAVE",
                ov.leave_rect.x, ov.leave_rect.y, ov.leave_rect.w, ov.leave_rect.h
            ));
            for p in &ov.picks {
                let tag = if p.rank == 1 {
                    "#1 DUPLICATE"
                } else {
                    "#2 ALT"
                };
                rects_spec.push(format!(
                    "pick{},{:.5},{:.5},{:.5},{:.5},{}",
                    p.rank, p.rect.x, p.rect.y, p.rect.w, p.rect.h, tag
                ));
            }
            let py_draw = r#"
import sys
from PIL import Image, ImageDraw, ImageFont
im = Image.open(sys.argv[1]).convert('RGBA')
w, h = im.size
ov = Image.new('RGBA', (w, h), (0, 0, 0, 0))
d = ImageDraw.Draw(ov)
try:
    font = ImageFont.truetype('/System/Library/Fonts/Helvetica.ttc', 26)
except Exception:
    font = ImageFont.load_default()
for item in sys.argv[3].split(';'):
    kind, x, y, rw, rh, lbl = item.split(',', 5)
    x0, y0, x1, y1 = int(float(x)*w), int(float(y)*h), int((float(x)+float(rw))*w), int((float(y)+float(rh))*h)
    if kind == 'grid':
        d.rectangle([x0, y0, x1, y1], outline=(110, 210, 255, 130), width=2)
    elif kind == 'leave':
        d.rectangle([x0, y0, x1, y1], outline=(216, 174, 88, 180), width=3)
    elif kind == 'pick1':
        d.rectangle([x0-2, y0-2, x1+2, y1+2], outline=(10, 12, 14, 230), width=8)
        d.rectangle([x0, y0, x1, y1], outline=(62, 224, 130, 255), width=5)
        bw, bh = 186, 32
        bx0 = max(4, (x0+x1)//2 - bw//2)
        by0 = max(4, y0 - bh - 5)
        d.rounded_rectangle([bx0, by0, bx0+bw, by0+bh], radius=5, fill=(62, 224, 130, 245), outline=(14, 18, 16, 255), width=2)
        d.text((bx0+10, by0+3), lbl, fill=(14, 18, 16, 255), font=font)
    elif kind == 'pick2':
        d.rectangle([x0-1, y0-1, x1+1, y1+1], outline=(10, 12, 14, 210), width=6)
        d.rectangle([x0, y0, x1, y1], outline=(245, 184, 65, 255), width=4)
        bw, bh = 104, 28
        bx0 = max(4, (x0+x1)//2 - bw//2)
        by0 = min(h - bh - 4, y1 + 4)
        d.rounded_rectangle([bx0, by0, bx0+bw, by0+bh], radius=5, fill=(245, 184, 65, 240), outline=(14, 18, 16, 255), width=2)
        d.text((bx0+10, by0+2), lbl, fill=(14, 18, 16, 255), font=font)
out = Image.alpha_composite(im, ov).convert('RGB')
out.save(sys.argv[2])
"#;
                let st = std::process::Command::new("python3")
                    .args([
                        "-c",
                        py_draw,
                        &img_path,
                        &out_png_str,
                        &rects_spec.join(";"),
                    ])
                    .status()
                    .expect("render 01_live_ditto_v0710_aligned.png");
                assert!(st.success());
            }
        }
    }
}
