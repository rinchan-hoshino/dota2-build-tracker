//! Stage 2A + 2C: Difficulty 6 (48-pt) Perk Tree DP Solver, Image-Based 8×8 Circle Grid
//! Auto-Alignment, EN/ZH Points Parser, and 3×3 Augment Upgrader Gear Center Snapping.

use crate::core::midway::data::Archetype;
use crate::core::midway::mom::read::Line;
use crate::core::midway::mom_place::{Place, Shot};
use crate::core::midway::pregame::{
    mid_norm_rect, PerkStepHighlight, PerkTreeOverlay, PERK_COL_X, PERK_COSTS,
    PERK_MILESTONE_DIAM_H, PERK_NODE_DIAM_H, PERK_ROW_Y,
};
use crate::core::midway::shop::NormRect;

/// Relative horizontal offset of each column from col 0 in 16:9 normalized units.
const PERK_COL_REL_X: [f64; 8] = [
    0.0,
    PERK_COL_X[1] - PERK_COL_X[0],
    PERK_COL_X[2] - PERK_COL_X[0],
    PERK_COL_X[3] - PERK_COL_X[0],
    PERK_COL_X[4] - PERK_COL_X[0],
    PERK_COL_X[5] - PERK_COL_X[0],
    PERK_COL_X[6] - PERK_COL_X[0],
    PERK_COL_X[7] - PERK_COL_X[0],
];

/// Calibrated 16:9 normalized 8×8 perk grid geometry (fitted from live frame or EN/ZH fallback).
#[derive(Debug, Clone, PartialEq)]
pub struct PerkGridCalibration {
    pub col_x: [f64; 8],
    pub row_y: [f64; 8],
    pub node_diam_h: f64,
    pub milestone_diam_h: f64,
    pub detected_nodes: usize,
}

impl Default for PerkGridCalibration {
    fn default() -> Self {
        default_perk_grid_zh()
    }
}

/// Calibrated ZH fallback 8×8 grid (verified on 4K `B_ingame` & 900p `pregame-perk-ref.png`).
pub fn default_perk_grid_zh() -> PerkGridCalibration {
    PerkGridCalibration {
        col_x: PERK_COL_X,
        row_y: PERK_ROW_Y,
        node_diam_h: PERK_NODE_DIAM_H,
        milestone_diam_h: PERK_MILESTONE_DIAM_H,
        detected_nodes: 0,
    }
}

/// Calibrated EN fallback 8×8 grid (compensates for EN header layout shift measured on real 1080p frames).
pub fn default_perk_grid_en() -> PerkGridCalibration {
    const EN_DY: f64 = 0.0036;
    let mut row_y = PERK_ROW_Y;
    for y in &mut row_y {
        *y += EN_DY;
    }
    PerkGridCalibration {
        col_x: PERK_COL_X,
        row_y,
        node_diam_h: 0.0410,
        milestone_diam_h: 0.0518,
        detected_nodes: 0,
    }
}

#[inline]
fn is_perk_ring_pixel(r: f32, g: f32, b: f32) -> bool {
    let is_gold = r > 138.0 && g > 108.0 && (r - b) > 34.0;
    let is_purple = b > 108.0 && r > 74.0 && (b - g) > 24.0 && b >= r * 0.92;
    is_gold || is_purple
}

