// Portions derived from Midway of Madness Plus — Copyright (c) 2026 Umid Sodikov (MIT License)
//! Offline icon & souvenir fingerprint matching ported from `midway-of-madness-cn`
//! (`iconmatch.rs` + `achread.rs::row`).
//!
//! 100% offline, zero network calls, zero `image` crate dependency:
//! - 186 souvenirs: pre-baked 6x6 normalized RGB fingerprints in `assets/midway_souv_fps.bin` (`FMS1`).
//! - 199 shop items: decoded on demand from embedded `assets/midway_items.bin` (`FPA1`) via `zune-jpeg`.
//! - 31 Midway heroes: decoded on demand from embedded `assets/hero_portraits.bin` (`FPA1`) via `zune-jpeg`.
#![allow(dead_code)]

use crate::core::atlas::PortraitAtlas;
use crate::core::midway::data::MidwayDb;
use crate::core::midway::mom::read::{IconHit, Line, Pin};
use crate::core::midway::mom::text::norm;
use crate::core::midway::mom_place::{Shot, SOUVENIR_ROW_REF};
use crate::core::model::MetaMatrix;
use std::sync::OnceLock;
use zune_jpeg::JpegDecoder;

// ---- 1. Bottom-right Souvenir Row Reader (ported from achread.rs::row) ----

const SOUV_N: usize = 6;
const SOUV_LEN: usize = SOUV_N * SOUV_N * 3;
const SOUV_KNOWN_DIST: f32 = 0.38;
pub const SOUV_HIGH_CONF_DIST: f32 = 0.28;
pub const SOUV_HIGH_CONF_LEAD: f32 = 0.15;

/// True when a single-frame souvenir icon match is confident enough to accept immediately
/// without waiting for a 2-frame consistency confirmation.
pub fn is_high_confidence_souvenir_hit(dist: f32, lead: f32) -> bool {
    dist <= SOUV_HIGH_CONF_DIST && lead >= SOUV_HIGH_CONF_LEAD
}

static SOUV_FPS_BYTES: &[u8] = include_bytes!("../../../assets/midway_souv_fps.bin");
static SOUV_REFS: OnceLock<Vec<(String, [f32; SOUV_LEN])>> = OnceLock::new();

fn souv_refs() -> &'static Vec<(String, [f32; SOUV_LEN])> {
    SOUV_REFS.get_or_init(|| parse_souv_fps(SOUV_FPS_BYTES).unwrap_or_default())
}

fn parse_souv_fps(raw: &[u8]) -> Result<Vec<(String, [f32; SOUV_LEN])>, String> {
    if raw.len() < 6 || &raw[0..4] != b"FMS1" {
        return Err("invalid FMS1 souvenir fingerprint file".into());
    }
    let count = u16::from_le_bytes([raw[4], raw[5]]) as usize;
    let mut off = 6usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if off + 2 > raw.len() {
            return Err("truncated FMS1 id len".into());
        }
        let id_len = u16::from_le_bytes([raw[off], raw[off + 1]]) as usize;
        off += 2;
        if off + id_len + SOUV_LEN * 4 > raw.len() {
            return Err("truncated FMS1 entry".into());
        }
        let id = String::from_utf8_lossy(&raw[off..off + id_len]).into_owned();
        off += id_len;
        let mut fp = [0f32; SOUV_LEN];
        for slot in &mut fp {
            *slot = f32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
            off += 4;
        }
        out.push((id, fp));
    }
    Ok(out)
}

fn sample_souv(px: impl Fn(f64, f64) -> (f32, f32, f32)) -> [f32; SOUV_LEN] {
    let (a, b) = (0.2, 0.8);
    let mut f = [0f32; SOUV_LEN];
    for gy in 0..SOUV_N {
        for gx in 0..SOUV_N {
            let i = (gy * SOUV_N + gx) * 3;
            for sy in 0..4 {
                for sx in 0..4 {
                    let u = a + (b - a) * (gx as f64 + (sx as f64 + 0.5) / 4.0) / SOUV_N as f64;
                    let v = a + (b - a) * (gy as f64 + (sy as f64 + 0.5) / 4.0) / SOUV_N as f64;
                    let (r, g, bl) = px(u, v);
                    f[i] += r / 16.0;
                    f[i + 1] += g / 16.0;
                    f[i + 2] += bl / 16.0;
                }
            }
        }
    }
    let m = f.iter().sum::<f32>() / SOUV_LEN as f32;
    let sd = (f.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / SOUV_LEN as f32)
        .sqrt()
        .max(0.5);
    for x in &mut f {
        *x = (*x - m) / sd;
    }
    f
}

fn l1_dist(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len() as f32
}

/// Read the owned souvenir row from the cropped `Place::souvenirs()` shot.
/// Returns `Vec<(id, dist, runner_up, lead)>`.
pub fn read_souvenir_row_raw(s: &Shot) -> Vec<(String, f32, String, f32)> {
    let refs = souv_refs();
    if refs.len() < 2 {
        return vec![];
    }
    let (kx, ky) = (s.w as f64 / SOUVENIR_ROW_REF.0, s.h as f64 / SOUVENIR_ROW_REF.1);
    let cell = |x: f64, y: f64| {
        let mut best = (String::new(), f32::MAX, String::new(), 0.0f32);
        for dy in [-2.0, 0.0, 2.0] {
            for dx in [-2.0, 0.0, 2.0] {
                let f = sample_souv(|a, b| {
                    s.px(
                        ((x + dx + (a - 0.5) * 48.0) * kx) as i32,
                        ((y + dy + (b - 0.5) * 48.0) * ky) as i32,
                    )
                });
                let (mut b1, mut b2) = ((f32::MAX, 0usize), (f32::MAX, 0usize));
                for (i, q) in refs.iter().enumerate() {
                    let d = l1_dist(&f, &q.1);
                    if d < b1.0 {
                        b2 = b1;
                        b1 = (d, i);
                    } else if d < b2.0 {
                        b2 = (d, i);
                    }
                }
                if b1.0 < best.1 {
                    best = (
                        refs[b1.1].0.clone(),
                        b1.0,
                        refs[b2.1].0.clone(),
                        b2.0 - b1.0,
                    );
                }
            }
        }
        best
    };

    for n in (1..=12usize).rev() {
        let lines = n.div_ceil(4);
        let first = SOUVENIR_ROW_REF.0 / 2.0 - (n.min(4) - 1) as f64 * 22.0;
        let mut out = Vec::new();
        for i in 0..n {
            let c = cell(
                first + (i % 4) as f64 * 44.0,
                SOUVENIR_ROW_REF.1 - 46.0 - (lines - 1 - i / 4) as f64 * 72.0,
            );
            if c.1 > SOUV_KNOWN_DIST || (c.3 > 0.005 && c.3 < 0.12) {
                break;
            }
            out.push(c);
        }
        if out.len() == n {
            return out;
        }
    }
    vec![]
}

