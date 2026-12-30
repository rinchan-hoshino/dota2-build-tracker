use crate::core::atlas::PortraitAtlas;
use crate::core::midway::data::MidwayDb;
use crate::core::midway::shop::NormRect;
use crate::core::vision::{crop_rgb24, match_slot, HeroTemplate, PixelRect, PortraitFeature};

/// 6×4 RGB mean-centered grid fingerprint (72 floats) for <0.1ms item icon template matching.
pub const GRID_W: usize = 6;
pub const GRID_H: usize = 4;
pub const FP_LEN: usize = GRID_W * GRID_H * 3;

/// Strict dual matching thresholds proven in MidwayOverlay v1.4.1 & midway-of-madness-cn:
/// - Normalized L1 error <= 0.120 (on 0..1 pixel scale, equivalent to 30.6 on 0..255)
/// - Margin between top-1 and top-2 >= 0.023
pub const ICON_MAX_ERR: f32 = 0.120;
pub const ICON_MIN_MARGIN: f32 = 0.023;
pub const ICON_MIN_VARIANCE: f32 = 0.024;

#[derive(Debug, Clone)]
pub struct ItemIconTemplate {
    pub item_id: String,
    pub icon_id: u16,
    pub fp: [f32; FP_LEN],
}

#[derive(Debug, Clone, PartialEq)]
pub struct IconMatch {
    pub item_id: String,
    pub err: f32,
    pub margin: f32,
}

/// Extract a 6×4 mean-centered normalized RGB fingerprint from an RGB24 buffer rectangle.
/// Crops the inner 80%×72% region to exclude item borders, sockets, and price overlays.
pub fn extract_icon_fp_rgb24(
    rgb: &[u8],
    img_w: u32,
    img_h: u32,
    rx: u32,
    ry: u32,
    rw: u32,
    rh: u32,
) -> Option<([f32; FP_LEN], f32)> {
    if rw < 8 || rh < 8 || rx + rw > img_w || ry + rh > img_h {
        return None;
    }
    let mut fp = [0.0f32; FP_LEN];
    for gy in 0..GRID_H {
        for gx in 0..GRID_W {
            let mut sum = [0.0f32; 3];
            let mut n = 0.0f32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let u = 0.10 + 0.80 * (gx as f32 + (sx as f32 + 0.5) / 4.0) / GRID_W as f32;
                    let v = 0.08 + 0.72 * (gy as f32 + (sy as f32 + 0.5) / 4.0) / GRID_H as f32;
                    let px = (rx as f32 + u * rw as f32).clamp(0.0, (img_w - 1) as f32) as usize;
                    let py = (ry as f32 + v * rh as f32).clamp(0.0, (img_h - 1) as f32) as usize;
                    let off = (py * img_w as usize + px) * 3;
                    if off + 2 < rgb.len() {
                        sum[0] += rgb[off] as f32 / 255.0;
                        sum[1] += rgb[off + 1] as f32 / 255.0;
                        sum[2] += rgb[off + 2] as f32 / 255.0;
                        n += 1.0;
                    }
                }
            }
            if n <= 0.0 {
                return None;
            }
            let idx = (gy * GRID_W + gx) * 3;
            fp[idx] = sum[0] / n;
            fp[idx + 1] = sum[1] / n;
            fp[idx + 2] = sum[2] / n;
        }
    }

    let mean = fp.iter().sum::<f32>() / FP_LEN as f32;
    let mut mad = 0.0f32;
    for v in &mut fp {
        *v -= mean;
        mad += v.abs();
    }
    mad /= FP_LEN as f32;
    Some((fp, mad))
}

#[inline]
pub fn fp_l1_distance(a: &[f32; FP_LEN], b: &[f32; FP_LEN]) -> f32 {
    let mut s = 0.0f32;
    for i in 0..FP_LEN {
        s += (a[i] - b[i]).abs();
    }
    s / FP_LEN as f32
}

/// Match a single icon fingerprint against all item templates with strict dual thresholds.
pub fn match_icon_fp(fp: &[f32; FP_LEN], mad: f32, templates: &[ItemIconTemplate]) -> Option<IconMatch> {
    if mad < ICON_MIN_VARIANCE || templates.is_empty() {
        return None;
    }
    let mut best_err = f32::MAX;
    let mut best_id = "";
    let mut second_err = f32::MAX;

    for t in templates {
        let d = fp_l1_distance(fp, &t.fp);
        if d < best_err {
            if t.item_id != best_id {
                second_err = best_err;
            }
            best_err = d;
            best_id = t.item_id.as_str();
        } else if d < second_err && t.item_id != best_id {
            second_err = d;
        }
    }

    let margin = (second_err - best_err).max(0.0);
    if !best_id.is_empty() && best_err <= ICON_MAX_ERR && margin >= ICON_MIN_MARGIN {
        Some(IconMatch {
            item_id: best_id.to_string(),
            err: best_err,
            margin,
        })
    } else {
        None
    }
}

