/// Pure passive screen-vision algorithms for Dota 2 16:9 top-bar 10 hero slots.
/// Zero memory reading, zero DLL injection.

pub const FEAT_W: usize = 24;
pub const FEAT_H: usize = 14;
pub const FEAT_LEN: usize = FEAT_W * FEAT_H;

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
    // Reference 1920x1080 hero-selection / in-game top bar:
    // Radiant 5 portraits occupy ~x=[0.278..0.464], Dire 5 occupy ~x=[0.536..0.722], y=[0.006..0.041]
    // Each slot has width ~0.0342 * W, stride ~0.0366 * W, height ~0.034 * H.
    // For ultrawide (>16:9), Dota 2 centers the 16:9 HUD band horizontally.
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

/// Compact color (RGB) + horizontal/vertical luminance gradient signature for fast NCC matching.
#[derive(Debug, Clone)]
pub struct PortraitFeature {
    pub rgb_norm: Vec<f32>,  // FEAT_LEN * 3 zero-mean unit-norm
    pub grad_norm: Vec<f32>, // FEAT_LEN * 2 zero-mean unit-norm
    pub luma_std: f32,       // Low std => empty/dark unpicked slot
}

impl PortraitFeature {
    /// Extract feature from tightly packed RGB24 buffer of size `w * h * 3`.
    pub fn from_rgb24(rgb: &[u8], w: usize, h: usize) -> Option<Self> {
        if w < 4 || h < 4 || rgb.len() < w * h * 3 {
            return None;
        }
        // Bilinear/area downsample to FEAT_W x FEAT_H (crop 8% border to ignore slot frame/highlight)
        let mut small_rgb = vec![0.0f32; FEAT_LEN * 3];
        let mut luma = vec![0.0f32; FEAT_LEN];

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
            }
        }

        let mean_luma: f32 = luma.iter().sum::<f32>() / (FEAT_LEN as f32);
        let var_luma: f32 = luma
            .iter()
            .map(|&v| (v - mean_luma) * (v - mean_luma))
            .sum::<f32>()
            / (FEAT_LEN as f32);
        let luma_std = var_luma.sqrt();

        // Compute Sobel-like simple gradients (gx, gy)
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

        Some(Self {
            rgb_norm: small_rgb,
            grad_norm: grad,
            luma_std,
        })
    }

    /// Combined color + gradient Normalized Cross-Correlation in [-1.0, 1.0].
    pub fn ncc(&self, other: &Self) -> f32 {
        let mut c_dot = 0.0f32;
        for (a, b) in self.rgb_norm.iter().zip(&other.rgb_norm) {
            c_dot += a * b;
        }
        let mut g_dot = 0.0f32;
        for (a, b) in self.grad_norm.iter().zip(&other.grad_norm) {
            g_dot += a * b;
        }
        0.65 * c_dot + 0.35 * g_dot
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

/// Match a captured slot feature against all hero templates.
/// Returns `Some((hero_id, score))` if slot is non-empty and exceeds confidence threshold.
pub fn match_slot(
    slot: &PortraitFeature,
    templates: &[HeroTemplate],
    min_score: f32,
) -> Option<(u16, f32)> {
    // Reject empty/unpicked dark grey slots
    if slot.luma_std < 0.055 {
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

    // Require both absolute confidence and margin over runner-up
    if best_score >= min_score && (best_score - second_score >= 0.04 || templates.len() == 1) {
        Some((best_id, best_score))
    } else {
        None
    }
}

/// Lightweight Valve VPK v1/v2 directory header verifier & hero-portrait path scanner.
/// Allows verifying local Dota 2 `pak01_dir.vpk` presence and hero icon assets without external crates.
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

    // Walk null-terminated extension -> path -> filename triples and count hero portrait entries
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
                // Entry metadata is 18 bytes + preload_bytes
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

    #[test]
    fn slot_rects_scale_cleanly_across_1080p_2k_4k() {
        for (w, h) in [(1920u32, 1080u32), (2560, 1440), (3840, 2160)] {
            let slots = top_bar_slot_rects(w, h);
            // Strictly monotonic left-to-right, symmetric gap around center clock
            for i in 0..9 {
                assert!(slots[i].x + slots[i].w < slots[i + 1].x, "overlap at {i} for {w}x{h}");
            }
            let center_gap = slots[5].x - (slots[4].x + slots[4].w);
            assert!(center_gap > slots[0].w, "expected clock gap between Radiant and Dire");
        }
    }

    #[test]
    fn ncc_matches_noisy_portrait_accurately() {
        // Synthesize 3 distinct hero portrait patterns (64x36 RGB24)
        let make_pat = |seed: u32, noise: i32| -> Vec<u8> {
            let (w, h) = (64usize, 36usize);
            let mut buf = vec![0u8; w * h * 3];
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * 3;
                    let (r, g, b) = match seed {
                        1 => ((x * 4) as i32, (y * 6) as i32, 180 - (x as i32) * 2),
                        2 => (220 - (y as i32) * 5, (x * 3) as i32, (y * 5) as i32),
                        _ => ((y * 7) as i32, 210 - (x as i32) * 3, (x * 4) as i32),
                    };
                    let n = (((x * 13 + y * 7) % 11) as i32 - 5) * noise;
                    buf[i] = (r + n).clamp(0, 255) as u8;
                    buf[i + 1] = (g + n).clamp(0, 255) as u8;
                    buf[i + 2] = (b + n).clamp(0, 255) as u8;
                }
            }
            buf
        };

        let templates: Vec<HeroTemplate> = (1..=3)
            .map(|id| HeroTemplate {
                hero_id: id as u16,
                feature: PortraitFeature::from_rgb24(&make_pat(id, 0), 64, 36).unwrap(),
            })
            .collect();

        // Test matching with JPEG/compression noise
        let probe = PortraitFeature::from_rgb24(&make_pat(2, 4), 64, 36).unwrap();
        let (matched, score) = match_slot(&probe, &templates, 0.72).unwrap();
        assert_eq!(matched, 2);
        assert!(score > 0.90, "expected high NCC, got {score}");

        // Empty flat dark slot should be rejected
        let empty = PortraitFeature::from_rgb24(&vec![24u8; 64 * 36 * 3], 64, 36).unwrap();
        assert!(match_slot(&empty, &templates, 0.72).is_none());
    }
}
