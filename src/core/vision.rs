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

/// Compact color (RGB) + color histogram + luminance gradient signature for fast NCC matching
/// of 16:9 hero portraits in the Dota 2 top draft bar and ban strip.
#[derive(Debug, Clone)]
pub struct PortraitFeature {
    pub rgb_norm: Vec<f32>,   // FEAT_LEN * 3 zero-mean unit-norm
    pub grad_norm: Vec<f32>,  // FEAT_LEN * 2 zero-mean unit-norm
    pub hist_norm: [f32; HIST_BINS],
    pub luma_std: f32,        // Low std => empty/dark/blurred slot
    pub red_slash_ratio: f32, // Fraction of strong-red diagonal slash pixels (ban indicator)
    pub saturation_mean: f32, // Low saturation + red slash => grayscale banned portrait
}

impl PortraitFeature {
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

/// Build all hero portrait NCC templates from the embedded `FPA1` portrait atlas.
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

/// Detect whether a captured BGRA32 window buffer is a black frame inside its client region.
/// Samples a uniform 6×4 grid (24 points) across the client area; returns `true` only if
/// all 24 samples have `max(R, G, B) < 4` (or if the region/buffer is invalid).
pub fn is_bgra_client_black_frame(
    bgra: &[u8],
    buf_w: u32,
    buf_h: u32,
    client_dx: i32,
    client_dy: i32,
    client_w: u32,
    client_h: u32,
) -> bool {
    if buf_w == 0 || buf_h == 0 || client_w == 0 || client_h == 0 {
        return true;
    }
    let expected = (buf_w as usize).saturating_mul(buf_h as usize).saturating_mul(4);
    if bgra.len() < expected {
        return true;
    }
    let x0 = client_dx.max(0) as u32;
    let y0 = client_dy.max(0) as u32;
    if x0 >= buf_w || y0 >= buf_h {
        return true;
    }
    let cw = client_w.min(buf_w - x0);
    let ch = client_h.min(buf_h - y0);
    if cw == 0 || ch == 0 {
        return true;
    }

    let stride = (buf_w as usize) * 4;
    for row in 0..4u32 {
        let py = (y0 + ((row * 2 + 1) * ch) / 8).min(buf_h - 1) as usize;
        for col in 0..6u32 {
            let px = (x0 + ((col * 2 + 1) * cw) / 12).min(buf_w - 1) as usize;
            let off = py * stride + px * 4;
            let b = bgra[off];
            let g = bgra[off + 1];
            let r = bgra[off + 2];
            if r.max(g).max(b) >= 4 {
                return false;
            }
        }
    }
    true
}

/// Pure state machine governing `PrintWindow` black-frame detection and `BitBlt` cooldown fallback.
/// After 2 consecutive black/failed `PrintWindow` frames on the same HWND, skips `PrintWindow`
/// for 20 ticks (using single-frame client `BitBlt` directly) before re-probing `PrintWindow`.
/// Changing the target HWND immediately resets state and probes `PrintWindow` fresh.
#[derive(Debug, Clone, Default)]
pub struct CaptureFallbackState {
    last_hwnd_key: usize,
    consecutive_black: u8,
    cooldown_remaining: u8,
    in_fallback_mode: bool,
}

impl CaptureFallbackState {
    pub const BLACK_STREAK_THRESHOLD: u8 = 2;
    pub const BITBLT_COOLDOWN_FRAMES: u8 = 20;

    /// Call at the start of each capture tick. Returns `true` if `PrintWindow` should be attempted,
    /// or `false` if we are in `BitBlt` cooldown and should skip straight to `BitBlt`.
    pub fn begin_tick(&mut self, hwnd_key: usize) -> bool {
        if hwnd_key != self.last_hwnd_key {
            self.last_hwnd_key = hwnd_key;
            self.consecutive_black = 0;
            self.cooldown_remaining = 0;
            self.in_fallback_mode = false;
        }
        if self.cooldown_remaining > 0 {
            self.cooldown_remaining -= 1;
            return false;
        }
        true
    }

