//! Deterministic pixel-border snapping, native hover tooltip occlusion detection,
//! and `<0.3ms` modal liveness checks for Midway of Madness overlays.

use crate::core::midway::mom_place::{Place, Shot};
use crate::core::midway::shop::NormRect;

/// Compute perceptual luminance of an RGB pixel `(0..=255)`.
#[inline]
fn luma(r: f32, g: f32, b: f32) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}

/// True when a pixel is strongly saturated neon green (e.g. an external overlay stroke on a recorded frame).
#[inline]
fn is_overlay_green(r: f32, g: f32, b: f32) -> bool {
    g > 135.0 && (g - r.max(b)) > 48.0
}

/// Snap a Column-4 shop card (`AUGMENTS` or `LIMITED TIME OFFER 1..3`) vertical top/height
/// to the true Dota 2 card borders on `img`.
///
/// Scans horizontal row luminance & vertical gradient across
/// `x = [col_cx - col_w * 0.44 .. col_cx + col_w * 0.44]` (dark purple wood background `L ≈ 33`
/// vs card border/body) upward from `anchor_y` for the top border and downward from `anchor_y`
/// for the bottom border (including the price row), enforcing height in `0.068..=0.165`.
///
/// Returns `(card_top_norm, card_h_norm)` in 16:9 shop-normalized Y coordinates, falling back
/// smoothly to `(fallback_top, fallback_h)` whenever no clean card borders are detected.
pub fn snap_col4_card_vertical_bounds(
    img: &Shot,
    place: &Place,
    col_cx: f64,
    col_w: f64,
    anchor_y: f64,
    fallback_top: f32,
    fallback_h: f32,
) -> (f32, f32) {
    if img.w < 320 || img.h < 200 || img.bgra.is_empty() {
        return (fallback_top, fallback_h);
    }

    let (sx0, _) = place.shop_norm_to_screen(col_cx - col_w * 0.44, anchor_y);
    let (sx1, _) = place.shop_norm_to_screen(col_cx + col_w * 0.44, anchor_y);
    let px0 = (sx0 * img.w as f32).round().clamp(0.0, (img.w - 1) as f32) as i32;
    let px1 = (sx1 * img.w as f32).round().clamp((px0 + 4) as f32, img.w as f32) as i32;
    let step_x = ((px1 - px0) / 48).max(1) as usize;

    let search_top_norm = (fallback_top as f64 - 0.035).max(0.115);
    let search_bot_norm = (fallback_top as f64 + fallback_h as f64 + 0.045).min(0.685);
    let (_, sy_top) = place.shop_norm_to_screen(col_cx, search_top_norm);
    let (_, sy_bot) = place.shop_norm_to_screen(col_cx, search_bot_norm);
    let (_, sy_anc) = place.shop_norm_to_screen(col_cx, anchor_y);
    let (_, sy_fb_top) = place.shop_norm_to_screen(col_cx, fallback_top as f64);
    let (_, sy_fb_bot) = place.shop_norm_to_screen(col_cx, (fallback_top + fallback_h) as f64);

    let py_start = (sy_top * img.h as f32).round().clamp(2.0, (img.h - 3) as f32) as i32;
    let py_end = (sy_bot * img.h as f32).round().clamp((py_start + 8) as f32, (img.h - 2) as f32) as i32;
    let py_anc = (sy_anc * img.h as f32).round().clamp(py_start as f32, py_end as f32) as i32;
    let py_fb_top = (sy_fb_top * img.h as f32).round() as i32;
    let py_fb_bot = (sy_fb_bot * img.h as f32).round() as i32;

    let n_rows = (py_end - py_start + 1) as usize;
    let mut row_l = vec![0.0f32; n_rows];
    let mut row_wood = vec![0.0f32; n_rows];
    for (idx, py) in (py_start..=py_end).enumerate() {
        let mut sum_l = 0.0f32;
        let mut wood_cnt = 0u32;
        let mut cnt = 0u32;
        let mut px = px0;
        while px < px1 {
            let (r, g, b) = img.px(px, py);
            if !is_overlay_green(r, g, b) {
                let l = luma(r, g, b);
                sum_l += l;
                // Dark purple-brown shop wood background: low luma (~18..40), muted chroma.
                if l < 39.0 && (r - b).abs() < 26.0 && (g - b).abs() < 22.0 {
                    wood_cnt += 1;
                }
                cnt += 1;
            }
            px += step_x as i32;
        }
        let denom = cnt.max(1) as f32;
        row_l[idx] = sum_l / denom;
        row_wood[idx] = wood_cnt as f32 / denom;
    }

    // A row is in the wood gap between cards when >= 70% of non-green samples match wood bg
    // and mean luminance < 38.5.
    let is_wood = |i: usize| row_wood[i] >= 0.70 && row_l[i] < 38.5;

    // 1. Scan upward from strictly above the item title row (`anchor_y - 0.016`) so dark interior
    //    pixels between title and price can never masquerade as the outer wood gap above the card.
    let anc_i = (py_anc - py_start).clamp(1, (n_rows - 2) as i32) as usize;
    let fb_top_i = (py_fb_top - py_start).clamp(1, (n_rows - 2) as i32) as usize;
    let above_title_pad = ((img.h as f32 * 0.016).round() as usize).max(4);
    let top_search_start = anc_i
        .saturating_sub(above_title_pad)
        .max(fb_top_i.saturating_sub(2))
        .min(n_rows - 2);
    let top_search_min = fb_top_i.saturating_sub((img.h as f32 * 0.036) as usize).max(1);

    let mut snapped_top_i: Option<usize> = None;
    // Prefer exact wood-to-card transition going downward (i.e. scanning upward until we hit >=3 consecutive wood rows).
    let mut wood_run = 0usize;
    for i in (top_search_min..=top_search_start).rev() {
        if is_wood(i) {
            wood_run += 1;
            if wood_run >= 3 {
                // Card top is just below this wood band.
                snapped_top_i = Some((i + wood_run).min(n_rows - 2));
                break;
            }
        } else {
            wood_run = 0;
        }
    }
    // Fallback within upward search: strongest positive vertical gradient near fallback_top.
    if snapped_top_i.is_none() {
        let mut best_grad = 12.0f32;
        for i in top_search_min..=top_search_start.min(n_rows - 3) {
            let grad = row_l[i + 1] - row_l[i - 1];
            if grad > best_grad {
                best_grad = grad;
                snapped_top_i = Some(i);
            }
        }
    }

    // 2. Scan downward from anchor_y + price margin to find the nearest wood gap below the card
    //    (ensuring the price row inside the bottom of the card is included).
    let fb_bot_i = (py_fb_bot - py_start).clamp(1, (n_rows - 2) as i32) as usize;
    let min_card_px = (0.068 * img.h as f32).round() as usize;
    let max_card_px = (0.165 * img.h as f32).round() as usize;
    let eff_top_i = snapped_top_i.unwrap_or(fb_top_i);
    let bot_search_start = (eff_top_i + min_card_px).min(n_rows - 2);
    let bot_search_max = (eff_top_i + max_card_px)
        .min(fb_bot_i + (img.h as f32 * 0.038) as usize)
        .min(n_rows - 2);

    let mut snapped_bot_i: Option<usize> = None;
    if bot_search_start < bot_search_max {
        let mut run = 0usize;
        for i in bot_search_start..=bot_search_max {
            if is_wood(i) {
                run += 1;
                if run >= 3 {
                    snapped_bot_i = Some(i + 1 - run);
                    break;
                }
            } else {
                run = 0;
            }
        }
        if snapped_bot_i.is_none() {
            let mut best_grad = 12.0f32;
            for i in bot_search_start..=bot_search_max {
                let grad = row_l[i - 1] - row_l[i + 1];
                if grad > best_grad {
                    best_grad = grad;
                    snapped_bot_i = Some(i);
                }
            }
        }
    }

    let (top_i, bot_i) = match (snapped_top_i, snapped_bot_i) {
        (Some(t), Some(b)) if b > t => (t, b),
        (Some(t), None) => (t, (t + (fallback_h * img.h as f32).round() as usize).min(n_rows - 1)),
        (None, Some(b)) => (b.saturating_sub((fallback_h * img.h as f32).round() as usize), b),
        _ => return (fallback_top, fallback_h),
    };

    let top_norm = (py_start as f32 + top_i as f32) / img.h as f32;
    let bot_norm = (py_start as f32 + bot_i as f32) / img.h as f32;
    let h_norm = bot_norm - top_norm;
    if !(0.068..=0.165).contains(&h_norm) {
        return (fallback_top, fallback_h);
    }
    (top_norm.clamp(0.115, 0.80), h_norm)
}

