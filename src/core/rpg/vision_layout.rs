//! Normalized 16:9 (1080p / 1440p / 4K) & pillarboxed 21:9 ROI coordinate mapping,
//! scene discriminator (Shop / TrioPopup / Combat), and cross-platform OCR price parser
//! for Fulcrum Mode 2 (Dark Carnival Act II / Midway of Madness).

use crate::core::rpg::catalog::RpgCatalogDb;
use crate::core::rpg::shop_solver::{
    AffixPolarity, AffixRarity, ComponentCardKind, TrioCardKind, ICON_CONFIDENCE_THRESHOLD,
};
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
    /// Bottom red-bar curse text region (Spec §4.1.E).
    pub curse_rect: PixelRect,
}

/// Complete 3-pick-1 popup ROI layout for a client window resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrioPopupLayout {
    pub panel_rect: PixelRect,
    pub cards: [TrioSlotRects; 3],
}

/// v2 full-element 4-column Dark Carnival shop column layout (Spec §4.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShopColumnLayout {
    pub col_idx: u8,
    pub norm_x: f64,
    pub norm_w: f64,
    pub header_rect: PixelRect,
    pub title_rect: PixelRect,
    pub pin_rect: PixelRect,
    pub icon_rect: PixelRect,
    pub price_rect: PixelRect,
    pub stack_rect: PixelRect,
}

/// v2 Column 4 top Augment card layout (Spec §4.1.D).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShopAugmentLayout {
    pub pin_rect: PixelRect,
    pub card_rect: PixelRect,
    pub positive_rect: PixelRect,
    pub polarity_band_rect: PixelRect,
    pub curse_rect: PixelRect,
    pub price_rect: PixelRect,
}

/// v2 Column 4 middle Flash Deal card layout (Spec §4.1.D).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShopFlashDealLayout {
    pub deal_idx: u8,
    pub card_rect: PixelRect,
    pub icon_rect: PixelRect,
    pub title_rect: PixelRect,
    pub price_rect: PixelRect,
    pub discount_badge_rect: PixelRect,
}

/// v2 Column 4 bottom Extra Life card layout (Spec §4.1.D).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShopExtraLifeLayout {
    pub card_rect: PixelRect,
    pub price_rect: PixelRect,
}

/// Complete v2 4-column Dark Carnival shop board ROI layout (Spec §4.1).
#[derive(Debug, Clone, PartialEq)]
pub struct ShopBoardLayout {
    pub panel_rect: PixelRect,
    pub columns: [ShopColumnLayout; 3],
    pub augment: ShopAugmentLayout,
    pub flash_deals: [ShopFlashDealLayout; 2],
    pub extra_life: ShopExtraLifeLayout,
    pub visual_gold_rect: PixelRect,
    pub reroll_rect: PixelRect,
}

/// Dynamic component card segmented from Columns 1..3 by the Purple-Wood Gap Segmenter (Spec §4.1.C & §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentedComponentCard {
    pub col_idx: u8,
    pub row_idx: u8,
    pub kind: ComponentCardKind,
    pub card_rect: PixelRect,
    pub icon_rect: PixelRect,
    pub title_rect: PixelRect,
    pub price_rect: PixelRect,
    pub affix_text_rect: Option<PixelRect>,
    pub polarity_band_rect: Option<PixelRect>,
    pub discount_badge_rect: PixelRect,
    pub affix_polarity: AffixPolarity,
    pub has_discount: bool,
    pub is_owned: bool,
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

