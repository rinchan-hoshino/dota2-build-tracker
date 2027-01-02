//! Stage 2A: Zero-Jitter Fixed-Size 40Hz HUD Skill-Up `+` Tracker & Cursor Proximity Avoidance.
//!
//! Root cause fixed:
//! - Previous `scan_hud_plus_buttons` + `resolve_hud_skill_rects` drew the highlight box using the
//!   raw per-frame gold pixel connected-component width/height (`bh` fluctuated 3x, `bw` 2x whenever
//!   bright terrain scrolled behind the bottom HUD).
//! - This module extracts ONLY button presence & horizontal center `cx` from live frames, snaps to
//!   calibrated 4/5/6-slot grid geometry with **constant normalized button dimensions**, and applies
//!   temporal hysteresis (`>=2` frames to confirm appear, `>=4` frames to confirm vanish, EMA/deadband
//!   locked `dx` & locked `eff_slots`).

use crate::core::midway::mom_place::Place;
use crate::core::midway::pregame::hud_skill_slot_rect;
use crate::core::midway::shop::NormRect;

/// Standard fixed normalized `(icon_rect, plus_rect)` for `(slot_index, eff_slots)` shifted by `dx`.
/// Width, height, and Y are 100% deterministic constants of `(place, eff_slots)` — never derived
/// from noisy per-frame pixel spans!
pub fn fixed_hud_skill_rects(
    place: &Place,
    slot_index: u8,
    eff_slots: u8,
    is_ultimate: bool,
    dx_norm: f32,
) -> (NormRect, NormRect) {
    let n = eff_slots.clamp(4, 6);
    let idx = if is_ultimate {
        n - 1
    } else {
        slot_index.min(n - 1)
    };
    let mut icon_rect = hud_skill_slot_rect(place, idx, n);
    icon_rect.x = (icon_rect.x + dx_norm).clamp(0.0, (1.0 - icon_rect.w).max(0.0));

    let plus_w = icon_rect.w * 1.132;
    let plus_h = icon_rect.h * 0.604;
    let gap_y = plus_h * 0.39;
    let cx = icon_rect.x + icon_rect.w * 0.5;
    let plus_rect = NormRect {
        x: (cx - plus_w * 0.5).clamp(0.0, (1.0 - plus_w).max(0.0)),
        y: (icon_rect.y - gap_y - plus_h).max(0.0),
        w: plus_w,
        h: plus_h,
    };
    (icon_rect, plus_rect)
}