/// Read owned souvenir IDs from the cropped `Place::souvenirs()` shot.
pub fn read_souvenir_row(s: &Shot) -> Vec<String> {
    read_souvenir_row_with_confidence(s)
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

/// Read owned souvenir IDs along with whether each slot passed single-frame high-confidence
/// gating (`dist <= 0.28 && lead >= 0.15`).
pub fn read_souvenir_row_with_confidence(s: &Shot) -> Vec<(String, bool)> {
    read_souvenir_row_raw(s)
        .into_iter()
        .map(|c| {
            let id = if c.3 <= 0.005 {
                format!("{}|{}", c.0, c.2)
            } else {
                c.0
            };
            (id, is_high_confidence_souvenir_hit(c.1, c.3))
        })
        .collect()
}

// ---- 2. Shop Item & Teammate Inventory Icon Matching (ported from iconmatch.rs) ----

const GX: usize = 6;
const GY: usize = 4;
type ItemFp = [f32; GX * GY * 3];

static ITEM_ATLAS_BYTES: &[u8] = include_bytes!("../../../assets/midway_items.bin");
static AUG_ICON_ATLAS_BYTES: &[u8] = include_bytes!("../../../assets/midway_aug_icons.bin");
static MIDWAY_DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
static ITEM_FPS: OnceLock<Vec<(String, ItemFp)>> = OnceLock::new();
static BAR_ITEM_ZFPS: OnceLock<Vec<(String, ItemFp)>> = OnceLock::new();
static AUG_ICON_RGB16: OnceLock<std::collections::HashMap<u16, [f32; 16 * 16 * 3]>> =
    OnceLock::new();
static EMBEDDED_MIDWAY_DB: OnceLock<Option<MidwayDb>> = OnceLock::new();

fn aug_icon_rgb16() -> &'static std::collections::HashMap<u16, [f32; 16 * 16 * 3]> {
    AUG_ICON_RGB16.get_or_init(|| {
        let Ok(atlas) = PortraitAtlas::parse(AUG_ICON_ATLAS_BYTES) else {
            return std::collections::HashMap::new();
        };
        let mut out = std::collections::HashMap::with_capacity(atlas.len());
        for (icon_id, jpg) in atlas.entries() {
            let Some((w, h, rgb)) = decode_jpeg_rgb(jpg) else {
                continue;
            };
            if w == 0 || h == 0 || rgb.len() < w * h * 3 {
                continue;
            }
            let mut grid = [0f32; 16 * 16 * 3];
            for gy in 0..16 {
                for gx in 0..16 {
                    let u = (gx as f64 + 0.5) / 16.0;
                    let v = (gy as f64 + 0.5) / 16.0;
                    let ix = ((u * w as f64) as usize).min(w - 1);
                    let iy = ((v * h as f64) as usize).min(h - 1);
                    let o = (iy * w + ix) * 3;
                    let dst = (gy * 16 + gx) * 3;
                    grid[dst] = rgb[o] as f32;
                    grid[dst + 1] = rgb[o + 1] as f32;
                    grid[dst + 2] = rgb[o + 2] as f32;
                }
            }
            out.insert(icon_id, grid);
        }
        out
    })
}

/// Match a single circular augment socket icon inside the 3×3 picker modal against embedded
/// `assets/midway_aug_icons.bin` (`candidate_icon_ids` restricts to legal hero/Item/owned-souvenir icons).
///
/// When `is_cursed` is true, masks out the top-left quadrant (`u < 0.08 && v < 0.08`) where Dota 2
/// draws the small red Eldritch eye badge over cursed positive augments.
pub fn match_socket_aug_icon(
    shot: &Shot,
    cx: f64,
    cy: f64,
    rad_px: f64,
    is_cursed: bool,
    candidate_icon_ids: &[u16],
) -> Option<u16> {
    if shot.w <= 0 || shot.h <= 0 || rad_px < 4.0 || candidate_icon_ids.is_empty() {
        return None;
    }
    let atlas = aug_icon_rgb16();
    if atlas.is_empty() {
        return None;
    }

    // Build active mask indices inside 16x16 circular disc.
    let mut mask_idx: Vec<usize> = Vec::with_capacity(200);
    for gy in 0..16 {
        let v = (gy as f64 + 0.5) / 16.0 - 0.5;
        for gx in 0..16 {
            let u = (gx as f64 + 0.5) / 16.0 - 0.5;
            if u * u + v * v > 0.42 * 0.42 {
                continue;
            }
            if is_cursed && u < 0.08 && v < 0.08 {
                continue;
            }
            mask_idx.push((gy * 16 + gx) * 3);
        }
    }
    if mask_idx.is_empty() {
        return None;
    }
    let n_vals = (mask_idx.len() * 3) as f32;

    // Precompute z-scored candidate vectors on this mask.
    let mut cand_vecs: Vec<(u16, Vec<f32>)> = Vec::with_capacity(candidate_icon_ids.len());
    for &iid in candidate_icon_ids {
        let Some(grid) = atlas.get(&iid) else {
            continue;
        };
        let mut vals = Vec::with_capacity(mask_idx.len() * 3);
        for &o in &mask_idx {
            vals.push(grid[o]);
            vals.push(grid[o + 1]);
            vals.push(grid[o + 2]);
        }
        let mean = vals.iter().sum::<f32>() / n_vals;
        let sd = (vals.iter().map(|x| (x - mean) * (x - mean)).sum::<f32>() / n_vals)
            .sqrt()
            .max(1.0);
        for x in &mut vals {
            *x = (*x - mean) / sd;
        }
        cand_vecs.push((iid, vals));
    }
    if cand_vecs.is_empty() {
        return None;
    }

    let step = (shot.h as f64 / 2160.0) * 2.5;
    let mut best_id = 0u16;
    let mut best_dist = f32::MAX;
    let mut patch_vals = Vec::with_capacity(mask_idx.len() * 3);

    for dy in [-step, 0.0, step] {
        for dx in [-step, 0.0, step] {
            let x0 = cx + dx - rad_px;
            let y0 = cy + dy - rad_px;
            let span = 2.0 * rad_px;
            patch_vals.clear();
            for &o in &mask_idx {
                let cell = o / 3;
                let gx = cell % 16;
                let gy = cell / 16;
                let u = (gx as f64 + 0.5) / 16.0;
                let v = (gy as f64 + 0.5) / 16.0;
                let px_x = (x0 + u * span).round().clamp(0.0, (shot.w - 1) as f64) as i32;
                let px_y = (y0 + v * span).round().clamp(0.0, (shot.h - 1) as f64) as i32;
                let (r, g, b) = shot.px(px_x, px_y);
                patch_vals.push(r);
                patch_vals.push(g);
                patch_vals.push(b);
            }
            let mean = patch_vals.iter().sum::<f32>() / n_vals;
            let sd = (patch_vals.iter().map(|x| (x - mean) * (x - mean)).sum::<f32>() / n_vals)
                .sqrt();
            if sd < 4.0 {
                continue;
            }
            for x in &mut patch_vals {
                *x = (*x - mean) / sd;
            }
            for (iid, cvec) in &cand_vecs {
                let d = l1_dist(&patch_vals, cvec);
                if d < best_dist {
                    best_dist = d;
                    best_id = *iid;
                }
            }
        }
    }

    if best_dist < 0.85 {
        Some(best_id)
    } else {
        None
    }
}

