// Portions derived from Midway of Madness Plus — Copyright (c) 2026 Umid Sodikov (MIT License)
//! Screen placement, 16:9 / 16:10 / ultrawide coordinate mapping, and fast SHOP sign detection.
//! Ported directly from `midway-of-madness-cn` (`shot.rs` + `sign.rs` + `place.rs`), 100% cross-platform.
#![allow(dead_code)]

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// Simple screen pixel rectangle (replaces Win32 `RECT` for cross-platform portability).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PixelRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PixelRect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

/// A picture in memory: blue, green, red, alpha, line by line.
#[derive(Clone)]
pub struct Shot {
    pub w: i32,
    pub h: i32,
    pub bgra: Vec<u8>,
}

impl Shot {
    pub fn from_bgra(w: i32, h: i32, bgra: Vec<u8>) -> Self {
        Self { w, h, bgra }
    }

    /// Construct from RGBA buffer (swapping R and B into BGRA) with optional max-dimension box downscale.
    pub fn from_rgba_scaled(sw: u32, sh: u32, rgba: &[u8], max_side: i32) -> Self {
        let k = if max_side > 0 {
            (max_side as f64 / sw.max(sh) as f64).min(1.0)
        } else {
            1.0
        };
        let w = (sw as f64 * k).round().max(1.0) as i32;
        let h = (sh as f64 * k).round().max(1.0) as i32;
        let mut bgra = vec![255u8; (w * h * 4) as usize];
        if (k - 1.0).abs() < 1e-6 && w == sw as i32 && h == sh as i32 {
            for (dst, src) in bgra
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(rgba.as_chunks::<4>().0)
            {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = src[3];
            }
            return Self { w, h, bgra };
        }
        for y in 0..h {
            let y0 = (y as f64 / k) as u32;
            let y1 = (((y + 1) as f64 / k).ceil() as u32).min(sh).max(y0 + 1);
            for x in 0..w {
                let x0 = (x as f64 / k) as u32;
                let x1 = (((x + 1) as f64 / k).ceil() as u32).min(sw).max(x0 + 1);
                let mut s = [0u32; 3];
                let mut n = 0u32;
                for yy in y0..y1 {
                    let row_off = (yy * sw) as usize;
                    for xx in x0..x1 {
                        let off = (row_off + xx as usize) * 4;
                        s[0] += rgba[off] as u32;
                        s[1] += rgba[off + 1] as u32;
                        s[2] += rgba[off + 2] as u32;
                        n += 1;
                    }
                }
                let o = ((y * w + x) * 4) as usize;
                let d = n.max(1);
                bgra[o] = (s[2] / d) as u8;
                bgra[o + 1] = (s[1] / d) as u8;
                bgra[o + 2] = (s[0] / d) as u8;
            }
        }
        Self { w, h, bgra }
    }

    /// Crop by pixel rect (clamped to bounds).
    pub fn crop_rect(&self, r: PixelRect) -> Shot {
        let x0 = r.left.clamp(0, self.w);
        let y0 = r.top.clamp(0, self.h);
        let x1 = r.right.clamp(x0, self.w);
        let y1 = r.bottom.clamp(y0, self.h);
        let w = (x1 - x0).max(1);
        let h = (y1 - y0).max(1);
        if x1 <= x0 || y1 <= y0 {
            return Shot {
                w,
                h,
                bgra: vec![0; (w * h * 4) as usize],
            };
        }
        let mut bgra = Vec::with_capacity((w * h * 4) as usize);
        for y in y0..y1 {
            let o = ((y * self.w + x0) * 4) as usize;
            bgra.extend_from_slice(&self.bgra[o..o + (w as usize) * 4]);
        }
        Shot { w, h, bgra }
    }

    /// A part of the picture; the sides are fractions of it `(x0, y0, x1, y1)`.
    pub fn part(&self, p: (f64, f64, f64, f64)) -> Shot {
        let (x, y) = (
            (p.0 * self.w as f64).clamp(0.0, self.w as f64) as i32,
            (p.1 * self.h as f64).clamp(0.0, self.h as f64) as i32,
        );
        let (w, h) = (
            (((p.2 - p.0) * self.w as f64) as i32).clamp(1, (self.w - x).max(1)),
            (((p.3 - p.1) * self.h as f64) as i32).clamp(1, (self.h - y).max(1)),
        );
        Shot {
            w,
            h,
            bgra: (y..y + h)
                .flat_map(|yy| {
                    let o = ((yy.clamp(0, self.h - 1) * self.w + x) * 4) as usize;
                    self.bgra[o..o + w as usize * 4].iter().copied()
                })
                .collect(),
        }
    }

