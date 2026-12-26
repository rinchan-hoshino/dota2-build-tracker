//! Pure passive screen-vision algorithms for Dota 2 16:9 top-bar 10 hero pick slots + ban strip.
//! Zero memory reading, zero DLL injection.

pub const FEAT_W: usize = 24;
pub const FEAT_H: usize = 14;
pub const FEAT_LEN: usize = FEAT_W * FEAT_H;
const HIST_BINS: usize = 12; // 4 bins per channel (R, G, B)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Compute the 10 top-bar hero portrait slots (Radiant 0..5, Dire 5..10) for any 16:9 resolution
/// (1080p, 1440p/2K, 2160p/4K). Coordinates are derived from Dota 2 Reborn HUD layout.
pub fn top_bar_slot_rects(win_w: u32, win_h: u32) -> [PixelRect; 10] {
    let eff_w = ((win_h as f64) * 16.0 / 9.0).min(win_w as f64);
    let x_offset = ((win_w as f64) - eff_w) * 0.5;
    let h = win_h as f64;

    let slot_w = (eff_w * 0.0338).round().max(8.0) as u32;
    let slot_h = (h * 0.0335).round().max(6.0) as u32;
    let y = (h * 0.0065).round() as u32;

    let rad_start = 0.2785;
    let dire_start = 0.5375;
    let stride = 0.0368;

    let mut out = [PixelRect { x: 0, y: 0, w: 0, h: 0 }; 10];
    for i in 0..5 {
        let rx = (x_offset + eff_w * (rad_start + stride * (i as f64))).round() as u32;
        out[i] = PixelRect {
            x: rx,
            y,
            w: slot_w,
            h: slot_h,
        };
        let dx = (x_offset + eff_w * (dire_start + stride * (i as f64))).round() as u32;
        out[5 + i] = PixelRect {
            x: dx,
            y,
            w: slot_w,
            h: slot_h,
        };
    }
    out
}

/// Compute the 10 compact top-bar ban-strip portrait slots (5 Radiant left, 5 Dire right)
/// positioned directly beneath the top hero portrait bar during Ranked All Pick / Captain's Mode.
pub fn top_bar_ban_rects(win_w: u32, win_h: u32) -> [PixelRect; 10] {
    let eff_w = ((win_h as f64) * 16.0 / 9.0).min(win_w as f64);
    let x_offset = ((win_w as f64) - eff_w) * 0.5;
    let h = win_h as f64;

    let slot_w = (eff_w * 0.0245).round().max(8.0) as u32;
    let slot_h = (h * 0.0235).round().max(6.0) as u32;
    let y = (h * 0.0485).round() as u32;

    let rad_start = 0.2820;
    let dire_start = 0.5410;
    let stride = 0.0285;

    let mut out = [PixelRect { x: 0, y: 0, w: 0, h: 0 }; 10];
    for i in 0..5 {
        let rx = (x_offset + eff_w * (rad_start + stride * (i as f64))).round() as u32;
        out[i] = PixelRect {
            x: rx,
            y,
            w: slot_w,
            h: slot_h,
        };
        let dx = (x_offset + eff_w * (dire_start + stride * (i as f64))).round() as u32;
        out[5 + i] = PixelRect {
            x: dx,
            y,
            w: slot_w,
            h: slot_h,
        };
    }
    out
}

/// Compact color (RGB) + color histogram + luminance gradient signature for fast NCC matching.
/// Generalized across Mode 1 (16:9 hero portraits) and Mode 2 (4:3/square RPG item, souvenir, and affix icons).
#[derive(Debug, Clone)]
pub struct IconFeature {
    pub rgb_norm: Vec<f32>,   // FEAT_LEN * 3 zero-mean unit-norm
    pub grad_norm: Vec<f32>,  // FEAT_LEN * 2 zero-mean unit-norm
    pub hist_norm: [f32; HIST_BINS],
    pub luma_std: f32,        // Low std => empty/dark/blurred slot
    pub red_slash_ratio: f32, // Fraction of strong-red diagonal slash pixels (Mode 1 ban indicator)
    pub saturation_mean: f32, // Low saturation + red slash => grayscale banned portrait
}

/// Backward-compatible alias for Mode 1 hero portrait features.
pub type PortraitFeature = IconFeature;