/// Build runtime item icon templates directly from an embedded `FPA1` item atlas + `MidwayDb`.
pub fn build_item_templates_from_atlas(
    atlas: &PortraitAtlas<'_>,
    db: &MidwayDb,
) -> Vec<ItemIconTemplate> {
    let mut out = Vec::with_capacity(atlas.len() + 4);
    for (icon_id, blob) in atlas.entries() {
        let Some(it) = db.item_by_icon(icon_id) else {
            continue;
        };
        let mut dec = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(blob));
        let Ok(pixels) = dec.decode() else {
            continue;
        };
        let Some(info) = dec.info() else {
            continue;
        };
        let (w, h) = (info.width as u32, info.height as u32);
        if pixels.len() != (w as usize) * (h as usize) * 3 {
            continue;
        }
        if let Some((fp, mad)) = extract_icon_fp_rgb24(&pixels, w, h, 0, 0, w, h) {
            if mad >= ICON_MIN_VARIANCE {
                out.push(ItemIconTemplate {
                    item_id: it.id.clone(),
                    icon_id,
                    fp,
                });
                // Treads of Ermacor & Power Treads rotate RGB channels by active stat
                if it.id == "item_treads_of_ermacor" || it.id == "item_power_treads" {
                    for rot in [1usize, 2usize] {
                        let mut rfp = fp;
                        for c in 0..(GRID_W * GRID_H) {
                            for j in 0..3 {
                                rfp[c * 3 + j] = fp[c * 3 + (j + rot) % 3];
                            }
                        }
                        out.push(ItemIconTemplate {
                            item_id: it.id.clone(),
                            icon_id,
                            fp: rfp,
                        });
                    }
                }
            }
        }
    }
    out
}

/// 16:9 / 16:10 / ultrawide client-area geometry mapper (derived from Dota 2 Panorama layout rules).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShopGeometry {
    pub client_w: f32,
    pub client_h: f32,
    /// Width of the virtual 16:9 layout area inside the client window (`client_h * 16/9`).
    pub full_16_9_w: f32,
    /// Horizontal shop offset on 16:10 screens (`+34/1080 * h`).
    pub shop_x_shift: f32,
}

impl ShopGeometry {
    pub fn from_client(w: u32, h: u32) -> Self {
        let wf = w.max(1) as f32;
        let hf = h.max(1) as f32;
        let ar = wf / hf;
        let shop_x_shift = if (1.56..1.69).contains(&ar) {
            34.0 / 1080.0 * hf
        } else {
            0.0
        };
        Self {
            client_w: wf,
            client_h: hf,
            full_16_9_w: hf * 16.0 / 9.0,
            shop_x_shift,
        }
    }

    /// Map a 16:9 normalized `(x, y, w, h)` box to pixel `(x, y, w, h)` in client coordinates.
    pub fn to_client_px(&self, r: NormRect, is_shop: bool) -> (i32, i32, u32, u32) {
        let mid_x = self.client_w * 0.5 + if is_shop { self.shop_x_shift } else { 0.0 };
        let px = (mid_x + (r.x - 0.5) * self.full_16_9_w).round() as i32;
        let py = (r.y * self.client_h).round() as i32;
        let pw = (r.w * self.full_16_9_w).round().max(1.0) as u32;
        let ph = (r.h * self.client_h).round().max(1.0) as u32;
        (px, py, pw, ph)
    }

    /// Fixed 16:9 normalized shop column header icon rectangles for 3-column or 4-column shops.
    pub fn shop_header_rects(columns: usize) -> Vec<NormRect> {
        let col_step = 302.0 / 1920.0;
        let icon_w = 125.0 / 3840.0 * 2.0; // ~0.0651
        let icon_h = 91.0 / 2160.0 * 2.0;  // ~0.0842
        let center_start = if columns >= 4 {
            0.228
        } else {
            0.307
        };
        (0..columns.clamp(3, 4))
            .map(|i| {
                let cx = center_start + i as f32 * col_step;
                NormRect {
                    x: cx - icon_w * 0.5,
                    y: 0.135,
                    w: icon_w,
                    h: icon_h,
                }
            })
            .collect()
    }

    /// Fixed 16:9 normalized shop column title text ROI (right of header icon) for OCR fallback when mouse occludes icon.
    pub fn shop_header_title_rect(header_rect: NormRect) -> NormRect {
        NormRect {
            x: header_rect.x + header_rect.w + 0.004,
            y: header_rect.y + 0.004,
            w: 0.088,
            h: 0.036,
        }
    }

    /// Fixed 16:9 normalized component part icon rectangles inside one shop column (up to 4 parts stacked vertically).
    pub fn shop_part_rects(col_index: usize, columns: usize) -> [NormRect; 4] {
        let col_step = 302.0 / 1920.0;
        let center_start = if columns >= 4 { 0.228 } else { 0.307 };
        let cx = center_start + col_index as f32 * col_step;
        let icon_w = 110.0 / 3840.0 * 2.0; // ~0.0573
        let icon_h = 80.0 / 2160.0 * 2.0;  // ~0.0740
        let start_y = 0.285f32;
        let row_step = 0.125f32;
        std::array::from_fn(|row| NormRect {
            x: cx - icon_w * 0.5 - 0.032,
            y: start_y + row as f32 * row_step,
            w: icon_w,
            h: icon_h,
        })
    }