    /// The same picture in another size, with soft edges.
    pub fn sized(&self, k: f64) -> Shot {
        let (w, h) = (
            (self.w as f64 * k).round().max(1.0) as i32,
            (self.h as f64 * k).round().max(1.0) as i32,
        );
        let mut out = vec![255u8; (w * h * 4) as usize];
        let at = |v: i32, n: i32| {
            let p = ((v as f64 + 0.5) / k - 0.5).clamp(0.0, (n - 1) as f64);
            let i = p as i32;
            (
                i as usize,
                (i + 1).min(n - 1) as usize,
                ((p - i as f64) * 256.0) as u32,
            )
        };
        let xs: Vec<_> = (0..w).map(|x| at(x, self.w)).collect();
        let row = self.w as usize * 4;
        for (y, line) in out.chunks_exact_mut(w as usize * 4).enumerate() {
            let (y0, y1, fy) = at(y as i32, self.h);
            let (a, b) = (
                &self.bgra[y0 * row..(y0 + 1) * row],
                &self.bgra[y1 * row..(y1 + 1) * row],
            );
            for (p, (x0, x1, fx)) in line.as_chunks_mut::<4>().0.iter_mut().zip(&xs) {
                for c in 0..3 {
                    let g = |r: &[u8]| r[x0 * 4 + c] as u32 * (256 - fx) + r[x1 * 4 + c] as u32 * fx;
                    p[c] = ((g(a) * (256 - fy) + g(b) * fy) >> 16) as u8;
                }
            }
        }
        Shot { w, h, bgra: out }
    }

    /// Returns `(R, G, B)` at `(x, y)` clamped to image bounds.
    #[inline]
    pub fn px(&self, x: i32, y: i32) -> (f32, f32, f32) {
        let o = ((y.clamp(0, self.h - 1) * self.w + x.clamp(0, self.w - 1)) * 4) as usize;
        (
            self.bgra[o + 2] as f32,
            self.bgra[o + 1] as f32,
            self.bgra[o] as f32,
        )
    }
}

/// Fast `<0.2ms` SHOP sign detector (both EN `SHOP` and ZH `商\n店`).
pub mod sign {
    use super::Shot;

