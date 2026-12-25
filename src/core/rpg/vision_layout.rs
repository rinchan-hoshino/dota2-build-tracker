//! Normalized 16:9 (1080p / 1440p / 4K) & pillarboxed 21:9 ROI coordinate mapping,
//! scene discriminator (Shop / TrioPopup / Combat), and cross-platform OCR price parser
//! for Fulcrum Mode 2 (Dark Carnival Act II / Midway of Madness).

use crate::core::rpg::catalog::RpgCatalogDb;
use crate::core::rpg::shop_solver::{TrioCardKind, ICON_CONFIDENCE_THRESHOLD};
use crate::core::vision::{crop_rgb24, PixelRect, RpgIconMatcher};

/// Shop grid column mode (3-column or 4-column layout).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopLayoutMode {
    Cols3,
    Cols4,
}

impl ShopLayoutMode {
    pub fn cols(self) -> usize {
        match self {
            ShopLayoutMode::Cols3 => 3,
            ShopLayoutMode::Cols4 => 4,
        }
    }

    pub fn rows(self) -> usize {
        2
    }
}

/// Screen pixel rectangles for a single shop card slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShopSlotRects {
    pub slot_idx: u8,
    pub card_rect: PixelRect,
    pub icon_rect: PixelRect,
    pub title_rect: PixelRect,
    pub price_rect: PixelRect,
}

/// Complete shop grid ROI layout for a client window resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopGridLayout {
    pub mode: ShopLayoutMode,
    pub panel_rect: PixelRect,
    pub slots: Vec<ShopSlotRects>,
    pub reroll_rect: PixelRect,
}

/// Screen pixel rectangles for a single 3-pick-1 souvenir/affix/event card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrioSlotRects {
    pub slot_idx: u8,
    pub card_rect: PixelRect,
    pub icon_rect: PixelRect,
    pub title_rect: PixelRect,
}

/// Complete 3-pick-1 popup ROI layout for a client window resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrioPopupLayout {
    pub panel_rect: PixelRect,
    pub cards: [TrioSlotRects; 3],
}

/// Detected Mode 2 screen scene. Overlay badges are strictly hidden in `Combat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RpgScreenScene {
    Combat,
    Shop(ShopLayoutMode),
    TrioPopup,
}

/// Compute the centered 16:9 virtual viewport inside `(win_w, win_h)`.
/// Automatically pillarboxes 21:9 ultrawide (e.g. `3440×1440`) and letterboxes narrower ratios.
#[inline]
fn virtual_16_9_bounds(win_w: u32, win_h: u32) -> (f64, f64, f64, f64) {
    let fw = win_w as f64;
    let fh = win_h as f64;
    let target_aspect = 16.0 / 9.0;
    let cur_aspect = if fh > 0.0 { fw / fh } else { target_aspect };
    if cur_aspect >= target_aspect {
        let eff_w = fh * target_aspect;
        let x0 = (fw - eff_w) * 0.5;
        (x0, 0.0, eff_w, fh)
    } else {
        let eff_h = fw / target_aspect;
        let y0 = (fh - eff_h) * 0.5;
        (0.0, y0, fw, eff_h)
    }
}

#[inline]
fn norm_rect(
    vx: f64,
    vy: f64,
    vw: f64,
    vh: f64,
    nx: f64,
    ny: f64,
    nw: f64,
    nh: f64,
    win_w: u32,
    win_h: u32,
) -> PixelRect {
    let x = (vx + vw * nx).round().clamp(0.0, win_w.saturating_sub(1) as f64) as u32;
    let y = (vy + vh * ny).round().clamp(0.0, win_h.saturating_sub(1) as f64) as u32;
    let max_w = win_w.saturating_sub(x).max(1);
    let max_h = win_h.saturating_sub(y).max(1);
    let w = ((vw * nw).round().max(1.0) as u32).min(max_w);
    let h = ((vh * nh).round().max(1.0) as u32).min(max_h);
    PixelRect { x, y, w, h }
}