fn embedded_midway_db() -> Option<&'static MidwayDb> {
    EMBEDDED_MIDWAY_DB
        .get_or_init(|| MidwayDb::from_json(MIDWAY_DATA_BYTES).ok())
        .as_ref()
}

/// Z-score normalized inner-crop item fingerprint (avoids top-left hotkey badge & right-edge socket dots,
/// and is invariant to uniform brightness dimming when a visitor modal overlays the bottom HUD).
fn item_grid_zscore(px: impl Fn(f64, f64) -> (f32, f32, f32)) -> Option<ItemFp> {
    let mut f = [0f32; GX * GY * 3];
    for gy in 0..GY {
        for gx in 0..GX {
            let (mut r, mut g, mut b, mut n) = (0f32, 0f32, 0f32, 0f32);
            for sy in 0..3 {
                for sx in 0..3 {
                    let u = 0.14 + 0.62 * (gx as f64 + (sx as f64 + 0.5) / 3.0) / GX as f64;
                    let v = 0.14 + 0.66 * (gy as f64 + (sy as f64 + 0.5) / 3.0) / GY as f64;
                    let (pr, pg, pb) = px(u, v);
                    r += pr;
                    g += pg;
                    b += pb;
                    n += 1.0;
                }
            }
            let i = (gy * GX + gx) * 3;
            f[i] = r / n;
            f[i + 1] = g / n;
            f[i + 2] = b / n;
        }
    }
    let m = f.iter().sum::<f32>() / f.len() as f32;
    let var = f.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / f.len() as f32;
    let sd = var.sqrt();
    if sd < 4.0 {
        return None;
    }
    for x in &mut f {
        *x = (*x - m) / sd;
    }
    Some(f)
}

fn bar_item_zfps() -> &'static Vec<(String, ItemFp)> {
    BAR_ITEM_ZFPS.get_or_init(|| {
        let Ok(atlas) = PortraitAtlas::parse(ITEM_ATLAS_BYTES) else {
            return vec![];
        };
        let Some(db) = embedded_midway_db() else {
            return vec![];
        };
        let mut out = Vec::with_capacity(db.raw.items.len());
        for it in &db.raw.items {
            let Some(jpg) = atlas.get(it.icon_id) else {
                continue;
            };
            let Some((w, h, rgb)) = decode_jpeg_rgb(jpg) else {
                continue;
            };
            if w == 0 || h == 0 || rgb.len() < w * h * 3 {
                continue;
            }
            if let Some(fp) = item_grid_zscore(|u, v| {
                let x = ((u * w as f64) as usize).min(w - 1);
                let y = ((v * h as f64) as usize).min(h - 1);
                let o = (y * w + x) * 3;
                (rgb[o] as f32, rgb[o + 1] as f32, rgb[o + 2] as f32)
            }) {
                out.push((it.id.clone(), fp));
            }
        }
        out
    })
}

fn item_grid(px: impl Fn(f64, f64) -> (f32, f32, f32)) -> ItemFp {
    let mut f = [0f32; GX * GY * 3];
    for gy in 0..GY {
        for gx in 0..GX {
            let (mut r, mut g, mut b, mut n) = (0f32, 0f32, 0f32, 0f32);
            for sy in 0..4 {
                for sx in 0..4 {
                    let u = 0.10 + 0.80 * (gx as f64 + (sx as f64 + 0.5) / 4.0) / GX as f64;
                    let v = 0.08 + 0.72 * (gy as f64 + (sy as f64 + 0.5) / 4.0) / GY as f64;
                    let (pr, pg, pb) = px(u, v);
                    r += pr;
                    g += pg;
                    b += pb;
                    n += 1.0;
                }
            }
            let i = (gy * GX + gx) * 3;
            f[i] = r / n;
            f[i + 1] = g / n;
            f[i + 2] = b / n;
        }
    }
    let m = f.iter().sum::<f32>() / f.len() as f32;
    for x in &mut f {
        *x -= m;
    }
    f
}

fn decode_jpeg_rgb(bytes: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let mut dec = JpegDecoder::new(std::io::Cursor::new(bytes));
    let pixels = dec.decode().ok()?;
    let info = dec.info()?;
    Some((info.width as usize, info.height as usize, pixels))
}

fn item_fps() -> &'static Vec<(String, ItemFp)> {
    ITEM_FPS.get_or_init(|| {
        let Ok(atlas) = PortraitAtlas::parse(ITEM_ATLAS_BYTES) else {
            return vec![];
        };
        let Ok(db) = MidwayDb::from_json(MIDWAY_DATA_BYTES) else {
            return vec![];
        };
        let mut out = Vec::with_capacity(db.raw.items.len());
        for it in &db.raw.items {
            let Some(jpg) = atlas.get(it.icon_id) else {
                continue;
            };
            let Some((w, h, rgb)) = decode_jpeg_rgb(jpg) else {
                continue;
            };
            if w == 0 || h == 0 || rgb.len() < w * h * 3 {
                continue;
            }
            let fp = item_grid(|u, v| {
                let x = ((u * w as f64) as usize).min(w - 1);
                let y = ((v * h as f64) as usize).min(h - 1);
                let o = (y * w + x) * 3;
                (rgb[o] as f32, rgb[o + 1] as f32, rgb[o + 2] as f32)
            });
            out.push((it.id.clone(), fp));
        }
        out
    })
}

fn name_like(s: &str) -> bool {
    let letters = s.chars().filter(|c| c.is_ascii_alphabetic()).count();
    letters >= 4
        && !s.chars().any(|c| c.is_ascii_digit() || c == ':')
        && s.chars().filter(|c| c.is_ascii_lowercase()).count() * 3 < letters
}