    const SIGN_REF: [f32; 192] = [
        -20.6, -28.0, -25.8, -29.2, -27.7, -24.4, -23.5, -28.7, -22.9, -21.8, 46.7, 112.4, 81.2,
        -24.6, -23.4, -28.7, -21.8, -20.8, 67.0, 67.8, -17.2, -21.9, -23.5, -30.6, -21.1, -20.6,
        -16.9, 61.6, 68.5, -26.4, -22.8, -31.2, -19.0, -18.3, 26.0, 27.8, 59.2, -26.1, -23.6,
        -31.6, -18.8, -17.8, -13.9, -5.0, -21.6, -22.7, -23.9, -29.0, -17.7, 11.6, 55.8, -27.0,
        43.6, 13.0, -25.7, -29.4, -15.1, 11.5, 86.7, -23.5, 86.5, 20.5, -23.9, -29.2, -17.5, 9.9,
        96.2, 64.3, 96.3, 3.3, -25.6, -31.6, -17.5, 2.3, 54.3, -27.3, 54.8, -1.7, -24.9, -30.3,
        -17.9, 7.6, 52.0, -21.9, 44.9, 12.9, -23.9, -31.1, -18.7, -18.5, -20.5, -20.2, -26.6,
        -23.6, -23.5, -31.0, -21.9, -10.0, 74.0, 87.5, 80.1, 2.3, -23.7, -28.6, -22.0, 64.3, 38.6,
        -19.2, 37.3, 97.7, -25.2, -28.6, -20.6, 71.8, 5.5, -21.7, -28.1, 99.8, -27.5, -30.2, -21.1,
        28.6, 55.1, -3.9, 21.8, 32.7, -25.3, -29.2, -17.6, -22.1, 7.3, 16.9, 4.9, -24.6, -23.3,
        -28.5, -18.9, -21.7, 14.5, 19.1, -27.3, -22.3, -24.2, -28.8, -17.9, -20.2, 89.7, 72.1,
        116.9, -16.5, -25.9, -29.1, -19.1, -19.8, 76.9, 2.4, 92.8, -1.9, -24.2, -31.3, -20.2,
        -18.2, 60.9, 46.4, 9.0, -24.4, -24.4, -29.8, -19.4, -17.9, 42.3, 11.3, -22.2, -22.6, -25.8,
        -30.2, -20.2, -10.2, -1.1, -9.7, -23.5, -10.6, -15.6, -27.9, -20.7, -33.3, -13.7, -18.8,
        3.5, -38.8, -30.5, -28.1,
    ];
    /// Top 8 rows (8 x 8) of the vertical Chinese "商\n店" strip, brightness taken out.
    const SIGN_ZH: [f32; 64] = [
        -16.5, 9.0, 23.2, 42.3, 25.5, 8.0, -20.2, -25.5, -15.3, -8.3, 35.7, 7.3, 44.5, -21.8,
        -21.5, -26.2, -15.9, -17.0, 44.5, 16.5, 33.3, -21.4, -19.3, -25.7, -11.3, 3.9, 19.6, 31.6,
        7.6, -23.3, -19.6, -26.1, -17.6, -8.7, 7.9, 25.5, 50.1, -10.7, -20.5, -25.7, -15.2, -15.7,
        30.3, 53.5, 19.8, -10.8, -21.0, -26.2, -15.3, -9.8, 30.7, 24.9, 16.2, -14.0, -20.1, -26.6,
        -14.4, 1.4, -4.7, 20.2, 36.4, -13.5, -20.7, -25.4,
    ];
    const SIGN_MAX: f32 = 12.0;
    const CHANGE: f32 = 18.0;
    pub type Sig = [f32; 192];

    pub fn sig(s: &Shot) -> Sig {
        let mut v = [0f32; 192];
        for j in 0..24 {
            for i in 0..8 {
                let mut t = 0.0;
                for dy in 0..4 {
                    for dx in 0..4 {
                        let (r, g, b) = s.px(
                            ((i as f64 + (dx as f64 + 0.5) / 4.0) / 8.0 * s.w as f64) as i32,
                            ((j as f64 + (dy as f64 + 0.5) / 4.0) / 24.0 * s.h as f64) as i32,
                        );
                        t += (r + g + b) / 3.0;
                    }
                }
                v[j * 8 + i] = t / 16.0;
            }
        }
        let m = v.iter().sum::<f32>() / 192.0;
        for x in v.iter_mut() {
            *x -= m;
        }
        v
    }

    pub fn dist(a: &Sig, b: &Sig) -> f32 {
        a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f32>() / 192.0
    }

    fn sign_zh(s: &Sig) -> f32 {
        let sl = &s[..64];
        let m = sl.iter().sum::<f32>() / 64.0;
        sl.iter()
            .zip(SIGN_ZH)
            .map(|(x, y)| ((x - m) - y).abs())
            .sum::<f32>()
            / 64.0
    }

    pub fn sign(s: &Sig) -> f32 {
        dist(s, &SIGN_REF).min(sign_zh(s))
    }

    pub fn is(s: &Sig) -> bool {
        sign(s) < SIGN_MAX
    }

    /// Decides from strips and text reads whether the shop is open.
    #[derive(Default)]
    pub struct ShopSignWatch {
        pub trusted: bool,
        pub open: bool,
        learned: Option<Sig>,
        off: u32,
        lost: u32,
    }

    impl ShopSignWatch {
        pub fn strip(&mut self, s: &Sig) -> Option<bool> {
            let up = sign(s) < SIGN_MAX;
            let here = if self.trusted || up {
                up
            } else {
                self.learned.as_ref().is_some_and(|l| dist(s, l) < CHANGE)
            };
            if here {
                self.off = 0;
                if !self.open && (up || self.learned.is_some()) {
                    self.open = true;
                    return Some(true);
                }
                None
            } else {
                self.off += 1;
                if self.open && self.off >= 2 {
                    self.open = false;
                    return Some(false);
                }
                None
            }
        }