/// Compute normalized Dark Carnival shop ROIs.
/// - `Cols4` matches the real 4-column Dark Carnival Act II shop layout (`20261226-screen2.png`):
///   - Slots 0..2: Top finished items in Columns 1..3 (e.g. 魔龙枪 / EUL的神圣法杖 / 奥术鞋)
///   - Slots 3..4: Column 4 `限时特惠` limited-time discounted deals (2 standalone items)
///   - Slots 5..7: First component row beneath Columns 1..3
///   - `reroll_rect`: Bottom-center `刷新商店` button
/// - `Cols3` retains a clean 3×2 compact grid fallback.
pub fn shop_grid_layout(win_w: u32, win_h: u32, mode: ShopLayoutMode) -> ShopGridLayout {
    let (vx, vy, vw, vh) = virtual_16_9_bounds(win_w, win_h);

    if mode == ShopLayoutMode::Cols4 {
        let panel_rect = norm_rect(vx, vy, vw, vh, 0.175, 0.085, 0.648, 0.740, win_w, win_h);
        let mut slots = Vec::with_capacity(8);

        // Slots 0..2: Columns 1..3 main finished item header cards
        let col_xs = [0.1945, 0.3525, 0.5100];
        for (i, &cx) in col_xs.iter().enumerate() {
            let card_rect = norm_rect(vx, vy, vw, vh, cx, 0.104, 0.136, 0.152, win_w, win_h);
            let title_rect = norm_rect(vx, vy, vw, vh, cx + 0.015, 0.1058, 0.106, 0.0342, win_w, win_h);
            let icon_rect = norm_rect(vx, vy, vw, vh, cx + 0.0478, 0.1702, 0.0405, 0.0506, win_w, win_h);
            let price_rect = norm_rect(vx, vy, vw, vh, cx + 0.018, 0.2260, 0.100, 0.0280, win_w, win_h);
            slots.push(ShopSlotRects {
                slot_idx: i as u8,
                card_rect,
                icon_rect,
                title_rect,
                price_rect,
            });
        }

        // Slots 3..4: Column 4 `限时特惠` (2 discounted standalone items)
        let deal_ys = [0.3182, 0.4147];
        for (i, &dy) in deal_ys.iter().enumerate() {
            let card_rect = norm_rect(vx, vy, vw, vh, 0.6670, dy, 0.1400, 0.0825, win_w, win_h);
            let icon_rect = norm_rect(vx, vy, vw, vh, 0.6755, dy + 0.0140, 0.0310, 0.0388, win_w, win_h);
            let title_rect = norm_rect(vx, vy, vw, vh, 0.7090, dy + 0.0120, 0.0940, 0.0320, win_w, win_h);
            let price_rect = norm_rect(vx, vy, vw, vh, 0.6800, dy + 0.0550, 0.1200, 0.0270, win_w, win_h);
            slots.push(ShopSlotRects {
                slot_idx: (3 + i) as u8,
                card_rect,
                icon_rect,
                title_rect,
                price_rect,
            });
        }

        // Slots 5..7: Columns 1..3 top component row (y = 0.264..0.324)
        for (i, &cx) in col_xs.iter().enumerate() {
            let card_rect = norm_rect(vx, vy, vw, vh, cx, 0.264, 0.136, 0.060, win_w, win_h);
            let icon_rect = norm_rect(vx, vy, vw, vh, cx + 0.0048, 0.2720, 0.0308, 0.0392, win_w, win_h);
            let title_rect = norm_rect(vx, vy, vw, vh, cx + 0.038, 0.2690, 0.094, 0.0195, win_w, win_h);
            let price_rect = norm_rect(vx, vy, vw, vh, cx + 0.038, 0.2905, 0.094, 0.0245, win_w, win_h);
            slots.push(ShopSlotRects {
                slot_idx: (5 + i) as u8,
                card_rect,
                icon_rect,
                title_rect,
                price_rect,
            });
        }

        let reroll_rect = norm_rect(vx, vy, vw, vh, 0.484, 0.806, 0.107, 0.036, win_w, win_h);
        return ShopGridLayout {
            mode,
            panel_rect,
            slots,
            reroll_rect,
        };
    }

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

/// Compute full v2 4-column Dark Carnival shop ROIs calibrated to 4K (`20261226-screen2.png`, Spec §4.1).
pub fn shop_board_layout(win_w: u32, win_h: u32) -> ShopBoardLayout {
    let (vx, vy, vw, vh) = virtual_16_9_bounds(win_w, win_h);
    let panel_rect = norm_rect(vx, vy, vw, vh, 0.175, 0.085, 0.648, 0.720, win_w, win_h);

    let col_xs = [0.1945, 0.3525, 0.5100];
    let cw = 0.1360;
    let mut columns = [ShopColumnLayout {
        col_idx: 0,
        norm_x: 0.0,
        norm_w: cw,
        header_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        title_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        pin_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        icon_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        price_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        stack_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
    }; 3];

    for (i, &cx) in col_xs.iter().enumerate() {
        columns[i] = ShopColumnLayout {
            col_idx: i as u8,
            norm_x: cx,
            norm_w: cw,
            header_rect: norm_rect(vx, vy, vw, vh, cx, 0.104, cw, 0.152, win_w, win_h),
            title_rect: norm_rect(vx, vy, vw, vh, cx + 0.015, 0.1058, 0.106, 0.0342, win_w, win_h),
            pin_rect: norm_rect(vx, vy, vw, vh, cx + 0.056, 0.1380, 0.024, 0.0220, win_w, win_h),
            icon_rect: norm_rect(vx, vy, vw, vh, cx + 0.0478, 0.1702, 0.0405, 0.0506, win_w, win_h),
            price_rect: norm_rect(vx, vy, vw, vh, cx + 0.018, 0.2260, 0.100, 0.0280, win_w, win_h),
            stack_rect: norm_rect(vx, vy, vw, vh, cx, 0.260, cw, 0.525, win_w, win_h),
        };
    }

    let augment = ShopAugmentLayout {
        pin_rect: norm_rect(vx, vy, vw, vh, 0.725, 0.122, 0.024, 0.018, win_w, win_h),
        card_rect: norm_rect(vx, vy, vw, vh, 0.6670, 0.1336, 0.1400, 0.1512, win_w, win_h),
        positive_rect: norm_rect(vx, vy, vw, vh, 0.6710, 0.1400, 0.1320, 0.0640, win_w, win_h),
        polarity_band_rect: norm_rect(vx, vy, vw, vh, 0.6730, 0.2050, 0.1280, 0.0210, win_w, win_h),
        curse_rect: norm_rect(vx, vy, vw, vh, 0.6710, 0.2280, 0.1320, 0.0280, win_w, win_h),
        price_rect: norm_rect(vx, vy, vw, vh, 0.6730, 0.2590, 0.1280, 0.0230, win_w, win_h),
    };

    let deal_ys = [0.3182, 0.4147];
    let mut flash_deals = [ShopFlashDealLayout {
        deal_idx: 0,
        card_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        icon_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        title_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        price_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        discount_badge_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
    }; 2];
    for (i, &dy) in deal_ys.iter().enumerate() {
        flash_deals[i] = ShopFlashDealLayout {
            deal_idx: i as u8,
            card_rect: norm_rect(vx, vy, vw, vh, 0.6670, dy, 0.1400, 0.0825, win_w, win_h),
            icon_rect: norm_rect(vx, vy, vw, vh, 0.6755, dy + 0.0140, 0.0310, 0.0388, win_w, win_h),
            title_rect: norm_rect(vx, vy, vw, vh, 0.7090, dy + 0.0120, 0.0940, 0.0320, win_w, win_h),
            price_rect: norm_rect(vx, vy, vw, vh, 0.6800, dy + 0.0550, 0.1200, 0.0270, win_w, win_h),
            discount_badge_rect: norm_rect(
                vx,
                vy,
                vw,
                vh,
                0.6670 + 0.1400 - 0.044,
                dy - 0.006,
                0.044,
                0.024,
                win_w,
                win_h,
            ),
        };
    }

    let extra_life = ShopExtraLifeLayout {
        card_rect: norm_rect(vx, vy, vw, vh, 0.6670, 0.6892, 0.1400, 0.0993, win_w, win_h),
        price_rect: norm_rect(vx, vy, vw, vh, 0.6730, 0.7580, 0.1280, 0.0260, win_w, win_h),
    };

    let visual_gold_rect = norm_rect(vx, vy, vw, vh, 0.4040, 0.8060, 0.0780, 0.0380, win_w, win_h);
    let reroll_rect = norm_rect(vx, vy, vw, vh, 0.4830, 0.8060, 0.1070, 0.0380, win_w, win_h);

    ShopBoardLayout {
        panel_rect,
        columns,
        augment,
        flash_deals,
        extra_life,
        visual_gold_rect,
        reroll_rect,
    }
}

/// Deterministic pixel-band polarity classifier for affix/augment cards (Spec §4.2).
/// Thresholds handle both full-brightness affordable cards and dimmed (~40% darker) unaffordable cards.
pub fn detect_polarity_band(
    frame_rgb: &[u8],
    fw: usize,
    fh: usize,
    band_rect: PixelRect,
) -> AffixPolarity {
    let green_frac = region_color_fraction(frame_rgb, fw, fh, band_rect, |r, g, b| {
        g > r.saturating_add(16) && g > b.saturating_add(12) && g >= 38
    });
    if green_frac >= 0.40 {
        return AffixPolarity::Positive(AffixRarity::Common);
    }

    let red_frac = region_color_fraction(frame_rgb, fw, fh, band_rect, |r, g, b| {
        r > g.saturating_add(28) && r > b.saturating_add(28) && r >= 65
    });
    if red_frac >= 0.40 {
        return AffixPolarity::NegativeCurse;
    }

    let blue_frac = region_color_fraction(frame_rgb, fw, fh, band_rect, |r, g, b| {
        b > r.saturating_add(24) && b > g.saturating_add(8) && b >= 65
    });
    if blue_frac >= 0.40 {
        return AffixPolarity::Positive(AffixRarity::Rare);
    }

    let purple_frac = region_color_fraction(frame_rgb, fw, fh, band_rect, |r, g, b| {
        r >= 60 && b >= 75 && g < r.saturating_sub(15)
    });
    if purple_frac >= 0.40 {
        return AffixPolarity::Positive(AffixRarity::Epic);
    }

    let gold_frac = region_color_fraction(frame_rgb, fw, fh, band_rect, |r, g, b| {
        r >= 115 && g >= 85 && b < 60
    });
    if gold_frac >= 0.40 {
        return AffixPolarity::Positive(AffixRarity::Legendary);
    }

    AffixPolarity::None
}

/// Deterministic green `-20%` discount badge detector on upper-right corner of a card (Spec §4.2).
pub fn detect_discount_badge(
    frame_rgb: &[u8],
    fw: usize,
    fh: usize,
    badge_rect: PixelRect,
) -> bool {
    let frac = region_color_fraction(frame_rgb, fw, fh, badge_rect, |r, g, b| {
        g > r.saturating_add(22) && g > b.saturating_add(16) && g >= 68
    });
    frac >= 0.25
}

/// Deterministic dimmed `已拥有` card detector for Plain component cards (Spec §4.2).
/// Owned cards in Dark Carnival are heavily dimmed (`luma < 0.15`) and completely lack the
/// gold coin icon & gold price digits present on every purchasable Plain card.
pub fn detect_owned_card(
    frame_rgb: &[u8],
    fw: usize,
    fh: usize,
    card_rect: PixelRect,
) -> bool {
    let probe = PixelRect {
        x: card_rect.x + (card_rect.w * 30) / 100,
        y: card_rect.y + (card_rect.h * 10) / 100,
        w: ((card_rect.w * 66) / 100).max(1),
        h: ((card_rect.h * 80) / 100).max(1),
    };
    let luma = region_mean_luma(frame_rgb, fw, fh, probe);
    let gold_price_frac = region_color_fraction(frame_rgb, fw, fh, probe, |r, g, b| {
        r >= 160 && g >= 120 && b < 80
    });
    luma < 0.15 && gold_price_frac < 0.005
}

/// Purple-Wood Gap Segmenter for dynamic-height component cards in Columns 1..3 (Spec §4.1.C).
pub fn segment_column_components(
    frame_rgb: &[u8],
    win_w: u32,
    win_h: u32,
    col: &ShopColumnLayout,
) -> Vec<SegmentedComponentCard> {
    let fw = win_w as usize;
    let fh = win_h as usize;
    if win_w < 640 || win_h < 360 || frame_rgb.len() < fw * fh * 3 {
        return Vec::new();
    }

    let (vx, vy, vw, vh) = virtual_16_9_bounds(win_w, win_h);
    let is_purple_wood = |r: u8, g: u8, b: u8| {
        b >= r && r >= g && (20..=85).contains(&b) && g <= 58 && b.saturating_sub(g) >= 5
    };

    let x_start = (vx + vw * (col.norm_x + 0.005)).round().clamp(0.0, (win_w - 1) as f64) as usize;
    let x_end = (vx + vw * (col.norm_x + col.norm_w - 0.005))
        .round()
        .clamp((x_start + 1) as f64, win_w as f64) as usize;
    let y_start = (vy + vh * 0.260).round().clamp(0.0, (win_h - 1) as f64) as usize;
    let y_end = (vy + vh * 0.785)
        .round()
        .clamp((y_start + 1) as f64, win_h as f64) as usize;

    // Scan each row for purple-wood background fraction
    let mut non_wood_rows: Vec<bool> = Vec::with_capacity(y_end - y_start);
    let step_x = ((x_end - x_start) / 48).max(1);
    for y in y_start..y_end {
        let mut wood = 0usize;
        let mut total = 0usize;
        let mut x = x_start;
        while x < x_end {
            let idx = (y * fw + x) * 3;
            if is_purple_wood(frame_rgb[idx], frame_rgb[idx + 1], frame_rgb[idx + 2]) {
                wood += 1;
            }
            total += 1;
            x += step_x;
        }
        let frac = if total > 0 { wood as f32 / total as f32 } else { 1.0 };
        non_wood_rows.push(frac < 0.55);
    }

    // Extract contiguous vertical card spans with normalized height >= 0.036
    let mut raw_spans: Vec<(usize, usize)> = Vec::new();
    let mut cur_start: Option<usize> = None;
    for (i, &is_card) in non_wood_rows.iter().enumerate() {
        if is_card {
            if cur_start.is_none() {
                cur_start = Some(y_start + i);
            }
        } else if let Some(s) = cur_start.take() {
            let e = y_start + i;
            let nh = (e - s) as f64 / vh;
            if nh >= 0.036 {
                raw_spans.push((s, e));
            }
        }
    }
    if let Some(s) = cur_start {
        let e = y_end;
        let nh = (e - s) as f64 / vh;
        if nh >= 0.036 {
            raw_spans.push((s, e));
        }
    }

    let total_spans = raw_spans.len();
    let mut out = Vec::with_capacity(total_spans);
    for (idx, (yt, yb)) in raw_spans.into_iter().enumerate() {
        let ny_top = (yt as f64 - vy) / vh;
        let ny_bot = (yb as f64 - vy) / vh;
        let nh = ny_bot - ny_top;

        let kind = if (0.115..=0.175).contains(&nh) {
            ComponentCardKind::Affixed
        } else if nh < 0.051 && idx + 1 == total_spans {
            ComponentCardKind::Scroll
        } else if (0.050..=0.072).contains(&nh) {
            ComponentCardKind::Plain
        } else if nh < 0.051 {
            ComponentCardKind::Scroll
        } else {
            ComponentCardKind::Affixed
        };

        let cx = col.norm_x;
        let cw = col.norm_w;
        let card_rect = norm_rect(vx, vy, vw, vh, cx, ny_top, cw, nh, win_w, win_h);
        let icon_rect = norm_rect(
            vx,
            vy,
            vw,
            vh,
            cx + 0.0048,
            ny_top + 0.0080,
            0.0308,
            (nh - 0.014).clamp(0.028, 0.0392),
            win_w,
            win_h,
        );
        let title_rect = norm_rect(
            vx,
            vy,
            vw,
            vh,
            cx + 0.038,
            ny_top + 0.006,
            0.094,
            0.0185,
            win_w,
            win_h,
        );
        let price_rect = norm_rect(
            vx,
            vy,
            vw,
            vh,
            cx + 0.038,
            ny_top + 0.0255,
            0.094,
            0.0245,
            win_w,
            win_h,
        );
        let discount_badge_rect = norm_rect(
            vx,
            vy,
            vw,
            vh,
            cx + cw - 0.044,
            (ny_top - 0.006).max(0.0),
            0.044,
            0.024,
            win_w,
            win_h,
        );

        let (affix_text_rect, polarity_band_rect, affix_polarity) =
            if kind == ComponentCardKind::Affixed {
                let text_r = norm_rect(
                    vx,
                    vy,
                    vw,
                    vh,
                    cx + 0.006,
                    ny_top + 0.060,
                    0.094,
                    (nh - 0.088).max(0.020),
                    win_w,
                    win_h,
                );
                let band_r = norm_rect(
                    vx,
                    vy,
                    vw,
                    vh,
                    cx + 0.008,
                    (ny_bot - 0.027).max(ny_top),
                    0.120,
                    0.017,
                    win_w,
                    win_h,
                );
                let mut pol = detect_polarity_band(frame_rgb, fw, fh, band_r);
                if pol == AffixPolarity::None {
                    // Dual-affix card (positive rarity band + crimson Eldritch curse bar at bottom):
                    // detect the dark-crimson curse row (r > g + 16 && r > b + 14 && r >= 48)
                    let curse_row_r = norm_rect(
                        vx,
                        vy,
                        vw,
                        vh,
                        cx + 0.006,
                        (ny_bot - 0.026).max(ny_top),
                        0.124,
                        0.021,
                        win_w,
                        win_h,
                    );
                    let crimson_frac = region_color_fraction(frame_rgb, fw, fh, curse_row_r, |r, g, b| {
                        r > g.saturating_add(16) && r > b.saturating_add(14) && r >= 48
                    });
                    if crimson_frac >= 0.30 {
                        pol = AffixPolarity::NegativeCurse;
                    }
                }
                (Some(text_r), Some(band_r), pol)
            } else {
                (None, None, AffixPolarity::None)
            };

        let has_discount = if kind != ComponentCardKind::Scroll {
            detect_discount_badge(frame_rgb, fw, fh, discount_badge_rect)
        } else {
            false
        };
        let is_owned = if kind == ComponentCardKind::Plain {
            detect_owned_card(frame_rgb, fw, fh, card_rect)
        } else {
            false
        };

        out.push(SegmentedComponentCard {
            col_idx: col.col_idx,
            row_idx: idx as u8,
            kind,
            card_rect,
            icon_rect,
            title_rect,
            price_rect,
            affix_text_rect,
            polarity_band_rect,
            discount_badge_rect,
            affix_polarity,
            has_discount,
            is_owned,
        });
    }

    out
}

/// Extract a single clean integer price token (25..=25000) from a segment without dual-price splitting.
fn parse_single_price_segment(trimmed: &str) -> Option<(u32, f32)> {
    if trimmed.is_empty() || trimmed.len() > 24 {
        return None;
    }

    let mut digits = String::new();
    let mut noise_chars = 0usize;
    let mut started_digits = false;
    let mut ended_digits = false;
    let mut saw_currency_hint = false;
    let mut after_thousands_sep = false;

    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            if ended_digits {
                return None;
            }
            started_digits = true;
            after_thousands_sep = false;
            digits.push(ch);
        } else if ch == ',' || ch == '.' || ch == '，' {
            if !started_digits || ended_digits {
                noise_chars += 1;
            } else {
                after_thousands_sep = true;
            }
        } else if ch.is_whitespace() {
            if started_digits && !after_thousands_sep {
                ended_digits = true;
            }
        } else if matches!(ch, 'g' | 'G' | '金' | '币') {
            saw_currency_hint = true;
            if started_digits {
                ended_digits = true;
            }
            after_thousands_sep = false;
        } else {
            noise_chars += 1;
            after_thousands_sep = false;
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

/// Try to parse a dual-segment Dark Carnival shop price when Windows OCR swallows or misreads
/// the `▼` / `▲` arrow (e.g. `"1,000 800"`, `"1,600 1,850"`, `"1,000 v 800"`, `"505 V 404"`).
/// Validates that the right-hand final price is within Dark Carnival's plausible discount/markup
/// range (`0.50x ..= 1.85x` of the left-hand original price), rejecting unrelated disjoint numbers
/// like `"120 350"`.
fn try_parse_dual_price_segments(trimmed: &str) -> Option<(u32, u32, f32)> {
    // Extract contiguous numeric tokens (digits + internal `,`/`.`/`，`) and verify what sits between them
    let bytes = trimmed.as_bytes();
    let chars: Vec<(usize, char)> = trimmed.char_indices().collect();
    let mut num_spans: Vec<(usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].1.is_ascii_digit() {
            let start = chars[i].0;
            let mut end = start + chars[i].1.len_utf8();
            i += 1;
            while i < chars.len() {
                let (byte_idx, c) = chars[i];
                if c.is_ascii_digit() {
                    end = byte_idx + c.len_utf8();
                    i += 1;
                } else if matches!(c, ',' | '.' | '，') {
                    // Look ahead for digit (skipping optional single space after comma)
                    let next_digit = chars.get(i + 1).is_some_and(|(_, nc)| nc.is_ascii_digit())
                        || (chars.get(i + 1).is_some_and(|(_, nc)| nc.is_whitespace())
                            && chars.get(i + 2).is_some_and(|(_, nc)| nc.is_ascii_digit()));
                    if next_digit {
                        i += 1;
                        if i < chars.len() && chars[i].1.is_whitespace() {
                            i += 1;
                        }
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            num_spans.push((start, end));
        } else {
            i += 1;
        }
    }

    if num_spans.len() != 2 {
        return None;
    }

    let (s0, e0) = num_spans[0];
    let (s1, e1) = num_spans[1];
    let between = trimmed[e0..s1].trim();
    let after = trimmed[e1..].trim();
    let before = trimmed[..s0].trim();

    // Reject if there is heavy non-price junk before or after the two numbers
    if before.chars().count() > 1 {
        return None;
    }
    let after_non_currency = after
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, 'g' | 'G' | '金' | '币'))
        .count();
    if after_non_currency > 1 {
        return None;
    }

    // Separator between the two numbers must be empty (whitespace only) or a short arrow/glyph misread
    let sep_ok = between.is_empty()
        || between == "->"
        || (between.chars().count() <= 2
            && between.chars().all(|c| {
                matches!(
                    c,
                    '▼' | '↓'
                        | '▲'
                        | '↑'
                        | '→'
                        | '▾'
                        | '▴'
                        | '▽'
                        | '△'
                        | '▶'
                        | 'v'
                        | 'V'
                        | '^'
                        | 'A'
                        | 'Y'
                        | '>'
                        | '-'
                        | '~'
                        | '/'
                        | '|'
                        | '·'
                        | '•'
                )
            }));
    if !sep_ok {
        return None;
    }

    let _ = bytes;
    let (base, _) = parse_single_price_segment(&trimmed[s0..e0])?;
    let (cur, _) = parse_single_price_segment(&trimmed[s1..e1])?;

    // Plausible Dark Carnival discount (-20% .. -50%) or affix markup (+5% .. +85%)
    let ratio = cur as f32 / base as f32;
    if !(0.50..=1.85).contains(&ratio) {
        return None;
    }

    let conf = if between.is_empty() { 0.88 } else { 0.92 };
    Some((cur, base, conf))
}

/// Parse both final price and optional base/original price from `"450 ▲ 560"`, `"1,400 ▼ 1,120"`,
/// or OCR-swallowed dual prices like `"1,000 800"`, `"1,600 1,850"`, `"505 v 404"`.
pub fn parse_price_with_base(raw: &str) -> Option<(u32, Option<u32>, f32)> {
    let repaired = repair_zh_ocr_text(raw);
    let trimmed = repaired.trim();
    if trimmed.is_empty()
        || trimmed.contains('?')
        || trimmed.contains('？')
        || trimmed.contains("未知")
        || trimmed.contains("已拥有")
    {
        return None;
    }
    for sep in ['▼', '↓', '▲', '↑', '→'] {
        if let Some((lhs, rhs)) = trimmed.rsplit_once(sep) {
            let (cur, conf) = parse_price_text(rhs)?;
            let base = parse_price_text(lhs).map(|(v, _)| v);
            return Some((cur, base, conf));
        }
    }
    if let Some((lhs, rhs)) = trimmed.rsplit_once("->") {
        let (cur, conf) = parse_price_text(rhs)?;
        let base = parse_price_text(lhs).map(|(v, _)| v);
        return Some((cur, base, conf));
    }
    if let Some((cur, base, conf)) = try_parse_dual_price_segments(trimmed) {
        return Some((cur, Some(base), conf));
    }
    let (cur, conf) = parse_price_text(trimmed)?;
    Some((cur, None, conf))
}

/// Parse bottom-center reroll button text: `"刷新商店免费 (1)"` -> `(1, None)`,
/// `"刷新商店 50"` -> `(0, Some(50))`, `"刷新商店 150"` -> `(0, Some(150))`.
pub fn parse_reroll_text(raw: &str) -> (u8, Option<u32>) {
    let repaired = repair_zh_ocr_text(raw);
    let t = repaired.trim();
    if t.contains("免费") || t.to_ascii_lowercase().contains("free") {
        // Extract first small integer inside parentheses or trailing digits
        let mut digits = String::new();
        for ch in t.chars() {
            if ch.is_ascii_digit() {
                digits.push(ch);
            } else if !digits.is_empty() {
                break;
            }
        }
        let n = digits.parse::<u8>().unwrap_or(1).max(1);
        return (n, None);
    }

    // Strip known button prefixes ("刷新商店", "刷新", "Reroll Shop", "Reroll") and punctuation
    let mut rest = t;
    for prefix in ["刷新商店", "刷新", "商店"] {
        if let Some((_, after)) = rest.split_once(prefix) {
            rest = after;
            break;
        }
    }
    let lower = rest.to_ascii_lowercase();
    for ascii_prefix in ["reroll shop", "reroll", "refresh"] {
        if let Some(pos) = lower.find(ascii_prefix) {
            rest = &rest[pos + ascii_prefix.len()..];
            break;
        }
    }
    let cleaned = rest
        .trim()
        .trim_start_matches(|c: char| matches!(c, ':' | '：' | '-' | '·' | '(' | '（'))
        .trim_end_matches(|c: char| matches!(c, ')' | '）'))
        .trim();

    let paid = parse_price_text(cleaned).map(|(v, _)| v);
    (0, paid)
}

/// Parse bottom-center visual gold bar (e.g. `"1,206"` or `"0"` -> `Some(1206)`).
pub fn parse_visual_gold(raw: &str) -> Option<u32> {
    let repaired = repair_zh_ocr_text(raw);
    let digits: String = repaired
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() || digits.len() > 6 {
        return None;
    }
    digits.parse::<u32>().ok()
}

/// Compute normalized 3-pick-1 souvenir/affix/event popup ROIs (3 dark-green wood cards).
/// Calibrated directly to live 4K Dark Carnival Act II screenshot (`20261226-souvenir-3choice.png`),
/// where the NPC ("炸毛怪") stands on the left (`x ≈ 14%..33%`) and 3 vertical cards span `x ≈ 34.2%..82.5%`.
pub fn trio_popup_layout(win_w: u32, win_h: u32) -> TrioPopupLayout {
    let (vx, vy, vw, vh) = virtual_16_9_bounds(win_w, win_h);

    let panel_rect = norm_rect(vx, vy, vw, vh, 0.330, 0.265, 0.506, 0.430, win_w, win_h);
    let card_w = 0.1535;
    let card_h = 0.4050;
    let gap_x = 0.0110;
    let start_x = 0.3425;
    let start_y = 0.2750;

    let mut cards = [TrioSlotRects {
        slot_idx: 0,
        card_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        icon_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        title_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
        curse_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
    }; 3];

    for i in 0..3 {
        let cx = start_x + (i as f64) * (card_w + gap_x);
        let card_rect = norm_rect(vx, vy, vw, vh, cx, start_y, card_w, card_h, win_w, win_h);
        // Circular souvenir icon sits centered at top of card (y ≈ 0.286..0.363, square in 16:9)
        let icon_h = card_h * 0.192;
        let icon_w = icon_h * (9.0 / 16.0);
        let icon_rect = norm_rect(
            vx,
            vy,
            vw,
            vh,
            cx + (card_w - icon_w) * 0.5,
            start_y + card_h * 0.026,
            icon_w,
            icon_h,
            win_w,
            win_h,
        );
        // Chinese souvenir title sits cleanly beneath the circular icon and above description (y ≈ 0.368..0.396)
        let title_rect = norm_rect(
            vx,
            vy,
            vw,
            vh,
            cx + card_w * 0.08,
            start_y + card_h * 0.230,
            card_w * 0.84,
            card_h * 0.068,
            win_w,
            win_h,
        );
        // Red-bar negative curse text region at bottom of card (y ≈ 0.642..0.676, Spec §4.1.E)
        let curse_rect = norm_rect(
            vx,
            vy,
            vw,
            vh,
            cx + 0.010,
            0.642,
            card_w - 0.020,
            0.034,
            win_w,
            win_h,
        );
        cards[i] = TrioSlotRects {
            slot_idx: i as u8,
            card_rect,
            icon_rect,
            title_rect,
            curse_rect,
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

/// Fraction of pixels in `rect` matching a color predicate (sampled for speed).
fn region_color_fraction<F>(
    frame_rgb: &[u8],
    fw: usize,
    fh: usize,
    rect: PixelRect,
    pred: F,
) -> f32
where
    F: Fn(u8, u8, u8) -> bool,
{
    let Some(sub) = crop_rgb24(frame_rgb, fw, fh, rect) else {
        return 0.0;
    };
    if sub.is_empty() {
        return 0.0;
    }
    let mut hits = 0usize;
    let mut count = 0usize;
    for px in sub.chunks_exact(3).step_by(7) {
        if pred(px[0], px[1], px[2]) {
            hits += 1;
        }
        count += 1;
    }
    if count == 0 {
        0.0
    } else {
        hits as f32 / count as f32
    }
}

/// Structural detector for the real Dark Carnival Act II 3-pick-1 souvenir screen:
/// 3 symmetric dark-green wood cards (`g > r + 8 && g > b + 2`, `g in 18..=130`, `r <= 75`)
/// separated by dark vertical gaps. Works even when custom souvenir art does not match
/// synthetic fallback icon templates, allowing Windows offline OCR to read the Chinese titles.
fn looks_like_trio_souvenir_cards(
    frame_rgb: &[u8],
    fw: usize,
    fh: usize,
    trio: &TrioPopupLayout,
) -> bool {
    let is_green_wood = |r: u8, g: u8, b: u8| {
        g > r.saturating_add(8) && g > b.saturating_add(2) && (18..=130).contains(&g) && r <= 75
    };

    for card in &trio.cards {
        let cr = card.card_rect;
        // Sample the middle-lower wood body (below description text, above red curse bar)
        let body = PixelRect {
            x: cr.x + cr.w / 8,
            y: cr.y + (cr.h * 52) / 100,
            w: (cr.w * 3 / 4).max(1),
            h: (cr.h * 34 / 100).max(1),
        };
        let frac = region_color_fraction(frame_rgb, fw, fh, body, is_green_wood);
        if frac < 0.45 {
            return false;
        }
    }

    // Verify the two narrow vertical gaps between Card 0-1 and Card 1-2 are NOT green wood
    for i in 0..2 {
        let left_end = trio.cards[i].card_rect.x + trio.cards[i].card_rect.w;
        let right_start = trio.cards[i + 1].card_rect.x;
        if right_start > left_end + 2 {
            let gap = PixelRect {
                x: left_end + 1,
                y: trio.cards[i].card_rect.y + trio.cards[i].card_rect.h / 2,
                w: (right_start - left_end - 2).max(1),
                h: (trio.cards[i].card_rect.h / 3).max(1),
            };
            let gap_green = region_color_fraction(frame_rgb, fw, fh, gap, is_green_wood);
            if gap_green > 0.25 {
                return false;
            }
        }
    }

    true
}

/// Structural detector for the real Dark Carnival Act II 4-column shop popup:
/// dark-purple wood interior (`b >= r && r >= g && b in 20..=85 && g <= 60`) across the
/// panel plus warm-tan header banners (`r > b + 5 && r >= 55 && g >= 40`) on at least 2 of
/// the 3 main columns.
fn looks_like_dark_carnival_shop(
    frame_rgb: &[u8],
    fw: usize,
    fh: usize,
    shop4: &ShopGridLayout,
) -> bool {
    let is_purple_wood = |r: u8, g: u8, b: u8| {
        b >= r && r >= g && b.saturating_sub(g) >= 4 && (20..=85).contains(&b) && g <= 60
    };
    let is_header_banner = |r: u8, g: u8, b: u8| r > b.saturating_add(5) && r >= 55 && g >= 40;

    let pr = shop4.panel_rect;
    let purple_frac = region_color_fraction(frame_rgb, fw, fh, pr, is_purple_wood);
    if purple_frac < 0.22 {
        return false;
    }

    let mut banner_hits = 0usize;
    for slot in shop4.slots.iter().take(3) {
        let frac = region_color_fraction(frame_rgb, fw, fh, slot.title_rect, is_header_banner);
        if frac >= 0.25 {
            banner_hits += 1;
        }
    }
    banner_hits >= 2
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

    // 1. Structural detection for real Dark Carnival 3-pick-1 dark-green wood cards
    if trio_dark && looks_like_trio_souvenir_cards(frame_rgb, fw, fh, &trio) {
        return RpgScreenScene::TrioPopup;
    }

    let mut shop4_hits = 0usize;
    let mut shop3_hits = 0usize;
    if shop_dark {
        let s4 = matcher.scan_shop_icons(frame_rgb, win_w, win_h, &shop4, ICON_CONFIDENCE_THRESHOLD);
        shop4_hits = s4.iter().filter(|(_, id, _)| id.is_some()).count();

        // Structural detection for real Dark Carnival 4-column dark-purple wood shop
        if shop4_hits >= 1 && looks_like_dark_carnival_shop(frame_rgb, fw, fh, &shop4) {
            return RpgScreenScene::Shop(ShopLayoutMode::Cols4);
        }
        if looks_like_dark_carnival_shop(frame_rgb, fw, fh, &shop4) {
            return RpgScreenScene::Shop(ShopLayoutMode::Cols4);
        }

        let s3 = matcher.scan_shop_icons(frame_rgb, win_w, win_h, &shop3, ICON_CONFIDENCE_THRESHOLD);
        shop3_hits = s3.iter().filter(|(_, id, _)| id.is_some()).count();
    }

    let mut trio_hits = 0usize;
    if trio_dark {
        let tr = matcher.scan_trio_icons(frame_rgb, win_w, win_h, &trio, ICON_CONFIDENCE_THRESHOLD);
        trio_hits = tr.iter().filter(|(_, id, _)| id.is_some()).count();
    }

    // 2. Icon-NCC fallback detection (synthetic/non-standard themes & regression tests)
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

/// Repair common Windows `zh-Hans-CN` OCR artifacts:
/// strips spaces adjacent to CJK glyphs and rejoins split radicals
/// (`钅艮 -> 银`, `讠十 -> 计`, `氵去 -> 法`, etc.).
pub fn repair_zh_ocr_text(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let is_cjk = |ch: Option<&char>| ch.is_some_and(|c| *c >= '\u{2e80}');
    let mut joined = String::with_capacity(raw.len());
    for (i, &ch) in chars.iter().enumerate() {
        if ch.is_whitespace()
            && (is_cjk(i.checked_sub(1).and_then(|k| chars.get(k))) || is_cjk(chars.get(i + 1)))
        {
            continue;
        }
        let mapped = match ch {
            '\u{ff10}'..='\u{ff19}' => char::from(b'0' + (ch as u32 - 0xff10) as u8),
            _ => ch,
        };
        joined.push(mapped);
    }
    for (broken, fixed) in [
        ("讠十", "计"),
        ("氵去", "法"),
        ("氵肖", "消"),
        ("亻方", "伤"),
        ("亻害", "伤害"),
        ("軎", "害"),
        ("钅艮", "银"),
        ("币艮", "银"),
    ] {
        if joined.contains(broken) {
            joined = joined.replace(broken, fixed);
        }
    }
    joined
}

/// Pure cross-platform shop price text parser with strict confidence scoring.
/// Handles clean, noisy, and real Dark Carnival shop OCR formats:
/// `"420"`, `"1,280g"`, `"380 金"`, `"总计: 2,110"`, `"2,250 ▼ 1,800"`, `"450 ▲ 560"`.
/// Returns `None` on empty, garbled, ambiguous, or implausible values (which forces `ShopAction::Uncertain` -> `?`).
pub fn parse_price_text(raw: &str) -> Option<(u32, f32)> {
    let repaired = repair_zh_ocr_text(raw);
    let mut trimmed = repaired.trim();
    if trimmed.is_empty() || trimmed.len() > 48 {
        return None;
    }

    // Reject strings containing explicit unknown/owned/error markers
    if trimmed.contains('?')
        || trimmed.contains('？')
        || trimmed.contains("未知")
        || trimmed.contains("已拥有")
    {
        return None;
    }

    // Strip real Dark Carnival prefix labels ("总计: 2,110", "总计：2,600", "总计 2,000", "Total: 1,500")
    for prefix in [
        "总计：", "总计:", "总计", "计：", "计:", "价格：", "价格:", "Total:", "total:",
    ] {
        if let Some((_, rest)) = trimmed.split_once(prefix) {
            trimmed = rest.trim().trim_start_matches([':', '：']).trim();
            break;
        }
    }

    // Handle real Dark Carnival discount/price-change arrows ("2,250 ▼ 1,800" -> "1,800")
    for sep in ['▼', '↓', '▲', '↑', '→'] {
        if let Some((_, rhs)) = trimmed.rsplit_once(sep) {
            trimmed = rhs.trim();
            break;
        }
    }
    if let Some((_, rhs)) = trimmed.rsplit_once("->") {
        trimmed = rhs.trim();
    }

    // Handle OCR-swallowed or misread dual-segment prices ("1,000 800", "1,600 1,850", "505 v 404")
    if let Some((cur, _base, conf)) = try_parse_dual_price_segments(trimmed) {
        return Some((cur, conf));
    }

    parse_single_price_segment(trimmed)
}

fn normalize_title_for_match(raw: &str) -> String {
    repair_zh_ocr_text(raw)
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '·' | ':' | '：' | '-' | '_' | '\'' | '’'))
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Bounded Levenshtein edit distance (returns `usize::MAX` if length diff > max_dist).
fn edit_distance_bounded(a: &str, b: &str, max_dist: usize) -> usize {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    if av.len().abs_diff(bv.len()) > max_dist {
        return usize::MAX;
    }
    let mut prev: Vec<usize> = (0..=bv.len()).collect();
    let mut curr = vec![0usize; bv.len() + 1];
    for (i, &ac) in av.iter().enumerate() {
        curr[0] = i + 1;
        let mut row_min = curr[0];
        for (j, &bc) in bv.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
            row_min = row_min.min(curr[j + 1]);
        }
        if row_min > max_dist {
            return usize::MAX;
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[bv.len()]
}

/// Official Dota 2 Simplified Chinese display name aliases that differ from short catalog labels.
const OFFICIAL_ZH_ITEM_ALIASES: &[(&str, &str)] = &[
    ("eul的神圣法杖", "item_cyclone"),
    ("奥术鞋", "item_arcane_boots"),
    ("秘法鞋", "item_arcane_boots"),
    ("阿哈利姆魔晶", "item_aghanims_shard"),
    ("阿哈利姆神杖", "item_ultimate_scepter"),
    ("闪烁匕首", "item_blink"),
    ("速度之靴", "item_boots"),
    ("动力鞋", "item_power_treads"),
    ("相位鞋", "item_phase_boots"),
    ("远行鞋", "item_travel_boots"),
    ("代达罗斯之殇", "item_greater_crit"),
    ("黑皇杖", "item_black_king_bar"),
    ("散失之刃", "item_diffusal_blade"),
    ("净魂之刃", "item_diffusal_blade"),
    ("雷神之锤", "item_mjollnir"),
    ("漩涡", "item_maelstrom"),
    ("斯嘉蒂之眼", "item_skadi"),
    ("强袭胸甲", "item_assault"),
    ("希瓦的守护", "item_shivas_guard"),
    ("血棘", "item_bloodthorn"),
    ("紫怨", "item_orchid"),
    ("虚灵之刃", "item_ethereal_blade"),
    ("慧光", "item_kaya"),
    ("散华", "item_sange"),
    ("夜叉", "item_yasha"),
    ("慧夜对剑", "item_yasha_and_kaya"),
    ("散慧对剑", "item_kaya_and_sange"),
    ("散夜对剑", "item_sange_and_yasha"),
    ("枯萎之珠", "item_blight_stone"),
    ("圣斧", "item_devastator"),
    ("弗拉迪米尔的祭品", "item_vladmir"),
];

/// Safe OCR title fallback for shop items when icon NCC is below threshold (e.g. custom antiques).
/// Strictly requires an exact, official alias, unique substring, or unique 1-char fuzzy match
/// against `RpgCatalogDb`; ambiguous or noisy OCR strings return `None` so the card honestly falls back to `?`.
pub fn match_shop_item_by_title(db: &RpgCatalogDb, raw_title: &str) -> Option<(String, f32)> {
    let norm = normalize_title_for_match(raw_title);
    if norm.chars().count() < 2 {
        return None;
    }

    // 0. Official Dota 2 Simplified Chinese display name aliases
    for &(alias, item_id) in OFFICIAL_ZH_ITEM_ALIASES {
        if norm == alias && db.item(item_id).is_some() {
            return Some((item_id.to_string(), 0.90));
        }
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

    // 4. Safe unique 1-char fuzzy match for >= 4-char OCR strings (tolerates 1 misread CJK char)
    if norm.chars().count() >= 4 {
        let mut fuzzy_hits: Vec<&str> = Vec::new();
        for it in &db.catalog.items {
            let zn = normalize_title_for_match(&it.zh_name);
            if zn.chars().count() >= 4 && edit_distance_bounded(&norm, &zn, 1) <= 1 {
                fuzzy_hits.push(it.item_id.as_str());
            }
        }
        if fuzzy_hits.len() == 1 {
            return Some((fuzzy_hits[0].to_string(), 0.78));
        }
    }

    None
}

fn match_trio_single_line(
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

    // 3. Safe unique 1-char fuzzy match for >= 4-char OCR strings
    if norm.chars().count() >= 4 {
        let mut fuzzy_hits: Vec<(TrioCardKind, &str)> = Vec::new();
        for s in &db.catalog.souvenirs {
            let zn = normalize_title_for_match(&s.zh_name);
            if zn.chars().count() >= 4 && edit_distance_bounded(&norm, &zn, 1) <= 1 {
                fuzzy_hits.push((TrioCardKind::Souvenir, s.souvenir_id.as_str()));
            }
        }
        for a in &db.catalog.affixes {
            let zn = normalize_title_for_match(&a.zh_name);
            if zn.chars().count() >= 4 && edit_distance_bounded(&norm, &zn, 1) <= 1 {
                fuzzy_hits.push((TrioCardKind::Affix, a.affix_id.as_str()));
            }
        }
        if fuzzy_hits.len() == 1 {
            return Some((fuzzy_hits[0].0, fuzzy_hits[0].1.to_string(), 0.78));
        }
    }

    None
}

/// Safe OCR title fallback for 3-pick-1 souvenir/affix cards when icon NCC is below threshold.
/// Tries the first non-empty OCR line before the full text so any stray description bleed never
/// breaks exact title matching. Returns `None` on any ambiguous or unclear OCR string.
pub fn match_trio_by_title(
    db: &RpgCatalogDb,
    raw_title: &str,
) -> Option<(TrioCardKind, String, f32)> {
    for line in raw_title.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(hit) = match_trio_single_line(db, line) {
            return Some(hit);
        }
    }
    match_trio_single_line(db, raw_title)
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

    /// Live 4K capture calibration & Hoodwink 3-pick-1 / 4-column Dark Carnival shop regression test.
    #[test]
    fn live_4k_dark_carnival_calibration_and_hoodwink_trio_recommendation() {
        use crate::core::rpg::copy_lint::lint_trio_decisions;
        use crate::core::rpg::shop_solver::{solve_trio, TrioCardObservation, TrioRank};

        let cat_bytes = include_bytes!("../../../assets/rpg_catalog.json");
        let icon_bytes = include_bytes!("../../../assets/rpg_icons.bin");
        let db = RpgCatalogDb::from_json(cat_bytes).expect("catalog parse");
        let matcher = RpgIconMatcher::from_atlas_and_catalog(icon_bytes, &db).expect("matcher init");

        // 1. Real Dark Carnival shop price formats (prefix "总计:" & discount arrow "▼"/"▲" + swallowed arrow + reroll)
        assert_eq!(parse_price_text("总计: 2,110").map(|(v, _)| v), Some(2110));
        assert_eq!(parse_price_text("总计：2,600").map(|(v, _)| v), Some(2600));
        assert_eq!(parse_price_text("总计: 2,000").map(|(v, _)| v), Some(2000));
        assert_eq!(parse_price_text("总计：4,550").map(|(v, _)| v), Some(4550));
        assert_eq!(parse_price_text("总计 950").map(|(v, _)| v), Some(950));
        assert_eq!(parse_price_text("已拥有"), None);
        assert_eq!(parse_price_with_base("已拥有"), None);
        assert_eq!(parse_price_text("2,250 ▼ 1,800").map(|(v, _)| v), Some(1800));
        assert_eq!(parse_price_text("1,400 ▼ 1,120").map(|(v, _)| v), Some(1120));
        assert_eq!(parse_price_text("450 ▲ 560").map(|(v, _)| v), Some(560));
        assert_eq!(parse_price_with_base("1,000 ▼ 800").map(|(c, b, _)| (c, b)), Some((800, Some(1000))));
        assert_eq!(parse_price_with_base("1,000 800").map(|(c, b, _)| (c, b)), Some((800, Some(1000))));
        assert_eq!(parse_price_with_base("1,000 v 800").map(|(c, b, _)| (c, b)), Some((800, Some(1000))));
        assert_eq!(parse_price_with_base("1,600 1,850").map(|(c, b, _)| (c, b)), Some((1850, Some(1600))));
        assert_eq!(parse_price_with_base("1,600 ^ 1,850").map(|(c, b, _)| (c, b)), Some((1850, Some(1600))));
        assert_eq!(parse_price_with_base("505 404").map(|(c, b, _)| (c, b)), Some((404, Some(505))));
        assert_eq!(parse_price_text("1,000 800").map(|(v, _)| v), Some(800));
        assert_eq!(parse_price_text("1,600 1,850").map(|(v, _)| v), Some(1850));
        assert_eq!(parse_price_text("505 404").map(|(v, _)| v), Some(404));
        assert_eq!(parse_price_text("120 350"), None);
        assert_eq!(parse_reroll_text("刷新商店 50"), (0, Some(50)));
        assert_eq!(parse_reroll_text("↻ 刷新商店 50"), (0, Some(50)));
        assert_eq!(parse_reroll_text("刷新商店 150"), (0, Some(150)));
        assert_eq!(parse_reroll_text("Reroll 50"), (0, Some(50)));
        assert_eq!(parse_reroll_text("刷新商店免费 (1)"), (1, None));
        assert_eq!(parse_reroll_text("???"), (0, None));

        // 2. Real Dota 2 Simplified Chinese display names (including official aliases + 1-char OCR fuzzy)
        assert_eq!(
            match_shop_item_by_title(&db, "魔龙枪").map(|(id, _)| id),
            Some("item_dragon_lance".to_string())
        );
        assert_eq!(
            match_shop_item_by_title(&db, "EUL的神圣法杖").map(|(id, _)| id),
            Some("item_cyclone".to_string())
        );
        assert_eq!(
            match_shop_item_by_title(&db, "奥术鞋").map(|(id, _)| id),
            Some("item_arcane_boots".to_string())
        );
        assert_eq!(
            match_shop_item_by_title(&db, "闪烁匕首").map(|(id, _)| id),
            Some("item_blink".to_string())
        );
        assert_eq!(
            match_shop_item_by_title(&db, "阿哈利姆魔晶").map(|(id, _)| id),
            Some("item_aghanims_shard".to_string())
        );
        assert_eq!(
            match_shop_item_by_title(&db, "枯萎之珠").map(|(id, _)| id),
            Some("item_blight_stone".to_string())
        );
        assert_eq!(
            match_shop_item_by_title(&db, "圣斧").map(|(id, _)| id),
            Some("item_devastator".to_string())
        );
        assert_eq!(
            match_shop_item_by_title(&db, "弗拉迪米尔的祭品").map(|(id, _)| id),
            Some("item_vladmir".to_string())
        );

        // 2b. Windows zh-Hans-CN OCR split-radical repair
        assert_eq!(repair_zh_ocr_text("钅艮 夜 战 刃"), "银夜战刃");
        assert_eq!(repair_zh_ocr_text("总 讠 十 ： 2 ， 450"), "总计：2，450");
        assert_eq!(
            parse_price_text("， 。 、 讠 十 ： 2 ， 450").map(|(v, _)| v),
            Some(2450)
        );
        assert_eq!(
            match_shop_item_by_title(&db, "EUL 的 神 圣 氵去 杖").map(|(id, _)| id),
            Some("item_cyclone".to_string())
        );
        assert_eq!(
            match_trio_by_title(&db, "钅艮 夜 战 刃").map(|(k, id, _)| (k, id)),
            Some((
                TrioCardKind::Souvenir,
                "item_dark_carnival_relic_moon_glaive".to_string()
            ))
        );

        // 3. Exact 3 souvenirs + red-bar curses from live screenshot for Hoodwink (森海飞霞, hero_id=123)
        let trio_layout = trio_popup_layout(3836, 2156);
        let titles = ["维生素软糖", "种子连发器", "银夜战刃"];
        let curses = ["失去7%最大生命值", "失去3点全属性", "失去5%攻击速度"];
        let mut tracker = BuildTracker::new();
        tracker.set_hero(123, &db); // 森海飞霞

        let mut obs = Vec::with_capacity(3);
        for (i, (&title, &curse)) in titles.iter().zip(curses.iter()).enumerate() {
            let (kind, id, conf) = match_trio_by_title(&db, title)
                .unwrap_or_else(|| panic!("must match live souvenir title `{title}`"));
            obs.push(TrioCardObservation {
                slot_idx: i as u8,
                screen_rect: trio_layout.cards[i].card_rect,
                kind,
                id: Some(id),
                confidence: conf,
                curse_text: Some(curse.to_string()),
            });
        }
        let decs = solve_trio(&db, &tracker, &obs);
        assert_eq!(decs.len(), 3);
        // Middle card: 种子连发器 (Hoodwink signature Acorn Shot) -> Primary (推荐)
        assert_eq!(decs[1].rank, TrioRank::Primary);
        assert_eq!(decs[1].badge_text, "推荐");
        assert_eq!(decs[1].curse_note.as_deref(), Some("代价 · 减全属性"));
        // Right card: 银夜战刃 (Moon Glaive bounce) -> Secondary (可选)
        assert_eq!(decs[2].rank, TrioRank::Secondary);
        assert_eq!(decs[2].badge_text, "可选");
        // Left card: 维生素软糖 (STR zombie + -7% max HP) -> Avoid (谨慎购买)
        assert_eq!(decs[0].rank, TrioRank::Avoid);
        assert_eq!(decs[0].badge_text, "谨慎购买");
        assert_eq!(decs[0].curse_note.as_deref(), Some("代价 · 减最大生命"));
        assert!(lint_trio_decisions(&decs).is_empty());

        // 3b. Lina live-capture souvenir trio regression (`基恩信标`, `最亮核心`, `巫毒法杖`)
        {
            let lina_titles = [
                ("基恩信标", "item_dark_carnival_relic_deploy_turrets"),
                ("最亮核心\n光击阵命中时发射火球", "item_dark_carnival_relic_brightest_core"),
                ("巫 毒 法 杖", "item_dark_carnival_relic_death_ward"),
            ];
            let lina_curses = ["失去7%最大魔法值。", "失去7%最大生命值。", "失去6%基础攻击力。"];
            let mut lina_tracker = BuildTracker::new();
            lina_tracker.set_hero(25, &db); // 莉娜
            let mut lina_obs = Vec::with_capacity(3);
            for (i, ((raw_t, expected_id), curse)) in
                lina_titles.iter().zip(lina_curses.iter()).enumerate()
            {
                let (kind, id, conf) = match_trio_by_title(&db, raw_t)
                    .unwrap_or_else(|| panic!("must match Lina souvenir `{raw_t}`"));
                assert_eq!(kind, TrioCardKind::Souvenir);
                assert_eq!(id, *expected_id);
                lina_obs.push(TrioCardObservation {
                    slot_idx: i as u8,
                    screen_rect: trio_layout.cards[i].card_rect,
                    kind,
                    id: Some(id),
                    confidence: conf,
                    curse_text: Some((*curse).to_string()),
                });
            }
            let lina_decs = solve_trio(&db, &lina_tracker, &lina_obs);
            assert_eq!(lina_decs.len(), 3);
            assert_eq!(lina_decs[1].rank, TrioRank::Primary);
            assert!(lint_trio_decisions(&lina_decs).is_empty());
        }

        // 4. Deterministic synthetic dark-green wood Trio fixture (always runs in CI)
        {
            let (cw, ch) = (1920u32, 1080u32);
            let mut frame = vec![10u8; (cw as usize) * (ch as usize) * 3];
            let tl = trio_popup_layout(cw, ch);
            for card in &tl.cards {
                for y in card.card_rect.y..(card.card_rect.y + card.card_rect.h) {
                    for x in card.card_rect.x..(card.card_rect.x + card.card_rect.w) {
                        let idx = ((y as usize) * (cw as usize) + (x as usize)) * 3;
                        frame[idx] = 24;
                        frame[idx + 1] = 62;
                        frame[idx + 2] = 51;
                    }
                }
            }
            assert_eq!(
                detect_rpg_scene(&frame, cw, ch, &matcher),
                RpgScreenScene::TrioPopup
            );
        }

        // 5. Real 4K live capture verification (when present on developer workstation)
        let live_lina_shop = Path::new("/Users/rin/.rin/work/fulcrum/live-captures/20261226-shop-lina-miss.png");
        if live_lina_shop.exists() {
            let img = image::open(live_lina_shop).expect("open lina shop png").to_rgb8();
            let (w, h) = img.dimensions();
            let fw = w as usize;
            let fh = h as usize;
            let raw = img.as_raw();
            let scene = detect_rpg_scene(raw, w, h, &matcher);
            assert_eq!(scene, RpgScreenScene::Shop(ShopLayoutMode::Cols4));
            let board = shop_board_layout(w, h);

            let match_icon = |rect: PixelRect| -> Option<(String, f32)> {
                let sub = crop_rgb24(raw, fw, fh, rect)?;
                let feat = crate::core::vision::IconFeature::from_rgb24(
                    &sub,
                    rect.w as usize,
                    rect.h as usize,
                )?;
                matcher
                    .match_item_icon(&feat, ICON_CONFIDENCE_THRESHOLD)
                    .map(|(id, s)| (id.to_string(), s))
            };

            // Verify all 3 column headers match cleanly via NCC alone (>= 0.72)
            let expected_headers = ["item_force_staff", "item_black_king_bar", "item_phase_boots"];
            for (col, expected) in board.columns.iter().zip(expected_headers.iter()) {
                let got = match_icon(col.icon_rect);
                eprintln!("[lina-miss] col {} header => {:?}", col.col_idx, got);
                assert_eq!(
                    got.as_ref().map(|(id, _)| id.as_str()),
                    Some(*expected),
                    "Col {} header icon must match {expected}, got {got:?}",
                    col.col_idx
                );
            }

            // Col 0: 魔力法杖 (-20% Plain), 毛毛帽 (Plain), 卷轴 (Scroll)
            let s0 = segment_column_components(raw, w, h, &board.columns[0]);
            assert_eq!(s0.len(), 3);
            assert_eq!(s0[0].kind, ComponentCardKind::Plain);
            assert!(s0[0].has_discount);
            assert_eq!(match_icon(s0[0].icon_rect).as_ref().map(|(id, _)| id.as_str()), Some("item_staff_of_wizardry"));
            assert_eq!(s0[1].kind, ComponentCardKind::Plain);
            assert_eq!(match_icon(s0[1].icon_rect).as_ref().map(|(id, _)| id.as_str()), Some("item_fluffy_hat"));
            assert_eq!(s0[2].kind, ComponentCardKind::Scroll);

            // Col 1: 秘银锤 (Affixed + Eldritch curse), 食人魔之斧 (Affixed positive), 卷轴 (Scroll)
            let s1 = segment_column_components(raw, w, h, &board.columns[1]);
            assert_eq!(s1.len(), 3);
            assert_eq!(s1[0].kind, ComponentCardKind::Affixed);
            assert_eq!(s1[0].affix_polarity, AffixPolarity::NegativeCurse);
            assert_eq!(match_icon(s1[0].icon_rect).as_ref().map(|(id, _)| id.as_str()), Some("item_mithril_hammer"));
            assert_eq!(s1[1].kind, ComponentCardKind::Affixed);
            assert_eq!(s1[1].affix_polarity, AffixPolarity::Positive(AffixRarity::Common));
            assert_eq!(match_icon(s1[1].icon_rect).as_ref().map(|(id, _)| id.as_str()), Some("item_ogre_axe"));
            assert_eq!(s1[2].kind, ComponentCardKind::Scroll);

            // Col 2: 速度之靴 (owned), 锁子甲 (Plain), 攻击之爪 (Plain)
            let s2 = segment_column_components(raw, w, h, &board.columns[2]);
            assert_eq!(s2.len(), 3);
            assert_eq!(s2[0].kind, ComponentCardKind::Plain);
            assert!(s2[0].is_owned);
            assert_eq!(s2[1].kind, ComponentCardKind::Plain);
            assert_eq!(match_icon(s2[1].icon_rect).as_ref().map(|(id, _)| id.as_str()), Some("item_chainmail"));
            assert_eq!(s2[2].kind, ComponentCardKind::Plain);
            assert_eq!(match_icon(s2[2].icon_rect).as_ref().map(|(id, _)| id.as_str()), Some("item_blades_of_attack"));

            // Col 4: Augment (Rare blue band) + Flash Deal 0 (怨灵系带 -20%)
            let aug_pol = detect_polarity_band(raw, fw, fh, board.augment.polarity_band_rect);
            assert_eq!(aug_pol, AffixPolarity::Positive(AffixRarity::Rare));
            assert!(detect_discount_badge(raw, fw, fh, board.flash_deals[0].discount_badge_rect));
            assert_eq!(
                match_icon(board.flash_deals[0].icon_rect).as_ref().map(|(id, _)| id.as_str()),
                Some("item_wraith_band")
            );

            // Verify pure augment skill name extraction (no glued `光击阵C` / `光击阵COOLDOWN`)
            let lina_arch = db.archetype("lina_fiery_crit");
            assert_eq!(
                crate::core::rpg::shop_solver::extract_augment_skill_name(
                    Some("光击阵COOLDOWN: -12%\nMANA COST: -6%"),
                    lina_arch,
                )
                .as_deref(),
                Some("光击阵")
            );
            assert_eq!(
                crate::core::rpg::shop_solver::extract_augment_skill_name(
                    Some("光击阵C"),
                    None,
                )
                .as_deref(),
                Some("光击阵")
            );
        }

        let live_trio = Path::new("/Users/rin/.rin/work/fulcrum/live-captures/20261226-souvenir-3choice.png");
        if live_trio.exists() {
            let img = image::open(live_trio).expect("open live trio png").to_rgb8();
            let (w, h) = img.dimensions();
            let scene = detect_rpg_scene(img.as_raw(), w, h, &matcher);
            eprintln!("[live-trio {w}x{h}] detected scene = {scene:?}");
            assert_eq!(scene, RpgScreenScene::TrioPopup);
        }

        let live_shop = Path::new("/Users/rin/.rin/work/fulcrum/live-captures/20261226-screen2.png");
        if live_shop.exists() {
            use crate::core::rpg::copy_lint::lint_live_shop_actions;
            use crate::core::rpg::shop_solver::{
                solve_shop_v2, LiveActionKind, ShopAugmentObs, ShopBoardObservation,
                ShopColumnObs, ShopComponentObs, ShopExtraLifeObs, ShopFlashDealObs,
                ShopRerollObs,
            };

            let img = image::open(live_shop).expect("open live shop png").to_rgb8();
            let (w, h) = img.dimensions();
            let fw = w as usize;
            let fh = h as usize;
            let raw = img.as_raw();

            let scene = detect_rpg_scene(raw, w, h, &matcher);
            assert_eq!(scene, RpgScreenScene::Shop(ShopLayoutMode::Cols4));

            // G-V2-3: Purple-Wood Gap Segmenter + pixel-band detectors on real 4K screen2.png
            let board = shop_board_layout(w, h);
            let seg0 = segment_column_components(raw, w, h, &board.columns[0]);
            let seg1 = segment_column_components(raw, w, h, &board.columns[1]);
            let seg2 = segment_column_components(raw, w, h, &board.columns[2]);

            eprintln!(
                "[G-V2-3 screen2 {w}x{h}] col0={:?}, col1={:?}, col2={:?}",
                seg0.iter()
                    .map(|c| (c.kind, c.affix_polarity, c.has_discount, c.is_owned))
                    .collect::<Vec<_>>(),
                seg1.iter()
                    .map(|c| (c.kind, c.affix_polarity, c.has_discount, c.is_owned))
                    .collect::<Vec<_>>(),
                seg2.iter()
                    .map(|c| (c.kind, c.affix_polarity, c.has_discount, c.is_owned))
                    .collect::<Vec<_>>(),
            );

            // Col 0: 2 Affixed + 1 Scroll
            assert_eq!(seg0.len(), 3, "G-V2-3: Col 1 must segment 3 cards");
            assert_eq!(seg0[0].kind, ComponentCardKind::Affixed);
            assert_eq!(seg0[0].affix_polarity, AffixPolarity::NegativeCurse);
            assert_eq!(seg0[1].kind, ComponentCardKind::Affixed);
            assert!(seg0[1].has_discount, "G-V2-3: Col 1 comp 2 must detect -20% discount");
            assert_eq!(
                seg0[1].affix_polarity,
                AffixPolarity::Positive(AffixRarity::Common)
            );
            assert_eq!(seg0[2].kind, ComponentCardKind::Scroll);

            // Col 1: 3 Plain + 1 Scroll
            assert_eq!(seg1.len(), 4, "G-V2-3: Col 2 must segment 4 cards");
            assert_eq!(seg1[0].kind, ComponentCardKind::Plain);
            assert_eq!(seg1[1].kind, ComponentCardKind::Plain);
            assert_eq!(seg1[2].kind, ComponentCardKind::Plain);
            assert_eq!(seg1[3].kind, ComponentCardKind::Scroll);

            // Col 2: 1 Plain (owned) + 2 Affixed (green) + 1 Scroll
            assert_eq!(seg2.len(), 4, "G-V2-3: Col 3 must segment 4 cards");
            assert_eq!(seg2[0].kind, ComponentCardKind::Plain);
            assert!(seg2[0].is_owned, "G-V2-3: Col 3 comp 1 must detect is_owned");
            assert_eq!(seg2[1].kind, ComponentCardKind::Affixed);
            assert!(matches!(seg2[1].affix_polarity, AffixPolarity::Positive(_)));
            assert_eq!(seg2[2].kind, ComponentCardKind::Affixed);
            assert!(matches!(seg2[2].affix_polarity, AffixPolarity::Positive(_)));
            assert_eq!(seg2[3].kind, ComponentCardKind::Scroll);

            // Col 4: Augment green band + both Flash Deals -20% discount
            let aug_pol = detect_polarity_band(raw, fw, fh, board.augment.polarity_band_rect);
            assert!(
                matches!(aug_pol, AffixPolarity::Positive(_)),
                "G-V2-3: Col 4 augment must detect positive green band, got {aug_pol:?}"
            );
            assert!(
                detect_discount_badge(raw, fw, fh, board.flash_deals[0].discount_badge_rect),
                "G-V2-3: Flash deal 0 must detect -20% discount"
            );
            assert!(
                detect_discount_badge(raw, fw, fh, board.flash_deals[1].discount_badge_rect),
                "G-V2-3: Flash deal 1 must detect -20% discount"
            );

            // G-V2-3: End-to-end solve_shop_v2 golden test (Hoodwink 1,206 gold, round 2, free reroll 1)
            let (free_rerolls, paid_cost) = parse_reroll_text("刷新商店免费 (1)");
            assert_eq!(free_rerolls, 1);
            assert_eq!(paid_cost, None);
            assert_eq!(parse_visual_gold("1,206"), Some(1206));
            let (belt_price, belt_base, _) = parse_price_with_base("450 ▲ 560").unwrap();
            assert_eq!((belt_price, belt_base), (560, Some(450)));

            let mut hw_tracker = BuildTracker::new();
            hw_tracker.set_hero(123, &db);
            hw_tracker.manual_select_archetype("hoodwink_acorn", &db);
            hw_tracker.set_round(2);
            hw_tracker.manual_add_item("item_boots", &db);

            let obs = ShopBoardObservation {
                columns: vec![
                    ShopColumnObs {
                        col_idx: 0,
                        header_rect: board.columns[0].header_rect,
                        pin_rect: board.columns[0].pin_rect,
                        is_pinned: false,
                        item_id: Some("item_dragon_lance".into()),
                        icon_confidence: 0.90,
                        total_price: Some(2110),
                        price_confidence: 0.96,
                        components: vec![
                            ShopComponentObs {
                                col_idx: 0,
                                row_idx: 0,
                                kind: seg0[0].kind,
                                card_rect: seg0[0].card_rect,
                                item_id: Some("item_blade_of_alacrity".into()),
                                icon_confidence: 0.90,
                                price: Some(1000),
                                base_price: Some(1000),
                                price_confidence: 0.96,
                                is_owned: seg0[0].is_owned,
                                has_discount: seg0[0].has_discount,
                                affix_polarity: seg0[0].affix_polarity,
                                affix_text: Some("力量: -3".into()),
                            },
                            ShopComponentObs {
                                col_idx: 0,
                                row_idx: 1,
                                kind: seg0[1].kind,
                                card_rect: seg0[1].card_rect,
                                item_id: Some("item_belt_of_strength".into()),
                                icon_confidence: 0.90,
                                price: Some(belt_price),
                                base_price: belt_base,
                                price_confidence: 0.96,
                                is_owned: seg0[1].is_owned,
                                has_discount: seg0[1].has_discount,
                                affix_polarity: seg0[1].affix_polarity,
                                affix_text: Some("密林奔走 加成持续时间: +1.5".into()),
                            },
                            ShopComponentObs {
                                col_idx: 0,
                                row_idx: 2,
                                kind: seg0[2].kind,
                                card_rect: seg0[2].card_rect,
                                item_id: None,
                                icon_confidence: 0.0,
                                price: Some(550),
                                base_price: None,
                                price_confidence: 0.95,
                                is_owned: false,
                                has_discount: false,
                                affix_polarity: AffixPolarity::None,
                                affix_text: None,
                            },
                        ],
                    },
                    ShopColumnObs {
                        col_idx: 1,
                        header_rect: board.columns[1].header_rect,
                        pin_rect: board.columns[1].pin_rect,
                        is_pinned: false,
                        item_id: Some("item_cyclone".into()),
                        icon_confidence: 0.90,
                        total_price: Some(2600),
                        price_confidence: 0.96,
                        components: vec![],
                    },
                    ShopColumnObs {
                        col_idx: 2,
                        header_rect: board.columns[2].header_rect,
                        pin_rect: board.columns[2].pin_rect,
                        is_pinned: false,
                        item_id: Some("item_arcane_boots".into()),
                        icon_confidence: 0.90,
                        total_price: Some(1400),
                        price_confidence: 0.96,
                        components: vec![ShopComponentObs {
                            col_idx: 2,
                            row_idx: 0,
                            kind: seg2[0].kind,
                            card_rect: seg2[0].card_rect,
                            item_id: Some("item_boots".into()),
                            icon_confidence: 0.90,
                            price: Some(500),
                            base_price: Some(500),
                            price_confidence: 0.95,
                            is_owned: seg2[0].is_owned,
                            has_discount: false,
                            affix_polarity: AffixPolarity::None,
                            affix_text: None,
                        }],
                    },
                ],
                augment: Some(ShopAugmentObs {
                    card_rect: board.augment.card_rect,
                    pin_rect: board.augment.pin_rect,
                    is_pinned: false,
                    positive_text: Some("野地奇袭 作用范围: +65".into()),
                    rarity: Some(AffixRarity::Common),
                    curse_text: Some("攻击速度: -5".into()),
                    price: Some(500),
                    price_confidence: 0.96,
                }),
                flash_deals: vec![
                    ShopFlashDealObs {
                        deal_idx: 0,
                        card_rect: board.flash_deals[0].card_rect,
                        item_id: Some("item_blink".into()),
                        icon_confidence: 0.90,
                        price: Some(1800),
                        original_price: Some(2250),
                        price_confidence: 0.96,
                        has_discount: true,
                    },
                    ShopFlashDealObs {
                        deal_idx: 1,
                        card_rect: board.flash_deals[1].card_rect,
                        item_id: Some("item_aghanims_shard".into()),
                        icon_confidence: 0.90,
                        price: Some(1120),
                        original_price: Some(1400),
                        price_confidence: 0.96,
                        has_discount: true,
                    },
                ],
                extra_life: Some(ShopExtraLifeObs {
                    card_rect: board.extra_life.card_rect,
                    price: Some(800),
                    price_confidence: 0.96,
                    current_lives: Some(2),
                    max_lives: Some(3),
                }),
                reroll: Some(ShopRerollObs {
                    button_rect: board.reroll_rect,
                    free_rerolls,
                    paid_cost,
                }),
                visual_gold: Some(1206),
            };

            let res = solve_shop_v2(&db, &hw_tracker, &obs, 1206, 150);
            eprintln!("[G-V2-3 solve_shop_v2] spend={}/{}, actions:", res.total_spend, res.effective_gold);
            for a in &res.actions {
                eprintln!(
                    "  [{:?}] {} | {} | {:?} | {} | {}",
                    a.kind, a.badge_text, a.title, a.price, a.location_hint, a.short_reason
                );
            }
            assert!(res.total_spend <= 1206);
            assert_eq!(res.remaining_gold, 86);
            assert!(
                res.actions
                    .iter()
                    .any(|a| a.kind == LiveActionKind::FlashDealBuy
                        && a.item_id.as_deref() == Some("item_aghanims_shard")),
                "G-V2-3: must recommend buying discounted Aghanim's Shard (1,120g)"
            );
            let pin_left = res
                .actions
                .iter()
                .find(|a| a.kind == LiveActionKind::PinColumn && a.location_hint.contains("左列"))
                .expect("G-V2-3: must recommend pinning left column (Dragon Lance)");
            assert!(
                pin_left.risk_note.is_some(),
                "G-V2-3: pinned Dragon Lance column should calmly disclose cleanseable curse risk_note"
            );
            assert!(
                !res.actions.iter().any(|a| a.kind == LiveActionKind::FreeReroll),
                "G-V2-3: must NOT recommend FreeReroll when rem_gold=86g < 450g & R2 without Shopkeeper's Favor"
            );
            assert!(!res.recommend_free_reroll);
            assert!(
                res.actions
                    .iter()
                    .any(|a| a.kind == LiveActionKind::AvoidTrap && a.location_hint == "右上强化"),
                "G-V2-3: must flag -5 attack speed independent augment scroll as AvoidTrap"
            );
            assert!(
                !res.actions
                    .iter()
                    .any(|a| a.kind == LiveActionKind::AvoidTrap
                        && a.item_id.as_deref() == Some("item_blade_of_alacrity")),
                "G-V2-3: must NEVER flag Blade of Alacrity inside core Dragon Lance column as AvoidTrap"
            );
            let lint_v = lint_live_shop_actions(&res.actions);
            assert!(lint_v.is_empty(), "G-V2-3 copy_lint violations: {lint_v:?}");
        }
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