/// Match item icons inside the bottom "Craftable from inventory" (`可从物品栏合成`) strip.
/// Each `(cx, cy)` in `craft_at` is the normalized center of a `0.086 × 0.050` craftable card
/// in the `Place::shop()` crop; the item icon sits in the left half of that card.
pub fn scan_craft_icons(shot: &Shot, craft_at: &[(f64, f64)]) -> Vec<Option<String>> {
    let fps = item_fps();
    if fps.is_empty() || craft_at.is_empty() || shot.w <= 0 || shot.h <= 0 {
        return vec![None; craft_at.len()];
    }
    let (w, h) = (shot.w as f64, shot.h as f64);
    let iw = 0.034 * w;
    let ih = 0.043 * h;
    let mut out = Vec::with_capacity(craft_at.len());
    for &(cx, cy) in craft_at {
        let mut best_overall = (f32::MAX, f32::MAX, "");
        for dy in [-0.004, -0.002, 0.0, 0.002, 0.004] {
            for dx in [-0.006, -0.003, 0.0, 0.003, 0.006] {
                let x0 = (cx - 0.039 + dx) * w;
                let y0 = (cy - 0.0215 + dy) * h;
                if x0 < 0.0 || y0 < 0.0 || x0 + iw >= w || y0 + ih >= h {
                    continue;
                }
                let fp = item_grid(|u, v| shot.px((x0 + u * iw) as i32, (y0 + v * ih) as i32));
                if fp.iter().map(|x| x.abs()).sum::<f32>() / fp.len() as f32 <= 6.0 {
                    continue;
                }
                let mut best = (f32::MAX, "");
                let mut second = f32::MAX;
                for (id, f) in fps.iter() {
                    let d = l1_dist(&fp, f);
                    if d < best.0 {
                        if id != best.1 {
                            second = best.0;
                        }
                        best = (d, id);
                    } else if d < second && id != best.1 {
                        second = d;
                    }
                }
                if best.0 < best_overall.0 {
                    best_overall = (best.0, second, best.1);
                }
            }
        }
        let margin = best_overall.1 - best_overall.0;
        let accepted = !best_overall.2.is_empty()
            && ((best_overall.0 < 18.0 && margin > 1.0)
                || (best_overall.0 < 22.0 && margin > 2.5));
        if accepted {
            out.push(Some(best_overall.2.to_string()));
        } else {
            out.push(None);
        }
    }
    out
}

/// Match item icons left of shop card titles (backup when OCR text is ambiguous).
pub fn scan_shop_icons(shot: &Shot, lines: &[Line]) -> Vec<IconHit> {
    let fps = item_fps();
    if fps.is_empty() {
        return vec![];
    }
    let (w, h) = (shot.w as f64, shot.h as f64);
    let k = h / 2160.0;
    let mut parts = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if !name_like(&l.s) {
            continue;
        }
        let (x0, y0, iw, ih) = (l.x * w - 143.0 * k, l.y * h - 13.0 * k, 125.0 * k, 91.0 * k);
        if x0 < 0.0 || y0 < 0.0 || x0 + iw >= w || y0 + ih >= h {
            continue;
        }
        let fp = item_grid(|u, v| {
            shot.px((x0 + u * iw) as i32, (y0 + v * ih) as i32)
        });
        if fp.iter().map(|x| x.abs()).sum::<f32>() / fp.len() as f32 <= 6.0 {
            continue;
        }
        let mut best = (f32::MAX, "");
        let mut second = f32::MAX;
        for (id, f) in fps.iter() {
            let d = l1_dist(&fp, f);
            if d < best.0 {
                if id != best.1 {
                    second = best.0;
                }
                best = (d, id);
            } else if d < second && id != best.1 {
                second = d;
            }
        }
        if best.0 < 15.0 && second - best.0 > 2.0 {
            parts.push(IconHit {
                i,
                id: best.1.to_string(),
            });
        }
    }
    parts
}

/// Match a single item icon inside an arbitrary pixel rect `(x0, y0, iw, ih)` of `shot`.
/// Used as a visual fallback for the backstage visitor `CHOOSE AN ITEM` 3×3 grid when GSI is absent.
pub fn match_item_icon_in_rect(
    shot: &Shot,
    x0: f64,
    y0: f64,
    iw: f64,
    ih: f64,
) -> Option<String> {
    let fps = item_fps();
    if fps.is_empty() || iw < 8.0 || ih < 8.0 {
        return None;
    }
    if x0 < 0.0 || y0 < 0.0 || x0 + iw > shot.w as f64 || y0 + ih > shot.h as f64 {
        return None;
    }
    let fp = item_grid(|u, v| shot.px((x0 + u * iw) as i32, (y0 + v * ih) as i32));
    if fp.iter().map(|x| x.abs()).sum::<f32>() / fp.len() as f32 <= 6.0 {
        return None;
    }
    let mut best = (f32::MAX, "");
    let mut second = f32::MAX;
    for (id, f) in fps.iter() {
        let d = l1_dist(&fp, f);
        if d < best.0 {
            if id != best.1 {
                second = best.0;
            }
            best = (d, id);
        } else if d < second && id != best.1 {
            second = d;
        }
    }
    if best.0 < 16.0 && second - best.0 > 1.5 {
        Some(best.1.to_string())
    } else {
        None
    }
}

/// Friendly team-aura item IDs and their unified aura group keys for passive HUD buff-bar scanning.
const HUD_BUFF_AURA_ITEMS: &[(&str, &str)] = &[
    ("item_vladmir", "lifesteal"),
    ("item_ristuls_devotion", "lifesteal"),
    ("item_assault", "armor"),
    ("item_pipe", "pipe"),
    ("item_guardian_greaves", "heal"),
    ("item_mekansm", "heal"),
    ("item_ancient_janggo", "endurance"),
    ("item_boots_of_bearing", "endurance"),
    ("item_dc_boots_of_bearing", "endurance"),
];

const BUFF_N: usize = 6;
const BUFF_LEN: usize = BUFF_N * BUFF_N * 3;
type HudBuffZfpEntry = (String, Option<&'static str>, [f32; BUFF_LEN]);

static HUD_BUFF_ITEM_ZFPS: OnceLock<Vec<HudBuffZfpEntry>> = OnceLock::new();

fn sample_circular_zfp(px: impl Fn(f64, f64) -> (f32, f32, f32)) -> ([f32; BUFF_LEN], f32) {
    let mut f = [0f32; BUFF_LEN];
    let cell = 0.64 / BUFF_N as f64;
    for gy in 0..BUFF_N {
        for gx in 0..BUFF_N {
            let u0 = 0.18 + cell * gx as f64;
            let v0 = 0.18 + cell * gy as f64;
            let (mut sr, mut sg, mut sb) = (0f32, 0f32, 0f32);
            for sy in [0.25, 0.75] {
                for sx in [0.25, 0.75] {
                    let (r, g, b) = px(u0 + cell * sx, v0 + cell * sy);
                    sr += r;
                    sg += g;
                    sb += b;
                }
            }
            let i = (gy * BUFF_N + gx) * 3;
            f[i] = sr * 0.25;
            f[i + 1] = sg * 0.25;
            f[i + 2] = sb * 0.25;
        }
    }
    let m = f.iter().sum::<f32>() / BUFF_LEN as f32;
    let sd = (f.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / BUFF_LEN as f32).sqrt();
    let denom = sd.max(1.0);
    for x in &mut f {
        *x = (*x - m) / denom;
    }
    (f, sd)
}

fn hud_buff_item_zfps() -> &'static Vec<HudBuffZfpEntry> {
    HUD_BUFF_ITEM_ZFPS.get_or_init(|| {
        let Ok(atlas) = PortraitAtlas::parse(ITEM_ATLAS_BYTES) else {
            return Vec::new();
        };
        let Some(db) = EMBEDDED_MIDWAY_DB
            .get_or_init(|| MidwayDb::from_json(MIDWAY_DATA_BYTES).ok())
            .as_ref()
        else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(db.raw.items.len());
        for it in &db.raw.items {
            let Some(jpg) = atlas.get(it.icon_id) else {
                continue;
            };
            let Some((w, h, rgb)) = decode_jpeg_rgb(jpg) else {
                continue;
            };
            if w == 0 || h == 0 || rgb.len() < w * h * 3 {
                continue;
            }
            let (zfp, sd) = sample_circular_zfp(|u, v| {
                let ix = ((u * w as f64) as usize).min(w - 1);
                let iy = ((v * h as f64) as usize).min(h - 1);
                let o = (iy * w + ix) * 3;
                (rgb[o] as f32, rgb[o + 1] as f32, rgb[o + 2] as f32)
            });
            if sd < 8.0 {
                continue;
            }
            let aura_key = HUD_BUFF_AURA_ITEMS
                .iter()
                .find(|(id, _)| *id == it.id)
                .map(|(_, k)| *k);
            out.push((it.id.clone(), aura_key, zfp));
        }
        out
    })
}