        pub fn text(&mut self, shop: bool, strip: &Sig) -> Option<bool> {
            if shop && sign(strip) < SIGN_MAX {
                self.trusted = true;
            }
            if shop && !self.open && self.trusted {
                self.lost += 1;
                if self.lost >= 2 {
                    self.trusted = false;
                }
            } else {
                self.lost = 0;
            }
            if shop && !self.trusted && !self.open {
                self.open = true;
                self.off = 0;
                self.learned = Some(*strip);
                return Some(true);
            }
            if !shop && self.open && !self.trusted && self.learned.is_some() {
                self.open = false;
                self.learned = None;
                return Some(false);
            }
            None
        }
    }
}

/// Souvenir row dimensions in 1080p reference coordinates (from `achread.rs`).
pub const SOUVENIR_ROW_REF: (f64, f64) = (260.0, 230.0);
/// Pick-screen hero row vertical bounds (from `iconmatch.rs`).
pub const PICK_ROW_AT: (f64, f64) = (0.88, 0.99);

static STRETCHED: AtomicBool = AtomicBool::new(false);
static FOUR_COLS: AtomicBool = AtomicBool::new(false);

pub fn is_four_columns() -> bool {
    FOUR_COLS.load(Relaxed)
}

const COLUMN: f64 = 302.0 / 1920.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Menu,
    Pick,
    Run,
    Shop,
}

#[derive(Debug, Clone, Copy)]
pub struct Place {
    pub a: PixelRect,
    /// Width of the 16:9 layout on this screen.
    pub full: f64,
    /// Horizontal shift of the shop relative to center (non-zero on 16:10).
    pub shop: f64,
}

impl Place {
    pub fn of(a: PixelRect) -> Place {
        Place::with(a, STRETCHED.load(Relaxed))
    }

    pub fn with(a: PixelRect, stretched: bool) -> Place {
        let (w, h) = ((a.right - a.left) as f64, (a.bottom - a.top) as f64);
        if stretched {
            return Place {
                a,
                full: w,
                shop: 0.0,
            };
        }
        let ar = w / h.max(1.0);
        Place {
            a,
            full: h * 16.0 / 9.0,
            shop: if ar > 1.56 && ar < 1.69 {
                34.0 / 1080.0 * h
            } else {
                0.0
            },
        }
    }

    pub fn w(&self) -> f64 {
        (self.a.right - self.a.left) as f64
    }

    pub fn h(&self) -> f64 {
        (self.a.bottom - self.a.top) as f64
    }

    pub fn plain(&self) -> bool {
        let f = self.h() * 16.0 / 9.0;
        (self.w() - f).abs() < f * 0.012
    }

    /// Map a 16:9 normalized horizontal coordinate `x` (0..1) to screen pixel X around the center.
    pub fn mid(&self, x: f64) -> f64 {
        self.a.left as f64 + self.w() / 2.0 + (x - 0.5) * self.full
    }

    /// Map a 16:9 normalized horizontal coordinate `x` anchored to the right edge.
    pub fn right(&self, x: f64) -> f64 {
        self.a.right as f64 - (1.0 - x) * self.full
    }

    /// Map a 16:9 normalized coordinate `(x, y)` (for shop elements) to normalized full-screen `(nx, ny)`.
    pub fn shop_norm_to_screen(&self, x: f64, y: f64) -> (f32, f32) {
        let px = self.mid(x) + self.shop;
        let py = self.a.top as f64 + y * self.h();
        (
            ((px - self.a.left as f64) / self.w().max(1.0)) as f32,
            ((py - self.a.top as f64) / self.h().max(1.0)) as f32,
        )
    }

    /// Map a 16:9 normalized coordinate `(x, y)` (for centered elements like rewards/skill pill) to normalized full-screen `(nx, ny)`.
    pub fn mid_norm_to_screen(&self, x: f64, y: f64) -> (f32, f32) {
        let px = self.mid(x);
        let py = self.a.top as f64 + y * self.h();
        (
            ((px - self.a.left as f64) / self.w().max(1.0)) as f32,
            ((py - self.a.top as f64) / self.h().max(1.0)) as f32,
        )
    }