/// Compute normalized Dark Carnival shop grid ROIs (3-column or 4-column, 2 rows + reroll button).
/// Matches the centered-left shop overlay geometry leaving the right companion strip clear.
pub fn shop_grid_layout(win_w: u32, win_h: u32, mode: ShopLayoutMode) -> ShopGridLayout {
    let (vx, vy, vw, vh) = virtual_16_9_bounds(win_w, win_h);

    let panel_rect = norm_rect(vx, vy, vw, vh, 0.045, 0.145, 0.670, 0.610, win_w, win_h);
    let cols = mode.cols();
    let rows = mode.rows();

    let grid_x = 0.062;
    let grid_y = 0.215;
    let grid_w = 0.636;
    let grid_h = 0.435;
    let gap_x = 0.012;
    let gap_y = 0.020;

    let card_w = (grid_w - gap_x * (cols as f64 - 1.0)) / (cols as f64);
    let card_h = (grid_h - gap_y * (rows as f64 - 1.0)) / (rows as f64);

    let mut slots = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let slot_idx = (r * cols + c) as u8;
            let cx = grid_x + (c as f64) * (card_w + gap_x);
            let cy = grid_y + (r as f64) * (card_h + gap_y);
            let card_rect = norm_rect(vx, vy, vw, vh, cx, cy, card_w, card_h, win_w, win_h);

            // Icon sits in the upper-left interior of the card (4:3 aspect)
            let icon_rect = norm_rect(
                vx,
                vy,
                vw,
                vh,
                cx + card_w * 0.075,
                cy + card_h * 0.18,
                card_w * 0.26,
                card_h * 0.31,
                win_w,
                win_h,
            );
            // Title sits in the upper-right interior of the card (used for OCR fallback)
            let title_rect = norm_rect(
                vx,
                vy,
                vw,
                vh,
                cx + card_w * 0.37,
                cy + card_h * 0.16,
                card_w * 0.56,
                card_h * 0.22,
                win_w,
                win_h,
            );
            // Price pill sits in the lower-right interior of the card
            let price_rect = norm_rect(
                vx,
                vy,
                vw,
                vh,
                cx + card_w * 0.56,
                cy + card_h * 0.72,
                card_w * 0.37,
                card_h * 0.20,
                win_w,
                win_h,
            );
            slots.push(ShopSlotRects {
                slot_idx,
                card_rect,
                icon_rect,
                title_rect,
                price_rect,
            });
        }
    }

    // Reroll button sits cleanly below row 2 on the bottom-left of the shop panel
    let reroll_rect = norm_rect(vx, vy, vw, vh, 0.062, 0.678, 0.145, 0.056, win_w, win_h);

    ShopGridLayout {
        mode,
        panel_rect,
        slots,
        reroll_rect,
    }
}

/// Compute normalized 3-pick-1 souvenir/affix/event popup ROIs (3 vertical cards).
pub fn trio_popup_layout(win_w: u32, win_h: u32) -> TrioPopupLayout {
    let (vx, vy, vw, vh) = virtual_16_9_bounds(win_w, win_h);

    let panel_rect = norm_rect(vx, vy, vw, vh, 0.055, 0.210, 0.585, 0.575, win_w, win_h);
    let card_w = 0.175;
    let card_h = 0.455;
    let gap_x = 0.018;
    let start_x = 0.068;
    let start_y = 0.295;

    let mut cards = [TrioSlotRects {
        slot_idx: 0,
        card_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        icon_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        title_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
    }; 3];

    for i in 0..3 {
        let cx = start_x + (i as f64) * (card_w + gap_x);
        let card_rect = norm_rect(vx, vy, vw, vh, cx, start_y, card_w, card_h, win_w, win_h);
        let icon_rect = norm_rect(
            vx,
            vy,
            vw,
            vh,
            cx + card_w * 0.26,
            start_y + card_h * 0.15,
            card_w * 0.48,
            card_h * 0.24,
            win_w,
            win_h,
        );
        let title_rect = norm_rect(
            vx,
            vy,
            vw,
            vh,
            cx + card_w * 0.10,
            start_y + card_h * 0.43,
            card_w * 0.80,
            card_h * 0.12,
            win_w,
            win_h,
        );
        cards[i] = TrioSlotRects {
            slot_idx: i as u8,
            card_rect,
            icon_rect,
            title_rect,
        };
    }

    TrioPopupLayout { panel_rect, cards }
}