impl IconFeature {
    /// Extract feature from tightly packed RGB24 buffer of size `w * h * 3`.
    pub fn from_rgb24(rgb: &[u8], w: usize, h: usize) -> Option<Self> {
        if w < 4 || h < 4 || rgb.len() < w * h * 3 {
            return None;
        }
        let mut small_rgb = vec![0.0f32; FEAT_LEN * 3];
        let mut luma = vec![0.0f32; FEAT_LEN];
        let mut hist = [0.0f32; HIST_BINS];
        let mut sat_sum = 0.0f32;
        let mut diag_red_hits = 0u32;
        let mut diag_total = 0u32;

        let x0 = (w as f32) * 0.08;
        let x1 = (w as f32) * 0.92;
        let y0 = (h as f32) * 0.08;
        let y1 = (h as f32) * 0.92;

        for fy in 0..FEAT_H {
            let sy0 = (y0 + (fy as f32 / FEAT_H as f32) * (y1 - y0)).floor() as usize;
            let sy1 = (y0 + ((fy + 1) as f32 / FEAT_H as f32) * (y1 - y0)).ceil() as usize;
            let sy0 = sy0.min(h - 1);
            let sy1 = sy1.clamp(sy0 + 1, h);
            for fx in 0..FEAT_W {
                let sx0 = (x0 + (fx as f32 / FEAT_W as f32) * (x1 - x0)).floor() as usize;
                let sx1 = (x0 + ((fx + 1) as f32 / FEAT_W as f32) * (x1 - x0)).ceil() as usize;
                let sx0 = sx0.min(w - 1);
                let sx1 = sx1.clamp(sx0 + 1, w);

                let (mut sr, mut sg, mut sb, mut cnt) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for iy in sy0..sy1 {
                    for ix in sx0..sx1 {
                        let src = (iy * w + ix) * 3;
                        sr += rgb[src] as f32;
                        sg += rgb[src + 1] as f32;
                        sb += rgb[src + 2] as f32;
                        cnt += 1.0;
                    }
                }
                let inv = 1.0 / (255.0 * cnt.max(1.0));
                let r = sr * inv;
                let g = sg * inv;
                let b = sb * inv;
                let dst = fy * FEAT_W + fx;
                small_rgb[dst * 3] = r;
                small_rgb[dst * 3 + 1] = g;
                small_rgb[dst * 3 + 2] = b;
                luma[dst] = 0.299 * r + 0.587 * g + 0.114 * b;

                let rb = ((r * 4.0) as usize).min(3);
                let gb = ((g * 4.0) as usize).min(3);
                let bb = ((b * 4.0) as usize).min(3);
                hist[rb] += 1.0;
                hist[4 + gb] += 1.0;
                hist[8 + bb] += 1.0;

                let cmax = r.max(g).max(b);
                let cmin = r.min(g).min(b);
                sat_sum += cmax - cmin;

                // Check diagonal red slash (either top-left->bottom-right or top-right->bottom-left)
                let u = fx as f32 / (FEAT_W - 1) as f32;
                let v = fy as f32 / (FEAT_H - 1) as f32;
                if (u - v).abs() < 0.14 || (u + v - 1.0).abs() < 0.14 {
                    diag_total += 1;
                    if r > 0.55 && r - g > 0.25 && r - b > 0.25 {
                        diag_red_hits += 1;
                    }
                }
            }
        }

        let mean_luma: f32 = luma.iter().sum::<f32>() / (FEAT_LEN as f32);
        let var_luma: f32 = luma
            .iter()
            .map(|&v| (v - mean_luma) * (v - mean_luma))
            .sum::<f32>()
            / (FEAT_LEN as f32);
        let luma_std = var_luma.sqrt();

        let mut grad = vec![0.0f32; FEAT_LEN * 2];
        for fy in 0..FEAT_H {
            for fx in 0..FEAT_W {
                let xm = fx.saturating_sub(1);
                let xp = (fx + 1).min(FEAT_W - 1);
                let ym = fy.saturating_sub(1);
                let yp = (fy + 1).min(FEAT_H - 1);
                let gx = luma[fy * FEAT_W + xp] - luma[fy * FEAT_W + xm];
                let gy = luma[yp * FEAT_W + fx] - luma[ym * FEAT_W + fx];
                let idx = (fy * FEAT_W + fx) * 2;
                grad[idx] = gx;
                grad[idx + 1] = gy;
            }
        }

        normalize_zero_mean(&mut small_rgb);
        normalize_zero_mean(&mut grad);
        normalize_zero_mean(&mut hist);

        Some(Self {
            rgb_norm: small_rgb,
            grad_norm: grad,
            hist_norm: hist,
            luma_std,
            red_slash_ratio: if diag_total > 0 {
                diag_red_hits as f32 / diag_total as f32
            } else {
                0.0
            },
            saturation_mean: sat_sum / (FEAT_LEN as f32),
        })
    }