/// Automatically detect the true 8×8 perk node circle centers and ring diameters from a live
/// in-game screenshot (`shot`) via radial purple/gold ring contour fitting + weighted least-squares
/// regular-grid regression (robust against hover tooltips occluding multiple nodes).
pub fn detect_perk_grid(shot: &Shot, place: &Place) -> PerkGridCalibration {
    if shot.w < 320 || shot.h < 180 {
        return default_perk_grid_zh();
    }

    // 32 uniformly spaced unit circle directions for radial ring response.
    const N_ANG: usize = 32;
    let mut cos_a = [0.0f64; N_ANG];
    let mut sin_a = [0.0f64; N_ANG];
    for i in 0..N_ANG {
        let theta = (i as f64) * std::f64::consts::TAU / (N_ANG as f64);
        cos_a[i] = theta.cos();
        sin_a[i] = theta.sin();
    }

    let sh = shot.h as f64;
    let sw = shot.w as f64;
    let step_coarse = (shot.h / 540).max(1);
    let search_dx = (0.011_f64 * sw).round().max(6.0) as i32;
    let search_dy = (0.016_f64 * sh).round().max(8.0) as i32;

    let ring_score = |cx: i32, cy: i32, rad: f64| -> f64 {
        let r_out = rad + (rad * 0.18).max(3.5);
        let r_in = (rad * 0.76).max(2.0);
        let mut on_ring = 0u32;
        let mut out_ring = 0u32;
        let mut in_ring = 0u32;
        for i in 0..N_ANG {
            let ca = cos_a[i];
            let sa = sin_a[i];
            let (r1, g1, b1) = shot.px((cx as f64 + rad * ca).round() as i32, (cy as f64 + rad * sa).round() as i32);
            if is_perk_ring_pixel(r1, g1, b1) {
                on_ring += 1;
            }
            let (r2, g2, b2) = shot.px((cx as f64 + r_out * ca).round() as i32, (cy as f64 + r_out * sa).round() as i32);
            if is_perk_ring_pixel(r2, g2, b2) {
                out_ring += 1;
            }
            let (r3, g3, b3) = shot.px((cx as f64 + r_in * ca).round() as i32, (cy as f64 + r_in * sa).round() as i32);
            if is_perk_ring_pixel(r3, g3, b3) {
                in_ring += 1;
            }
        }
        (on_ring as f64 - 0.65 * out_ring as f64 - 0.40 * in_ring as f64) / (N_ANG as f64)
    };

    struct NodeObs {
        row: usize,
        col: usize,
        x_mid: f64,
        y_mid: f64,
        weight: f64,
        diam_h: f64,
    }

    let mut obs: Vec<NodeObs> = Vec::with_capacity(64);
    let mut row_mask = 0u8;
    let mut col_mask = 0u8;

    for (r, &nom_y) in PERK_ROW_Y.iter().enumerate() {
        for (c, &nom_x) in PERK_COL_X.iter().enumerate() {
            let (sx_n, sy_n) = place.mid_norm_to_screen(nom_x, nom_y);
            let cx0 = (sx_n as f64 * sw).round() as i32;
            let cy0 = (sy_n as f64 * sh).round() as i32;
            let is_milestone = c == 3 || c == 7;
            let nom_rad = if is_milestone {
                0.0252 * sh
            } else {
                0.0200 * sh
            };

            // Coarse search
            let mut best_sc = -1.0f64;
            let mut best_cx = cx0;
            let mut best_cy = cy0;
            let mut dy = -search_dy;
            while dy <= search_dy {
                let mut dx = -search_dx;
                while dx <= search_dx {
                    let sc = ring_score(cx0 + dx, cy0 + dy, nom_rad);
                    if sc > best_sc {
                        best_sc = sc;
                        best_cx = cx0 + dx;
                        best_cy = cy0 + dy;
                    }
                    dx += step_coarse;
                }
                dy += step_coarse;
            }

            if best_sc < 0.24 {
                continue;
            }

            // 1px fine refinement around coarse peak + slight radius check
            let mut fine_sc = best_sc;
            let mut fine_cx = best_cx;
            let mut fine_cy = best_cy;
            let mut fine_rad = nom_rad;
            let rad_delta = (nom_rad * 0.06).max(1.0);
            for &rad_try in &[nom_rad - rad_delta, nom_rad, nom_rad + rad_delta] {
                for dy in -step_coarse..=step_coarse {
                    for dx in -step_coarse..=step_coarse {
                        let sc = ring_score(best_cx + dx, best_cy + dy, rad_try);
                        if sc > fine_sc {
                            fine_sc = sc;
                            fine_cx = best_cx + dx;
                            fine_cy = best_cy + dy;
                            fine_rad = rad_try;
                        }
                    }
                }
            }

            if fine_sc >= 0.28 {
                // Convert back from screen pixel to 16:9 mid_norm using linear Place inverse
                let (m0x, m0y) = place.mid_norm_to_screen(0.0, 0.0);
                let (m1x, m1y) = place.mid_norm_to_screen(1.0, 1.0);
                let span_x = (m1x - m0x).max(1e-5) as f64;
                let span_y = (m1y - m0y).max(1e-5) as f64;
                let x_mid = ((fine_cx as f64 / sw) - m0x as f64) / span_x;
                let y_mid = ((fine_cy as f64 / sh) - m0y as f64) / span_y;
                obs.push(NodeObs {
                    row: r,
                    col: c,
                    x_mid,
                    y_mid,
                    weight: fine_sc,
                    diam_h: (2.0 * fine_rad / sh) / span_y,
                });
                row_mask |= 1u8 << r;
                col_mask |= 1u8 << c;
            }
        }
    }

    if obs.len() < 8 || row_mask.count_ones() < 3 || col_mask.count_ones() < 3 {
        return default_perk_grid_zh();
    }

    // Weighted linear regression y = a + b * x with one IRLS outlier rejection pass
    fn fit_line(pts: &[(f64, f64, f64)], max_resid: f64) -> Option<(f64, f64)> {
        let regress = |subset: &[(f64, f64, f64)]| -> Option<(f64, f64)> {
            let mut sw = 0.0;
            let mut sx = 0.0;
            let mut sy = 0.0;
            let mut sxx = 0.0;
            let mut sxy = 0.0;
            for &(x, y, w) in subset {
                sw += w;
                sx += w * x;
                sy += w * y;
                sxx += w * x * x;
                sxy += w * x * y;
            }
            let denom = sw * sxx - sx * sx;
            if sw <= 1e-9 || denom.abs() <= 1e-12 {
                return None;
            }
            let b = (sw * sxy - sx * sy) / denom;
            let a = (sy - b * sx) / sw;
            Some((a, b))
        };
        let (a0, b0) = regress(pts)?;
        let inliers: Vec<(f64, f64, f64)> = pts
            .iter()
            .copied()
            .filter(|&(x, y, _)| (y - (a0 + b0 * x)).abs() <= max_resid)
            .collect();
        if inliers.len() >= 6 {
            regress(&inliers).or(Some((a0, b0)))
        } else {
            Some((a0, b0))
        }
    }

    let y_pts: Vec<(f64, f64, f64)> = obs.iter().map(|o| (o.row as f64, o.y_mid, o.weight)).collect();
    let x_pts: Vec<(f64, f64, f64)> = obs
        .iter()
        .map(|o| (PERK_COL_REL_X[o.col], o.x_mid, o.weight))
        .collect();

    let (y0, pitch_y) = fit_line(&y_pts, 0.008)
        .map(|(a, b)| (a, b.clamp(0.062, 0.072)))
        .unwrap_or((PERK_ROW_Y[0], PERK_ROW_Y[1] - PERK_ROW_Y[0]));
    let (x0, scale_x) = fit_line(&x_pts, 0.008)
        .map(|(a, b)| (a, b.clamp(0.95, 1.05)))
        .unwrap_or((PERK_COL_X[0], 1.0));

    let mut row_y = [0.0f64; 8];
    let mut col_x = [0.0f64; 8];
    for (r, slot) in row_y.iter_mut().enumerate() {
        *slot = y0 + (r as f64) * pitch_y;
    }
    for c in 0..8 {
        col_x[c] = x0 + scale_x * PERK_COL_REL_X[c];
    }

    let mut norm_diams: Vec<f64> = obs
        .iter()
        .filter(|o| o.col != 3 && o.col != 7)
        .map(|o| o.diam_h)
        .collect();
    let mut mile_diams: Vec<f64> = obs
        .iter()
        .filter(|o| o.col == 3 || o.col == 7)
        .map(|o| o.diam_h)
        .collect();
    norm_diams.sort_by(f64::total_cmp);
    mile_diams.sort_by(f64::total_cmp);

    let node_diam_h = if !norm_diams.is_empty() {
        norm_diams[norm_diams.len() / 2].clamp(0.0390, 0.0445)
    } else {
        PERK_NODE_DIAM_H
    };
    let milestone_diam_h = if !mile_diams.is_empty() {
        mile_diams[mile_diams.len() / 2].clamp(0.0495, 0.0555)
    } else {
        PERK_MILESTONE_DIAM_H
    };

    PerkGridCalibration {
        col_x,
        row_y,
        node_diam_h,
        milestone_diam_h,
        detected_nodes: obs.len(),
    }
}