/// Measure mean luminance (0.0..=1.0) of a dark modal panel region.
fn region_mean_luma(frame_rgb: &[u8], fw: usize, fh: usize, rect: PixelRect) -> f32 {
    let Some(sub) = crop_rgb24(frame_rgb, fw, fh, rect) else {
        return 1.0;
    };
    if sub.is_empty() {
        return 1.0;
    }
    let mut sum = 0.0f64;
    let mut count = 0usize;
    for px in sub.chunks_exact(3).step_by(7) {
        sum += 0.299 * (px[0] as f64) + 0.587 * (px[1] as f64) + 0.114 * (px[2] as f64);
        count += 1;
    }
    if count == 0 {
        1.0
    } else {
        (sum / (count as f64 * 255.0)) as f32
    }
}

/// Classify whether the current Dota 2 frame displays the Dark Carnival Shop, a 3-pick-1 popup,
/// or normal Combat (in which case overlay badges must be immediately hidden).
pub fn detect_rpg_scene(
    frame_rgb: &[u8],
    win_w: u32,
    win_h: u32,
    matcher: &RpgIconMatcher,
) -> RpgScreenScene {
    if win_w < 640 || win_h < 360 || frame_rgb.len() < (win_w as usize) * (win_h as usize) * 3 {
        return RpgScreenScene::Combat;
    }

    let fw = win_w as usize;
    let fh = win_h as usize;

    let shop4 = shop_grid_layout(win_w, win_h, ShopLayoutMode::Cols4);
    let shop3 = shop_grid_layout(win_w, win_h, ShopLayoutMode::Cols3);
    let trio = trio_popup_layout(win_w, win_h);

    let shop_dark = region_mean_luma(frame_rgb, fw, fh, shop4.panel_rect) <= 0.34;
    let trio_dark = region_mean_luma(frame_rgb, fw, fh, trio.panel_rect) <= 0.34;

    let mut shop4_hits = 0usize;
    let mut shop3_hits = 0usize;
    if shop_dark {
        let s4 = matcher.scan_shop_icons(frame_rgb, win_w, win_h, &shop4, ICON_CONFIDENCE_THRESHOLD);
        shop4_hits = s4.iter().filter(|(_, id, _)| id.is_some()).count();

        let s3 = matcher.scan_shop_icons(frame_rgb, win_w, win_h, &shop3, ICON_CONFIDENCE_THRESHOLD);
        shop3_hits = s3.iter().filter(|(_, id, _)| id.is_some()).count();
    }

    let mut trio_hits = 0usize;
    if trio_dark {
        let tr = matcher.scan_trio_icons(frame_rgb, win_w, win_h, &trio, ICON_CONFIDENCE_THRESHOLD);
        trio_hits = tr.iter().filter(|(_, id, _)| id.is_some()).count();
    }

    // Require >= 2 confident icon matches for Shop or >= 2 for TrioPopup to avoid combat false positives
    if shop4_hits >= 2 || shop3_hits >= 2 || trio_hits >= 2 {
        if trio_hits >= 2 && trio_hits >= shop4_hits && trio_hits >= shop3_hits {
            return RpgScreenScene::TrioPopup;
        }
        if shop4_hits >= shop3_hits {
            return RpgScreenScene::Shop(ShopLayoutMode::Cols4);
        }
        return RpgScreenScene::Shop(ShopLayoutMode::Cols3);
    }

    RpgScreenScene::Combat
}