    /// True if the slot shows a Dota 2 red diagonal ban slash over a dimmed/desaturated portrait.
    pub fn looks_banned(&self) -> bool {
        self.red_slash_ratio >= 0.20
    }

    /// Combined color + histogram + edge-gradient NCC in [-1.0, 1.0].
    /// Automatically shifts weight to luminance-gradient when a ban overlay desaturates the portrait.
    pub fn ncc(&self, other: &Self) -> f32 {
        let mut c_dot = 0.0f32;
        for (a, b) in self.rgb_norm.iter().zip(&other.rgb_norm) {
            c_dot += a * b;
        }
        let mut g_dot = 0.0f32;
        for (a, b) in self.grad_norm.iter().zip(&other.grad_norm) {
            g_dot += a * b;
        }
        let mut h_dot = 0.0f32;
        for (a, b) in self.hist_norm.iter().zip(&other.hist_norm) {
            h_dot += a * b;
        }
        if self.looks_banned() {
            // Grayscale + red slash distorts RGB; lean strongly on luminance edge gradients
            0.20 * c_dot + 0.72 * g_dot + 0.08 * h_dot
        } else {
            0.55 * c_dot + 0.30 * g_dot + 0.15 * h_dot
        }
    }

    /// Language-agnostic icon NCC for Mode 2 RPG shop/trio cards (no ban-slash branch).
    pub fn icon_ncc(&self, other: &Self) -> f32 {
        let mut c_dot = 0.0f32;
        for (a, b) in self.rgb_norm.iter().zip(&other.rgb_norm) {
            c_dot += a * b;
        }
        let mut g_dot = 0.0f32;
        for (a, b) in self.grad_norm.iter().zip(&other.grad_norm) {
            g_dot += a * b;
        }
        let mut h_dot = 0.0f32;
        for (a, b) in self.hist_norm.iter().zip(&other.hist_norm) {
            h_dot += a * b;
        }
        0.55 * c_dot + 0.35 * g_dot + 0.10 * h_dot
    }
}

/// Kind of RPG icon stored in `RpgIconMatcher`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RpgIconKind {
    Item,
    Souvenir,
    Affix,
}

#[derive(Debug, Clone)]
pub struct RpgIconTemplate {
    pub id: String,
    pub icon_id: u16,
    pub kind: RpgIconKind,
    pub feature: IconFeature,
}

/// Prebuilt in-memory NCC template matcher for Mode 2 RPG shop items, souvenirs, and affixes.
/// Built from embedded `assets/rpg_icons.bin` (`FPA1`) + `RpgCatalogDb`.
#[derive(Debug, Clone)]
pub struct RpgIconMatcher {
    pub items: Vec<RpgIconTemplate>,
    pub souvenirs: Vec<RpgIconTemplate>,
    pub affixes: Vec<RpgIconTemplate>,
}

/// Decode a JPEG blob into tightly packed RGB24 bytes `(width, height, rgb24)`.
pub fn decode_jpeg_rgb24(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    use zune_jpeg::JpegDecoder;

    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(std::io::Cursor::new(bytes), opts);
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let w = info.width as usize;
    let h = info.height as usize;
    if w == 0 || h == 0 || pixels.len() < w * h * 3 {
        return None;
    }
    Some((w, h, pixels))
}

impl RpgIconMatcher {
    /// Build in-memory feature library from `assets/rpg_icons.bin` and `RpgCatalogDb`.
    pub fn from_atlas_and_catalog(
        atlas_bytes: &[u8],
        db: &crate::core::rpg::catalog::RpgCatalogDb,
    ) -> Result<Self, String> {
        let atlas = crate::core::atlas::PortraitAtlas::parse(atlas_bytes)?;

        let mut items = Vec::with_capacity(db.catalog.items.len());
        for it in &db.catalog.items {
            if let Some(jpeg) = atlas.get(it.icon_id) {
                if let Some((w, h, rgb)) = decode_jpeg_rgb24(jpeg) {
                    if let Some(feature) = IconFeature::from_rgb24(&rgb, w, h) {
                        items.push(RpgIconTemplate {
                            id: it.item_id.clone(),
                            icon_id: it.icon_id,
                            kind: RpgIconKind::Item,
                            feature,
                        });
                    }
                }
            }
        }

        let mut souvenirs = Vec::with_capacity(db.catalog.souvenirs.len());
        for s in &db.catalog.souvenirs {
            if let Some(jpeg) = atlas.get(s.icon_id) {
                if let Some((w, h, rgb)) = decode_jpeg_rgb24(jpeg) {
                    if let Some(feature) = IconFeature::from_rgb24(&rgb, w, h) {
                        souvenirs.push(RpgIconTemplate {
                            id: s.souvenir_id.clone(),
                            icon_id: s.icon_id,
                            kind: RpgIconKind::Souvenir,
                            feature,
                        });
                    }
                }
            }
        }

        let mut affixes = Vec::with_capacity(db.catalog.affixes.len());
        for a in &db.catalog.affixes {
            if let Some(jpeg) = atlas.get(a.icon_id) {
                if let Some((w, h, rgb)) = decode_jpeg_rgb24(jpeg) {
                    if let Some(feature) = IconFeature::from_rgb24(&rgb, w, h) {
                        affixes.push(RpgIconTemplate {
                            id: a.affix_id.clone(),
                            icon_id: a.icon_id,
                            kind: RpgIconKind::Affix,
                            feature,
                        });
                    }
                }
            }
        }

        Ok(Self {
            items,
            souvenirs,
            affixes,
        })
    }