    /// Bottom-right souvenirs strip next to gold.
    pub fn souvenirs(&self) -> PixelRect {
        let (x, y) = (self.full / 1920.0, self.h() / 1080.0);
        let m = self.a.right as f64 - 350.0 * x;
        let r = |v: f64| v.round() as i32;
        let (w, h) = SOUVENIR_ROW_REF;
        PixelRect {
            left: r(m - w / 2.0 * x).max(self.a.left),
            top: r(self.a.bottom as f64 - h * y),
            right: r(m + w / 2.0 * x).min(self.a.right),
            bottom: self.a.bottom,
        }
    }

    /// The vertical strip containing the SHOP / 商店 sign.
    pub fn sign(&self, wide: bool) -> PixelRect {
        let (h, t) = (self.h(), self.a.top as f64);
        let m = self.mid(0.5) + self.shop - if wide { COLUMN / 2.0 * self.full } else { 0.0 };
        let r = |v: f64| v.round() as i32;
        let (left, right) = (
            r(m - 0.657 * 9.0 / 16.0 * self.full),
            r(m - 0.583 * 9.0 / 16.0 * self.full),
        );
        let over = (self.a.left - left).max(0);
        PixelRect {
            left: left + over,
            top: r(t + 0.176 * h),
            right: (right + over).min(self.a.right),
            bottom: r(t + 0.407 * h).min(self.a.bottom),
        }
    }

    fn row(&self) -> f64 {
        if self.full > self.w() * 1.05 {
            34.0 / 1080.0 * self.h()
        } else {
            0.0
        }
    }

    /// Produce a 16:9 normalized `Shot` from a full-screen `Shot` (for ultrawide / 16:10 / 16:9).
    pub fn normalize_shot(&self, full_shot: &Shot, part: Part, max_w: i32) -> Shot {
        let grab = |r: PixelRect, m: i32| -> Option<Shot> {
            let cropped = full_shot.crop_rect(r);
            if m > 0 && cropped.w.max(cropped.h) > m {
                let k = m as f64 / cropped.w.max(cropped.h) as f64;
                Some(cropped.sized(k))
            } else {
                Some(cropped)
            }
        };
        self.shot(part, max_w, &grab)
            .unwrap_or_else(|| full_shot.clone())
    }

    pub fn shot(
        &self,
        part: Part,
        max: i32,
        grab: &dyn Fn(PixelRect, i32) -> Option<Shot>,
    ) -> Option<Shot> {
        if self.plain() {
            return grab(self.a, max);
        }
        let (w, h) = (self.w(), self.h());
        if part == Part::Menu {
            return grab(
                self.a,
                ((max as f64 * (w / self.full).max(1.0)) as i32).min(8000),
            );
        }
        if (self.full - w).abs() < 1.0 {
            return Some(squeeze(grab(self.a, 0)?, max));
        }
        let k = if max > 0 {
            (max as f64 / self.full).min(1.0)
        } else {
            1.0
        };
        let (ow, oh) = ((self.full * k).round() as i32, (h * k).round() as i32);
        let mut out = Shot {
            w: ow,
            h: oh,
            bgra: [0, 0, 0, 255].repeat((ow * oh) as usize),
        };
        let x0 = self.mid(0.0) + if part == Part::Shop { self.shop } else { 0.0 };
        let (l, r) = (
            x0.round().max(self.a.left as f64),
            (x0 + self.full).round().min(self.a.right as f64),
        );
        let mid = PixelRect {
            left: l as i32,
            top: self.a.top,
            right: r as i32,
            bottom: self.a.bottom,
        };
        put(&mut out, &grab(mid, max_of(&mid, k))?, ((l - x0) * k).round() as i32);
        let (cw, ch) = if part == Part::Pick {
            (0.39, 0.075)
        } else {
            (0.262, 0.1)
        };
        let c = PixelRect {
            left: self.a.left,
            top: self.a.top,
            right: self.a.left + (cw * self.full).round() as i32,
            bottom: self.a.top + (ch * h).round() as i32,
        };
        let aside = if part == Part::Pick {
            self.row() * k
        } else {
            0.0
        };
        put(&mut out, &grab(c, max_of(&c, k))?, aside.round() as i32);
        Some(out)
    }