/// Pure cross-platform shop price text parser with strict confidence scoring.
/// Handles clean & noisy OCR formats: `"420"`, `"1,280g"`, `"380 金"`, `"1 250 G"`, `"420金"`.
/// Returns `None` on empty, garbled, ambiguous, or implausible values (which forces `ShopAction::Uncertain` -> `?`).
pub fn parse_price_text(raw: &str) -> Option<(u32, f32)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 24 {
        return None;
    }

    // Reject strings containing explicit unknown/error markers
    if trimmed.contains('?') || trimmed.contains('？') || trimmed.contains("未知") {
        return None;
    }

    let mut digits = String::new();
    let mut noise_chars = 0usize;
    let mut started_digits = false;
    let mut ended_digits = false;
    let mut saw_currency_hint = false;

    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            if ended_digits {
                // Two disjoint numbers (e.g. "120 350") => ambiguous OCR line
                return None;
            }
            started_digits = true;
            digits.push(ch);
        } else if ch == ',' || ch == '.' || ch == '，' {
            // Thousand separator only valid inside digit run
            if !started_digits || ended_digits {
                noise_chars += 1;
            }
        } else if ch.is_whitespace() {
            if started_digits {
                ended_digits = true;
            }
        } else if matches!(ch, 'g' | 'G' | '金' | '币') {
            saw_currency_hint = true;
            if started_digits {
                ended_digits = true;
            }
        } else {
            noise_chars += 1;
            if started_digits {
                ended_digits = true;
            }
        }
    }

    if digits.is_empty() || digits.len() > 5 {
        return None;
    }
    if noise_chars > 1 {
        return None;
    }

    let value: u32 = digits.parse().ok()?;
    // Plausible Dark Carnival shop item price range: 25..=25000 gold
    if !(25..=25_000).contains(&value) {
        return None;
    }

    let mut conf = 0.96f32;
    if noise_chars == 1 {
        conf -= 0.12;
    }
    if saw_currency_hint {
        conf = (conf + 0.02).min(0.99);
    }
    Some((value, conf))
}

fn normalize_title_for_match(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '·' | ':' | '：' | '-' | '_' | '\'' | '’'))
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Safe OCR title fallback for shop items when icon NCC is below threshold (e.g. custom antiques).
/// Strictly requires an exact or unique `>= 2`-char match against `RpgCatalogDb`; ambiguous or noisy
/// OCR strings return `None` so the card honestly falls back to `?`.
pub fn match_shop_item_by_title(db: &RpgCatalogDb, raw_title: &str) -> Option<(String, f32)> {
    let norm = normalize_title_for_match(raw_title);
    if norm.chars().count() < 2 {
        return None;
    }

    // 1. Exact Chinese name match (highest confidence)
    for it in &db.catalog.items {
        if normalize_title_for_match(&it.zh_name) == norm {
            return Some((it.item_id.clone(), 0.90));
        }
    }

    // 2. Exact English item_id stem match (e.g. "Minotaur Horn" -> "item_dc_minotaur_horn")
    for it in &db.catalog.items {
        let stem = it
            .item_id
            .strip_prefix("item_dc_")
            .or_else(|| it.item_id.strip_prefix("item_"))
            .unwrap_or(&it.item_id);
        if normalize_title_for_match(stem) == norm {
            return Some((it.item_id.clone(), 0.88));
        }
    }

    // 3. Unique substring match (only if >= 3 chars and matches exactly 1 item)
    if norm.chars().count() >= 3 {
        let mut hits: Vec<&str> = Vec::new();
        for it in &db.catalog.items {
            let zh_norm = normalize_title_for_match(&it.zh_name);
            if zh_norm.contains(&norm) || (zh_norm.chars().count() >= 3 && norm.contains(&zh_norm)) {
                hits.push(it.item_id.as_str());
            }
        }
        if hits.len() == 1 {
            return Some((hits[0].to_string(), 0.82));
        }
    }

    None
}