    /// Lower augment band ROI directly beneath a shop part card (SPEC §2.1: `card_y + 0.038 .. card_y + 0.062` expanded for OCR).
    pub fn part_augment_strip_rect(part_rect: NormRect) -> NormRect {
        NormRect {
            x: part_rect.x,
            y: part_rect.y + part_rect.h + 0.004,
            w: 0.132,
            h: 0.034,
        }
    }

    /// Right-side standalone `AUGMENTS` zone offer rectangles (up to 3 offers).
    pub fn standalone_augment_rects(columns: usize) -> [NormRect; 3] {
        let base_x = if columns >= 4 { 0.845 } else { 0.772 };
        std::array::from_fn(|i| NormRect {
            x: base_x,
            y: 0.245 + i as f32 * 0.145,
            w: 0.138,
            h: 0.095,
        })
    }

    /// Bottom-center reroll button rectangle in 16:9 normalized space.
    pub fn reroll_button_rect() -> NormRect {
        NormRect {
            x: 0.435,
            y: 0.842,
            w: 0.130,
            h: 0.054,
        }
    }

    /// Vertical SHOP sign strip rectangle (`wide == true` for 4-column shop, `false` for 3-column).
    pub fn shop_sign_rect(&self, wide: bool) -> (i32, i32, u32, u32) {
        let col = 302.0 / 1920.0;
        let mid_x = self.client_w * 0.5 + self.shop_x_shift - if wide { col * 0.5 * self.full_16_9_w } else { 0.0 };
        let left = (mid_x - 0.657 * 9.0 / 16.0 * self.full_16_9_w).round() as i32;
        let right = (mid_x - 0.583 * 9.0 / 16.0 * self.full_16_9_w).round() as i32;
        let top = (0.176 * self.client_h).round() as i32;
        let bottom = (0.407 * self.client_h).round() as i32;
        let over = (-left).max(0);
        let x = left + over;
        let w = (right - left).max(1) as u32;
        let h = (bottom - top).max(1) as u32;
        (x, top.max(0), w, h)
    }

    /// Shop core bounding ROI (headers + parts + right augments + reroll) so Mode 2 captures ONLY the shop core.
    pub fn shop_core_roi(&self, columns: usize) -> (i32, i32, u32, u32) {
        let r = if columns >= 4 {
            NormRect { x: 0.14, y: 0.11, w: 0.85, h: 0.81 }
        } else {
            NormRect { x: 0.21, y: 0.11, w: 0.72, h: 0.81 }
        };
        let (x, y, w, h) = self.to_client_px(r, true);
        let cx = x.clamp(0, (self.client_w as i32 - 1).max(0));
        let cy = y.clamp(0, (self.client_h as i32 - 1).max(0));
        let cw = w.min((self.client_w as i32 - cx).max(1) as u32);
        let ch = h.min((self.client_h as i32 - cy).max(1) as u32);
        (cx, cy, cw, ch)
    }

    /// Top-center stage/round sign ROI (`UP NEXT: STAGE 1-2` / `第5关` / `Round 5`) for automatic round tracking.
    pub fn stage_roi(&self) -> (i32, i32, u32, u32) {
        let r = NormRect {
            x: 0.39,
            y: 0.056,
            w: 0.22,
            h: 0.032,
        };
        let (x, y, w, h) = self.to_client_px(r, false);
        let cx = x.clamp(0, (self.client_w as i32 - 1).max(0));
        let cy = y.clamp(0, (self.client_h as i32 - 1).max(0));
        let cw = w.min((self.client_w as i32 - cx).max(1) as u32);
        let ch = h.min((self.client_h as i32 - cy).max(1) as u32);
        (cx, cy, cw, ch)
    }

    /// Lower-right souvenir row bounding ROI.
    pub fn souvenir_bar_roi(&self) -> (i32, i32, u32, u32) {
        let sx = self.full_16_9_w / 1920.0;
        let sy = self.client_h / 1080.0;
        let mid_x = self.client_w - 350.0 * sx;
        let w = (460.0 * sx).round().max(1.0) as u32;
        let h = (76.0 * sy).round().max(1.0) as u32;
        let x = (mid_x - w as f32 * 0.5).round().max(0.0) as i32;
        let y = (self.client_h - h as f32).round().max(0.0) as i32;
        (x, y, w.min((self.client_w as i32 - x).max(1) as u32), h)
    }

    /// Fixed 16:9 normalized bottom HUD 6+3 inventory slot rectangles (for real teammate aura detection).
    pub fn bottom_inventory_rects(&self) -> [(i32, i32, u32, u32); 9] {
        let k = self.client_h / 2160.0;
        let cx = self.client_w * 0.5;
        let mut out = [(0, 0, 1, 1); 9];
        for (slot, item) in out.iter_mut().enumerate() {
            let (col, row) = (slot % 3, slot / 3);
            let x0 = (cx + (294.0 + 132.0 * col as f32) * k).round() as i32;
            let (y0, ih) = if row < 2 {
                (((1885.0 + 97.5 * row as f32) * k).round() as i32, (91.0 * k).round() as u32)
            } else {
                ((2079.0 * k).round() as i32, (66.0 * k).round() as u32)
            };
            let iw = (121.0 * k).round().max(1.0) as u32;
            *item = (x0, y0, iw, ih.max(1));
        }
        out
    }