/// Passive scan of the bottom-HUD circular buff strip (`x ∈ [0.38, 0.58], y ∈ [0.75, 0.87]` in 16:9)
/// for friendly team-aura buff icons (`vladmir`, `ristuls_devotion`, `assault`, `pipe`,
/// `guardian_greaves`, `mekansm`, `ancient_janggo`, `boots_of_bearing`).
///
/// Strict high-confidence gating (`l1 <= 0.60 && margin_over_other_group >= 0.14 && sd >= 22.0`)
/// prevents false positives on hero ability icons or terrain, and excludes any aura group already
/// owned by the local player (`my_bag`). Callers (`capture.rs`) additionally require `>= 3`
/// consecutive frames before committing to `detected_teammate_auras`.
pub fn scan_hud_buff_auras(shot: &Shot, my_bag: &[String]) -> Vec<String> {
    let refs = hud_buff_item_zfps();
    if refs.is_empty() || shot.w < 640 || shot.h < 360 {
        return Vec::new();
    }
    let w = shot.w as f64;
    let h = shot.h as f64;
    let icon_d = (0.0225 * h).max(12.0);
    let step_x = (0.0145 * w).max(8.0);
    let mut found: Vec<String> = Vec::new();

    // Two possible horizontal buff-icon rows above the ability/consumable bar in 16:9 HUD
    for &row_cy_norm in &[0.795f64, 0.842f64] {
        let cy = row_cy_norm * h;
        let mut cx = 0.385 * w;
        let max_cx = 0.575 * w;
        while cx <= max_cx {
            let x0 = cx - icon_d * 0.5;
            let y0 = cy - icon_d * 0.5;
            if x0 >= 0.0 && y0 >= 0.0 && x0 + icon_d < w && y0 + icon_d < h {
                let (fp, sd) = sample_circular_zfp(|u, v| {
                    shot.px((x0 + u * icon_d) as i32, (y0 + v * icon_d) as i32)
                });
                if sd >= 22.0 {
                    let mut best_d = f32::MAX;
                    let mut best_aura: Option<&'static str> = None;
                    let mut second_other_d = f32::MAX;
                    for (_id, aura_opt, rfp) in refs.iter() {
                        let d = l1_dist(&fp, rfp);
                        if d < best_d {
                            if best_aura != *aura_opt {
                                second_other_d = best_d;
                            }
                            best_d = d;
                            best_aura = *aura_opt;
                        } else if d < second_other_d && *aura_opt != best_aura {
                            second_other_d = d;
                        }
                    }
                    if let Some(aura_key) = best_aura {
                        if best_d <= 0.60 && (second_other_d - best_d) >= 0.14 {
                            let player_owns_group = HUD_BUFF_AURA_ITEMS
                                .iter()
                                .filter(|(_, k)| *k == aura_key)
                                .any(|(id, _)| my_bag.iter().any(|b| b == id));
                            if !player_owns_group && !found.iter().any(|k| k == aura_key) {
                                found.push(aura_key.to_string());
                            }
                        }
                    }
                }
            }
            cx += step_x;
        }
    }
    found
}

/// Match the selected unit's 6+3 inventory slots at bottom-center.
pub fn scan_inventory(shot: &Shot) -> Vec<String> {
    let fps = item_fps();
    if fps.is_empty() {
        return vec![];
    }
    let (w, h) = (shot.w as f64, shot.h as f64);
    let k = h / 2160.0;
    let cx = w / 2.0;
    let mut out = Vec::new();
    for slot in 0..9 {
        let (col, row) = (slot % 3, slot / 3);
        let x0 = cx + (294.0 + 132.0 * col as f64) * k;
        let (y0, ih) = if row < 2 {
            ((1885.0 + 97.5 * row as f64) * k, 91.0 * k)
        } else {
            (2079.0 * k, 66.0 * k)
        };
        let iw = 121.0 * k;
        if x0 + iw >= w || y0 + ih >= h {
            continue;
        }
        let fp = item_grid(|u, v| shot.px((x0 + u * iw) as i32, (y0 + v * ih) as i32));
        if fp.iter().map(|x| x.abs()).sum::<f32>() / fp.len() as f32 <= 6.0 {
            continue;
        }
        let mut best = (f32::MAX, "");
        let mut second = f32::MAX;
        for (id, f) in fps.iter() {
            let d = l1_dist(&fp, f);
            if d < best.0 {
                if id != best.1 {
                    second = best.0;
                }
                best = (d, id);
            } else if d < second && id != best.1 {
                second = d;
            }
        }
        if best.0 < 15.0 && second - best.0 > 1.5 {
            out.push(best.1.to_string());
        }
    }
    out
}

/// Visual socket-dot scan result for one of the 6 main bottom-HUD inventory slots (`slot 0..6`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BarSlotSockets {
    pub slot_idx: usize,
    pub item_id: Option<String>,
    pub max_sockets: u8,
    pub used_sockets: u8,
    pub empty_sockets: u8,
}