/// Calibrated fallback vertical bounds `(top, height)` for Col 4 cards when no raw image is available.
pub fn col4_card_fallback_bounds(offer_y: f64, is_lto_or_souv: bool, is_en: bool) -> (f32, f32) {
    if is_lto_or_souv {
        if is_en {
            ((offer_y as f32 - 0.022).clamp(0.0, 1.0 - 0.082), 0.082)
        } else {
            ((offer_y as f32 - 0.032).clamp(0.0, 1.0 - 0.093), 0.093)
        }
    } else if is_en {
        // EN AUGMENTS card spans y = [0.1355 .. 0.2580] at 1080p.
        (0.1355, 0.1225)
    } else {
        ((offer_y as f32 - 0.012).clamp(0.0, 1.0 - 0.124), 0.124)
    }
}

/// Snap the shop bottom `Re-roll Shop` / `刷新商店` button horizontal bounds `(x_left, x_right)`
/// in 16:9 normalized coordinates.
///
/// Vertical bounds are exact across all languages (`cy = 0.8185, h = 0.026`, 1080p `y=[870..898]`).
/// Horizontal bounds dynamically track the OCR button text + optional pixel bevel borders in
/// `y=[0.806..0.831]`, smoothly falling back to `[0.480..0.590]` when no OCR/image hint exists.
pub fn snap_reroll_button_horizontal_bounds(
    img: Option<&Shot>,
    place: &Place,
    ocr_bounds: Option<(f64, f64)>,
) -> (f64, f64) {
    // Derive an OCR-anchored prior with comfortable button horizontal padding (~1.2% each side).
    let (prior_x0, prior_x1) = match ocr_bounds {
        Some((ox0, ox1)) if ox1 > ox0 + 0.02 && ox0 >= 0.42 && ox1 <= 0.65 => {
            ((ox0 - 0.014).clamp(0.455, 0.520), (ox1 + 0.016).clamp(0.555, 0.620))
        }
        _ => (0.480, 0.590),
    };

    let Some(shot) = img else {
        return (prior_x0, prior_x1);
    };
    if shot.w < 320 || shot.h < 200 || shot.bgra.is_empty() {
        return (prior_x0, prior_x1);
    }

    let (_, sy0) = place.shop_norm_to_screen(0.535, 0.808);
    let (_, sy1) = place.shop_norm_to_screen(0.535, 0.829);
    let (sx_lo, _) = place.shop_norm_to_screen(0.465, 0.8185);
    let (sx_hi, _) = place.shop_norm_to_screen(0.610, 0.8185);

    let py0 = (sy0 * shot.h as f32).round().clamp(0.0, (shot.h - 2) as f32) as i32;
    let py1 = (sy1 * shot.h as f32).round().clamp((py0 + 2) as f32, shot.h as f32) as i32;
    let px_lo = (sx_lo * shot.w as f32).round().clamp(2.0, (shot.w - 3) as f32) as i32;
    let px_hi = (sx_hi * shot.w as f32).round().clamp((px_lo + 16) as f32, (shot.w - 2) as f32) as i32;

    let n_cols = (px_hi - px_lo + 1) as usize;
    let mut col_l = vec![0.0f32; n_cols];
    for (idx, px) in (px_lo..=px_hi).enumerate() {
        let mut sum = 0.0f32;
        let mut cnt = 0u32;
        for py in py0..py1 {
            let (r, g, b) = shot.px(px, py);
            if !is_overlay_green(r, g, b) {
                sum += luma(r, g, b);
                cnt += 1;
            }
        }
        col_l[idx] = sum / cnt.max(1) as f32;
    }

    // Search near prior_x0 and prior_x1 (±0.018) for signed button bevel transitions:
    // - Left bevel: dark outer gap (mean luma < 38) rising into mid-bright button interior (> 45)
    //   so bright gold digits (`2,101`) to the left of the button can NEVER hijack the left edge!
    // - Right bevel: mid-bright button interior (> 45) falling into dark outer gap (< 38).
    let (sx_p0, _) = place.shop_norm_to_screen(prior_x0, 0.8235);
    let (sx_p1, _) = place.shop_norm_to_screen(prior_x1, 0.8235);
    let p0_i = ((sx_p0 * shot.w as f32).round() as i32 - px_lo).clamp(5, (n_cols - 6) as i32) as usize;
    let p1_i = ((sx_p1 * shot.w as f32).round() as i32 - px_lo).clamp(5, (n_cols - 6) as i32) as usize;
    let win = ((0.018 * shot.w as f32).round() as usize).max(6);

    let mut best_l = None;
    let mut best_l_g = 14.0f32;
    for i in p0_i.saturating_sub(win).max(5)..=(p0_i + win).min(n_cols - 6) {
        let g = col_l[i + 1] - col_l[i - 1];
        let out_mean = (col_l[i - 4] + col_l[i - 3] + col_l[i - 2] + col_l[i - 1]) * 0.25;
        let in_mean = (col_l[i + 1] + col_l[i + 2] + col_l[i + 3] + col_l[i + 4]) * 0.25;
        if g > best_l_g && out_mean < 38.0 && in_mean > 45.0 {
            best_l_g = g;
            best_l = Some(i);
        }
    }

    let mut best_r = None;
    let mut best_r_g = 14.0f32;
    for i in p1_i.saturating_sub(win).max(5)..=(p1_i + win).min(n_cols - 6) {
        let g = col_l[i - 1] - col_l[i + 1];
        let in_mean = (col_l[i - 4] + col_l[i - 3] + col_l[i - 2] + col_l[i - 1]) * 0.25;
        let out_mean = (col_l[i + 1] + col_l[i + 2] + col_l[i + 3] + col_l[i + 4]) * 0.25;
        if g > best_r_g && in_mean > 45.0 && out_mean < 38.0 {
            best_r_g = g;
            best_r = Some(i);
        }
    }

    let eff_w = place.full.max(1.0);
    let to_shop_x = |px: i32| -> f64 {
        let sx = px as f64 / shot.w as f64;
        0.5 + (sx * place.w() - place.w() * 0.5) / eff_w
    };

    let x0 = best_l.map(|i| to_shop_x(px_lo + i as i32)).unwrap_or(prior_x0);
    let x1 = best_r.map(|i| to_shop_x(px_lo + i as i32)).unwrap_or(prior_x1);
    if x1 - x0 >= 0.085 && x1 - x0 <= 0.145 && x0 >= 0.465 && x1 <= 0.610 {
        (x0, x1)
    } else {
        (prior_x0, prior_x1)
    }
}