    /// Fixed 16:9 normalized top-left 3 teammate portrait rectangles.
    pub fn teammate_portrait_rects(&self) -> [(i32, i32, u32, u32); 3] {
        let k = self.client_h / 2160.0;
        const MATE_X: [f32; 3] = [534.0, 682.0, 830.0];
        let mut out = [(0, 0, 1, 1); 3];
        for (i, &x) in MATE_X.iter().enumerate() {
            out[i] = (
                (x * k).round() as i32,
                (21.0 * k).round() as i32,
                (142.0 * k).round().max(1.0) as u32,
                (80.0 * k).round().max(1.0) as u32,
            );
        }
        out
    }
}

/// Visual pre-filter for an augment strip below a shop part card (<0.2ms).
/// Detects whether an augment band is present and estimates rarity tier (1..=4) from border/tint color
/// so plain part cards pay ZERO OCR cost!
pub fn detect_augment_strip_tier(
    rgb: &[u8],
    img_w: u32,
    img_h: u32,
    rx: u32,
    ry: u32,
    rw: u32,
    rh: u32,
) -> Option<u8> {
    if rw < 12 || rh < 8 || rx + rw > img_w || ry + rh > img_h {
        return None;
    }
    let (mut r_sum, mut g_sum, mut b_sum, mut sat_hits, mut n) = (0f32, 0f32, 0f32, 0u32, 0u32);
    let step_x = (rw / 12).max(1);
    let step_y = (rh / 6).max(1);
    for dy in (0..rh).step_by(step_y as usize) {
        for dx in (0..rw).step_by(step_x as usize) {
            let off = (((ry + dy) * img_w + (rx + dx)) * 3) as usize;
            if off + 2 >= rgb.len() {
                continue;
            }
            let (r, g, b) = (rgb[off] as f32, rgb[off + 1] as f32, rgb[off + 2] as f32);
            r_sum += r;
            g_sum += g;
            b_sum += b;
            let span = r.max(g).max(b) - r.min(g).min(b);
            if span > 35.0 {
                sat_hits += 1;
            }
            n += 1;
        }
    }
    if n == 0 || sat_hits * 8 < n {
        return None; // Flat dark background -> no augment strip
    }
    let (r, g, b) = (r_sum / n as f32, g_sum / n as f32, b_sum / n as f32);
    // Classify rough rarity band by dominant hue (Legendary gold/orange, Rare purple/blue, Uncommon green/cyan, Common grey/white)
    if r > 150.0 && g > 105.0 && b < 95.0 {
        Some(4)
    } else if b > r + 20.0 && r > 90.0 {
        Some(3)
    } else if g > r + 15.0 && g > b {
        Some(2)
    } else {
        Some(1)
    }
}

/// Detect any unique team aura items present in a captured bottom 6+3 inventory bar
/// (after verifying the slots differ from our own GSI bag so we only record teammates!).
pub fn detect_teammate_auras_in_inventory(
    db: &MidwayDb,
    rgb: &[u8],
    img_w: u32,
    img_h: u32,
    templates: &[ItemIconTemplate],
    my_bag: &[String],
) -> Vec<String> {
    let geom = ShopGeometry::from_client(img_w, img_h);
    let mut detected_items = Vec::new();

    for (x, y, w, h) in geom.bottom_inventory_rects() {
        if x < 0 || y < 0 {
            continue;
        }
        if let Some((fp, mad)) = extract_icon_fp_rgb24(rgb, img_w, img_h, x as u32, y as u32, w, h)
        {
            if let Some(m) = match_icon_fp(&fp, mad, templates) {
                detected_items.push(m.item_id);
            }
        }
    }

    // If all detected items are already in our own bag, player is selecting themselves, not a teammate.
    if detected_items.is_empty()
        || detected_items
            .iter()
            .all(|id| my_bag.iter().any(|mine| mine == id))
    {
        return Vec::new();
    }

    let mut aura_keys = Vec::new();
    for id in &detected_items {
        if let Some(group) = db.aura_group_of(id) {
            if !aura_keys.contains(&group.key) {
                aura_keys.push(group.key.clone());
            }
        }
    }
    aura_keys
}