/// Scan the 6 main bottom-HUD inventory slots (`0..6`) for item identity (preferring GSI `known_slots`
/// when available, falling back to `item_fps()` icon matching) AND real right-edge augment socket dots.
///
/// Calibrated 4K geometry:
/// - Slot `s ∈ 0..6`: `col = s % 3, row = s / 3`, `x0 = w/2 + (294 + 132*col)*k`, `y0 = (1885 + 97.5*row)*k`,
///   `iw = 121*k`, `ih = 91*k` (`k = h / 2160.0`).
/// - Socket dot `k ∈ 0..max_sockets`: center `xr = if k % 2 == 0 { 0.875 } else { 0.995 }`,
///   `yr = 0.885 - k * 0.0925`, sample radius `rx = 0.032 * iw`, `ry = 0.044 * ih`.
/// - Empty dot: uniform dark gray (`r,g,b ∈ [28, 66] && sat <= 14`).
/// - Filled dot: colored or bright dot (`sat >= 42 || lum >= 135`).
pub fn scan_bar_inventory_and_sockets(
    shot: &Shot,
    known_slots: Option<&[Option<String>; 9]>,
) -> [BarSlotSockets; 6] {
    let mut out: [BarSlotSockets; 6] = std::array::from_fn(|i| BarSlotSockets {
        slot_idx: i,
        ..Default::default()
    });
    if shot.w <= 0 || shot.h <= 0 {
        return out;
    }
    let Some(db) = embedded_midway_db() else {
        return out;
    };
    let zfps = bar_item_zfps();
    let (w, h) = (shot.w as f64, shot.h as f64);
    let k = h / 2160.0;
    let cx = w / 2.0;

    for (slot, entry) in out.iter_mut().enumerate() {
        let (col, row) = (slot % 3, slot / 3);
        let x0 = cx + (294.0 + 132.0 * col as f64) * k;
        let y0 = (1885.0 + 97.5 * row as f64) * k;
        let iw = 121.0 * k;
        let ih = 91.0 * k;
        if x0 < 0.0 || y0 < 0.0 || x0 + iw >= w || y0 + ih >= h {
            continue;
        }

        // 1. Identify item: prefer authoritative GSI slot, fallback to dimming-invariant z-score icon matching
        let item_id = known_slots
            .and_then(|slots| slots[slot].as_ref())
            .map(|id| db.item(id).map(|it| it.id.clone()).unwrap_or_else(|| id.clone()))
            .or_else(|| {
                if zfps.is_empty() {
                    return None;
                }
                let fp = item_grid_zscore(|u, v| {
                    shot.px((x0 + u * iw) as i32, (y0 + v * ih) as i32)
                })?;
                let mut best = (f32::MAX, "");
                let mut second = f32::MAX;
                for (id, f) in zfps.iter() {
                    let d = l1_dist(&fp, f);
                    if d < best.0 {
                        if id != best.1 {
                            second = best.0;
                        }
                        best = (d, id);
                    } else if d < second && id != best.1 {
                        second = d;
                    }
                }
                if best.0 < 0.58 && (second - best.0 > 0.06 || best.0 < 0.35) {
                    Some(best.1.to_string())
                } else {
                    None
                }
            });

        let (max_sockets, stop_on_non_dot) = if let Some(id) = item_id {
            let ms = db
                .item(&id)
                .map(|it| it.sockets.clamp(0, 8) as u8)
                .unwrap_or(2);
            entry.item_id = Some(id);
            entry.max_sockets = ms;
            (ms, false)
        } else {
            // Even when GSI slot ID is unavailable (e.g. dimmed offline screenshot), scan contiguous
            // right-edge socket dots from k=0..4 so `MidwaySession::apply_mom_analysis` can zip with GSI slots.
            (4u8, true)
        };

        if max_sockets == 0 {
            continue;
        }

        let rx = (0.032 * iw).round().max(1.0) as i32;
        let ry = (0.044 * ih).round().max(1.0) as i32;
        let mut used = 0u8;
        let mut empty = 0u8;

        for dot_k in 0..max_sockets {
            let xr = if dot_k % 2 == 0 { 0.875_f64 } else { 0.995_f64 };
            let yr = 0.885_f64 - (dot_k as f64) * 0.0925_f64;
            let dcx = (x0 + xr * iw).round() as i32;
            let dcy = (y0 + yr * ih).round() as i32;

            let (mut r_sum, mut g_sum, mut b_sum, mut sat_sum, mut lum_sum, mut n) =
                (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for yy in (dcy - ry).max(0)..=(dcy + ry).min(shot.h - 1) {
                for xx in (dcx - rx).max(0)..=(dcx + rx).min(shot.w - 1) {
                    let (r, g, b) = shot.px(xx, yy);
                    let sat = r.max(g).max(b) - r.min(g).min(b);
                    let lum = 0.299 * r + 0.587 * g + 0.114 * b;
                    r_sum += r;
                    g_sum += g;
                    b_sum += b;
                    sat_sum += sat;
                    lum_sum += lum;
                    n += 1.0;
                }
            }
            if n <= 0.0 {
                continue;
            }
            let mr = r_sum / n;
            let mg = g_sum / n;
            let mb = b_sum / n;
            let msat = sat_sum / n;
            let mlum = lum_sum / n;

            let is_filled = msat >= 42.0 || mlum >= 135.0;
            let is_empty = !is_filled
                && (28.0..=66.0).contains(&mr)
                && (28.0..=66.0).contains(&mg)
                && (28.0..=66.0).contains(&mb)
                && msat <= 14.0;
            if is_filled {
                used = used.saturating_add(1);
            } else if is_empty {
                empty = empty.saturating_add(1);
            } else if stop_on_non_dot {
                break;
            }
        }
        entry.used_sockets = used;
        entry.empty_sockets = empty;
        if stop_on_non_dot {
            entry.max_sockets = used.saturating_add(empty);
        }
    }

    out
}

// ---- 3. Top-left Teammates & Lives Detection (ported from iconmatch.rs) ----

const MATE_X: [f64; 3] = [534.0, 682.0, 830.0];
const MATE_W: f64 = 142.0;
const MATE_H: f64 = 80.0;
const MX: usize = 9;
const MY: usize = 4;

pub const MIDWAY_HERO_POOL: [&str; 31] = [
    "arc_warden",
    "axe",
    "bex",
    "crystal_maiden",
    "dark_seer",
    "dawnbreaker",
    "dazzle",
    "gyrocopter",
    "hoodwink",
    "invoker",
    "jakiro",
    "kez",
    "kunkka",
    "largo",
    "legion_commander",
    "lina",
    "mars",
    "mirana",
    "omniknight",
    "phoenix",
    "pugna",
    "queenofpain",
    "shredder",
    "sniper",
    "spirit_breaker",
    "storm_spirit",
    "techies",
    "troll_warlord",
    "ursa",
    "venomancer",
    "void_spirit",
];

static HERO_ATLAS_BYTES: &[u8] = include_bytes!("../../../assets/hero_portraits.bin");
static META_MATRIX_BYTES: &[u8] = include_bytes!("../../../assets/meta_matrix.json");

fn mgrid(px: &dyn Fn(f64, f64) -> Option<(f32, f32, f32)>) -> Option<Vec<f32>> {
    let mut f = Vec::with_capacity(MX * MY * 3 + 1);
    for gy in 0..MY {
        for gx in 0..MX {
            let mut c = [0f32; 3];
            for sy in 0..3 {
                for sx in 0..3 {
                    let (r, g, b) = px(
                        0.08 + 0.84 * (gx as f64 + (sx as f64 + 0.5) / 3.0) / MX as f64,
                        0.10 + 0.48 * (gy as f64 + (sy as f64 + 0.5) / 3.0) / MY as f64,
                    )?;
                    c[0] += r;
                    c[1] += g;
                    c[2] += b;
                }
            }
            f.extend(c.map(|x| x / 9.0));
        }
    }
    let m = f.iter().sum::<f32>() / f.len() as f32;
    for x in &mut f {
        *x -= m;
    }
    let sd = (f.iter().map(|x| x * x).sum::<f32>() / f.len() as f32)
        .sqrt()
        .max(1.0);
    for x in &mut f {
        *x /= sd;
    }
    f.push(sd);
    Some(f)
}

type MateRef = (String, Vec<Vec<f32>>);
static MATE_REFS: OnceLock<Vec<MateRef>> = OnceLock::new();

fn mate_refs() -> &'static Vec<MateRef> {
    MATE_REFS.get_or_init(|| {
        let Ok(atlas) = PortraitAtlas::parse(HERO_ATLAS_BYTES) else {
            return vec![];
        };
        let Ok(meta) = serde_json::from_slice::<MetaMatrix>(META_MATRIX_BYTES) else {
            return vec![];
        };
        let mut out = Vec::new();
        for short in MIDWAY_HERO_POOL {
            let npc = format!("npc_dota_hero_{short}");
            let Some(h) = meta.heroes.iter().find(|h| h.npc == npc) else {
                continue;
            };
            let Some(jpg) = atlas.get(h.id) else {
                continue;
            };
            let Some((iw, ih, rgb)) = decode_jpeg_rgb(jpg) else {
                continue;
            };
            if iw == 0 || ih == 0 || rgb.len() < iw * ih * 3 {
                continue;
            }
            let mut v = Vec::new();
            for z in 0..5 {
                let z = 1.0 + 0.08 * z as f64;
                for dx in -3..=3 {
                    for dy in -3..=3 {
                        let f = mgrid(&|u, w| {
                            let (x, y) = (
                                0.5 + (u - 0.5) / z + dx as f64 * 0.03,
                                0.5 + (w - 0.5) / z + dy as f64 * 0.03,
                            );
                            if !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
                                return None;
                            }
                            let ix = ((x * iw as f64) as usize).min(iw - 1);
                            let iy = ((y * ih as f64) as usize).min(ih - 1);
                            let o = (iy * iw + ix) * 3;
                            Some((rgb[o] as f32, rgb[o + 1] as f32, rgb[o + 2] as f32))
                        });
                        v.extend(f);
                    }
                }
            }
            out.push((npc, v));
        }
        out
    })
}