    /// Record the outcome of a `PrintWindow` attempt (`true` = succeeded and non-black).
    /// Returns `Some(true)` on transition into `BitBlt` fallback mode, `Some(false)` on recovery
    /// back to `PrintWindow`, or `None` when the steady mode did not change.
    pub fn record_print_window_result(&mut self, valid_non_black: bool) -> Option<bool> {
        if valid_non_black {
            self.consecutive_black = 0;
            self.cooldown_remaining = 0;
            if self.in_fallback_mode {
                self.in_fallback_mode = false;
                return Some(false);
            }
            None
        } else {
            self.consecutive_black = self.consecutive_black.saturating_add(1);
            if self.consecutive_black >= Self::BLACK_STREAK_THRESHOLD {
                self.cooldown_remaining = Self::BITBLT_COOLDOWN_FRAMES;
                if !self.in_fallback_mode {
                    self.in_fallback_mode = true;
                    return Some(true);
                }
            }
            None
        }
    }

    pub fn is_in_fallback_mode(&self) -> bool {
        self.in_fallback_mode
    }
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
    fn bgra_black_frame_detector_samples_client_grid_accurately() {
        let (w, h) = (120u32, 80u32);
        // All-zero frame -> black
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        assert!(is_bgra_client_black_frame(&bgra, w, h, 10, 10, 100, 60));

        // Near-black noise (max channel 3 < 4) -> still black
        for px in bgra.chunks_exact_mut(4) {
            px[0] = 2;
            px[1] = 3;
            px[2] = 1;
            px[3] = 255;
        }
        assert!(is_bgra_client_black_frame(&bgra, w, h, 10, 10, 100, 60));

        // Bright pixel outside client area (in title bar y=2) -> still black inside client
        let title_off = (2 * w as usize + 50) * 4;
        bgra[title_off + 2] = 220;
        assert!(is_bgra_client_black_frame(&bgra, w, h, 10, 10, 100, 60));

        // Non-black pixel at one of the 6×4 grid sample points inside client -> non-black
        let sample_x = 10 + ((2 * 2 + 1) * 100) / 12;
        let sample_y = 10 + ((1 * 2 + 1) * 60) / 8;
        let off = (sample_y as usize * w as usize + sample_x as usize) * 4;
        bgra[off + 1] = 4;
        assert!(!is_bgra_client_black_frame(&bgra, w, h, 10, 10, 100, 60));
    }

    #[test]
    fn capture_fallback_state_enters_cooldown_after_two_blacks_and_reprobes() {
        let mut st = CaptureFallbackState::default();
        let hwnd_a = 0x1001usize;
        let hwnd_b = 0x2002usize;

        // Tick 1: probe PW -> black (streak 1, no cooldown yet)
        assert!(st.begin_tick(hwnd_a));
        assert_eq!(st.record_print_window_result(false), None);
        assert!(!st.is_in_fallback_mode());

        // Tick 2: probe PW -> black (streak 2 -> enters fallback + 20-frame cooldown)
        assert!(st.begin_tick(hwnd_a));
        assert_eq!(st.record_print_window_result(false), Some(true));
        assert!(st.is_in_fallback_mode());

        // Next 20 ticks skip PW straight to BitBlt
        for _ in 0..CaptureFallbackState::BITBLT_COOLDOWN_FRAMES {
            assert!(!st.begin_tick(hwnd_a));
        }

        // Tick 23: cooldown expired -> re-probe PW; if still black, re-enters 20-frame cooldown silently
        assert!(st.begin_tick(hwnd_a));
        assert_eq!(st.record_print_window_result(false), None);
        assert!(!st.begin_tick(hwnd_a));

        // Switching to a new HWND resets immediately and probes PW fresh
        assert!(st.begin_tick(hwnd_b));
        assert!(!st.is_in_fallback_mode());

        // Recovery path on hwnd_b
        assert_eq!(st.record_print_window_result(false), None);
        assert!(st.begin_tick(hwnd_b));
        assert_eq!(st.record_print_window_result(false), Some(true));
        for _ in 0..CaptureFallbackState::BITBLT_COOLDOWN_FRAMES {
            assert!(!st.begin_tick(hwnd_b));
        }
        assert!(st.begin_tick(hwnd_b));
        assert_eq!(st.record_print_window_result(true), Some(false));
        assert!(!st.is_in_fallback_mode());
        assert!(st.begin_tick(hwnd_b));
    }
}