/// English vertical "SHOP" sign 8×24 luminance fingerprint (mean-centered, 0..255 scale).
const SIGN_REF: [f32; 192] = [
    -20.6, -28.0, -25.8, -29.2, -27.7, -24.4, -23.5, -28.7, -22.9, -21.8, 46.7, 112.4, 81.2,
    -24.6, -23.4, -28.7, -21.8, -20.8, 67.0, 67.8, -17.2, -21.9, -23.5, -30.6, -21.1, -20.6,
    -16.9, 61.6, 68.5, -26.4, -22.8, -31.2, -19.0, -18.3, 26.0, 27.8, 59.2, -26.1, -23.6, -31.6,
    -18.8, -17.8, -13.9, -5.0, -21.6, -22.7, -23.9, -29.0, -17.7, 11.6, 55.8, -27.0, 43.6, 13.0,
    -25.7, -29.4, -15.1, 11.5, 86.7, -23.5, 86.5, 20.5, -23.9, -29.2, -17.5, 9.9, 96.2, 64.3,
    96.3, 3.3, -25.6, -31.6, -17.5, 2.3, 54.3, -27.3, 54.8, -1.7, -24.9, -30.3, -17.9, 7.6, 52.0,
    -21.9, 44.9, 12.9, -23.9, -31.1, -18.7, -18.5, -20.5, -20.2, -26.6, -23.6, -23.5, -31.0,
    -21.9, -10.0, 74.0, 87.5, 80.1, 2.3, -23.7, -28.6, -22.0, 64.3, 38.6, -19.2, 37.3, 97.7,
    -25.2, -28.6, -20.6, 71.8, 5.5, -21.7, -28.1, 99.8, -27.5, -30.2, -21.1, 28.6, 55.1, -3.9,
    21.8, 32.7, -25.3, -29.2, -17.6, -22.1, 7.3, 16.9, 4.9, -24.6, -23.3, -28.5, -18.9, -21.7,
    14.5, 19.1, -27.3, -22.3, -24.2, -28.8, -17.9, -20.2, 89.7, 72.1, 116.9, -16.5, -25.9, -29.1,
    -19.1, -19.8, 76.9, 2.4, 92.8, -1.9, -24.2, -31.3, -20.2, -18.2, 60.9, 46.4, 9.0, -24.4,
    -24.4, -29.8, -19.4, -17.9, 42.3, 11.3, -22.2, -22.6, -25.8, -30.2, -20.2, -10.2, -1.1, -9.7,
    -23.5, -10.6, -15.6, -27.9, -20.7, -33.3, -13.7, -18.8, 3.5, -38.8, -30.5, -28.1,
];

/// Simplified Chinese vertical "商\n店" top 8×8 luminance fingerprint.
const SIGN_ZH: [f32; 64] = [
    -16.5, 9.0, 23.2, 42.3, 25.5, 8.0, -20.2, -25.5, -15.3, -8.3, 35.7, 7.3, 44.5, -21.8, -21.5,
    -26.2, -15.9, -17.0, 44.5, 16.5, 33.3, -21.4, -19.3, -25.7, -11.3, 3.9, 19.6, 31.6, 7.6,
    -23.3, -19.6, -26.1, -17.6, -8.7, 7.9, 25.5, 50.1, -10.7, -20.5, -25.7, -15.2, -15.7, 30.3,
    53.5, 19.8, -10.8, -21.0, -26.2, -15.3, -9.8, 30.7, 24.9, 16.2, -14.0, -20.1, -26.6, -14.4,
    1.4, -4.7, 20.2, 36.4, -13.5, -20.7, -25.4,
];

const SIGN_MAX_DIST: f32 = 12.0;

pub type ShopSignSig = [f32; 192];

/// Compute an 8×24 mean-centered luminance signature for the vertical SHOP / 商店 strip.
pub fn extract_shop_sign_sig(rgb: &[u8], w: u32, h: u32) -> Option<ShopSignSig> {
    if w < 8 || h < 24 || rgb.len() < (w as usize) * (h as usize) * 3 {
        return None;
    }
    let mut v = [0.0f32; 192];
    for j in 0..24 {
        for i in 0..8 {
            let mut sum = 0.0f32;
            for dy in 0..4 {
                for dx in 0..4 {
                    let px = (((i as f32 + (dx as f32 + 0.5) / 4.0) / 8.0) * w as f32)
                        .clamp(0.0, (w - 1) as f32) as usize;
                    let py = (((j as f32 + (dy as f32 + 0.5) / 4.0) / 24.0) * h as f32)
                        .clamp(0.0, (h - 1) as f32) as usize;
                    let o = (py * w as usize + px) * 3;
                    sum += (rgb[o] as f32 + rgb[o + 1] as f32 + rgb[o + 2] as f32) / 3.0;
                }
            }
            v[j * 8 + i] = sum / 16.0;
        }
    }
    let mean = v.iter().sum::<f32>() / 192.0;
    for x in &mut v {
        *x -= mean;
    }
    Some(v)
}

/// Distance to either English "SHOP" or Chinese "商店" vertical strip (<12.0 = open shop).
pub fn shop_sign_distance(sig: &ShopSignSig) -> f32 {
    let d_en = sig
        .iter()
        .zip(SIGN_REF.iter())
        .map(|(a, b)| (a - b).abs())
        .sum::<f32>()
        / 192.0;
    let sl = &sig[..64];
    let m = sl.iter().sum::<f32>() / 64.0;
    let d_zh = sl
        .iter()
        .zip(SIGN_ZH.iter())
        .map(|(a, b)| ((a - m) - b).abs())
        .sum::<f32>()
        / 64.0;
    d_en.min(d_zh)
}

pub fn is_shop_sign_match(sig: &ShopSignSig) -> bool {
    shop_sign_distance(sig) < SIGN_MAX_DIST
}

/// Two-frame debounced shop open/close detector driven by `<0.2ms` sign strips.
#[derive(Debug, Default, Clone)]
pub struct ShopSignWatch {
    pub open: bool,
    pub four_columns: bool,
    off_streak: u8,
}