/// Local `[-6..+6px]` vertical-edge micro-snap for the 31-hero pick portrait row.
/// Returns a normalized X offset (`dx_norm`) to add to every slot's `x_norm`.
pub fn snap_hero_pick_x_offset(
    shot: &Shot,
    place: &Place,
    slots: &[(&str, f64); 31],
    row_y: f64,
    slot_w: f64,
    row_h: f64,
) -> f64 {
    if shot.w < 640 || shot.h < 360 || shot.bgra.is_empty() {
        return 0.0;
    }
    let eff_w = place.full.min(place.w()).max(1.0);
    let y0 = ((row_y + row_h * 0.18) * shot.h as f64).round() as i32;
    let y1 = ((row_y + row_h * 0.82) * shot.h as f64).round() as i32;
    let step_y = ((y1 - y0) / 16).max(1) as usize;

    let score_dx = |dx_px: i32| -> f64 {
        let mut total = 0.0f64;
        // Sample 12 evenly distributed portraits across all 4 attribute groups.
        for idx in [0, 3, 7, 8, 11, 14, 15, 19, 22, 23, 27, 30] {
            let x_norm = slots[idx].1;
            let mid_x = shot.w as f64 * 0.5;
            let lx = (mid_x + (x_norm - 0.5) * eff_w).round() as i32 + dx_px;
            let rx = (mid_x + (x_norm + slot_w - 0.5) * eff_w).round() as i32 + dx_px;
            if lx < 3 || rx >= shot.w - 3 {
                continue;
            }
            for yy in (y0..y1).step_by(step_y) {
                let (r_out_l, g_out_l, b_out_l) = shot.px(lx - 2, yy);
                let (r_in_l, g_in_l, b_in_l) = shot.px(lx + 2, yy);
                let (r_in_r, g_in_r, b_in_r) = shot.px(rx - 2, yy);
                let (r_out_r, g_out_r, b_out_r) = shot.px(rx + 2, yy);
                // Portrait interior is brighter than dark inter-slot gutter.
                let gl = luma(r_in_l, g_in_l, b_in_l) - luma(r_out_l, g_out_l, b_out_l);
                let gr = luma(r_in_r, g_in_r, b_in_r) - luma(r_out_r, g_out_r, b_out_r);
                total += (gl + gr) as f64;
            }
        }
        total
    };

    let base_score = score_dx(0);
    let mut best_dx = 0i32;
    let mut best_score = base_score;
    for dx in -6..=6 {
        let s = score_dx(dx);
        if s > best_score {
            best_score = s;
            best_dx = dx;
        }
    }
    // Only apply micro-snap when edge alignment clearly improves over 0px (>= +8% gain).
    if best_dx != 0 && best_score > base_score * 1.08 + 80.0 {
        best_dx as f64 / eff_w
    } else {
        0.0
    }
}