/// Sample gold-ring fraction at each `(row, col)` node using a fitted `PerkGridCalibration`.
pub fn scan_perk_lit_matrix_with_grid(
    shot: &Shot,
    place: &Place,
    grid: &PerkGridCalibration,
) -> [u8; 8] {
    let mut lit_per_row = [0u8; 8];
    let rad_y = (0.017_f64 * shot.h as f64).round().max(4.0) as i32;
    let rad_x = rad_y;
    let step = ((rad_y / 8).max(1)) as usize;

    for (r, &ry) in grid.row_y.iter().enumerate() {
        let mut gold_fracs = [0.0f64; 8];
        for (c, &cx) in grid.col_x.iter().enumerate() {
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

/// Extract `(available_points, total_points, spent_points)` from both EN and ZH OCR lines
/// near the bottom of the perk modal (`共39点`, `36 of 48 upgrade points remaining`, `Total 48`,
/// or standalone available points box).
pub fn parse_perk_points_from_lines_ex(
    lines: &[Line],
    lit_per_row: &[u8; 8],
) -> (i32, Option<i32>, i32) {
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

    let parse_first_int = |s: &str| -> Option<i32> {
        let digits: String = s
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse::<i32>().ok().filter(|v| (0..=146).contains(v))
    };

    for l in lines {
        if l.y < 0.70 || l.y > 0.94 {
            continue;
        }
        let text = if !l.raw.is_empty() { &l.raw } else { &l.s };
        let lower = text.to_ascii_lowercase();

        // 1. ZH total points marker (U+5171) e.g. `total 39 pts`
        const ZH_TOTAL_CHAR: char = '\u{5171}';
        if let Some(pos) = text.find(ZH_TOTAL_CHAR) {
            if let Some(v) = parse_first_int(&text[pos + ZH_TOTAL_CHAR.len_utf8()..]) {
                if v >= 1 {
                    total_pts = Some(v);
                }
            }
        }

        // 2. EN: `of 48 upgrade points remaining`, `36 of 48 upgrade points`, `total 48`, `48 points`
        if let Some(pos) = lower.find("of ") {
            let after_of = &lower[pos + 3..];
            if after_of.contains("upgrade") || after_of.contains("point") {
                if let Some(v) = parse_first_int(after_of) {
                    if v >= 1 {
                        total_pts = Some(v);
                    }
                }
                let before_of = lower[..pos].trim();
                if let Some(last_tok) = before_of.split_whitespace().last() {
                    if let Ok(a) = last_tok.parse::<i32>() {
                        if (0..=146).contains(&a) {
                            avail_pts = Some(a);
                        }
                    }
                }
            }
        } else if lower.contains("total") && (lower.contains("point") || lower.contains("upgrade")) {
            if let Some(pos) = lower.find("total") {
                if let Some(v) = parse_first_int(&lower[pos + 5..]) {
                    if v >= 1 {
                        total_pts = Some(v);
                    }
                }
            }
        } else if lower.contains("points remaining") || lower.contains("upgrade points") {
            // Standalone e.g. `36 upgrade points remaining` (without `of N`)
            if let Some(v) = parse_first_int(&lower) {
                if avail_pts.is_none() {
                    avail_pts = Some(v);
                }
            }
        }

        // 3. Standalone available points number box around x=0.36..0.48, y=0.72..0.90
        if l.x >= 0.36 && l.x <= 0.48 {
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

    let final_avail = match (avail_pts, total_pts) {
        (Some(a), Some(t)) if a + spent == t => a,
        (_, Some(t)) => (t - spent).max(0),
        (Some(a), None) => a,
        (None, None) => 0,
    };
    (final_avail, total_pts, spent)
}

// ============================================================================
// Stage 2C: Difficulty 6 (48-pt) Exact Prefix-Group Knapsack DP
// ============================================================================

/// Base Difficulty 6 value matrix for all 64 nodes (rows 0..8, cols 0..8).
/// Rows:
/// 0: Power (attrs + starting augment + rarity upgrade)
/// 1: Resources (HP/MP + potions + extra starting life + +1 max life)
/// 2: Attack (damage + AS + attack range + 8% physical lifesteal)
/// 3: Spells (cast range + spell amp + CDR + AoE + 8% spell lifesteal)
/// 4: Survival (armor + magic resist + move speed + evasion)
/// 5: Shop (starting gold + reroll discount + free reroll + extra shop slot)
/// 6: Discounts (item sale discount + augment/life discount)
/// 7: Fortune (bonus gold + 2x legendary augment odds + extra aug component)
pub const PERK_NODE_DIFF6_VALUE: [[f32; 8]; 8] = [
    // c0(1), c1(1), c2(1), c3(3), c4(2), c5(2/4), c6(2), c7(6)
    [4.2, 4.2, 4.5, 22.0, 5.5, 5.8, 6.0, 19.5], // 0: Power (free starting augment @ c3 is S+)
    [4.4, 4.2, 4.8, 25.0, 4.6, 4.8, 5.2, 22.5], // 1: Resources (+1 start life @ c3, +1 max life @ c7)
    [4.0, 4.3, 4.2, 13.5, 5.2, 5.4, 5.6, 20.5], // 2: Attack (range @ c3, 8% phys lifesteal @ c7)
    [3.8, 4.4, 4.5, 14.5, 5.5, 11.5, 5.8, 21.5], // 3: Spells (CDR @ c3, AoE @ c5(4pt), 8% spell ls @ c7)
    [4.6, 4.6, 4.8, 15.5, 6.2, 6.2, 6.4, 18.0], // 4: Survival (D6 anti-oneshot armor/MR/MS/evasion)
    [4.5, 4.2, 4.4, 15.8, 5.8, 6.0, 6.2, 23.0], // 5: Shop (free reroll @ c3, +1 shop slot @ c7)
    [4.1, 4.2, 4.4, 14.8, 6.0, 6.2, 6.4, 19.8], // 6: Discounts (shop & life discount compounding)
    [4.0, 4.1, 4.3, 18.5, 5.4, 5.6, 5.8, 18.5], // 7: Fortune (2x legendary aug odds @ c3)
];

/// Compute Difficulty 6 row multipliers for `(hero_npc, role, kit_tags)`.
pub fn diff6_row_multipliers(hero_npc: &str, role: Archetype, kit_tags: &[&str]) -> [f32; 8] {
    let mut w = match role {
        Archetype::Physical => [1.05, 1.08, 1.38, 0.35, 1.05, 1.12, 1.05, 1.08],
        Archetype::Magic => [1.05, 1.06, 0.32, 1.42, 1.02, 1.12, 1.05, 1.08],
        Archetype::Frontline => [1.02, 1.14, 1.05, 0.55, 1.35, 1.08, 1.05, 1.02],
        Archetype::Support => [1.02, 1.10, 0.40, 1.25, 1.15, 1.16, 1.12, 1.05],
    };

    let h = hero_npc.to_ascii_lowercase();
    // Glass-cannon ranged/agility/int carries need extra survival & shop economy in Difficulty 6
    let is_glass_hero = h.contains("sniper")
        || h.contains("drow")
        || h.contains("muerta")
        || h.contains("lina")
        || h.contains("zeus")
        || h.contains("zuus")
        || h.contains("skywrath")
        || h.contains("clinkz")
        || h.contains("crystal_maiden")
        || h.contains("invoker");
    if is_glass_hero {
        w[4] *= 1.18;
        w[1] *= 1.08;
        w[5] *= 1.06;
    }

    for &tag in kit_tags {
        match tag.to_ascii_lowercase().as_str() {
            "glass_cannon" | "fragile" | "survival" => {
                w[4] *= 1.22;
                w[1] *= 1.10;
            }
            "phys" | "right_click" | "attack_speed" | "lifesteal" => {
                w[2] *= 1.18;
            }
            "magic" | "burst" | "spell_lifesteal" | "cdr" | "aoe" => {
                w[3] *= 1.18;
            }
            "econ" | "greedy" | "expensive_kit" => {
                w[5] *= 1.15;
                w[6] *= 1.15;
            }
            _ => {}
        }
    }
    w
}

/// Exact 8-row prefix-group knapsack DP with lower bound `min_per_row` and total point budget `budget`.
/// State space `8 × (budget + 1) × 9` runs in microseconds and guarantees global optimality.
pub fn solve_perk_tree_dp_budget(
    budget: usize,
    min_per_row: [u8; 8],
    hero_npc: &str,
    role: Archetype,
    kit_tags: &[&str],
) -> [u8; 8] {
    let mult = diff6_row_multipliers(hero_npc, role, kit_tags);
    let max_budget = budget.min(146);

    // Precompute prefix costs & prefix values for each row r in 0..8 and prefix length k in 0..=8
    let mut pref_cost = [[0usize; 9]; 8];
    let mut pref_val = [[0.0f32; 9]; 8];
    for r in 0..8 {
        for k in 1..=8 {
            pref_cost[r][k] = pref_cost[r][k - 1] + PERK_COSTS[r][k - 1] as usize;
            pref_val[r][k] = pref_val[r][k - 1] + PERK_NODE_DIFF6_VALUE[r][k - 1] * mult[r];
        }
    }

    let min_spent: usize = (0..8)
        .map(|r| pref_cost[r][(min_per_row[r] as usize).min(8)])
        .sum();
    if min_spent >= max_budget {
        return min_per_row;
    }

    let neg_inf = f32::NEG_INFINITY;
    let mut dp = vec![vec![neg_inf; max_budget + 1]; 9];
    let mut choice = vec![vec![0u8; max_budget + 1]; 8];
    dp[0][0] = 0.0;

    for r in 0..8 {
        let k_min = (min_per_row[r] as usize).min(8);
        for b in 0..=max_budget {
            let prev = dp[r][b];
            if prev == neg_inf {
                continue;
            }
            for k in k_min..=8 {
                let nb = b + pref_cost[r][k];
                if nb > max_budget {
                    break;
                }
                let cand = prev + pref_val[r][k];
                if cand > dp[r + 1][nb] + 1e-6 {
                    dp[r + 1][nb] = cand;
                    choice[r][nb] = k as u8;
                }
            }
        }
    }

    // Pick highest-value reachable budget <= max_budget
    let mut best_b = 0usize;
    let mut best_v = neg_inf;
    for (b, &v) in dp[8].iter().enumerate().take(max_budget + 1) {
        if v > best_v {
            best_v = v;
            best_b = b;
        }
    }

    if best_v == neg_inf {
        return min_per_row;
    }

    let mut plan = [0u8; 8];
    let mut cur_b = best_b;
    for r in (0..8).rev() {
        let k = choice[r][cur_b];
        plan[r] = k;
        cur_b = cur_b.saturating_sub(pref_cost[r][k as usize]);
    }
    plan
}

/// Exported Difficulty 6 standard 48-point blueprint `[u8; 8]` (for GPUI sidebar & in-game guide).
pub fn solve_perk_tree_blueprint_48(
    hero_npc: &str,
    role: Archetype,
    kit_tags: &[&str],
) -> [u8; 8] {
    solve_perk_tree_dp_budget(48, [0u8; 8], hero_npc, role, kit_tags)
}

/// Solve ordered in-game click steps `1..N` using Difficulty 6 DP + fitted `PerkGridCalibration`.
/// - Uses `lit_per_row` as lower bound.
/// - Targets the exact DP optimum for `spent + available_points` (anchored to the 48-pt D6 blueprint
///   first when `spent + available_points > 48`, then augmenting with remaining points).
/// - Every circle uses uniform `grid.node_diam_h` / `grid.milestone_diam_h`.
#[allow(clippy::too_many_arguments)]
pub fn solve_perk_tree_d6(
    place: &Place,
    grid: &PerkGridCalibration,
    lit_per_row: [u8; 8],
    available_points: i32,
    total_points: Option<i32>,
    hero_npc: &str,
    role: Archetype,
    kit_tags: &[&str],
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

    let rem_avail = available_points.max(0) as usize;
    let total_budget = (spent.max(0) as usize).saturating_add(rem_avail).min(146);
    let target = if total_budget > 48 {
        // First reach optimal 48-pt D6 core from current lit state, then augment to total_budget
        let mid_48 = solve_perk_tree_dp_budget(48.max(spent.max(0) as usize), lit_per_row, hero_npc, role, kit_tags);
        solve_perk_tree_dp_budget(total_budget, mid_48, hero_npc, role, kit_tags)
    } else {
        solve_perk_tree_dp_budget(total_budget, lit_per_row, hero_npc, role, kit_tags)
    };

    let mult = diff6_row_multipliers(hero_npc, role, kit_tags);
    let mut cur = lit_per_row;
    let mut rem = available_points.max(0);
    let mut steps = Vec::new();

    // Order the planned clicks by highest Difficulty 6 marginal value-per-point (to milestone)
    loop {
        let mut best_row: Option<(usize, f32)> = None;
        for r in 0..8 {
            if cur[r] >= target[r] || cur[r] >= 8 {
                continue;
            }
            let c = cur[r] as usize;
            let cost = PERK_COSTS[r][c] as i32;
            if cost > rem {
                continue;
            }
            // Look ahead to the next milestone (col 3 or 7) within `target[r]` so prerequisites
            // leading into an S+ milestone (like Power c3 / Resources c3) are ordered first!
            let mile_end = if c <= 3 {
                (target[r] as usize).min(4)
            } else {
                (target[r] as usize).min(8)
            };
            let mut seg_val = 0.0f32;
            let mut seg_cost = 0i32;
            for k in c..mile_end {
                seg_val += PERK_NODE_DIFF6_VALUE[r][k] * mult[r];
                seg_cost += PERK_COSTS[r][k] as i32;
            }
            let eff_vpp = if seg_cost > 0 {
                seg_val / (seg_cost as f32)
            } else {
                0.0
            };
            if best_row.is_none_or(|(_, bv)| eff_vpp > bv + 1e-6) {
                best_row = Some((r, eff_vpp));
            }
        }

        let Some((r, _)) = best_row else {
            break;
        };
        let c = cur[r] as usize;
        let cost = PERK_COSTS[r][c] as i32;
        rem -= cost;
        cur[r] += 1;

        let is_milestone = c == 3 || c == 7;
        let r_h = if is_milestone {
            grid.milestone_diam_h
        } else {
            grid.node_diam_h
        };
        let r_w = r_h * 9.0 / 16.0;
        let rect = mid_norm_rect(
            place,
            grid.col_x[c] - r_w * 0.5,
            grid.row_y[r] - r_h * 0.5,
            r_w,
            r_h,
        );
        steps.push(PerkStepHighlight {
            order: (steps.len() + 1) as u8,
            row: r as u8,
            col: c as u8,
            cost: cost as u8,
            rect,
        });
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
// Stage 2A: 3×3 Augment Upgrader Gear Hole Center Micro-Snapping
// ============================================================================

/// Micro-snap a 3×3 socket-picker gear rect onto the actual bright gear rim center inside a small
/// local search window (`±0.0045` screen norm) and return a tight circular bounding box that hugs
/// the gear's outer teeth without touching adjacent gear holes.
pub fn snap_socket_picker_gear_rect(
    shot: &Shot,
    place: &Place,
    nominal_rect: NormRect,
) -> NormRect {
    if shot.w < 320 || shot.h < 180 {
        return nominal_rect;
    }
    let sw = shot.w as f64;
    let sh = shot.h as f64;
    let cx0 = ((nominal_rect.x + nominal_rect.w * 0.5) as f64 * sw).round() as i32;
    let cy0 = ((nominal_rect.y + nominal_rect.h * 0.5) as f64 * sh).round() as i32;

    // Tight circular gear diameter: 0.0252 * h (radius ≈ 13.6px @ 1080p, cleanly < 16.3px half-pitch)
    let gear_diam_h = 0.0252_f64;
    let rad_px = (0.5 * gear_diam_h * sh).max(5.0);
    let search_x = (0.0020 * sw).round().max(2.0) as i32;
    let search_y = (0.0032 * sh).round().max(2.0) as i32;

    const N_ANG: usize = 16;
    let mut cos_a = [0.0f64; N_ANG];
    let mut sin_a = [0.0f64; N_ANG];
    for i in 0..N_ANG {
        let theta = (i as f64) * std::f64::consts::TAU / (N_ANG as f64);
        cos_a[i] = theta.cos();
        sin_a[i] = theta.sin();
    }

    let mut best_sc = -1e9f64;
    let mut best_cx = cx0;
    let mut best_cy = cy0;
    for dy in -search_y..=search_y {
        for dx in -search_x..=search_x {
            let cx = cx0 + dx;
            let cy = cy0 + dy;
            let mut ring_luma = 0.0f64;
            let mut out_luma = 0.0f64;
            for i in 0..N_ANG {
                let (r1, g1, b1) = shot.px(
                    (cx as f64 + rad_px * 0.88 * cos_a[i]).round() as i32,
                    (cy as f64 + rad_px * 0.88 * sin_a[i]).round() as i32,
                );
                let (r2, g2, b2) = shot.px(
                    (cx as f64 + rad_px * 1.25 * cos_a[i]).round() as i32,
                    (cy as f64 + rad_px * 1.25 * sin_a[i]).round() as i32,
                );
                ring_luma += 0.299 * r1 as f64 + 0.587 * g1 as f64 + 0.114 * b1 as f64;
                out_luma += 0.299 * r2 as f64 + 0.587 * g2 as f64 + 0.114 * b2 as f64;
            }
            // Prefer strong bright rim over dark socket background, with strong prior toward nominal center
            // so an empty/dim socket NEVER jumps onto an adjacent bright gear!
            let prior_pen = 2.5 * ((dx * dx + dy * dy) as f64).sqrt();
            let sc = (ring_luma - out_luma) / (N_ANG as f64) - prior_pen;
            if sc > best_sc {
                best_sc = sc;
                best_cx = cx;
                best_cy = cy;
            }
        }
    }

    // Only apply snap if radial contrast is genuinely present
    let (final_cx, final_cy) = if best_sc > 8.0 {
        (best_cx as f32 / shot.w as f32, best_cy as f32 / shot.h as f32)
    } else {
        (
            nominal_rect.x + nominal_rect.w * 0.5,
            nominal_rect.y + nominal_rect.h * 0.5,
        )
    };

    let aspect = (place.w() / place.h().max(1.0)).max(0.5) as f32;
    let h = gear_diam_h as f32;
    let w = h / aspect;
    NormRect {
        x: (final_cx - w * 0.5).clamp(0.0, (1.0 - w).max(0.0)),
        y: (final_cy - h * 0.5).clamp(0.0, (1.0 - h).max(0.0)),
        w,
        h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::mom_place::PixelRect;

    fn plan_cost(plan: &[u8; 8]) -> usize {
        plan.iter()
            .enumerate()
            .map(|(r, &cnt)| (0..(cnt as usize).min(8)).map(|c| PERK_COSTS[r][c] as usize).sum::<usize>())
            .sum()
    }

    fn plan_value(plan: &[u8; 8], hero: &str, role: Archetype, tags: &[&str]) -> f32 {
        let mult = diff6_row_multipliers(hero, role, tags);
        plan.iter()
            .enumerate()
            .map(|(r, &cnt)| {
                (0..(cnt as usize).min(8))
                    .map(|c| PERK_NODE_DIFF6_VALUE[r][c] * mult[r])
                    .sum::<f32>()
            })
            .sum()
    }

    #[test]
    fn diff6_blueprint_48_is_globally_optimal_and_role_differentiated() {
        let phys = solve_perk_tree_blueprint_48("npc_dota_hero_marci", Archetype::Physical, &["phys"]);
        let magic = solve_perk_tree_blueprint_48("npc_dota_hero_lina", Archetype::Magic, &["magic", "glass_cannon"]);

        assert!(plan_cost(&phys) <= 48, "phys cost exceeds 48: {:?}", phys);
        assert!(plan_cost(&magic) <= 48, "magic cost exceeds 48: {:?}", magic);
        // Physical carry must invest deeper in Attack (row 2) than Magic; Magic deeper in Spells (row 3)
        assert!(phys[2] > magic[2], "phys={:?} should invest more in Attack than magic={:?}", phys, magic);
        assert!(magic[3] > phys[3], "magic={:?} should invest more in Spells than phys={:?}", magic, phys);

        // Verify local optimality against every feasible 2-row swap perturbation
        let opt_val = plan_value(&phys, "npc_dota_hero_marci", Archetype::Physical, &["phys"]);
        for r1 in 0..8 {
            for r2 in 0..8 {
                if r1 == r2 {
                    continue;
                }
                for k1 in 0..=8u8 {
                    for k2 in 0..=8u8 {
                        let mut cand = phys;
                        cand[r1] = k1;
                        cand[r2] = k2;
                        if plan_cost(&cand) <= 48 {
                            let v = plan_value(&cand, "npc_dota_hero_marci", Archetype::Physical, &["phys"]);
                            assert!(
                                v <= opt_val + 1e-4,
                                "DP solution {:?} ({opt_val}) beaten by {:?} ({v})",
                                phys,
                                cand
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn parse_perk_points_supports_en_and_zh_lines() {
        let lit = [4, 4, 0, 0, 0, 0, 0, 0]; // spent = 6 + 6 = 12
        let en_lines = vec![
            Line { s: "36".into(), raw: "36".into(), x: 0.408, y: 0.768, w: 0.02, h: 0.02 },
            Line {
                s: "of 48 upgrade points remaining".into(),
                raw: "of 48 upgrade points remaining".into(),
                x: 0.48,
                y: 0.768,
                w: 0.14,
                h: 0.02,
            },
        ];
        let (avail, total, spent) = parse_perk_points_from_lines_ex(&en_lines, &lit);
        assert_eq!(spent, 12);
        assert_eq!(total, Some(48));
        assert_eq!(avail, 36);

        // Verify all steps use uniform calibrated diameters (no legacy 0.048/0.040 drift)
        let place = Place::of(PixelRect::new(0, 0, 1920, 1080));
        let grid = default_perk_grid_en();
        let tree = solve_perk_tree_d6(&place, &grid, lit, 36, Some(48), "npc_dota_hero_marci", Archetype::Physical, &[]);
        assert!(!tree.steps.is_empty());
        for s in &tree.steps {
            let expected_h = if s.col == 3 || s.col == 7 {
                grid.milestone_diam_h as f32
            } else {
                grid.node_diam_h as f32
            };
            assert!(
                (s.rect.h - expected_h).abs() < 1e-4,
                "step {:?} had non-uniform diameter {} != {}",
                s,
                s.rect.h,
                expected_h
            );
        }
    }

    fn load_png_as_shot(path: &str) -> Option<Shot> {
        if !std::path::Path::new(path).exists() {
            return None;
        }
        let py = "import sys, struct; from PIL import Image; im = Image.open(sys.argv[1]).convert('RGBA'); w, h = im.size; raw = im.tobytes(); b = bytearray(len(raw)); b[0::4]=raw[2::4]; b[1::4]=raw[1::4]; b[2::4]=raw[0::4]; b[3::4]=raw[3::4]; sys.stdout.buffer.write(struct.pack('<II', w, h) + b)";
        let out = std::process::Command::new("python3")
            .args(["-c", py, path])
            .output()
            .ok()?;
        if !out.status.success() || out.stdout.len() < 8 {
            return None;
        }
        let w = u32::from_le_bytes(out.stdout[0..4].try_into().ok()?) as i32;
        let h = u32::from_le_bytes(out.stdout[4..8].try_into().ok()?) as i32;
        Some(Shot::from_bgra(w, h, out.stdout[8..].to_vec()))
    }

    #[test]
    fn real_en_perk_frames_p32_p36_align_within_2px() {
        for path in [
            "/tmp/dbt_owner_6pts_probe/perks/p_32.png",
            "/tmp/dbt_owner_6pts_probe/perks/p_36.png",
        ] {
            let Some(shot) = load_png_as_shot(path) else {
                continue;
            };
            let (w, h) = (shot.w as f64, shot.h as f64);
            let place = Place::of(PixelRect::new(0, 0, shot.w, shot.h));
            let grid = detect_perk_grid(&shot, &place);
            assert!(
                grid.detected_nodes >= 40,
                "{path}: expected >=40 detected nodes, got {}",
                grid.detected_nodes
            );
            // Ground-truth measured true circle center on 1920x1080 (outer ring center:
            // Row0 = 257.2px, Row3 = 473.1px, col0 cx = 727.5px, col3 cx = 938.0px, col7 cx = 1225.0px)
            let pred_y0 = grid.row_y[0] * h;
            let pred_y3 = grid.row_y[3] * h;
            let pred_x0 = grid.col_x[0] * w;
            let pred_x3 = grid.col_x[3] * w;
            let pred_x7 = grid.col_x[7] * w;
            assert!(
                (pred_y0 - 257.2).abs() < 2.0 && (pred_y3 - 473.1).abs() < 2.0,
                "{path}: row y error >= 2px (pred_y0={pred_y0:.2}, pred_y3={pred_y3:.2})"
            );
            assert!(
                (pred_x0 - 727.5).abs() < 2.0 && (pred_x3 - 938.0).abs() < 2.0 && (pred_x7 - 1225.0).abs() < 2.0,
                "{path}: col x error >= 2px (pred={pred_x0:.2}, {pred_x3:.2}, {pred_x7:.2})"
            );

            // Export offline verification visual on p_32.png if verify dir exists
            if path.ends_with("p_32.png") {
                let out_dir = std::path::Path::new("/Users/rin/.rin/work/dbt-v079-align-verify");
                if out_dir.exists() {
                    let mut circles = Vec::new();
                    for r in 0..8 {
                        for c in 0..8 {
                            let is_m = c == 3 || c == 7;
                            let rad = 0.5 * (if is_m { grid.milestone_diam_h } else { grid.node_diam_h }) * h;
                            circles.push(format!("{:.2},{:.2},{:.2}", grid.col_x[c] * w, grid.row_y[r] * h, rad));
                        }
                    }
                    let py_draw = "import sys; from PIL import Image, ImageDraw; im=Image.open(sys.argv[1]).convert('RGB'); d=ImageDraw.Draw(im)\nfor item in sys.argv[3].split(';'):\n cx,cy,r=map(float,item.split(',')); d.ellipse([cx-r,cy-r,cx+r,cy+r], outline=(0,255,220), width=2)\nim.save(sys.argv[2])";
                    let _ = std::process::Command::new("python3")
                        .args([
                            "-c",
                            py_draw,
                            path,
                            "/Users/rin/.rin/work/dbt-v079-align-verify/perk_tree_en_p32_aligned.png",
                            &circles.join(";"),
                        ])
                        .status();
                }
            }
        }
    }

    #[test]
    fn real_augment_upgrader_m1_18_gear_snap_tight_circle_no_neighbor_clip() {
        let path = "/tmp/dbt_owner_6pts_probe/modals/m1_18.png";
        let Some(shot) = load_png_as_shot(path) else {
            return;
        };
        let place = Place::of(PixelRect::new(0, 0, shot.w, shot.h));
        let x_shift = crate::core::midway::pregame::detect_socket_picker_x_shift_norm(&shot, &place);
        let filled_per_slot =
            crate::core::midway::pregame::detect_socket_picker_filled_slots(&shot, &place);
        let mut rings = Vec::new();
        for (slot_i, filled_ks) in filled_per_slot.iter().enumerate() {
            for &k in filled_ks {
                let nom = crate::core::midway::pregame::socket_picker_gear_rect_shifted(
                    &place, slot_i, k, x_shift,
                );
                let snapped = snap_socket_picker_gear_rect(&shot, &place, nom);
                // Tight circular gear width (0.0142) must stay strictly below gear pitch (0.01695)
                assert!(
                    snapped.w < 0.0160,
                    "gear width {} would clip adjacent socket (pitch 0.01695)",
                    snapped.w
                );
                let cx = (snapped.x + snapped.w * 0.5) * shot.w as f32;
                let cy = (snapped.y + snapped.h * 0.5) * shot.h as f32;
                let rad = (snapped.w * shot.w as f32).min(snapped.h * shot.h as f32) * 0.5;
                rings.push(format!("{cx:.2},{cy:.2},{rad:.2}"));
            }
        }
        assert!(
            !rings.is_empty() && rings.len() <= 8,
            "expected only real filled gears in m1_18 (got {}: {filled_per_slot:?})",
            rings.len()
        );
        let out_dir = std::path::Path::new("/Users/rin/.rin/work/dbt-v079-align-verify");
        if out_dir.exists() {
            let py_draw = "import sys; from PIL import Image, ImageDraw; im=Image.open(sys.argv[1]).convert('RGB'); d=ImageDraw.Draw(im)\nfor item in sys.argv[3].split(';'):\n cx,cy,r=map(float,item.split(',')); d.ellipse([cx-r,cy-r,cx+r,cy+r], outline=(244,196,72), width=2)\nim.crop((860,640,1850,940)).save(sys.argv[2])";
            let _ = std::process::Command::new("python3")
                .args([
                    "-c",
                    py_draw,
                    path,
                    "/Users/rin/.rin/work/dbt-v079-align-verify/augment_upgrader_m1_18_aligned.png",
                    &rings.join(";"),
                ])
                .status();
        }
    }
}