impl ShopSignWatch {
    pub fn update(&mut self, sig_3col: Option<&ShopSignSig>, sig_4col: Option<&ShopSignSig>) -> bool {
        let d3 = sig_3col.map(shop_sign_distance).unwrap_or(99.0);
        let d4 = sig_4col.map(shop_sign_distance).unwrap_or(99.0);
        let best = d3.min(d4);
        if best < SIGN_MAX_DIST {
            self.open = true;
            self.four_columns = d4 < d3;
            self.off_streak = 0;
        } else {
            self.off_streak = self.off_streak.saturating_add(1);
            if self.off_streak >= 2 {
                self.open = false;
            }
        }
        self.open
    }
}

/// Ultra-fast `<0.1ms` 16×10 quantized luminance FNV-1a hash for steady-state shop change detection.
/// Once `ShopStabilizer` is `Locked`, unchanged hashes skip all icon matching & OCR work!
pub fn roi_sample_hash_rgb24(rgb: &[u8], w: u32, h: u32) -> u64 {
    if w < 16 || h < 10 || rgb.len() < (w as usize) * (h as usize) * 3 {
        return 0;
    }
    let mut hash = 0xcbf29ce484222325u64;
    for gy in 0..10 {
        let py = ((gy * 2 + 1) * h as usize) / 20;
        for gx in 0..16 {
            let px = ((gx * 2 + 1) * w as usize) / 32;
            let off = (py * w as usize + px) * 3;
            let luma = ((rgb[off] as u32 * 3 + rgb[off + 1] as u32 * 6 + rgb[off + 2] as u32) / 10) >> 4;
            hash ^= luma as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    hash
}

fn normalize_ocr_token(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '·' | '-' | '\'' | '’' | ':' | '：' | '!' | '！' | ',' | '，' | '.' | '。'))
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Parse the current Midway round number (1..=15) from top-bar OCR text.
/// Supports English (`STAGE 1-2`, `Round 5`, `R11`, `5/15`) and Chinese (`第5关`, `关卡 2-3`, `第 12 回合`).
pub fn parse_round_from_ocr(ocr_text: &str) -> Option<i32> {
    let s = ocr_text.trim();
    if s.is_empty() {
        return None;
    }
    let up = s.to_ascii_uppercase();
    let compact: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let compact_up: String = up.chars().filter(|c| !c.is_whitespace()).collect();

    // 0. Explicit final-stage titles (EN + ZH) — zero miss on R14 / R15
    if compact_up.contains("ENCORE")
        || compact_up.contains("ENC0RE")
        || ["安可", "加演", "返场", "第15关"].iter().any(|p| compact.contains(p))
    {
        return Some(15);
    }
    if compact_up.contains("GRANDFINALE")
        || compact_up.contains("STAGE3:FINALE")
        || compact_up.contains("STAGE3FINALE")
        || [
            "盛大终场",
            "压轴大戏",
            "最终舞台",
            "第14关",
            "阶段3终幕",
            "关卡3终章",
            "阶段3终章",
            "大结局",
        ]
        .iter()
        .any(|p| compact.contains(p))
    {
        return Some(14);
    }
    if compact_up.contains("STAGE2:FINALE")
        || compact_up.contains("STAGE2FINALE")
        || compact.contains("关卡2终章")
        || compact.contains("阶段2终幕")
    {
        return Some(9);
    }
    if compact_up.contains("STAGE1:FINALE")
        || compact_up.contains("STAGE1FINALE")
        || compact.contains("关卡1终章")
        || compact.contains("阶段1终幕")
    {
        return Some(4);
    }

    // 1. Act-Sub format: "STAGE 1-2", "2-3", "关卡 3-1" -> (act - 1) * 5 + sub
    let bytes = up.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i].is_ascii_digit() {
            let act = (bytes[i] - b'0') as i32;
            if (1..=3).contains(&act) {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j] == b' ' {
                    j += 1;
                }
                if j < bytes.len() && matches!(bytes[j], b'-' | b'_' | b'.') {
                    j += 1;
                    while j < bytes.len() && bytes[j] == b' ' {
                        j += 1;
                    }
                    if j < bytes.len() && bytes[j].is_ascii_digit() {
                        let sub = (bytes[j] - b'0') as i32;
                        if (1..=5).contains(&sub) {
                            return Some(((act - 1) * 5 + sub).clamp(1, 15));
                        }
                    }
                }
            }
        }
    }

    // 2. Fraction format: "5/15", "11 / 14"
    if let Some(slash) = up.find('/') {
        let left_digits: String = up[..slash]
            .chars()
            .rev()
            .skip_while(|c| c.is_whitespace())
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let right_digits: String = up[slash + 1..]
            .chars()
            .skip_while(|c| c.is_whitespace())
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let (Ok(cur), Ok(total)) = (left_digits.parse::<i32>(), right_digits.parse::<i32>()) {
            if (1..=15).contains(&cur) && (10..=20).contains(&total) && cur <= total {
                return Some(cur);
            }
        }
    }

    // 3. Keyword + number format: "ROUND 5", "STAGE 11", "第5关", "第 12 回合", "R11"
    let has_kw = up.contains("ROUND")
        || up.contains("STAGE")
        || s.contains('关')
        || s.contains('回')
        || s.contains('第')
        || up.starts_with('R');
    if has_kw {
        let mut cur_num = String::new();
        for ch in s.chars() {
            if ch.is_ascii_digit() {
                cur_num.push(ch);
            } else if !cur_num.is_empty() {
                if let Ok(v) = cur_num.parse::<i32>() {
                    if (1..=15).contains(&v) {
                        return Some(v);
                    }
                }
                cur_num.clear();
            }
        }
        if !cur_num.is_empty() {
            if let Ok(v) = cur_num.parse::<i32>() {
                if (1..=15).contains(&v) {
                    return Some(v);
                }
            }
        }
    }

    None
}