/// Detect top-left teammates from the full 16:9 shot.
pub fn scan_mates(s: &Shot) -> Vec<String> {
    let k = s.h as f64 / 2160.0;
    let refs = mate_refs();
    let mut out = Vec::new();
    for x0 in MATE_X {
        let Some(f) = mgrid(&|u, v| {
            Some(s.px(
                ((x0 + u * MATE_W) * k) as i32,
                ((21.0 + v * MATE_H) * k) as i32,
            ))
        }) else {
            continue;
        };
        if f[f.len() - 1] < 10.0 {
            continue;
        }
        let n = f.len() - 1;
        let mut d: Vec<(f32, &str)> = refs
            .iter()
            .map(|(npc, v)| {
                let best = v
                    .iter()
                    .map(|g| l1_dist(&f[..n], &g[..n]))
                    .fold(f32::MAX, f32::min);
                (best, npc.as_str())
            })
            .collect();
        d.sort_by(|a, b| a.0.total_cmp(&b.0));
        if d.len() > 1 && d[0].0 < 0.42 && d[1].0 - d[0].0 > 0.12 {
            out.push(d[0].1.to_string());
        }
    }
    out
}

/// Detect red hearts (lives remaining) under player portrait at top-left.
/// Handles standard 3-heart (`[389, 422, 455]`), Asmodeal-reduced 2-heart (`[405.5, 438.5]`),
/// and +1 max-life perk 4-heart (`[372.5, 405.5, 438.5, 471.5]`) centered layouts.
pub fn scan_lives(s: &Shot) -> Option<i32> {
    let k = s.h as f64 / 2160.0;
    let sample = |x: f64| -> (f64, f64) {
        let (mut r, mut o, mut c) = (0.0_f64, 0.0_f64, 0.0_f64);
        for dy in -6..=6 {
            for dx in -6..=6 {
                let (a, g, b) = s.px(((x + dx as f64) * k) as i32, ((139.0 + dy as f64) * k) as i32);
                r += a as f64;
                o += ((g + b) / 2.0) as f64;
                c += 1.0;
            }
        }
        (r / c, o / c)
    };
    let is_full = |(r, o): (f64, f64)| r > 110.0 && r > o * 1.9;
    let is_empty = |(r, o): (f64, f64)| r < 75.0 && o < 60.0;

    let s372 = sample(372.5);
    let s389 = sample(389.0);
    let s405 = sample(405.5);
    let s422 = sample(422.0);
    let s438 = sample(438.5);
    let s455 = sample(455.0);
    let s471 = sample(471.5);

    // Peak detector for even-count centered layouts (2-heart & 4-heart), whose heart centers sit at
    // half-pitch offsets (372.5, 405.5, 438.5, 471.5) strictly redder than odd-layout neighbors.
    let peak_over = |mid: (f64, f64), left: (f64, f64), right: (f64, f64)| {
        let m_diff = mid.0 - mid.1;
        let l_diff = left.0 - left.1;
        let r_diff = right.0 - right.1;
        mid.0 > 135.0 && mid.0 > mid.1 * 2.4 && m_diff > l_diff + 15.0 && m_diff > r_diff + 15.0
    };

    // 4-heart layout (`+1 max life` perk unlocked): outer hearts at 372.5 / 471.5 are active
    let s356 = sample(356.0);
    let s488 = sample(488.0);
    let has_4_hearts = peak_over(s372, s356, s389) || peak_over(s471, s455, s488);
    if has_4_hearts {
        let mut n = 0;
        let mut seen = 0;
        for st in [s372, s405, s438, s471] {
            if is_full(st) {
                n += 1;
                seen += 1;
            } else if is_empty(st) {
                seen += 1;
            }
        }
        if seen == 4 {
            return Some(n);
        }
    }

    if peak_over(s405, s389, s422) || peak_over(s438, s422, s455) {
        let mut n = 0;
        let mut seen = 0;
        for st in [s405, s438] {
            if is_full(st) {
                n += 1;
                seen += 1;
            } else if is_empty(st) {
                seen += 1;
            }
        }
        return if seen == 2 { Some(n) } else { None };
    }

    let mut n = 0;
    let mut seen = 0;
    for st in [s389, s422, s455] {
        if is_full(st) {
            n += 1;
            seen += 1;
        } else if is_empty(st) {
            seen += 1;
        }
    }
    if seen == 3 {
        Some(n)
    } else {
        None
    }
}