    pub fn total_templates(&self) -> usize {
        self.items.len() + self.souvenirs.len() + self.affixes.len()
    }

    /// Match a captured shop item icon feature against all item templates.
    /// Honestly returns `None` when luminance variance is too low (occluded/blurred/empty)
    /// or best NCC score falls below `min_score` (default `0.72`).
    pub fn match_item_icon(&self, slot: &IconFeature, min_score: f32) -> Option<(&str, f32)> {
        if slot.luma_std < 0.055 || self.items.is_empty() {
            return None;
        }
        let mut best_idx = 0usize;
        let mut best_score = f32::NEG_INFINITY;
        let mut second_score = f32::NEG_INFINITY;

        for (i, t) in self.items.iter().enumerate() {
            let s = slot.icon_ncc(&t.feature);
            if s > best_score {
                second_score = best_score;
                best_score = s;
                best_idx = i;
            } else if s > second_score {
                second_score = s;
            }
        }

        let margin_ok = self.items.len() == 1 || (best_score - second_score) >= 0.025 || best_score >= 0.92;
        if best_score >= min_score && margin_ok {
            Some((self.items[best_idx].id.as_str(), best_score))
        } else {
            None
        }
    }

    /// Match a captured 3-pick-1 souvenir/affix icon feature.
    /// Honestly returns `None` below `min_score` (default `0.72`) or on low-contrast occlusion.
    pub fn match_trio_icon(
        &self,
        slot: &IconFeature,
        min_score: f32,
    ) -> Option<(RpgIconKind, &str, f32)> {
        if slot.luma_std < 0.055 || (self.souvenirs.is_empty() && self.affixes.is_empty()) {
            return None;
        }
        let mut best: Option<(RpgIconKind, &str, f32)> = None;
        let mut second_score = f32::NEG_INFINITY;

        for t in self.souvenirs.iter().chain(self.affixes.iter()) {
            let s = slot.icon_ncc(&t.feature);
            let cur_best = best.map(|b| b.2).unwrap_or(f32::NEG_INFINITY);
            if s > cur_best {
                second_score = cur_best;
                best = Some((t.kind, t.id.as_str(), s));
            } else if s > second_score {
                second_score = s;
            }
        }

        if let Some((kind, id, score)) = best {
            let margin_ok = (score - second_score) >= 0.025 || score >= 0.92;
            if score >= min_score && margin_ok {
                return Some((kind, id, score));
            }
        }
        None
    }

    /// Scan all item icon ROIs in a full RGB24 frame for a given shop grid layout.
    pub fn scan_shop_icons(
        &self,
        frame_rgb: &[u8],
        win_w: u32,
        win_h: u32,
        layout: &crate::core::rpg::vision_layout::ShopGridLayout,
        min_score: f32,
    ) -> Vec<(u8, Option<String>, f32)> {
        let fw = win_w as usize;
        let fh = win_h as usize;
        let mut out = Vec::with_capacity(layout.slots.len());
        for slot in &layout.slots {
            let mut matched = None;
            let mut conf = 0.0f32;
            if let Some(sub) = crop_rgb24(frame_rgb, fw, fh, slot.icon_rect) {
                if let Some(feat) = IconFeature::from_rgb24(
                    &sub,
                    slot.icon_rect.w as usize,
                    slot.icon_rect.h as usize,
                ) {
                    if let Some((id, score)) = self.match_item_icon(&feat, min_score) {
                        matched = Some(id.to_string());
                        conf = score;
                    }
                }
            }
            out.push((slot.slot_idx, matched, conf));
        }
        out
    }