/// Fallback item matcher from WinRT OCR text when an item icon is occluded by the mouse cursor.
pub fn match_item_name_ocr(db: &MidwayDb, ocr_text: &str) -> Option<String> {
    let clean = normalize_ocr_token(ocr_text);
    if clean.chars().count() < 2 {
        return None;
    }
    // 1. Exact Chinese or English match
    for it in &db.raw.items {
        if normalize_ocr_token(&it.zh) == clean || normalize_ocr_token(&it.en) == clean {
            return Some(it.id.clone());
        }
    }
    // 2. Longest substring containment match (prefer longest name so "黑皇杖" doesn't collide with shorter tokens)
    let mut best: Option<(&str, usize)> = None;
    for it in &db.raw.items {
        let zh = normalize_ocr_token(&it.zh);
        let en = normalize_ocr_token(&it.en);
        for cand in [zh, en] {
            let clen = cand.chars().count();
            if clen >= 2 && (clean.contains(&cand) || (clean.chars().count() >= 3 && cand.contains(&clean))) {
                let score = clen.min(clean.chars().count());
                if best.is_none_or(|(_, b)| score > b) {
                    best = Some((it.id.as_str(), score));
                }
            }
        }
    }
    best.map(|(id, _)| id.to_string())
}

/// Match WinRT OCR text from an augment strip or standalone augment offer against `MidwayDb.affixes`.
/// Returns `(affix_id, tier, has_eldritch_penalty)`.
pub fn match_affix_ocr(
    db: &MidwayDb,
    ocr_text: &str,
    hero_npc: &str,
    estimated_tier: u8,
) -> Option<(String, u8, bool)> {
    let clean = normalize_ocr_token(ocr_text);
    if clean.chars().count() < 2 {
        return None;
    }
    let has_penalty = clean.contains("eldritch")
        || clean.contains("诡异")
        || clean.contains("诅咒")
        || clean.contains("负面");

    let tier = if clean.contains("ancient") || clean.contains("远古") {
        5
    } else if clean.contains("legendary") || clean.contains("传说") {
        4
    } else if clean.contains("rare") || clean.contains("稀有") {
        3
    } else if clean.contains("uncommon") || clean.contains("罕见") {
        2
    } else if clean.contains("common") || clean.contains("普通") {
        1
    } else {
        estimated_tier.clamp(1, 5)
    };

    let mut best: Option<(&str, i32)> = None;
    for a in &db.raw.affixes {
        let zh = normalize_ocr_token(&a.zh);
        let en = normalize_ocr_token(&a.en);
        let mut score = 0i32;
        if !zh.is_empty() && clean.contains(&zh) {
            score = score.max((zh.chars().count() as i32) * 10);
        }
        if en.len() >= 4 && clean.contains(&en) {
            score = score.max((en.len() as i32) * 5);
        }
        if score > 0 {
            if !a.hero.is_empty() && a.hero == hero_npc {
                score += 15;
            }
            if best.is_none_or(|(_, b)| score > b) {
                best = Some((a.id.as_str(), score));
            }
        }
    }
    best.map(|(id, _)| (id.to_string(), tier, has_penalty))
}