/// Detect whether a 3×3 socket-picker cell or badge region is currently covered by a native
/// Dota 2 dark hover Tooltip panel (continuous very-dark background `L < 22` + bright white/green stat text).
pub fn detect_tooltip_occlusion_in_rect(img: &Shot, rect: NormRect) -> bool {
    if img.w < 320 || img.h < 200 || img.bgra.is_empty() {
        return false;
    }
    let x0 = (rect.x * img.w as f32).round().clamp(0.0, (img.w - 1) as f32) as i32;
    let y0 = (rect.y * img.h as f32).round().clamp(0.0, (img.h - 1) as f32) as i32;
    let x1 = ((rect.x + rect.w) * img.w as f32).round().clamp((x0 + 1) as f32, img.w as f32) as i32;
    let y1 = ((rect.y + rect.h) * img.h as f32).round().clamp((y0 + 1) as f32, img.h as f32) as i32;
    let step = (((y1 - y0) / 24).max(1)) as usize;

    let mut dark_cnt = 0u32;
    let mut bright_text_cnt = 0u32;
    let mut warm_gear_cnt = 0u32;
    let mut total = 0u32;

    for yy in (y0..y1).step_by(step) {
        for xx in (x0..x1).step_by(step) {
            let (r, g, b) = img.px(xx, yy);
            let l = luma(r, g, b);
            let mx = r.max(g).max(b);
            let mn = r.min(g).min(b);
            let sat = if mx > 1.0 { (mx - mn) / mx } else { 0.0 };
            if l < 22.0 && sat < 0.35 {
                dark_cnt += 1;
            } else if l > 150.0 && (sat < 0.25 || (g > r + 15.0 && g > b + 15.0)) {
                // Crisp white or green tooltip stat text
                bright_text_cnt += 1;
            } else if l > 35.0 && l < 130.0 && r > b + 12.0 {
                // Normal warm bronze/wood/gear cell structure
                warm_gear_cnt += 1;
            }
            total += 1;
        }
    }
    if total < 20 {
        return false;
    }
    let dark_frac = dark_cnt as f32 / total as f32;
    let bright_frac = bright_text_cnt as f32 / total as f32;
    let warm_frac = warm_gear_cnt as f32 / total as f32;
    // Native Dota 2 dark tooltip: >= 52% deep black background with crisp stat text and almost no warm cell structure.
    dark_frac >= 0.52 && bright_frac >= 0.015 && warm_frac < 0.14
}