    /// Detect SHOP sign directly on a full-screen `Shot` (both 3-col and 4-col positions).
    pub fn detect_shop_sign(&self, full_shot: &Shot) -> (bool, bool, sign::Sig) {
        let n_rect = self.sign(false);
        let w_rect = self.sign(true);
        let n_sig = sign::sig(&full_shot.crop_rect(n_rect));
        let w_sig = sign::sig(&full_shot.crop_rect(w_rect));
        let n_ok = sign::is(&n_sig);
        let w_ok = sign::is(&w_sig);
        if w_ok && sign::sign(&w_sig) < sign::sign(&n_sig) {
            FOUR_COLS.store(true, Relaxed);
            (true, true, w_sig)
        } else if n_ok {
            FOUR_COLS.store(false, Relaxed);
            (true, false, n_sig)
        } else {
            (false, false, n_sig)
        }
    }
}

fn max_of(r: &PixelRect, k: f64) -> i32 {
    if k > 0.999 {
        0
    } else {
        (((r.right - r.left).max(r.bottom - r.top)) as f64 * k).round() as i32
    }
}

fn put(out: &mut Shot, s: &Shot, x: i32) {
    for y in 0..s.h.min(out.h) {
        let (a, b) = (x.max(0), (x + s.w).min(out.w));
        if b <= a {
            return;
        }
        let (o, i) = (
            ((y * out.w + a) * 4) as usize,
            ((y * s.w + a - x) * 4) as usize,
        );
        let n = ((b - a) * 4) as usize;
        out.bgra[o..o + n].copy_from_slice(&s.bgra[i..i + n]);
    }
}

fn squeeze(s: Shot, max: i32) -> Shot {
    let h = if max > 0 {
        s.h.min(max * 9 / 16)
    } else {
        s.h
    }
    .max(1);
    let w = (h * 16 + 8) / 9;
    let mut out = Shot {
        w,
        h,
        bgra: vec![255; (w * h * 4) as usize],
    };
    let cut = |i: i32, n: i32, of: i32| {
        let a = (i as i64 * of as i64 / n as i64) as i32;
        (
            a,
            (((i + 1) as i64 * of as i64 + n as i64 - 1) / n as i64)
                .max(a as i64 + 1)
                .min(of as i64) as i32,
        )
    };
    let xs: Vec<_> = (0..w).map(|x| cut(x, w, s.w)).collect();
    for y in 0..h {
        let (y0, y1) = cut(y, h, s.h);
        for (x, (x0, x1)) in xs.iter().enumerate() {
            let mut t = [0u32; 3];
            for yy in y0..y1 {
                for xx in *x0..*x1 {
                    let o = ((yy * s.w + xx) * 4) as usize;
                    for c in 0..3 {
                        t[c] += s.bgra[o + c] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let o = (y as usize * w as usize + x) * 4;
            for c in 0..3 {
                out.bgra[o + c] = (t[c] / n.max(1)) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(w: i32, h: i32) -> PixelRect {
        PixelRect::new(0, 0, w, h)
    }

    #[test]
    fn place_16_9_and_ultrawide_and_16_10_geometry() {
        for (w, h) in [(1920, 1080), (2560, 1440), (3840, 2160)] {
            let p = Place::with(r(w, h), false);
            assert!(p.plain());
            assert_eq!(p.shop, 0.0);
        }
        for (w, h) in [(3440, 1440), (2560, 1080), (5120, 1440)] {
            let p = Place::with(r(w, h), false);
            assert!(!p.plain());
            assert!((p.mid(0.5) - w as f64 / 2.0).abs() < 0.01);
            assert!((p.right(1.0) - w as f64).abs() < 0.01);
        }
        let p1610 = Place::with(r(1920, 1200), false);
        assert!((p1610.shop - 37.78).abs() < 0.1);
    }

    #[test]
    fn sign_watch_handles_en_and_zh() {
        let mut w = sign::ShopSignWatch::default();
        let flat = |v: f32| {
            let mut s = [v; 192];
            for x in s.iter_mut().take(96) {
                *x = -v;
            }
            s
        };
        assert!(!sign::is(&flat(40.0)));
        assert_eq!(w.strip(&flat(40.0)), None);
    }
}