/// Match top-left 3 teammate portraits against DBT's existing 16:9 hero templates.
pub fn detect_teammate_heroes(
    rgb: &[u8],
    img_w: u32,
    img_h: u32,
    hero_templates: &[HeroTemplate],
    hero_id_to_npc: &std::collections::HashMap<u16, String>,
) -> Vec<String> {
    if hero_templates.is_empty() {
        return Vec::new();
    }
    let geom = ShopGeometry::from_client(img_w, img_h);
    let mut out = Vec::new();
    for (x, y, w, h) in geom.teammate_portrait_rects() {
        if x < 0 || y < 0 || x as u32 + w > img_w || y as u32 + h > img_h {
            continue;
        }
        let rect = PixelRect {
            x: x as u32,
            y: y as u32,
            w,
            h,
        };
        if let Some(crop) = crop_rgb24(rgb, img_w as usize, img_h as usize, rect) {
            if let Some(feat) = PortraitFeature::from_rgb24(&crop, w as usize, h as usize) {
                if let Some((hid, _score)) = match_slot(&feat, hero_templates, 0.70) {
                    if let Some(npc) = hero_id_to_npc.get(&hid) {
                        if !out.contains(npc) {
                            out.push(npc.clone());
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::data::*;
    use std::collections::BTreeMap;

    #[test]
    fn shop_sign_watch_matches_en_and_zh_and_debounces_close() {
        let mut watch = ShopSignWatch::default();
        assert!(!watch.open);
        assert!(watch.update(Some(&SIGN_REF), None));
        assert!(watch.open);
        assert!(!watch.four_columns);

        // Single miss frame keeps shop open (debounce)
        let flat = [0.0f32; 192];
        assert!(watch.update(Some(&flat), Some(&flat)));
        // Second consecutive miss closes shop
        assert!(!watch.update(Some(&flat), Some(&flat)));

        // Chinese 4-column shop sign opens and sets four_columns = true
        let mut zh_sig = [0.0f32; 192];
        zh_sig[..64].copy_from_slice(&SIGN_ZH);
        assert!(watch.update(Some(&flat), Some(&zh_sig)));
        assert!(watch.open);
        assert!(watch.four_columns);
    }

    #[test]
    fn ocr_fallback_matches_item_names_and_affixes_accurately() {
        let db = MidwayDb::from_data(MidwayData {
            schema_version: 1,
            client_build: "7052".into(),
            heroes: vec![],
            items: vec![MidwayItem {
                id: "item_dc_ballista".into(),
                icon_id: 1,
                category: ItemCategory::Antique,
                zh: "弩炮".into(),
                en: "Ballista".into(),
                blurb_zh: "远程加射程，普攻必中并击退".into(),
                cost: 6500,
                recipe_cost: 1000,
                recipes: vec![],
                heroes: vec![],
                sockets: 2,
                active: false,
                cooldown: 0.0,
                archetypes: vec![Archetype::Physical],
                core_archetypes: vec![Archetype::Physical],
                    utility_archetypes: vec![],
                is_boots: false,
            }],
            affixes: vec![MidwayAffix {
                id: "affix_headshot_crit".into(),
                short: "headshot_crit".into(),
                zh: "爆头暴击".into(),
                en: "Headshot Crit".into(),
                pool: "Hero".into(),
                hero: "npc_dota_hero_sniper".into(),
                target: "".into(),
                tier_vals: vec![],
                global_delta: 1.5,
            }],
            souvenirs: vec![],
            global_items: BTreeMap::new(),
            team_pairs: BTreeMap::new(),
            team_auras: vec![],
            overlaps: vec![],
            neutral_archetypes: vec![],
            augment_item_synergy: BTreeMap::new(),
        });

        assert_eq!(
            match_item_name_ocr(&db, "  弩 炮 ").as_deref(),
            Some("item_dc_ballista")
        );
        assert_eq!(
            match_item_name_ocr(&db, "BALLISTA").as_deref(),
            Some("item_dc_ballista")
        );

        let aug = match_affix_ocr(&db, "传说 爆头暴击 +45%", "npc_dota_hero_sniper", 2).unwrap();
        assert_eq!(aug.0, "affix_headshot_crit");
        assert_eq!(aug.1, 4);
        assert!(!aug.2);

        let cursed = match_affix_ocr(&db, "稀有 诡异 爆头暴击", "npc_dota_hero_sniper", 1).unwrap();
        assert_eq!(cursed.1, 3);
        assert!(cursed.2);
    }

    #[test]
    fn roi_sample_hash_is_stable_and_detects_change() {
        let mut rgb = vec![40u8; 320 * 180 * 3];
        let h1 = roi_sample_hash_rgb24(&rgb, 320, 180);
        let h2 = roi_sample_hash_rgb24(&rgb, 320, 180);
        assert_eq!(h1, h2);
        // Flip pixels around center sample -> hash changes
        for p in rgb.iter_mut().take(320 * 90 * 3) {
            *p = 200;
        }
        let h3 = roi_sample_hash_rgb24(&rgb, 320, 180);
        assert_ne!(h1, h3);
    }

    #[test]
    fn parse_round_from_ocr_handles_en_zh_and_act_formats() {
        assert_eq!(parse_round_from_ocr("UP NEXT: STAGE 1-2"), Some(2));
        assert_eq!(parse_round_from_ocr("STAGE 2-3"), Some(8));
        assert_eq!(parse_round_from_ocr("关卡 3-1"), Some(11));
        assert_eq!(parse_round_from_ocr("Round 5"), Some(5));
        assert_eq!(parse_round_from_ocr("第11关"), Some(11));
        assert_eq!(parse_round_from_ocr("第 13 回合"), Some(13));
        assert_eq!(parse_round_from_ocr("12/15"), Some(12));
        assert_eq!(parse_round_from_ocr("R9"), Some(9));
        assert_eq!(parse_round_from_ocr("GRAND FINALE"), Some(14));
        assert_eq!(parse_round_from_ocr("盛大终场"), Some(14));
        assert_eq!(parse_round_from_ocr("压轴大戏"), Some(14));
        assert_eq!(parse_round_from_ocr("最终舞台"), Some(14));
        assert_eq!(parse_round_from_ocr("第14关"), Some(14));
        assert_eq!(parse_round_from_ocr("阶段3终幕"), Some(14));
        assert_eq!(parse_round_from_ocr("ENCORE"), Some(15));
        assert_eq!(parse_round_from_ocr("安可"), Some(15));
        assert_eq!(parse_round_from_ocr("加演"), Some(15));
        assert_eq!(parse_round_from_ocr("第15关"), Some(15));
        assert_eq!(parse_round_from_ocr("SHOP"), None);
    }
}