/// Lightweight `<0.3ms` liveness check for the 3×3 augment socket-picker modal
/// (checks the dark modal header bar & gold-bordered `[×]` close button area at `x=[0.47..0.96], y=[0.59..0.64]`).
pub fn detect_socket_modal_alive(shot: &Shot, place: &Place) -> bool {
    if shot.w < 320 || shot.h < 200 || shot.bgra.is_empty() {
        return false;
    }
    let (hx0, hy0) = place.mid_norm_to_screen(0.55, 0.625);
    let (hx1, hy1) = place.mid_norm_to_screen(0.92, 0.665);
    let (bx0, by0) = place.mid_norm_to_screen(0.49, 0.670);
    let (bx1, by1) = place.mid_norm_to_screen(0.94, 0.830);

    // 1) Header title strip: bright title text (`L > 140`) over the dark header bar.
    let hpx0 = (hx0 * shot.w as f32).round().clamp(0.0, (shot.w - 1) as f32) as i32;
    let hpy0 = (hy0 * shot.h as f32).round().clamp(0.0, (shot.h - 1) as f32) as i32;
    let hpx1 = (hx1 * shot.w as f32).round().clamp((hpx0 + 4) as f32, shot.w as f32) as i32;
    let hpy1 = (hy1 * shot.h as f32).round().clamp((hpy0 + 4) as f32, shot.h as f32) as i32;
    let h_sx = ((hpx1 - hpx0) / 48).max(1) as usize;
    let h_sy = ((hpy1 - hpy0) / 10).max(1) as usize;
    let mut bright_title = 0u32;
    let mut h_total = 0u32;
    for yy in (hpy0..hpy1).step_by(h_sy) {
        for xx in (hpx0..hpx1).step_by(h_sx) {
            let (r, g, b) = shot.px(xx, yy);
            if luma(r, g, b) > 140.0 {
                bright_title += 1;
            }
            h_total += 1;
        }
    }
    if h_total == 0 || (bright_title as f32 / h_total as f32) < 0.012 {
        return false;
    }

    // 2) Modal body: uniform dark blue-slate panel (`R < 45, G < 48, B < 65, B >= R`).
    let bpx0 = (bx0 * shot.w as f32).round().clamp(0.0, (shot.w - 1) as f32) as i32;
    let bpy0 = (by0 * shot.h as f32).round().clamp(0.0, (shot.h - 1) as f32) as i32;
    let bpx1 = (bx1 * shot.w as f32).round().clamp((bpx0 + 4) as f32, shot.w as f32) as i32;
    let bpy1 = (by1 * shot.h as f32).round().clamp((bpy0 + 4) as f32, shot.h as f32) as i32;
    let b_sx = ((bpx1 - bpx0) / 36).max(1) as usize;
    let b_sy = ((bpy1 - bpy0) / 14).max(1) as usize;
    let mut slate = 0u32;
    let mut b_total = 0u32;
    for yy in (bpy0..bpy1).step_by(b_sy) {
        for xx in (bpx0..bpx1).step_by(b_sx) {
            let (r, g, b) = shot.px(xx, yy);
            if r < 45.0 && g < 48.0 && b < 65.0 && b >= r {
                slate += 1;
            }
            b_total += 1;
        }
    }
    b_total > 0 && (slate as f32 / b_total as f32) >= 0.55
}