/// Fit `(eff_slots, dx_norm)` from live detected `+` button centers (ignoring noisy per-frame widths
/// except as a weak tie-breaker on 1-button frames) and return **fixed-size** normalized rects.
pub fn resolve_hud_skill_rects_fixed(
    place: &Place,
    slot_index: u8,
    total_slots: u8,
    is_ultimate: bool,
    plus_buttons: &[NormRect],
    locked_slots: Option<u8>,
) -> Option<(NormRect, NormRect, u8, f32)> {
    let screen_w = place.w().max(1.0) as f32;

    if plus_buttons.is_empty() {
        let eff_slots = locked_slots.unwrap_or(total_slots).clamp(4, 6);
        let (icon_rect, plus_rect) = fixed_hud_skill_rects(place, slot_index, eff_slots, is_ultimate, 0.0);
        return Some((icon_rect, plus_rect, eff_slots, 0.0));
    }

    let eff_16_9_w = place.full.min(place.w()).max(1.0) as f32;
    let to_16_9 = screen_w / eff_16_9_w;

    // Weak tie-breaker when only 1 button is visible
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

    let max_dx = 0.015 / to_16_9;
    let mut best_fit: Option<(u8, usize, f32, f32, Vec<f32>, f32)> = None;

    for n in [4u8, 5, 6] {
        let nom_cxs: Vec<f32> = (0..n)
            .map(|i| {
                let r = hud_skill_slot_rect(place, i, n);
                r.x + r.w * 0.5
            })
            .collect();
        let nom_pitch = (nom_cxs[1] - nom_cxs[0]).abs().max(0.01);
        let match_tol = nom_pitch * 0.28;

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
            let refined_dx = (dx + sum_err / matched as f32).clamp(-max_dx, max_dx);
            for (si, bcx) in pairs {
                let e16 = (bcx - (nom_cxs[si] + refined_dx)) * to_16_9;
                rss_16_9 += e16 * e16;
            }
            if matched > best_n_dx.0 || (matched == best_n_dx.0 && rss_16_9 < best_n_dx.1 - 1e-9) {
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
                    // Prefer previously locked_slots first, then width_pref (reliable pixel width),
                    // then GSI total_slots (which can misreport 6 on 4-slot heroes).
                    let cur_key = (
                        locked_slots == Some(n),
                        n == width_pref,
                        n == total_slots,
                    );
                    let best_key = (
                        locked_slots == Some(bn),
                        bn == width_pref,
                        bn == total_slots,
                    );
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

    // Hard anti-blind-draw invariant: a real detected gold `+` button must sit near `target_cx`
    let has_target = plus_buttons
        .iter()
        .any(|b| ((b.x + b.w * 0.5) - target_cx).abs() <= nom_pitch * 0.35);
    if !has_target {
        return None;
    }

    // Output FIXED standard dimensions locked to `(eff_slots, dx)` — zero raw pixel width/height jitter!
    let (icon_rect, plus_rect) = fixed_hud_skill_rects(place, slot_index, eff_slots, is_ultimate, dx);
    Some((icon_rect, plus_rect, eff_slots, dx))
}

/// Multi-frame temporal hysteresis & grid-lock tracker for 40Hz bottom-HUD gold `+` buttons.
/// - Requires `>= CONFIRM_FRAMES` (2) consecutive detections to appear.
/// - Requires `>= VANISH_FRAMES` (4) consecutive misses to vanish.
/// - Locks `eff_slots` and deadband-EMAs `dx_norm`, outputting constant-size normalized buttons so
///   bright terrain scrolling underneath NEVER stretches or flickers the skill-up prompt.
#[derive(Debug, Clone, Default)]
pub struct HudSkillPlusTracker {
    confirm_streak: u8,
    miss_streak: u8,
    active: bool,
    locked_slots: Option<u8>,
    smoothed_dx: f32,
    stable_buttons: Vec<NormRect>,
}

impl HudSkillPlusTracker {
    pub const CONFIRM_FRAMES: u8 = 2;
    pub const VANISH_FRAMES: u8 = 4;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.confirm_streak = 0;
        self.miss_streak = 0;
        self.active = false;
        self.locked_slots = None;
        self.smoothed_dx = 0.0;
        self.stable_buttons.clear();
    }

    pub fn locked_slots(&self) -> Option<u8> {
        self.locked_slots
    }

    pub fn stable_buttons(&self) -> &[NormRect] {
        if self.active {
            &self.stable_buttons
        } else {
            &[]
        }
    }

    /// Feed a raw frame's detected `+` buttons at `(place, gsi_total_slots)`.
    /// Returns `Some(stable_fixed_buttons)` if the visible state changed, or `None` if unchanged.
    pub fn update(
        &mut self,
        place: &Place,
        gsi_total_slots: u8,
        raw_buttons: &[NormRect],
    ) -> Vec<NormRect> {
        if raw_buttons.is_empty() {
            self.confirm_streak = 0;
            if self.active {
                self.miss_streak = self.miss_streak.saturating_add(1);
                if self.miss_streak >= Self::VANISH_FRAMES {
                    self.reset();
                }
            }
            return self.stable_buttons().to_vec();
        }

        self.miss_streak = 0;
        self.confirm_streak = self.confirm_streak.saturating_add(1);

        // Fit `(eff_slots, dx)` across all detected buttons using fixed grid centers
        let (eff_slots, raw_dx, matched_slot_indices) =
            self.fit_all_slots(place, gsi_total_slots, raw_buttons);

        if let Some(prev_n) = self.locked_slots {
            // Only change locked_slots if not active yet or raw matched slots strictly exceeds old
            if !self.active || (eff_slots != prev_n && matched_slot_indices.len() >= 3) {
                self.locked_slots = Some(eff_slots);
            }
        } else {
            self.locked_slots = Some(eff_slots);
        }
        let n = self.locked_slots.unwrap_or(eff_slots).clamp(4, 6);

        // EMA + deadband (`0.0015` norm ≈ 2.8px @ 1080p) on horizontal shift `dx`
        if !self.active {
            self.smoothed_dx = raw_dx;
        } else if (raw_dx - self.smoothed_dx).abs() > 0.0015 {
            self.smoothed_dx = self.smoothed_dx * 0.75 + raw_dx * 0.25;
        }

        // Synthesize strictly fixed-size normalized `+` rects for every matched slot index
        let mut fixed: Vec<NormRect> = matched_slot_indices
            .into_iter()
            .filter(|&si| si < n)
            .map(|si| {
                let (_, plus_r) = fixed_hud_skill_rects(place, si, n, false, self.smoothed_dx);
                plus_r
            })
            .collect();
        fixed.sort_by(|a, b| a.x.total_cmp(&b.x));
        fixed.dedup_by(|a, b| (a.x - b.x).abs() < 1e-4);

        if self.confirm_streak >= Self::CONFIRM_FRAMES {
            self.active = true;
        }
        if !fixed.is_empty() {
            self.stable_buttons = fixed;
        }
        self.stable_buttons().to_vec()
    }

    fn fit_all_slots(
        &self,
        place: &Place,
        gsi_total_slots: u8,
        raw_buttons: &[NormRect],
    ) -> (u8, f32, Vec<u8>) {
        let screen_w = place.w().max(1.0) as f32;
        let eff_16_9_w = place.full.min(place.w()).max(1.0) as f32;
        let to_16_9 = screen_w / eff_16_9_w;
        let max_dx = 0.015 / to_16_9;

        let mut best: Option<(u8, usize, f32, f32, Vec<u8>)> = None;
        for n in [4u8, 5, 6] {
            let nom_cxs: Vec<f32> = (0..n)
                .map(|i| {
                    let r = hud_skill_slot_rect(place, i, n);
                    r.x + r.w * 0.5
                })
                .collect();
            let nom_pitch = (nom_cxs[1] - nom_cxs[0]).abs().max(0.01);
            let match_tol = nom_pitch * 0.30;

            let mut cand_dxs = vec![0.0f32];
            for b in raw_buttons {
                let bcx = b.x + b.w * 0.5;
                for &ncx in &nom_cxs {
                    let d = bcx - ncx;
                    if d.abs() <= max_dx {
                        cand_dxs.push(d);
                    }
                }
            }

            let mut best_n = (0usize, f32::INFINITY, 0.0f32, Vec::new());
            for dx in cand_dxs {
                let mut used = [false; 6];
                let mut pairs: Vec<(u8, f32)> = Vec::new();
                let mut sum_err = 0.0f32;
                for b in raw_buttons {
                    let bcx = b.x + b.w * 0.5;
                    if let Some((si, err)) = nom_cxs
                        .iter()
                        .enumerate()
                        .filter(|&(si, _)| !used[si])
                        .map(|(si, &ncx)| (si, bcx - (ncx + dx)))
                        .min_by(|a, c| a.1.abs().total_cmp(&c.1.abs()))
                    {
                        if err.abs() <= match_tol {
                            used[si] = true;
                            sum_err += err;
                            pairs.push((si as u8, bcx));
                        }
                    }
                }
                if pairs.is_empty() {
                    continue;
                }
                let refined_dx = (dx + sum_err / pairs.len() as f32).clamp(-max_dx, max_dx);
                let mut rss = 0.0f32;
                for &(si, bcx) in &pairs {
                    let e = (bcx - (nom_cxs[si as usize] + refined_dx)) * to_16_9;
                    rss += e * e;
                }
                if pairs.len() > best_n.0 || (pairs.len() == best_n.0 && rss < best_n.1 - 1e-9) {
                    best_n = (
                        pairs.len(),
                        rss,
                        refined_dx,
                        pairs.into_iter().map(|(si, _)| si).collect(),
                    );
                }
            }

            if best_n.0 == 0 {
                continue;
            }
            let replace = match &best {
                None => true,
                Some((bn, bm, brss, _, _)) => {
                    if best_n.0 != *bm {
                        best_n.0 > *bm
                    } else if (best_n.1 - *brss).abs() > 1e-6 {
                        best_n.1 < *brss
                    } else {
                        let cur_key = (self.locked_slots == Some(n), n == gsi_total_slots);
                        let best_key = (self.locked_slots == Some(*bn), *bn == gsi_total_slots);
                        cur_key > best_key
                    }
                }
            };
            if replace {
                best = Some((n, best_n.0, best_n.1, best_n.2, best_n.3));
            }
        }

        match best {
            Some((n, _, _, dx, idxs)) => (n, dx, idxs),
            None => (
                self.locked_slots.unwrap_or(gsi_total_slots).clamp(4, 6),
                self.smoothed_dx,
                Vec::new(),
            ),
        }
    }
}

/// Cursor proximity avoidance opacity multiplier (`1.0` when cursor is outside the expanded rect;
/// `0.22` when cursor enters within `pad_norm` of `rect`), eliminating cursor occlusion & hover flicker.
pub fn cursor_proximity_alpha(
    cursor_norm: Option<(f32, f32)>,
    rect: NormRect,
    pad_norm: f32,
) -> f32 {
    let Some((cx, cy)) = cursor_norm else {
        return 1.0;
    };
    let pad = pad_norm.max(0.0);
    if cx >= rect.x - pad
        && cx <= rect.x + rect.w + pad
        && cy >= rect.y - pad
        && cy <= rect.y + rect.h + pad
    {
        0.22
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::mom_place::PixelRect;

    #[test]
    fn tracker_zero_jitter_under_bright_terrain_width_height_noise_and_hysteresis() {
        let place = Place::of(PixelRect::new(0, 0, 1920, 1080));
        let mut tracker = HudSkillPlusTracker::new();
        let (_, nom_q) = fixed_hud_skill_rects(&place, 0, 4, false, 0.0);
        let (_, nom_e) = fixed_hud_skill_rects(&place, 2, 4, false, 0.0);
        let cx_q = nom_q.x + nom_q.w * 0.5;
        let cx_e = nom_e.x + nom_e.w * 0.5;

        // Frame 1: single frame detection must NOT pop in prematurely (requires >=2 frames)
        let noisy1 = vec![
            NormRect { x: cx_q - 0.010, y: 0.820, w: 0.020, h: 0.021 },
            NormRect { x: cx_e - 0.018, y: 0.815, w: 0.036, h: 0.055 },
        ];
        assert!(tracker.update(&place, 4, &noisy1).is_empty());

        // Frame 2: confirmed appear -> exact fixed standard dimensions!
        let out2 = tracker.update(&place, 4, &noisy1);
        assert_eq!(out2.len(), 2);
        let base_w = out2[0].w;
        let base_h = out2[0].h;

        // Frames 3..10: inject wild 2x width & 3x height bright-terrain noise
        for f in 0..8 {
            let w_noise = if f % 2 == 0 { 0.019 } else { 0.037 };
            let h_noise = if f % 2 == 0 { 0.020 } else { 0.059 };
            let noisy = vec![
                NormRect { x: cx_q - w_noise * 0.5, y: 0.818, w: w_noise, h: h_noise },
                NormRect { x: cx_e - w_noise * 0.5, y: 0.824, w: w_noise, h: h_noise },
            ];
            let out = tracker.update(&place, 4, &noisy);
            assert_eq!(out.len(), 2);
            assert!((out[0].w - base_w).abs() < 1e-6, "width jittered under bright terrain!");
            assert!((out[0].h - base_h).abs() < 1e-6, "height jittered under bright terrain!");
            assert!((out[1].w - base_w).abs() < 1e-6);
            assert!((out[1].h - base_h).abs() < 1e-6);
        }

        // 3 consecutive misses must HOLD steady (requires >=4 misses to vanish)
        for _ in 0..3 {
            assert_eq!(tracker.update(&place, 4, &[]).len(), 2);
        }
        // 4th consecutive miss vanishes cleanly
        assert!(tracker.update(&place, 4, &[]).is_empty());
    }

    #[test]
    fn cursor_proximity_avoidance_dims_inside_pad_and_stays_opaque_outside() {
        let r = NormRect { x: 0.42, y: 0.82, w: 0.03, h: 0.025 };
        assert!((cursor_proximity_alpha(None, r, 0.02) - 1.0).abs() < 1e-6);
        assert!((cursor_proximity_alpha(Some((0.10, 0.10)), r, 0.02) - 1.0).abs() < 1e-6);
        assert!((cursor_proximity_alpha(Some((0.435, 0.830)), r, 0.02) - 0.22).abs() < 1e-6);
        assert!((cursor_proximity_alpha(Some((0.405, 0.830)), r, 0.02) - 0.22).abs() < 1e-6);
    }
}