/// Safe OCR title fallback for 3-pick-1 souvenir/affix cards when icon NCC is below threshold.
/// Returns `None` on any ambiguous or unclear OCR string.
pub fn match_trio_by_title(
    db: &RpgCatalogDb,
    raw_title: &str,
) -> Option<(TrioCardKind, String, f32)> {
    let norm = normalize_title_for_match(raw_title);
    if norm.chars().count() < 2 {
        return None;
    }

    // 1. Exact match on souvenir or affix Chinese name
    for s in &db.catalog.souvenirs {
        if normalize_title_for_match(&s.zh_name) == norm {
            return Some((TrioCardKind::Souvenir, s.souvenir_id.clone(), 0.90));
        }
    }
    for a in &db.catalog.affixes {
        if normalize_title_for_match(&a.zh_name) == norm {
            return Some((TrioCardKind::Affix, a.affix_id.clone(), 0.90));
        }
    }

    // 2. Unique substring match (>= 3 chars, exactly 1 hit across souvenirs + affixes)
    if norm.chars().count() >= 3 {
        let mut hits: Vec<(TrioCardKind, &str)> = Vec::new();
        for s in &db.catalog.souvenirs {
            let zn = normalize_title_for_match(&s.zh_name);
            if zn.contains(&norm) || (zn.chars().count() >= 3 && norm.contains(&zn)) {
                hits.push((TrioCardKind::Souvenir, s.souvenir_id.as_str()));
            }
        }
        for a in &db.catalog.affixes {
            let zn = normalize_title_for_match(&a.zh_name);
            if zn.contains(&norm) || (zn.chars().count() >= 3 && norm.contains(&zn)) {
                hits.push((TrioCardKind::Affix, a.affix_id.as_str()));
            }
        }
        if hits.len() == 1 {
            return Some((hits[0].0, hits[0].1.to_string(), 0.82));
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::atlas::PortraitAtlas;
    use crate::core::rpg::catalog::RpgCatalogDb;
    use crate::core::rpg::shop_solver::{
        solve_shop, ShopAction, ShopCardObservation, PRICE_CONFIDENCE_THRESHOLD,
    };
    use crate::core::rpg::tracker::BuildTracker;
    use crate::core::vision::decode_jpeg_rgb24;
    use std::path::Path;
    use std::time::Instant;

    fn rects_overlap(a: PixelRect, b: PixelRect) -> bool {
        let ax2 = a.x + a.w;
        let ay2 = a.y + a.h;
        let bx2 = b.x + b.w;
        let by2 = b.y + b.h;
        a.x < bx2 && bx2 > a.x && b.x < ax2 && a.y < by2 && b.y < ay2
    }

    fn rect_inside(r: PixelRect, win_w: u32, win_h: u32) -> bool {
        r.w > 0 && r.h > 0 && r.x + r.w <= win_w && r.y + r.h <= win_h
    }

    /// G-P1-2: Multi-resolution ROI monotonicity & non-overlap across 1080p, 1440p, 4K, and 21:9.
    #[test]
    fn g_p1_2_multi_resolution_rois_non_overlapping_and_in_bounds() {
        for (w, h) in [
            (1920u32, 1080u32),
            (2560, 1440),
            (3840, 2160),
            (3440, 1440), // 21:9 ultrawide pillarboxed
        ] {
            for mode in [ShopLayoutMode::Cols3, ShopLayoutMode::Cols4] {
                let shop = shop_grid_layout(w, h, mode);
                assert!(rect_inside(shop.panel_rect, w, h));
                assert!(rect_inside(shop.reroll_rect, w, h));
                assert_eq!(shop.slots.len(), mode.cols() * mode.rows());

                for (i, s) in shop.slots.iter().enumerate() {
                    assert!(rect_inside(s.card_rect, w, h));
                    assert!(rect_inside(s.icon_rect, w, h));
                    assert!(rect_inside(s.title_rect, w, h));
                    assert!(rect_inside(s.price_rect, w, h));
                    assert!(!rects_overlap(s.card_rect, shop.reroll_rect));
                    assert!(!rects_overlap(s.icon_rect, s.price_rect));
                    assert!(!rects_overlap(s.icon_rect, s.title_rect));
                    assert!(!rects_overlap(s.title_rect, s.price_rect));
                    for (j, other) in shop.slots.iter().enumerate() {
                        if i != j {
                            assert!(
                                !rects_overlap(s.card_rect, other.card_rect),
                                "shop slot {i} overlaps {j} at {w}x{h} ({mode:?})"
                            );
                        }
                    }
                }
            }

            let trio = trio_popup_layout(w, h);
            assert!(rect_inside(trio.panel_rect, w, h));
            for i in 0..3 {
                assert!(rect_inside(trio.cards[i].card_rect, w, h));
                assert!(rect_inside(trio.cards[i].icon_rect, w, h));
                assert!(rect_inside(trio.cards[i].title_rect, w, h));
                assert!(!rects_overlap(trio.cards[i].icon_rect, trio.cards[i].title_rect));
                for j in (i + 1)..3 {
                    assert!(
                        !rects_overlap(trio.cards[i].card_rect, trio.cards[j].card_rect),
                        "trio card {i} overlaps {j} at {w}x{h}"
                    );
                }
            }
        }
    }

    /// Helper: nearest-neighbor blit RGB24 image into a canvas rectangle with optional noise or occlusion.
    fn blit_scaled_rgb24(
        canvas: &mut [u8],
        cw: usize,
        dst: PixelRect,
        src: &[u8],
        sw: usize,
        sh: usize,
        noise_amp: i32,
        occlude_blur: bool,
    ) {
        for y in 0..dst.h as usize {
            let sy = (y * sh) / (dst.h as usize).max(1);
            for x in 0..dst.w as usize {
                let sx = (x * sw) / (dst.w as usize).max(1);
                let si = (sy * sw + sx) * 3;
                let di = ((dst.y as usize + y) * cw + (dst.x as usize + x)) * 3;
                if occlude_blur {
                    // Simulate dark hover tooltip / heavy blur occlusion over the card icon
                    canvas[di] = 16;
                    canvas[di + 1] = 18;
                    canvas[di + 2] = 22;
                } else {
                    let n = (((x * 17 + y * 13) % 9) as i32 - 4) * noise_amp;
                    canvas[di] = (src[si] as i32 + n).clamp(0, 255) as u8;
                    canvas[di + 1] = (src[si + 1] as i32 + n).clamp(0, 255) as u8;
                    canvas[di + 2] = (src[si + 2] as i32 + n).clamp(0, 255) as u8;
                }
            }
        }
    }

    /// G-P1-3: Offline visual recognition, price parsing, occlusion safety, and latency regression suite.
    #[test]
    fn g_p1_3_offline_visual_price_and_occlusion_regression_suite() {
        let cat_bytes = include_bytes!("../../../assets/rpg_catalog.json");
        let icon_bytes = include_bytes!("../../../assets/rpg_icons.bin");
        let db = RpgCatalogDb::from_json(cat_bytes).expect("catalog parse");
        let atlas = PortraitAtlas::parse(icon_bytes).expect("atlas parse");

        let t0 = Instant::now();
        let matcher = RpgIconMatcher::from_atlas_and_catalog(icon_bytes, &db).expect("matcher init");
        let init_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(matcher.total_templates() >= 600);

        // 1. Unoccluded Top-1 recognition across 1080p & 1440p canvases with light resampling noise
        let mut total_unoccluded = 0usize;
        let mut correct_unoccluded = 0usize;
        let mut scan_ms_total = 0.0f64;
        let mut scan_frames = 0usize;

        let sample_items: Vec<_> = db.catalog.items.iter().take(32).collect();
        for &(cw, ch) in &[(1920u32, 1080u32), (2560u32, 1440u32)] {
            let layout = shop_grid_layout(cw, ch, ShopLayoutMode::Cols4);
            for chunk in sample_items.chunks(8) {
                let mut canvas = vec![15u8; (cw as usize) * (ch as usize) * 3];
                for (slot, it) in layout.slots.iter().zip(chunk.iter()) {
                    let jpeg = atlas.get(it.icon_id).expect("icon bytes");
                    let (sw, sh, rgb) = decode_jpeg_rgb24(jpeg).expect("decode jpeg");
                    blit_scaled_rgb24(&mut canvas, cw as usize, slot.icon_rect, &rgb, sw, sh, 2, false);
                }

                let ts = Instant::now();
                let hits = matcher.scan_shop_icons(&canvas, cw, ch, &layout, ICON_CONFIDENCE_THRESHOLD);
                scan_ms_total += ts.elapsed().as_secs_f64() * 1000.0;
                scan_frames += 1;

                // Scene classifier must recognize Shop(Cols4)
                assert_eq!(
                    detect_rpg_scene(&canvas, cw, ch, &matcher),
                    RpgScreenScene::Shop(ShopLayoutMode::Cols4)
                );

                for ((_, matched_id, _), it) in hits.iter().zip(chunk.iter()) {
                    total_unoccluded += 1;
                    if matched_id.as_deref() == Some(it.item_id.as_str()) {
                        correct_unoccluded += 1;
                    }
                }
            }
        }

        let top1_acc = (correct_unoccluded as f64) / (total_unoccluded.max(1) as f64);
        let avg_scan_ms = scan_ms_total / (scan_frames.max(1) as f64);
        eprintln!(
            "[G-P1-3] matcher_init={init_ms:.1}ms, avg_shop_scan={avg_scan_ms:.2}ms/frame, top1={correct_unoccluded}/{total_unoccluded} ({:.1}%)",
            top1_acc * 100.0
        );
        assert!(
            top1_acc >= 0.95,
            "Unoccluded Top-1 icon recognition {:.1}% < 95%",
            top1_acc * 100.0
        );

        // 2. Occluded / hover-covered cards must achieve 100% recall on ShopAction::Uncertain (`?`)
        let (cw, ch) = (1920u32, 1080u32);
        let layout = shop_grid_layout(cw, ch, ShopLayoutMode::Cols4);
        let mut occluded_canvas = vec![15u8; (cw as usize) * (ch as usize) * 3];
        for (slot, it) in layout.slots.iter().zip(sample_items.iter().take(8)) {
            let jpeg = atlas.get(it.icon_id).expect("icon bytes");
            let (sw, sh, rgb) = decode_jpeg_rgb24(jpeg).expect("decode jpeg");
            blit_scaled_rgb24(&mut occluded_canvas, cw as usize, slot.icon_rect, &rgb, sw, sh, 0, true);
        }
        let occ_hits =
            matcher.scan_shop_icons(&occluded_canvas, cw, ch, &layout, ICON_CONFIDENCE_THRESHOLD);
        let mut tracker = BuildTracker::new();
        tracker.set_hero(db.catalog.heroes[0].hero_id, &db);
        let occ_cards: Vec<ShopCardObservation> = occ_hits
            .iter()
            .zip(layout.slots.iter())
            .map(|((slot_idx, item_id, conf), slot)| ShopCardObservation {
                slot_idx: *slot_idx,
                screen_rect: slot.card_rect,
                item_id: item_id.clone(),
                icon_confidence: *conf,
                price: Some(420),
                price_confidence: 0.95,
            })
            .collect();
        let occ_res = solve_shop(&db, &tracker, &occ_cards, 2000, 150);
        for dec in &occ_res.decisions {
            assert_eq!(
                dec.action,
                ShopAction::Uncertain,
                "Occluded card must honestly return Uncertain (`?`), got {:?}",
                dec.action
            );
            assert_eq!(dec.badge_text, "?");
        }

        // Combat scene (bright varied non-panel frame) must return RpgScreenScene::Combat
        let combat_frame = vec![140u8; (cw as usize) * (ch as usize) * 3];
        assert_eq!(
            detect_rpg_scene(&combat_frame, cw, ch, &matcher),
            RpgScreenScene::Combat
        );

        // 3. Price text parsing accuracy >= 98% across clean, noisy, and invalid cases
        let price_cases: &[(&str, Option<u32>)] = &[
            ("420", Some(420)),
            ("1,280g", Some(1280)),
            ("380 金", Some(380)),
            ("420金", Some(420)),
            ("1,550 金", Some(1550)),
            ("950G", Some(950)),
            ("2,400 g", Some(2400)),
            (" 750 ", Some(750)),
            ("4,800", Some(4800)),
            ("120金币", Some(120)),
            ("", None),
            ("   ", None),
            ("???", None),
            ("价格未知", None),
            ("abc", None),
            ("120 350", None),
            ("999999", None),
            ("5", None),
            ("@@##$$", None),
            ("未识清", None),
        ];
        let mut price_ok = 0usize;
        for &(input, expected) in price_cases {
            let parsed = parse_price_text(input);
            let got = parsed.and_then(|(v, c)| (c >= PRICE_CONFIDENCE_THRESHOLD).then_some(v));
            if got == expected {
                price_ok += 1;
            }
        }
        let price_acc = (price_ok as f64) / (price_cases.len() as f64);
        assert!(
            price_acc >= 0.98,
            "Price parser accuracy {:.1}% < 98%",
            price_acc * 100.0
        );

        // 4. Title OCR fallback exact/unique match + ambiguous/noisy rejection
        assert_eq!(
            match_shop_item_by_title(&db, "恶牛角").map(|(id, _)| id),
            Some("item_dc_minotaur_horn".to_string())
        );
        assert_eq!(
            match_shop_item_by_title(&db, "Minotaur Horn").map(|(id, _)| id),
            Some("item_dc_minotaur_horn".to_string())
        );
        assert!(match_shop_item_by_title(&db, "???").is_none());
        assert!(match_shop_item_by_title(&db, "死灵书").is_none()); // ambiguous across tiers 1..3
        assert_eq!(
            match_trio_by_title(&db, "银夜战刃").map(|(k, id, _)| (k, id)),
            Some((
                TrioCardKind::Souvenir,
                "item_dark_carnival_relic_moon_glaive".to_string()
            ))
        );
        assert!(match_trio_by_title(&db, "模糊噪声").is_none());
    }

    /// G-P1-1: Static zero-ban compliance & zero-Python repository audit.
    #[test]
    fn g_p1_1_zero_ban_compliance_and_zero_python_audit() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let banned_apis = [
            "OpenProcess",
            "ReadProcessMemory",
            "SendInput",
            "mouse_event",
            "keybd_event",
            "SetWindowsHookEx",
            "CreateRemoteThread",
        ];

        fn walk_dir(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if name == "target" || name == ".git" || name == "dist" {
                        continue;
                    }
                    if p.is_dir() {
                        walk_dir(&p, out);
                    } else {
                        out.push(p);
                    }
                }
            }
        }

        let mut all_files = Vec::new();
        walk_dir(manifest_dir, &mut all_files);

        // 0 .py files across entire repository
        for p in &all_files {
            assert!(
                p.extension().and_then(|e| e.to_str()) != Some("py"),
                "Forbidden .py file found in repo: {}",
                p.display()
            );
        }

        // 0 banned Win32 process/input/hook APIs across src/
        let src_dir = manifest_dir.join("src");
        let mut src_files = Vec::new();
        walk_dir(&src_dir, &mut src_files);
        for p in &src_files {
            if p.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            // Skip checking this very test's banned_apis literal array
            if p.ends_with("vision_layout.rs") {
                continue;
            }
            let content = std::fs::read_to_string(p).expect("read rs file");
            for api in banned_apis {
                assert!(
                    !content.contains(api),
                    "Banned anti-cheat API `{api}` found in {}",
                    p.display()
                );
            }
        }
    }
}