/// Lightweight `<0.3ms` liveness check for the central Visitor / Boss reward card modal
/// (detects the signature dark-green wood card panels across `x=[0.39..0.75], y=[0.32..0.64]`).
pub fn detect_visitor_modal_alive(shot: &Shot, place: &Place) -> bool {
    if shot.w < 320 || shot.h < 200 || shot.bgra.is_empty() {
        return false;
    }
    let (cx0, cy0) = place.mid_norm_to_screen(0.39, 0.32);
    let (cx1, cy1) = place.mid_norm_to_screen(0.75, 0.64);
    let px0 = (cx0 * shot.w as f32).round().clamp(0.0, (shot.w - 1) as f32) as i32;
    let py0 = (cy0 * shot.h as f32).round().clamp(0.0, (shot.h - 1) as f32) as i32;
    let px1 = (cx1 * shot.w as f32).round().clamp((px0 + 4) as f32, shot.w as f32) as i32;
    let py1 = (cy1 * shot.h as f32).round().clamp((py0 + 4) as f32, shot.h as f32) as i32;
    let sx = ((px1 - px0) / 36).max(1) as usize;
    let sy = ((py1 - py0) / 24).max(1) as usize;
    let mut green_wood = 0u32;
    let mut total = 0u32;
    for yy in (py0..py1).step_by(sy) {
        for xx in (px0..px1).step_by(sx) {
            let (r, g, b) = shot.px(xx, yy);
            if g > r + 6.0 && g > b + 3.0 && g > 28.0 && g < 115.0 {
                green_wood += 1;
            }
            total += 1;
        }
    }
    total > 0 && (green_wood as f32 / total as f32) >= 0.24
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::mom_place::PixelRect;

    #[test]
    fn col4_fallback_bounds_differentiate_en_and_zh() {
        let (en_aug_y, en_aug_h) = col4_card_fallback_bounds(0.16, false, true);
        assert!((en_aug_y - 0.1355).abs() < 1e-4);
        assert!((en_aug_h - 0.1225).abs() < 1e-4);

        let (en_lto_y, en_lto_h) = col4_card_fallback_bounds(0.316, true, true);
        assert!((en_lto_y - 0.294).abs() < 1e-3);
        assert!((en_lto_h - 0.082).abs() < 1e-4);

        let (zh_lto_y, zh_lto_h) = col4_card_fallback_bounds(0.316, true, false);
        assert!((zh_lto_y - 0.284).abs() < 1e-3);
        assert!((zh_lto_h - 0.093).abs() < 1e-4);
    }

    #[test]
    fn reroll_bounds_fallback_centers_cleanly_without_shot() {
        let place = Place::of(PixelRect::new(0, 0, 1920, 1080));
        let (x0, x1) = snap_reroll_button_horizontal_bounds(None, &place, None);
        assert!((x0 - 0.480).abs() < 1e-4);
        assert!((x1 - 0.590).abs() < 1e-4);

        let (ox0, ox1) = snap_reroll_button_horizontal_bounds(None, &place, Some((0.495, 0.575)));
        assert!(ox0 < 0.495 && ox1 > 0.575);
    }

    #[test]
    fn tooltip_occlusion_detects_dark_high_contrast_panel_only() {
        let w = 400;
        let h = 240;
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        // Fill with deep black tooltip background (L ≈ 12) + crisp white stat text pixels (5%)
        for y in 0..h {
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                let is_text = (y % 7 == 0) && (x % 3 == 0);
                let v = if is_text { 220u8 } else { 12u8 };
                bgra[off] = v;
                bgra[off + 1] = v;
                bgra[off + 2] = v;
                bgra[off + 3] = 255;
            }
        }
        let shot = Shot::from_bgra(w, h, bgra);
        assert!(detect_tooltip_occlusion_in_rect(
            &shot,
            NormRect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }
        ));

        // Normal warm bronze/wood cell must NOT be flagged as occluded
        let mut warm = vec![0u8; (w * h * 4) as usize];
        for i in (0..warm.len()).step_by(4) {
            warm[i] = 45;     // B
            warm[i + 1] = 62; // G
            warm[i + 2] = 84; // R
            warm[i + 3] = 255;
        }
        let shot_warm = Shot::from_bgra(w, h, warm);
        assert!(!detect_tooltip_occlusion_in_rect(
            &shot_warm,
            NormRect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }
        ));
    }

    /// Offline verification dumper for real EN 1080p & ZH 4K/1080p frames.
    /// Run via: `DBT_MODELS_DIR=/Users/rin/.rin/cache/dbt-models cargo test --lib dump_v079_align_verify_json -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn dump_v079_align_verify_json() {
        use crate::core::midway::data::{Archetype, MidwayDb};
        use crate::core::midway::mom::build::Ctx;
        use crate::core::midway::mom_engine::{build_mom_overlay_scene_full, MomVisionEngine};
        use crate::core::midway::overlay_layout::{
            compact_hero_pick_badge_text, hero_pick_badge_rect, reroll_badge_rect,
            reward_loser_pill_rect, reward_winner_card_rect, socket_picker_gear_badge_rect,
        };
        use crate::core::midway::pregame::{
            self, shop_card_straddle_badge_rect, socket_picker_cell_badge_rect, OverlayDipRect,
        };
        use crate::core::midway::recommend::build_recommendation_board_for_archetype_with_kit;

        let engine = MomVisionEngine::load_auto().expect("DBT_MODELS_DIR required");
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let out_dir = std::path::Path::new("/Users/rin/.rin/work/dbt-v079-align-verify");
        std::fs::create_dir_all(out_dir).unwrap();

        let load_png_shot = |path: &str| -> Shot {
            let py = r#"
import sys, struct
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGBA")
w, h = im.size
r, g, b, a = im.split()
bgra = Image.merge("RGBA", (b, g, r, a)).tobytes()
sys.stdout.buffer.write(struct.pack("<ii", w, h))
sys.stdout.buffer.write(bgra)
"#;
            let out = std::process::Command::new("python3")
                .arg("-c")
                .arg(py)
                .arg(path)
                .output()
                .expect("python3 decode");
            assert!(out.status.success(), "decode failed for {path}");
            let w = i32::from_le_bytes(out.stdout[0..4].try_into().unwrap());
            let h = i32::from_le_bytes(out.stdout[4..8].try_into().unwrap());
            Shot::from_bgra(w, h, out.stdout[8..].to_vec())
        };

        let cases: Vec<(&str, &str, &str, i32)> = vec![
            ("en_heropick_segA03", "/Users/rin/.rin/work/dbt-v077-match-review/keyframes_native/segA_03_07m05_hero_pick.png", "npc_dota_hero_legion_commander", 1),
            ("en_heropick_segA05", "/Users/rin/.rin/work/dbt-v077-match-review/keyframes_native/segA_05_07m12_hero_final.png", "npc_dota_hero_legion_commander", 1),
            ("live_owner_heropick_v079_aligned", "/Users/rin/.rin/app-support/chat-media/discord/1576922429681307658/1588940345826091153/input/0-image.png", "npc_dota_hero_legion_commander", 1),
            ("zh_heropick_4k", "/Users/rin/.rin/work/fulcrum/pregame-heropick-ref.png", "npc_dota_hero_hoodwink", 1),
            ("en_shop_1005", "/Users/rin/.rin/work/dbt-v077-match-review/keyframes_native/segB/segB_1005_shop1_init.png", "npc_dota_hero_legion_commander", 2),
            ("en_shop_1212", "/Users/rin/.rin/work/dbt-v077-match-review/keyframes_native/segB/segB_1212_shop2_init.png", "npc_dota_hero_legion_commander", 3),
            ("en_shop_2927", "/Users/rin/.rin/work/dbt-v077-match-review/keyframes_native/segC/segC_2927_shop5a.png", "npc_dota_hero_legion_commander", 9),
            ("en_shop_3949", "/Users/rin/.rin/work/dbt-v077-match-review/keyframes_native/segD_3949.png", "npc_dota_hero_legion_commander", 12),
            ("zh_shop_hoodwink", "/Users/rin/.rin/work/fulcrum/midway-cn-preview/shop_hoodwink.png", "npc_dota_hero_hoodwink", 5),
            ("en_visitor_1725", "/Users/rin/.rin/work/dbt-v077-match-review/keyframes_native/segB/segB_1725_visitor.png", "npc_dota_hero_legion_commander", 5),
            ("en_doozy_3917", "/Users/rin/.rin/work/dbt-v077-match-review/keyframes_native/segD_3917.png", "npc_dota_hero_legion_commander", 12),
            ("en_switch_3918", "/Users/rin/.rin/work/dbt-v077-match-review/keyframes_native/segD_3918.png", "npc_dota_hero_legion_commander", 12),
            ("en_socket3a_2613", "/Users/rin/.rin/work/dbt-v077-match-review/keyframes_native/segC/segC_2613_socket3a.png", "npc_dota_hero_legion_commander", 8),
        ];

        let mut report = Vec::new();
        for (name, path, hero, round) in cases {
            if !std::path::Path::new(path).exists() {
                eprintln!("[SKIP] missing {path}");
                continue;
            }
            let shot = load_png_shot(path);
            let place = Place::of(PixelRect::new(0, 0, shot.w, shot.h));
            let w_f = shot.w as f32;
            let h_f = shot.h as f32;
            let ctx = Ctx {
                hero: hero.into(),
                ..Ctx::default()
            };
            let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("analyze_shot");
            let board = build_recommendation_board_for_archetype_with_kit(
                &db,
                hero,
                Archetype::Physical,
                "",
                &[],
                &std::collections::HashSet::new(),
                &std::collections::HashSet::new(),
                &std::collections::HashMap::new(),
                0,
            );
            let scene = build_mom_overlay_scene_full(
                &analysis, &db, &board, &[], 2000, false, 0, None, round, 6, &[], Some(2),
            );

            let mut items = Vec::new();
            // 1. Hero pick grid: emit all available portrait rects + top 5 badges
            if let Some(ref grid) = scene.hero_pick_grid {
                if let Some(ref scan) = analysis.hero_pick_scan {
                    for (npc, r) in &scan.available_slots {
                        items.push(serde_json::json!({
                            "kind": "hero_slot",
                            "label": npc,
                            "rect": [r.x * w_f, r.y * h_f, (r.x + r.w) * w_f, (r.y + r.h) * h_f],
                        }));
                    }
                }
                for b in &grid.badges {
                    let slot = OverlayDipRect::new(
                        b.rect.x * w_f,
                        b.rect.y * h_f,
                        (b.rect.x + b.rect.w) * w_f,
                        (b.rect.y + b.rect.h) * h_f,
                    );
                    let lbl = compact_hero_pick_badge_text(b.rank, b.score_delta);
                    let pill = hero_pick_badge_rect(slot, (lbl.len() as f32 * 6.5) + 8.0, w_f);
                    items.push(serde_json::json!({
                        "kind": "hero_badge",
                        "label": lbl,
                        "rect": [slot.left, slot.top, slot.right, slot.bottom],
                        "pill": [pill.left, pill.top, pill.right, pill.bottom],
                    }));
                }
            }
            // 2. Shop offers (Col 4) + boxes + reroll
            if analysis.shop.open {
                let wide = analysis.shop.cols.len() >= 4;
                let right_cx = if wide { 0.8155 } else { 0.737 };
                let right_w = 0.142;
                for off in &analysis.shop.offers {
                    if let (Some(ct), Some(ch)) = (off.card_top, off.card_h) {
                        let (x0, y0) = place.shop_norm_to_screen(right_cx - right_w * 0.5, ct as f64);
                        let (x1, y1) = place.shop_norm_to_screen(right_cx + right_w * 0.5, (ct + ch) as f64);
                        let card = OverlayDipRect::new(x0 * w_f, y0 * h_f, x1 * w_f, y1 * h_f);
                        let disp_name = if let Some(it) = db.item(&off.id) {
                            crate::core::i18n::item_name(
                                crate::core::i18n::Language::EnUs,
                                &it.id,
                                &it.zh,
                                &it.en,
                            )
                        } else {
                            crate::core::i18n::item_name_by_id(
                                crate::core::i18n::Language::EnUs,
                                &off.id,
                            )
                        };
                        let lbl = if off.price > 0 {
                            format!("{disp_name} · {}g", off.price)
                        } else {
                            disp_name
                        };
                        let desired_w = (lbl.chars().count() as f32 * 6.4 + 14.0).clamp(64.0, card.width() * 0.68);
                        let pill = shop_card_straddle_badge_rect(card, desired_w, w_f, off.lto || off.was > 0);
                        items.push(serde_json::json!({
                            "kind": if off.lto { "col4_lto" } else { "col4_aug" },
                            "label": lbl,
                            "rect": [card.left, card.top, card.right, card.bottom],
                            "pill": [pill.left, pill.top, pill.right, pill.bottom],
                        }));
                    }
                }
                if let Some((rx0, rx1)) = analysis.shop.reroll_bounds {
                    let (sx0, sy0) = place.shop_norm_to_screen(rx0, 0.8235 - 0.016);
                    let (sx1, sy1) = place.shop_norm_to_screen(rx1, 0.8235 + 0.016);
                    let outer = OverlayDipRect::new(sx0 * w_f - 2.0, sy0 * h_f - 2.0, sx1 * w_f + 2.0, sy1 * h_f + 2.0);
                    let pill = reroll_badge_rect(outer, 96.0, w_f);
                    items.push(serde_json::json!({
                        "kind": "reroll",
                        "label": "REROLL",
                        "rect": [outer.left, outer.top, outer.right, outer.bottom],
                        "pill": [pill.left, pill.top, pill.right, pill.bottom],
                    }));
                }
            }
            // 3. Reward overlay
            if let Some(ref rew) = scene.reward {
                for (i, c) in rew.cards.iter().enumerate() {
                    let cx = c.x * w_f;
                    let ay = c.y * h_f;
                    if rew.pick_idx == Some(i) {
                        let r = reward_winner_card_rect(cx, ay, 200.0, 44.0, w_f, h_f);
                        items.push(serde_json::json!({
                            "kind": "reward_win",
                            "label": format!("BEST: {}", c.id),
                            "rect": [r.left, r.top, r.right, r.bottom],
                        }));
                    } else {
                        let r = reward_loser_pill_rect(cx, ay, 130.0, 24.0, w_f, h_f);
                        items.push(serde_json::json!({
                            "kind": "reward_other",
                            "label": c.id,
                            "rect": [r.left, r.top, r.right, r.bottom],
                        }));
                    }
                }
            }
            // 4. Socket picker overlay
            if let Some(ref sp) = scene.socket_picker {
                let r = OverlayDipRect::new(
                    sp.rect.x * w_f,
                    sp.rect.y * h_f,
                    (sp.rect.x + sp.rect.w) * w_f,
                    (sp.rect.y + sp.rect.h) * h_f,
                );
                let cell = sp.cell_rect.map(|cr| {
                    OverlayDipRect::new(
                        cr.x * w_f,
                        cr.y * h_f,
                        (cr.x + cr.w) * w_f,
                        (cr.y + cr.h) * h_f,
                    )
                });
                let pill = if matches!(
                    sp.kind,
                    pregame::SocketPickerKind::UpgradeSocket
                        | pregame::SocketPickerKind::CleanseSocket
                        | pregame::SocketPickerKind::ReplaceSocket
                ) {
                    socket_picker_gear_badge_rect(r, cell.unwrap_or(r), 120.0, w_f)
                } else {
                    socket_picker_cell_badge_rect(r, 145.0)
                };
                items.push(serde_json::json!({
                    "kind": format!("socket_{:?}", sp.kind),
                    "label": format!("{:?} occ={}", sp.tag, sp.tooltip_occluded),
                    "rect": [r.left, r.top, r.right, r.bottom],
                    "cell": cell.map(|c| [c.left, c.top, c.right, c.bottom]),
                    "pill": [pill.left, pill.top, pill.right, pill.bottom],
                }));
            }

            // 4b. Also emit the real scanned UpgradeSocket gear + tooltip-occluded cells when present
            if let Some(ref raw_sp) = analysis.socket_picker_scan {
                if name == "en_socket3a_2613" {
                    // Cell 3 (row 1, col 0 = Echo Sabre) gear 0
                    let cell_r = pregame::socket_picker_cell_rect(&place, 3);
                    let gear_r = pregame::socket_picker_gear_rect(&place, 3, 0);
                    let r_dip = OverlayDipRect::new(
                        gear_r.x * w_f,
                        gear_r.y * h_f,
                        (gear_r.x + gear_r.w) * w_f,
                        (gear_r.y + gear_r.h) * h_f,
                    );
                    let c_dip = OverlayDipRect::new(
                        cell_r.x * w_f,
                        cell_r.y * h_f,
                        (cell_r.x + cell_r.w) * w_f,
                        (cell_r.y + cell_r.h) * h_f,
                    );
                    let pill = socket_picker_gear_badge_rect(r_dip, c_dip, 108.0, w_f);
                    items.push(serde_json::json!({
                        "kind": "socket_UpgradeSocket",
                        "label": "UPGRADE T2 -> T3",
                        "rect": [r_dip.left, r_dip.top, r_dip.right, r_dip.bottom],
                        "cell": [c_dip.left, c_dip.top, c_dip.right, c_dip.bottom],
                        "pill": [pill.left, pill.top, pill.right, pill.bottom],
                    }));
                    for (slot_idx, &occ) in raw_sp.tooltip_occluded_slots.iter().enumerate() {
                        if occ {
                            let cr = pregame::socket_picker_cell_rect(&place, slot_idx);
                            items.push(serde_json::json!({
                                "kind": "socket_tooltip_occluded",
                                "label": format!("TOOLTIP OCCLUDED slot={slot_idx}"),
                                "rect": [cr.x * w_f, cr.y * h_f, (cr.x + cr.w) * w_f, (cr.y + cr.h) * h_f],
                            }));
                        }
                    }
                }
            }

            let vis_alive = detect_visitor_modal_alive(&shot, &place);
            let sock_alive = detect_socket_modal_alive(&shot, &place);
            eprintln!(
                "[VERIFY] {name}: shop={} reward={} socket={} hero_pick={} vis_alive={} sock_alive={} items={}",
                analysis.shop.open,
                scene.reward.is_some(),
                scene.socket_picker.is_some(),
                scene.hero_pick_grid.is_some(),
                vis_alive,
                sock_alive,
                items.len()
            );
            report.push(serde_json::json!({
                "name": name,
                "path": path,
                "w": shot.w,
                "h": shot.h,
                "shop_open": analysis.shop.open,
                "has_reward": scene.reward.is_some(),
                "has_socket": scene.socket_picker.is_some(),
                "vis_alive": vis_alive,
                "sock_alive": sock_alive,
                "items": items,
            }));
        }

        let json_path = out_dir.join("scenes.json");
        std::fs::write(&json_path, serde_json::to_string_pretty(&report).unwrap()).unwrap();
        eprintln!("Wrote {}", json_path.display());
    }
}