/// Dual-source fallback: detect 3 or 4 large heart icons inside the bottom-right shop `LIVES` / `生命`
/// card (`y ≈ 0.720`, centered around `right_cx = 0.737` in 3-col or `0.8155` in 4-col shop).
/// Used when top-left HUD `scan_lives` is occluded or unavailable on non-16:9 screens.
pub fn scan_shop_life_hearts(s: &Shot, four_cols: bool) -> Option<i32> {
    if s.w <= 0 || s.h <= 0 {
        return None;
    }
    let right_cx = if four_cols { 0.8155 } else { 0.7374 };
    let cy = (0.720 * s.h as f64) as i32;
    let rad = ((s.h as f64 / 2160.0) * 8.0).round().max(3.0) as i32;
    let sample_at = |dx_norm: f64| -> (f64, f64) {
        let cx = ((right_cx + dx_norm) * s.w as f64) as i32;
        let (mut r, mut o, mut c) = (0.0_f64, 0.0_f64, 0.0_f64);
        for dy in -rad..=rad {
            for dx in -rad..=rad {
                let (a, g, b) = s.px(cx + dx, cy + dy);
                r += a as f64;
                o += ((g + b) / 2.0) as f64;
                c += 1.0;
            }
        }
        if c <= 0.0 { (0.0, 0.0) } else { (r / c, o / c) }
    };
    let is_full = |(r, o): (f64, f64)| r > 105.0 && r > o * 1.75;
    let is_empty = |(r, o): (f64, f64)| r < 85.0 && o < 70.0;

    // Check 4-heart layout (`+1 max life` perk) if 4th outer slot at `+0.012` is clearly a filled red heart
    let extra4 = sample_at(0.012);
    if is_full(extra4) {
        let offsets4 = [-0.044, -0.025, -0.006, 0.012];
        let mut filled = 0;
        let mut seen = 0;
        for dx_norm in offsets4 {
            let st = sample_at(dx_norm);
            if is_full(st) {
                filled += 1;
                seen += 1;
            } else if is_empty(st) {
                seen += 1;
            }
        }
        if seen == 4 {
            return Some(filled);
        }
    }

    // Standard 3-heart layout: `right_cx - 0.036, -0.020, -0.004`
    let offsets3 = [-0.036, -0.020, -0.004];
    let mut filled = 0;
    let mut seen = 0;
    for dx_norm in offsets3 {
        let st = sample_at(dx_norm);
        if is_full(st) {
            filled += 1;
            seen += 1;
        } else if is_empty(st) {
            seen += 1;
        }
    }
    if seen == 3 {
        Some(filled)
    } else {
        None
    }
}

/// Detect pinned shop columns and pinned right-side augment slot by their bright violet pin fill
/// (1:1 ported from `midway-of-madness-cn/src/app/src/pins.rs`, extended for both EN & ZH OCR lines).
pub fn scan_shop_pins(s: &Shot, ls: &[Line]) -> Vec<Pin> {
    if s.w <= 0 || s.h <= 0 {
        return Vec::new();
    }
    let (w, h) = (s.w as f64, s.h as f64);
    let need = (150.0 * (h / 1125.0).powi(2)).max(20.0) as i32;
    let violet = |x0: f64, x1: f64, y0: f64, y1: f64| {
        let mut n = 0;
        let ys = ((y0 * h) as i32).clamp(0, s.h - 1);
        let ye = ((y1 * h) as i32).clamp(0, s.h - 1);
        let xs = ((x0 * w) as i32).clamp(0, s.w - 1);
        let xe = ((x1 * w) as i32).clamp(0, s.w - 1);
        for y in ys..=ye {
            for x in xs..=xe {
                let (r, g, b) = s.px(x, y);
                if b >= 140.0 && b - r >= 45.0 && b - g >= 60.0 {
                    n += 1;
                }
            }
        }
        n
    };
    let mut v = Vec::new();
    let ar = (w / h) / (16.0 / 9.0);
    let ar = if ar > 0.2 { ar } else { 1.0 };
    for l in ls {
        let n = norm(&l.s);
        let raw_t = l.raw.trim();
        let is_total = n.starts_with("total")
            || raw_t.starts_with("总计")
            || raw_t.starts_with("總計")
            || raw_t.starts_with("合计");
        let is_augments = n == "augments"
            || raw_t == "强化"
            || raw_t == "強化"
            || raw_t == "附魔";
        if is_total && l.y > 0.19 && l.y < 0.26 {
            let (cx, cy) = (l.x + l.w / 2.0, l.y + l.h / 2.0 - 0.0958);
            v.push(Pin {
                x: cx,
                on: violet(cx - 0.025 / ar, cx + 0.025 / ar, cy - 0.02, cy + 0.02) >= need,
                aug: false,
            });
        } else if is_augments && l.y < 0.20 {
            let x = l.x + l.w;
            let cy = l.y + l.h / 2.0;
            v.push(Pin {
                x,
                on: violet(x, x + 0.0197 / ar, cy - 0.02, cy + 0.02) >= need,
                aug: true,
            });
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_souv_fps_and_item_fps_load_cleanly() {
        assert_eq!(souv_refs().len(), 186);
        assert!(item_fps().len() >= 190);
        assert_eq!(mate_refs().len(), 31);
    }

    #[test]
    fn hud_buff_aura_scanner_rejects_flat_and_owned_and_detects_ally_assault() {
        // 1. Blank dark frame produces zero false positives
        let blank = Shot {
            w: 1920,
            h: 1080,
            bgra: vec![18u8; 1920 * 1080 * 4],
        };
        assert!(scan_hud_buff_auras(&blank, &[]).is_empty());

        // 2. Composite real Assault Cuirass icon onto HUD buff strip row 0 -> detected as "armor"
        let atlas = PortraitAtlas::parse(ITEM_ATLAS_BYTES).expect("item atlas");
        let db = MidwayDb::from_json(MIDWAY_DATA_BYTES).expect("midway db");
        let assault_icon_id = db.item("item_assault").expect("assault item").icon_id;
        let jpg = atlas.get(assault_icon_id).expect("assault jpeg");
        let (iw, ih, irgb) = decode_jpeg_rgb(jpg).expect("decode assault jpeg");

        let mut shot = blank.clone();
        let icon_d = (0.0225 * 1080.0f64).round() as usize;
        let cx = (0.385 * 1920.0f64).round() as usize;
        let cy = (0.795 * 1080.0f64).round() as usize;
        let x0 = cx - icon_d / 2;
        let y0 = cy - icon_d / 2;
        for dy in 0..icon_d {
            for dx in 0..icon_d {
                let sx = (dx * iw) / icon_d;
                let sy = (dy * ih) / icon_d;
                let src = (sy * iw + sx) * 3;
                let dst = ((y0 + dy) * 1920 + (x0 + dx)) * 4;
                shot.bgra[dst] = irgb[src + 2];
                shot.bgra[dst + 1] = irgb[src + 1];
                shot.bgra[dst + 2] = irgb[src];
                shot.bgra[dst + 3] = 255;
            }
        }
        let hits = scan_hud_buff_auras(&shot, &[]);
        assert!(
            hits.contains(&"armor".to_string()),
            "HUD buff scanner must detect composited Assault Cuirass as armor aura, got: {hits:?}"
        );

        // 3. If local player already owns item_assault, scanner must NOT emit "armor" as teammate aura
        let owned_hits = scan_hud_buff_auras(&shot, &["item_assault".to_string()]);
        assert!(
            !owned_hits.contains(&"armor".to_string()),
            "Own Assault Cuirass must be excluded from teammate HUD buff auras: {owned_hits:?}"
        );
    }
}