    /// Scan all 3 card icon ROIs in a full RGB24 frame for a 3-pick-1 popup layout.
    pub fn scan_trio_icons(
        &self,
        frame_rgb: &[u8],
        win_w: u32,
        win_h: u32,
        layout: &crate::core::rpg::vision_layout::TrioPopupLayout,
        min_score: f32,
    ) -> Vec<(u8, Option<(RpgIconKind, String)>, f32)> {
        let fw = win_w as usize;
        let fh = win_h as usize;
        let mut out = Vec::with_capacity(3);
        for card in &layout.cards {
            let mut matched = None;
            let mut conf = 0.0f32;
            if let Some(sub) = crop_rgb24(frame_rgb, fw, fh, card.icon_rect) {
                if let Some(feat) = IconFeature::from_rgb24(
                    &sub,
                    card.icon_rect.w as usize,
                    card.icon_rect.h as usize,
                ) {
                    if let Some((kind, id, score)) = self.match_trio_icon(&feat, min_score) {
                        matched = Some((kind, id.to_string()));
                        conf = score;
                    }
                }
            }
            out.push((card.slot_idx, matched, conf));
        }
        out
    }
}

fn normalize_zero_mean(v: &mut [f32]) {
    if v.is_empty() {
        return;
    }
    let mean = v.iter().sum::<f32>() / (v.len() as f32);
    let mut norm_sq = 0.0f32;
    for x in v.iter_mut() {
        *x -= mean;
        norm_sq += *x * *x;
    }
    let norm = norm_sq.sqrt();
    if norm > 1e-6 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

#[derive(Debug, Clone)]
pub struct HeroTemplate {
    pub hero_id: u16,
    pub feature: PortraitFeature,
}

/// Build all Mode 1 / Mode 2 hero portrait NCC templates from the embedded `FPA1` portrait atlas.
pub fn build_hero_templates_from_atlas(atlas_bytes: &[u8]) -> Vec<HeroTemplate> {
    let Ok(atlas) = crate::core::atlas::PortraitAtlas::parse(atlas_bytes) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(atlas.len());
    for (hero_id, jpeg_bytes) in atlas.entries() {
        if let Some((w, h, rgb)) = decode_jpeg_rgb24(jpeg_bytes) {
            if let Some(feature) = PortraitFeature::from_rgb24(&rgb, w, h) {
                out.push(HeroTemplate { hero_id, feature });
            }
        }
    }
    out
}

/// Match a captured slot feature against all hero templates.
pub fn match_slot(
    slot: &PortraitFeature,
    templates: &[HeroTemplate],
    min_score: f32,
) -> Option<(u16, f32)> {
    if slot.luma_std < 0.050 {
        return None;
    }
    let mut best_id = 0u16;
    let mut best_score = f32::NEG_INFINITY;
    let mut second_score = f32::NEG_INFINITY;

    for t in templates {
        let s = slot.ncc(&t.feature);
        if s > best_score {
            second_score = best_score;
            best_score = s;
            best_id = t.hero_id;
        } else if s > second_score {
            second_score = s;
        }
    }

    let eff_min = if slot.looks_banned() {
        (min_score - 0.14).max(0.45)
    } else {
        min_score
    };

    if best_score >= eff_min && (best_score - second_score >= 0.04 || templates.len() == 1) {
        Some((best_id, best_score))
    } else {
        None
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeaderScanResult {
    pub picks: [Option<u16>; 10], // 0..5 Radiant, 5..10 Dire
    pub bans: Vec<u16>,
}

/// Crop a sub-rectangle from an RGB24 frame (or top-header strip of width `fw`).
pub fn crop_rgb24(frame: &[u8], fw: usize, fh: usize, r: PixelRect) -> Option<Vec<u8>> {
    let x0 = r.x as usize;
    let y0 = r.y as usize;
    let sw = r.w as usize;
    let sh = r.h as usize;
    if sw == 0 || sh == 0 || x0 + sw > fw || y0 + sh > fh || frame.len() < (y0 + sh) * fw * 3 {
        return None;
    }
    let mut sub = Vec::with_capacity(sw * sh * 3);
    for row in 0..sh {
        let start = ((y0 + row) * fw + x0) * 3;
        sub.extend_from_slice(&frame[start..start + sw * 3]);
    }
    Some(sub)
}

/// Pure deterministic full Dota 2 top draft header scanner (10 pick slots + 10 ban strip slots).
pub fn scan_draft_header(
    frame_rgb: &[u8],
    win_w: u32,
    win_h: u32,
    templates: &[HeroTemplate],
    min_score: f32,
) -> HeaderScanResult {
    let mut res = HeaderScanResult::default();
    if templates.is_empty() {
        return res;
    }
    let fw = win_w as usize;
    let fh = win_h as usize;

    let pick_rects = top_bar_slot_rects(win_w, win_h);
    for (i, sr) in pick_rects.iter().enumerate() {
        if let Some(sub) = crop_rgb24(frame_rgb, fw, fh, *sr) {
            if let Some(feat) = PortraitFeature::from_rgb24(&sub, sr.w as usize, sr.h as usize) {
                if let Some((hid, _)) = match_slot(&feat, templates, min_score) {
                    res.picks[i] = Some(hid);
                }
            }
        }
    }

    let ban_rects = top_bar_ban_rects(win_w, win_h);
    for sr in &ban_rects {
        if let Some(sub) = crop_rgb24(frame_rgb, fw, fh, *sr) {
            if let Some(feat) = PortraitFeature::from_rgb24(&sub, sr.w as usize, sr.h as usize) {
                if let Some((hid, _)) = match_slot(&feat, templates, min_score) {
                    if !res.bans.contains(&hid) && !res.picks.contains(&Some(hid)) {
                        res.bans.push(hid);
                    }
                }
            }
        }
    }

    res
}

/// Compute the 4 top-left Dark Carnival Act II party hero portrait slots:
/// `[0]` = local player (larger left portrait), `[1..4]` = 3 teammates (uniform strip to the right).
/// Calibrated to 16:9 live Dark Carnival captures (cropping slightly above the bottom heart icons).
pub fn rpg_party_slot_rects(win_w: u32, win_h: u32) -> [PixelRect; 4] {
    let eff_w = ((win_h as f64) * 16.0 / 9.0).min(win_w as f64);
    let x_offset = ((win_w as f64) - eff_w) * 0.5;
    let h = win_h as f64;

    let make = |nx: f64, ny: f64, nw: f64, nh: f64| PixelRect {
        x: (x_offset + eff_w * nx).round().max(0.0) as u32,
        y: (h * ny).round().max(0.0) as u32,
        w: (eff_w * nw).round().max(8.0) as u32,
        h: (h * nh).round().max(6.0) as u32,
    };

    // Slot 0 (Self): larger 16:9 portrait right of top-left menu icons (cropped inside HP bar & hearts)
    let self_rect = make(0.0865, 0.0125, 0.0490, 0.0445);
    // Slots 1..3 (Allies): 3 uniform portraits to the right of Self (cropped inside HP bar & hearts)
    let ally_w = 0.0350;
    let ally_h = 0.0320;
    let ally_y = 0.0108;
    let ally_x0 = 0.1375;
    let ally_stride = 0.0394;

    [
        self_rect,
        make(ally_x0, ally_y, ally_w, ally_h),
        make(ally_x0 + ally_stride, ally_y, ally_w, ally_h),
        make(ally_x0 + ally_stride * 2.0, ally_y, ally_w, ally_h),
    ]
}

/// Pure deterministic Dark Carnival top-left party portrait scanner.
/// Returns `[self_hero_id, ally1_id, ally2_id, ally3_id]`.
pub fn scan_rpg_party_heroes(
    frame_rgb: &[u8],
    win_w: u32,
    win_h: u32,
    templates: &[HeroTemplate],
    min_score: f32,
) -> [Option<u16>; 4] {
    let mut out = [None; 4];
    if templates.is_empty() {
        return out;
    }
    let fw = win_w as usize;
    let fh = win_h as usize;
    let rects = rpg_party_slot_rects(win_w, win_h);
    for (i, sr) in rects.iter().enumerate() {
        if let Some(sub) = crop_rgb24(frame_rgb, fw, fh, *sr) {
            if let Some(feat) = PortraitFeature::from_rgb24(&sub, sr.w as usize, sr.h as usize) {
                if let Some((hid, _)) = match_slot(&feat, templates, min_score) {
                    out[i] = Some(hid);
                }
            }
        }
    }
    out
}

/// Lightweight Valve VPK v1/v2 directory header verifier & hero-portrait path scanner.
#[derive(Debug, Clone)]
pub struct VpkSummary {
    pub version: u32,
    pub tree_size: u32,
    pub hero_icon_entries: usize,
}

pub fn inspect_vpk_dir(bytes: &[u8]) -> Result<VpkSummary, String> {
    if bytes.len() < 12 {
        return Err("VPK too small".into());
    }
    let sig = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if sig != 0x55aa1234 {
        return Err(format!("Invalid VPK signature: 0x{sig:08x}"));
    }
    let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let tree_size = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let header_len = match version {
        1 => 12usize,
        2 => 28usize,
        other => return Err(format!("Unsupported VPK version {other}")),
    };
    if bytes.len() < header_len {
        return Err("Truncated VPK header".into());
    }
    let end = (header_len + tree_size as usize).min(bytes.len());
    let tree = &bytes[header_len..end];

    let mut pos = 0usize;
    let mut hero_icon_entries = 0usize;
    while pos < tree.len() {
        let ext = read_cstr(tree, &mut pos);
        if ext.is_empty() {
            break;
        }
        let is_img_ext = ext == "vtex_c" || ext == "png";
        while pos < tree.len() {
            let dir = read_cstr(tree, &mut pos);
            if dir.is_empty() {
                break;
            }
            let is_hero_dir = is_img_ext && dir.contains("images/heroes") && !dir.contains("selection");
            while pos < tree.len() {
                let file = read_cstr(tree, &mut pos);
                if file.is_empty() {
                    break;
                }
                if pos + 18 > tree.len() {
                    return Ok(VpkSummary {
                        version,
                        tree_size,
                        hero_icon_entries,
                    });
                }
                let preload = u16::from_le_bytes([tree[pos + 4], tree[pos + 5]]) as usize;
                pos = (pos + 18 + preload).min(tree.len());
                if is_hero_dir && file.starts_with("npc_dota_hero_") {
                    hero_icon_entries += 1;
                }
            }
        }
    }

    Ok(VpkSummary {
        version,
        tree_size,
        hero_icon_entries,
    })
}

fn read_cstr<'a>(buf: &'a [u8], pos: &mut usize) -> &'a str {
    let start = *pos;
    while *pos < buf.len() && buf[*pos] != 0 {
        *pos += 1;
    }
    let s = std::str::from_utf8(&buf[start..*pos]).unwrap_or("");
    if *pos < buf.len() {
        *pos += 1;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_portrait(seed: u32, w: usize, h: usize, noise: i32, ban_overlay: bool) -> Vec<u8> {
        let mut buf = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                let u = (x as f32) / (w.max(1) as f32);
                let v = (y as f32) / (h.max(1) as f32);
                let (mut r, mut g, mut b) = match seed {
                    1 => ((u * 230.0) as i32, (v * 200.0) as i32, (190.0 - u * 140.0) as i32),
                    2 => ((220.0 - v * 190.0) as i32, (u * 180.0) as i32, (v * 220.0) as i32),
                    3 => (
                        (((u * std::f32::consts::TAU).sin() * 90.0 + 120.0) as i32),
                        (((v * std::f32::consts::TAU).cos() * 90.0 + 120.0) as i32),
                        ((u * 180.0) as i32),
                    ),
                    _ => ((v * 230.0) as i32, (210.0 - u * 170.0) as i32, (u * 200.0) as i32),
                };
                let n = (((x * 13 + y * 7) % 11) as i32 - 5) * noise;
                r = (r + n).clamp(0, 255);
                g = (g + n).clamp(0, 255);
                b = (b + n).clamp(0, 255);
                if ban_overlay {
                    // Dim grayscale + red diagonal slash
                    let lum = (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) * 0.72;
                    r = lum as i32;
                    g = lum as i32;
                    b = lum as i32;
                    if (u - v).abs() < 0.10 {
                        r = 225;
                        g = 32;
                        b = 42;
                    }
                }
                buf[i] = r as u8;
                buf[i + 1] = g as u8;
                buf[i + 2] = b as u8;
            }
        }
        buf
    }

    #[test]
    fn slot_and_ban_rects_scale_cleanly_across_1080p_2k_4k() {
        for (w, h) in [(1920u32, 1080u32), (2560, 1440), (3840, 2160)] {
            let slots = top_bar_slot_rects(w, h);
            let bans = top_bar_ban_rects(w, h);
            for i in 0..9 {
                assert!(slots[i].x + slots[i].w < slots[i + 1].x);
                assert!(bans[i].x + bans[i].w < bans[i + 1].x);
            }
            assert!(bans[0].y > slots[0].y + slots[0].h, "ban strip must sit below picks");
        }
    }

    #[test]
    fn header_scanner_detects_picks_and_red_slashed_bans_accurately() {
        let templates: Vec<HeroTemplate> = (1..=4)
            .map(|id| HeroTemplate {
                hero_id: id as u16,
                feature: PortraitFeature::from_rgb24(&synth_portrait(id, 64, 36, 0, false), 64, 36)
                    .unwrap(),
            })
            .collect();

        // Synthesize a 1920x120 top-header crop (win_h=1080 coords still fit inside y<120)
        let (fw, fh) = (1920u32, 1080u32);
        let mut frame = vec![20u8; (fw as usize) * (fh as usize) * 3];

        let pick_rects = top_bar_slot_rects(fw, fh);
        let ban_rects = top_bar_ban_rects(fw, fh);

        // Blit hero 1 into Radiant slot 0, hero 2 into Dire slot 0, hero 3 (banned!) into ban slot 0
        let blit = |frame: &mut [u8], r: PixelRect, src: &[u8]| {
            for y in 0..r.h as usize {
                for x in 0..r.w as usize {
                    let si = (y * r.w as usize + x) * 3;
                    let di = ((r.y as usize + y) * fw as usize + (r.x as usize + x)) * 3;
                    frame[di..di + 3].copy_from_slice(&src[si..si + 3]);
                }
            }
        };

        let p1 = synth_portrait(1, pick_rects[0].w as usize, pick_rects[0].h as usize, 3, false);
        let p2 = synth_portrait(2, pick_rects[5].w as usize, pick_rects[5].h as usize, 3, false);
        let b3 = synth_portrait(3, ban_rects[0].w as usize, ban_rects[0].h as usize, 2, true);

        blit(&mut frame, pick_rects[0], &p1);
        blit(&mut frame, pick_rects[5], &p2);
        blit(&mut frame, ban_rects[0], &b3);

        let res = scan_draft_header(&frame, fw, fh, &templates, 0.70);
        assert_eq!(res.picks[0], Some(1));
        assert_eq!(res.picks[5], Some(2));
        assert_eq!(res.picks[1], None);
        assert_eq!(res.bans, vec![3]);
    }

    #[test]
    fn embedded_portrait_atlas_builds_templates_and_matches_draft_header() {
        let atlas_bytes = include_bytes!("../../assets/hero_portraits.bin");
        let templates = build_hero_templates_from_atlas(atlas_bytes);
        assert!(
            templates.len() >= 100,
            "expected >= 100 hero templates from embedded atlas, got {}",
            templates.len()
        );

        let atlas = crate::core::atlas::PortraitAtlas::parse(atlas_bytes).unwrap();
        let (fw, fh) = (1920u32, 1080u32);
        let mut frame = vec![18u8; (fw as usize) * (fh as usize) * 3];
        let pick_rects = top_bar_slot_rects(fw, fh);

        // Blit 4 real hero portraits into Radiant slots 0..2 and Dire slots 5..7
        let sample_ids: Vec<u16> = templates.iter().take(4).map(|t| t.hero_id).collect();
        let target_slots = [0usize, 1, 5, 6];
        for (&hid, &slot_idx) in sample_ids.iter().zip(target_slots.iter()) {
            let jpeg = atlas.get(hid).expect("atlas entry");
            let (sw, sh, rgb) = decode_jpeg_rgb24(jpeg).expect("decode");
            let r = pick_rects[slot_idx];
            for y in 0..r.h as usize {
                let sy = ((y * sh) / r.h as usize).min(sh - 1);
                for x in 0..r.w as usize {
                    let sx = ((x * sw) / r.w as usize).min(sw - 1);
                    let si = (sy * sw + sx) * 3;
                    let di = ((r.y as usize + y) * fw as usize + (r.x as usize + x)) * 3;
                    frame[di..di + 3].copy_from_slice(&rgb[si..si + 3]);
                }
            }
        }

        let res = scan_draft_header(&frame, fw, fh, &templates, 0.72);
        for (&hid, &slot_idx) in sample_ids.iter().zip(target_slots.iter()) {
            assert_eq!(res.picks[slot_idx], Some(hid), "slot {slot_idx} mismatch");
        }
    }

    #[test]
    fn rpg_party_scanner_detects_live_party_portraits() {
        let path = std::path::Path::new(
            "/Users/rin/.rin/work/fulcrum/live-captures/20261226-weird-build-lina.png",
        );
        if !path.is_file() {
            return;
        }
        let img = image::open(path).expect("open png").to_rgb8();
        let (w, h) = img.dimensions();
        let templates =
            build_hero_templates_from_atlas(include_bytes!("../../assets/hero_portraits.bin"));
        let party = scan_rpg_party_heroes(img.as_raw(), w, h, &templates, 0.50);
        // Lina (25), Marci (136), Sniper (35), Spirit Breaker (71)
        assert_eq!(party[0], Some(25), "slot 0 must be Lina (25)");
        assert_eq!(party[1], Some(136), "slot 1 must be Marci (136)");
        assert_eq!(party[2], Some(35), "slot 2 must be Sniper (35)");
        assert_eq!(party[3], Some(71), "slot 3 must be Spirit Breaker (71)");
    }
}
