// Portions derived from Midway of Madness Plus — Copyright (c) 2026 Umid Sodikov (MIT License)
#![allow(dead_code, clippy::all)]
//! Text recognition without Windows: two small networks of PaddleOCR (Apache 2.0, see THIRD_PARTY_NOTICES.md and models/NOTICE.md), run by the `rten` library on the processor.
//! The first network marks where text stands, the second reads each piece. Pieces that look the same as a moment ago are not read again.
use crate::core::midway::mom_place::Shot;
use rten::{Model, ModelOptions, NodeId, RunOptions, ThreadPool};
use rten_tensor::{prelude::*, NdTensor};
use std::sync::{Arc, Mutex};

pub struct Piece { pub s: String, /// pixels of the picture
    pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
struct Net { m: Model, i: NodeId, o: NodeId }
impl Net {
    fn new(b: Vec<u8>) -> Result<Net, String> { let m = ModelOptions::with_all_ops().prepack_weights(true).load(b).map_err(|e| e.to_string())?; let (i, o) = (*m.input_ids().first().ok_or("no input")?, *m.output_ids().first().ok_or("no output")?); Ok(Net { m, i, o }) }
    fn run<const N: usize>(&self, x: NdTensor<f32, 4>, p: &Arc<ThreadPool>) -> Result<NdTensor<f32, N>, String> {
        let mut how = RunOptions::default(); how.thread_pool = Some(p.clone()); let r = self.m.run(vec![(self.i, x.into())], &[self.o], Some(how)).map_err(|e| e.to_string())?;
        r.into_iter().next().ok_or("no answer")?.try_into().map_err(|e| format!("{e:?}"))
    }
}
/// letters of a reader: number 0 is "nothing", the last one is the space
struct Reader { net: Net, abc: Vec<String> }
/// what a piece looked like when it was read
struct Known { w: i32, h: i32, look: Vec<u8>, s: Vec<String>, at: u64 }
pub struct Eyes { det: Net, recs: Vec<Reader>, pool: Arc<ThreadPool>, single: Vec<Arc<ThreadPool>>, known: Mutex<(u64, Vec<Known>)> }

/// the height the second network reads
const H: usize = 48;
/// a mark counts as text from this brightness on; a whole piece needs a little more on average
const MARK: f32 = 0.3; const PIECE: f32 = 0.5;
/// pieces read in one go
const BATCH: usize = 4;

impl Eyes {
    /// `recs` = readers with their letters. All of them read every piece.
    pub fn new(det: &[u8], recs: &[(&[u8], &str)]) -> Result<Eyes, String> {
        let abc = |abc: &str| { let mut v = vec![String::new()]; v.extend(abc.lines().map(String::from)); v.push(" ".into()); v };
        // half of the processor at most: Dota needs the other half
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4); let n = if n <= 4 { n } else { (n / 2).clamp(4, 8) };
        Ok(Eyes { det: Net::new(det.to_vec())?, recs: recs.iter().map(|(b, a)| Ok(Reader { net: Net::new(b.to_vec())?, abc: abc(a) })).collect::<Result<_, String>>()?, pool: Arc::new(ThreadPool::with_num_threads(n)), single: (0..n).map(|_| Arc::new(ThreadPool::with_num_threads(1))).collect(), known: Mutex::new((0, Vec::new())) })
    }
    /// The first run of a network is much slower than the ones after it, so it happens before the first shop.
    pub fn warm(&self, w: i32, h: i32, wide: i32) {
        let s = Shot { w, h, bgra: vec![40; (w * h * 4) as usize] }; let _ = self.places(&s, wide); let b = [Rect { x0: 0, y0: 0, x1: 240, y1: 24 }; BATCH];
        std::thread::scope(|t| for p in &self.single { let (s, b) = (&s, &b); t.spawn(move || for r in &self.recs { let _ = self.words(r, s, b, p); }); });
    }
    /// all text of a picture, once for every reader; `wide` = width of the smaller picture in which text is looked for
    pub fn read(&self, s: &Shot, wide: i32) -> Result<Vec<Vec<Piece>>, String> {
        let boxes = self.places(s, wide)?; let out = self.texts(s, &boxes)?;
        Ok((0..self.recs.len()).map(|r| boxes.iter().zip(&out).map(|(b, t)| (b, t[r].clone())).filter(|(_, t)| !t.is_empty()).map(|(b, s)| Piece { s, x: b.x0 as f32, y: b.y0 as f32, w: b.w() as f32, h: b.h() as f32 }).collect()).collect())
    }
    /// Same as `read`, returning `(pieces, det_ms, rec_ms, box_count)`.
    pub fn read_profiled(&self, s: &Shot, wide: i32) -> Result<(Vec<Vec<Piece>>, f64, f64, usize), String> {
        let t0 = std::time::Instant::now();
        let boxes = self.places(s, wide)?;
        let det_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let t1 = std::time::Instant::now();
        let out = self.texts(s, &boxes)?;
        let rec_ms = t1.elapsed().as_secs_f64() * 1000.0;
        let n = boxes.len();
        let res = (0..self.recs.len()).map(|r| boxes.iter().zip(&out).map(|(b, t)| (b, t[r].clone())).filter(|(_, t)| !t.is_empty()).map(|(b, s)| Piece { s, x: b.x0 as f32, y: b.y0 as f32, w: b.w() as f32, h: b.h() as f32 }).collect()).collect();
        Ok((res, det_ms, rec_ms, n))
    }
    /// what stands in one place that is known, once for every reader; `at` = left, top, right, bottom
    pub fn one(&self, s: &Shot, at: [i32; 4]) -> Result<Vec<String>, String> { let r = Rect { x0: at[0].max(0), y0: at[1].max(0), x1: at[2].min(s.w), y1: at[3].min(s.h) }; if r.w() < 3 || r.h() < 3 { return Ok(vec![]); } Ok(self.texts(s, &[r])?.remove(0)) }
    fn texts(&self, s: &Shot, boxes: &[Rect]) -> Result<Vec<Vec<String>>, String> {
        let mut k = self.known.lock().unwrap_or_else(|e| e.into_inner()); k.0 += 1; let now = k.0;
        let mut out: Vec<Option<Vec<String>>> = Vec::with_capacity(boxes.len()); let mut todo = Vec::new();
        for (i, b) in boxes.iter().enumerate() {
            let look = look(s, b); let old = k.1.iter_mut().find(|o| (o.w - b.w()).abs() <= 2 && (o.h - b.h()).abs() <= 1 && same(&o.look, &look));
            match old { Some(o) => { o.at = now; out.push(Some(o.s.clone())); } None => { out.push(None); todo.push((i, look)); } }
        }
        // pieces of about the same length together, so little is computed for nothing
        todo.sort_by_key(|(i, _)| boxes[*i].w() * 100 / boxes[*i].h().max(1));
        // every core reads its own pieces: faster than all cores on one group after the other
        let next = Mutex::new(todo.chunks(BATCH).collect::<Vec<_>>()); let new: Mutex<Vec<(usize, Vec<String>)>> = Mutex::new(Vec::new()); let bad: Mutex<Option<String>> = Mutex::new(None);
        std::thread::scope(|t| for p in self.single.iter().take(todo.len().div_ceil(BATCH)) { let (next, new, bad, boxes) = (&next, &new, &bad, &boxes); t.spawn(move || loop {
            let Some(c) = next.lock().unwrap().pop() else { break }; let b: Vec<Rect> = c.iter().map(|(i, _)| boxes[*i]).collect();
            match self.recs.iter().map(|r| self.words(r, s, &b, p)).collect::<Result<Vec<_>, _>>() { Ok(r) => new.lock().unwrap().extend(c.iter().enumerate().map(|(k, (i, _))| (*i, r.iter().map(|t| t[k].clone()).collect()))), Err(e) => { *bad.lock().unwrap() = Some(e); break } }
        }); }); if let Some(e) = bad.into_inner().unwrap() { return Err(e); }
        let new = new.into_inner().unwrap();
        for (i, t) in new { out[i] = Some(t.clone()); if let Some((_, look)) = todo.iter().find(|x| x.0 == i) { k.1.push(Known { w: boxes[i].w(), h: boxes[i].h(), look: look.clone(), s: t, at: now }); } }
        k.1.retain(|o| now - o.at < 80); let n = k.1.len(); if n > 600 { k.1.drain(..n - 600); }
        Ok(out.into_iter().map(|t| t.unwrap_or_else(|| vec![String::new(); self.recs.len()])).collect())
    }
    fn places(&self, s: &Shot, wide: i32) -> Result<Vec<Rect>, String> {
        let k = (wide as f64 / s.w as f64).min(1.0); let r32 = |v: f64| ((v / 32.0).round() as usize).max(1) * 32; let (w, h) = (r32(s.w as f64 * k), r32(s.h as f64 * k));
        let small = shrink(s, Rect { x0: 0, y0: 0, x1: s.w, y1: s.h }, w, h); let mut x = NdTensor::<f32, 4>::zeros([1, 3, h, w]); put(&small, w, h, w, x.data_mut().ok_or("shape")?);
        let p: NdTensor<f32, 4> = self.det.run(x, &self.pool)?; let [_, _, ph, pw] = p.shape(); let p = p.to_vec(); if (ph, pw) != (h, w) { return Err(format!("marks have size {pw}x{ph}")); }
        let (kx, ky) = (s.w as f32 / w as f32, s.h as f32 / h as f32); let mut seen = vec![false; w * h]; let mut out = Vec::new(); let mut st = Vec::new();
        for i in 0..w * h {
            if seen[i] || p[i] <= MARK { continue; } seen[i] = true; st.push(i); let (mut x0, mut y0, mut x1, mut y1, mut n, mut sum) = (w, h, 0, 0, 0, 0.0);
            while let Some(j) = st.pop() { let (x, y) = (j % w, j / w); x0 = x0.min(x); x1 = x1.max(x + 1); y0 = y0.min(y); y1 = y1.max(y + 1); n += 1; sum += p[j];
                for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) { for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) { let q = yy * w + xx; if !seen[q] && p[q] > MARK { seen[q] = true; st.push(q); } } } }
            let (bw, bh) = ((x1 - x0) as f32, (y1 - y0) as f32); if bw < 3.0 || bh < 3.0 || sum / (n as f32) < PIECE { continue; }
            // the marks cover only the middle of the letters
            let d = bw * bh * 1.6 / (2.0 * (bw + bh)); out.push(Rect { x0: ((x0 as f32 - d) * kx).max(0.0) as i32, y0: ((y0 as f32 - d) * ky).max(0.0) as i32, x1: ((x1 as f32 + d) * kx).ceil().min(s.w as f32) as i32, y1: ((y1 as f32 + d) * ky).ceil().min(s.h as f32) as i32 });
        }
        Ok(out)
    }
    fn words(&self, rec: &Reader, s: &Shot, b: &[Rect], pool: &Arc<ThreadPool>) -> Result<Vec<String>, String> {
        let ws: Vec<usize> = b.iter().map(|r| ((r.w() as f32 / r.h().max(1) as f32 * H as f32).ceil() as usize).clamp(16, 1600)).collect(); let w = ws.iter().max().copied().unwrap_or(16).div_ceil(32) * 32;
        let mut x = NdTensor::<f32, 4>::zeros([b.len(), 3, H, w]);
        for ((r, rw), d) in b.iter().zip(&ws).zip(x.data_mut().ok_or("shape")?.chunks_exact_mut(3 * H * w)) { put(&shrink(s, *r, *rw, H), *rw, H, w, d); }
        let p: NdTensor<f32, 3> = rec.net.run(x, pool)?; let [n, t, c] = p.shape(); if c != rec.abc.len() { return Err(format!("{c} letters, expected {}", rec.abc.len())); }
        let p = p.to_vec(); let step = w as f32 / t as f32;
        Ok((0..n).map(|i| { let mut v: Vec<(usize, f32, f32)> = Vec::new(); let mut last = 0;
            for k in 0..t { let r = &p[(i * t + k) * c..(i * t + k + 1) * c]; let (mut a, mut m) = (0, r[0]); for (j, q) in r.iter().enumerate() { if *q > m { m = *q; a = j; } } if a != last && a != 0 { v.push((a, m, k as f32 * step)); } last = a; }
            if v.is_empty() || v.iter().map(|x| x.1).sum::<f32>() / (v.len() as f32) < 0.5 { return String::new(); }
            tidy(&spaced(&v.iter().map(|x| (rec.abc[x.0].as_str(), x.2)).collect::<Vec<_>>())) }).collect())
    }
}

/// letters with the place where each was seen. An arrow between an old and a new price is no letter, but it leaves a gap between two digits.
/// In "93 / 184" the 1s are narrow, so an ordinary step looks wide next to them; the round sign behind such a count stands more than half a line's height away.
fn spaced(v: &[(&str, f32)]) -> String {
    let digit = |s: &str| s.len() == 1 && s.as_bytes()[0].is_ascii_digit(); let mut g: Vec<f32> = v.windows(2).filter(|w| digit(w[0].0) && digit(w[1].0)).map(|w| w[1].1 - w[0].1).collect(); g.sort_by(f32::total_cmp); let usual = g.get(g.len().saturating_sub(1) / 2).copied().unwrap_or(f32::MAX);
    let wide = if v.iter().any(|x| x.0 == "/") { (usual * 1.7).max(H as f32 / 2.0) } else { usual * 1.7 };
    let mut o = String::new(); for (i, (s, x)) in v.iter().enumerate() { if i > 0 && digit(s) && digit(v[i - 1].0) && g.len() > 2 && x - v[i - 1].1 > wide { o.push(' '); } o.push_str(s); } o
}
/// two prices side by side ("3,672 2,772") can come out as one word; a comma is always followed by exactly three digits
pub fn tidy(s: &str) -> String {
    let c: Vec<char> = s.trim().replace('，', ",").replace('：', ":").chars().collect(); let mut o = String::new(); let mut after = None;
    for (i, ch) in c.iter().enumerate() {
        if ch.is_ascii_digit() { if after == Some(3) { o.push(' '); after = None; } else { after = after.map(|n| n + 1); } } else if *ch == ',' && i > 0 && c[i - 1].is_ascii_digit() { after = Some(0); } else { after = None; }
        o.push(*ch);
    }
    // the coin behind a price looks like one more digit
    let b = o.as_bytes(); if let [.., x, b' ', y] = b { if x.is_ascii_digit() && y.is_ascii_digit() { o.truncate(o.len() - 2); } }
    o
}

#[derive(Clone, Copy, Debug)] struct Rect { x0: i32, y0: i32, x1: i32, y1: i32 }
impl Rect { fn w(&self) -> i32 { self.x1 - self.x0 } fn h(&self) -> i32 { self.y1 - self.y0 } }
/// a part of the picture in another size (blue, green, red); smaller = average, larger = soft edges
fn shrink(s: &Shot, r: Rect, w: usize, h: usize) -> Vec<f32> {
    // for every target row or column: the first source line and the weights from there on
    let axis = |a: i32, n: i32, m: usize, max: i32| -> Vec<(usize, Vec<f32>)> { let k = n as f32 / m as f32; let half = k.max(1.0); (0..m).map(|i| { let c = a as f32 + (i as f32 + 0.5) * k - 0.5; let (lo, hi) = ((c - half).ceil() as i32, (c + half).floor() as i32); let mut first = max; let mut ws: Vec<f32> = Vec::new();
        for p in lo..=hi { let f = (1.0 - (p as f32 - c).abs() / half).max(0.0); let q = p.clamp(0, max - 1); if ws.is_empty() { first = q; } let at = (q - first) as usize; if at < ws.len() { ws[at] += f; } else { ws.push(f); } } let t: f32 = ws.iter().sum(); ws.iter_mut().for_each(|x| *x /= t.max(1e-6)); (first as usize, ws) }).collect() };
    let (xs, ys) = (axis(r.x0, r.w(), w, s.w), axis(r.y0, r.h(), h, s.h)); let y0 = ys.first().map_or(0, |y| y.0); let y1 = ys.iter().map(|y| y.0 + y.1.len()).max().unwrap_or(0);
    let mut mid = vec![0f32; (y1 - y0) * w * 3]; for (line, y) in mid.chunks_exact_mut(w * 3).zip(y0..y1) { let src = &s.bgra[y * s.w as usize * 4..(y + 1) * s.w as usize * 4]; for (o, (x, ws)) in line.chunks_exact_mut(3).zip(&xs) { for (px, f) in src[x * 4..].chunks_exact(4).zip(ws) { for c in 0..3 { o[c] += px[c] as f32 * f; } } } }
    let mut out = vec![0f32; w * h * 3]; for (line, (y, ws)) in out.chunks_exact_mut(w * 3).zip(&ys) { for (k, f) in ws.iter().enumerate() { let m = &mid[(y - y0 + k) * w * 3..]; for (o, v) in line.iter_mut().zip(m) { *o += v * f; } } } out
}
/// one colour after the other, -1 to 1, into a picture `wide` pixels wide; what is right of it stays 0
fn put(p: &[f32], w: usize, h: usize, wide: usize, d: &mut [f32]) { for c in 0..3 { for y in 0..h { let o = &mut d[(c * h + y) * wide..]; for x in 0..w { o[x] = p[(y * w + x) * 3 + c] / 127.5 - 1.0; } } } }
/// a small grey copy, fine enough to tell a 3 from an 8
fn look(s: &Shot, r: &Rect) -> Vec<u8> { let h = 16; let w = (r.w() * 16 / r.h().max(1)).clamp(4, 400) as usize; shrink(s, *r, w, h).chunks_exact(3).map(|p| ((p[0] + p[1] * 2.0 + p[2]) / 4.0) as u8).collect() }
fn same(a: &[u8], b: &[u8]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) < 26) }

#[cfg(test)]
mod t { use super::*;
    #[test] fn two_prices_in_one_word() { assert_eq!(tidy("3,6722,772"), "3,672 2,772"); assert_eq!(tidy("TOTAL: 2,040"), "TOTAL: 2,040"); assert_eq!(tidy("1,266"), "1,266"); assert_eq!(tidy("250"), "250"); assert_eq!(tidy("1,6691"), "1,669"); assert_eq!(tidy("STAGE 2"), "STAGE 2"); }
    #[test] fn a_gap_parts_two_prices() { let v: Vec<(&str, f32)> = ["2", "5", "5", "5", "7", "8"].into_iter().zip([0.0, 24.0, 48.0, 120.0, 144.0, 168.0]).collect(); assert_eq!(spaced(&v), "255 578"); }
    #[test] fn a_count_stays_whole() { let t = |s: &'static [(&str, f32)]| tidy(&spaced(s)); assert_eq!(t(&[("9", 120.0), ("3", 128.0), (" ", 136.0), ("/", 144.0), (" ", 152.0), ("1", 160.0), ("8", 168.0), ("4", 184.0)]), "93 / 184"); assert_eq!(t(&[("2", 160.0), ("0", 176.0), (" ", 184.0), ("/", 200.0), (" ", 208.0), ("3", 216.0), ("1", 232.0), ("0", 272.0)]), "20 / 31"); }
    #[test] fn a_changed_digit_is_seen() { let mk = |on: bool| { let mut b = vec![20u8; 40 * 20 * 4]; for y in 4..16 { for x in 10..14 { let i = (y * 40 + x) * 4; b[i..i + 3].fill(230); } } if on { for x in 14..20 { let i = (9 * 40 + x) * 4; b[i..i + 3].fill(230); b[i + 160..i + 163].fill(230); } } Shot { w: 40, h: 20, bgra: b } }; let r = Rect { x0: 0, y0: 0, x1: 40, y1: 20 }; assert!(same(&look(&mk(false), &r), &look(&mk(false), &r))); assert!(!same(&look(&mk(false), &r), &look(&mk(true), &r))); }
}


// ---- DBT Disk-Loaded OcrReader (ported from linux/ocr.rs) ----

use crate::core::midway::mom::read::Line;
use crate::core::midway::mom::tongue::Tongue;
use std::path::{Path, PathBuf};

pub const DET_MODEL_FILE: &str = "PP-OCRv6_det_small.onnx";
pub const REC_MODEL_FILE: &str = "PP-OCRv6_rec_small.onnx";
pub const LETTERS_FILE: &str = "letters.txt";

/// Height of the downscaled picture used for text detection.
/// Empirically calibrated across 7 real 4K Chinese Dota 2 captures + 2 pregame captures
/// (`width = 1920, DETECT_HIGH = 608.0`: 100% zero-regression vs 2000/630, ~6.1% faster).
const DETECT_HIGH: f64 = 608.0;

fn detect_wide(w: f64, h: f64) -> i32 {
    (DETECT_HIGH * if w < h * 1.2 { 16.0 / 9.0 } else { w / h }) as i32
}

/// Check if a directory contains all 3 required offline PP-OCRv6 model files.
pub fn has_all_models(dir: &Path) -> bool {
    dir.join(DET_MODEL_FILE).is_file()
        && dir.join(REC_MODEL_FILE).is_file()
        && dir.join(LETTERS_FILE).is_file()
}

/// Resolve the offline PP-OCRv6 models directory in priority order:
/// 1. `DBT_MODELS_DIR` (or legacy `FULCRUM_MODELS_DIR`) env var
/// 2. `<exe_dir>/models`
/// 3. `%LOCALAPPDATA%\DBT\models` (falling back to legacy `%LOCALAPPDATA%\Fulcrum\models`)
pub fn resolve_models_dir() -> Option<PathBuf> {
    for var_name in ["DBT_MODELS_DIR", "FULCRUM_MODELS_DIR"] {
        if let Ok(env_dir) = std::env::var(var_name) {
            let p = PathBuf::from(env_dir.trim());
            if has_all_models(&p) {
                return Some(p);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let p = parent.join("models");
            if has_all_models(&p) {
                return Some(p);
            }
        }
    }
    if let Some(fallback) = default_local_models_dir() {
        if has_all_models(&fallback) {
            return Some(fallback);
        }
    }
    if let Some(legacy) = legacy_local_models_dir() {
        if has_all_models(&legacy) {
            return Some(legacy);
        }
    }
    None
}

/// Preferred writable destination directory for auto-downloaded models.
pub fn default_local_models_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("DBT").join("models"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join(".local")
                .join("share")
                .join("DBT")
                .join("models")
        })
    }
}

fn legacy_local_models_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Fulcrum").join("models"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(|h| {
            PathBuf::from(h)
                .join(".local")
                .join("share")
                .join("Fulcrum")
                .join("models")
        })
    }
}

/// Offline PP-OCRv6 reader backed by `rten` (100% cross-platform, zero WinRT dependency).
pub struct OcrReader {
    eyes: Arc<Eyes>,
    tongue: Option<Arc<Tongue>>,
}

impl OcrReader {
    /// Load models from `dir` (caching the loaded `Eyes` weights globally for the same path).
    pub fn load_from_dir(dir: &Path, tongue: Option<Arc<Tongue>>) -> Result<Self, String> {
        static CACHE: Mutex<Option<(PathBuf, Arc<Eyes>)>> = Mutex::new(None);
        let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let eyes = match guard.as_ref() {
            Some((cached_dir, e)) if cached_dir == dir => e.clone(),
            _ => {
                let det_bytes = std::fs::read(dir.join(DET_MODEL_FILE))
                    .map_err(|e| format!("read {DET_MODEL_FILE}: {e}"))?;
                let rec_bytes = std::fs::read(dir.join(REC_MODEL_FILE))
                    .map_err(|e| format!("read {REC_MODEL_FILE}: {e}"))?;
                let abc = std::fs::read_to_string(dir.join(LETTERS_FILE))
                    .map_err(|e| format!("read {LETTERS_FILE}: {e}"))?;
                let e = Arc::new(Eyes::new(&det_bytes, &[(&rec_bytes, &abc)])?);
                e.warm(1920, 1080, (DETECT_HIGH * 16.0 / 9.0) as i32);
                *guard = Some((dir.to_path_buf(), e.clone()));
                e
            }
        };
        Ok(Self { eyes, tongue })
    }

    /// Auto-resolve models directory and initialize `OcrReader`.
    pub fn load_auto(tongue: Option<Arc<Tongue>>) -> Result<Self, String> {
        let dir = resolve_models_dir().ok_or_else(|| {
            "PP-OCRv6 models not found (checked DBT_MODELS_DIR, <exe_dir>/models, LOCALAPPDATA/DBT/models)".to_string()
        })?;
        Self::load_from_dir(&dir, tongue)
    }

    pub fn with_tongue(&self, tongue: Option<Arc<Tongue>>) -> Self {
        Self {
            eyes: self.eyes.clone(),
            tongue,
        }
    }

    pub fn width(&self) -> i32 {
        1920
    }

    /// Run full-frame detection + recognition WITHOUT applying `Tongue` translation.
    pub fn lines_raw(&self, s: &Shot) -> Result<Vec<Line>, String> {
        let (w, h) = (s.w as f64, s.h as f64);
        let r4 = |v: f64| (v * 10000.0).round() / 10000.0;
        let line = |p: Piece| {
            let (x, y, pw, m) = (p.x as f64, p.y as f64, p.w as f64, p.h as f64);
            let side = (0.23 * m).min(pw / 4.0);
            Line {
                s: p.s,
                x: r4((x + side) / w),
                y: r4((y + 0.28 * m) / h),
                w: r4((pw - 2.0 * side) / w),
                h: r4(0.49 * m / h),
                ..Default::default()
            }
        };
        let k = if s.h > 1650 { 1.5 } else { 1.0 };
        let mut v = self
            .eyes
            .read(s, (detect_wide(w, h) as f64 * k) as i32)?
            .into_iter()
            .map(|v| v.into_iter().map(line).collect::<Vec<_>>());
        Ok(v.next().unwrap_or_default())
    }

    /// Translate raw OCR lines via configured `Tongue` when `use_tongue` is true, or keep raw English lines.
    pub fn translate_lines(&self, raw: Vec<Line>, use_tongue: bool) -> Vec<Line> {
        if use_tongue {
            match &self.tongue {
                Some(t) => t.both(raw, vec![]),
                None => raw,
            }
        } else {
            raw
        }
    }

    /// Run full-frame detection + recognition and translate via `Tongue` if configured.
    pub fn lines(&self, s: &Shot) -> Result<Vec<Line>, String> {
        let first = self.lines_raw(s)?;
        Ok(self.translate_lines(first, true))
    }

    /// Run full-frame detection + recognition with stage timing `(lines, det_ms, rec_ms, box_count)`.
    pub fn lines_profiled(&self, s: &Shot) -> Result<(Vec<Line>, f64, f64, usize), String> {
        let (w, h) = (s.w as f64, s.h as f64);
        let r4 = |v: f64| (v * 10000.0).round() / 10000.0;
        let line = |p: Piece| {
            let (x, y, pw, m) = (p.x as f64, p.y as f64, p.w as f64, p.h as f64);
            let side = (0.23 * m).min(pw / 4.0);
            Line {
                s: p.s,
                x: r4((x + side) / w),
                y: r4((y + 0.28 * m) / h),
                w: r4((pw - 2.0 * side) / w),
                h: r4(0.49 * m / h),
                ..Default::default()
            }
        };
        let k = if s.h > 1650 { 1.5 } else { 1.0 };
        let (raw, det_ms, rec_ms, n) = self
            .eyes
            .read_profiled(s, (detect_wide(w, h) as f64 * k) as i32)?;
        let mut v = raw
            .into_iter()
            .map(|v| v.into_iter().map(line).collect::<Vec<_>>());
        let first = v.next().unwrap_or_default();
        let translated = match &self.tongue {
            Some(t) => t.both(first, vec![]),
            None => first,
        };
        Ok((translated, det_ms, rec_ms, n))
    }

    fn placed(
        &self,
        s: &Shot,
        y: f64,
        x: (f64, f64),
        mid: (f64, f64),
    ) -> Option<(Line, Vec<String>)> {
        let (w, h) = (s.w as f64, s.h as f64);
        let x0 = (x.0 * w) as i32;
        let (y0, y1) = (((y + 0.0015) * h).round() as i32, ((y + 0.0075) * h).round() as i32);
        let col: Vec<f32> = (x0..(x.1 * w) as i32)
            .map(|xx| {
                (y0..=y1)
                    .map(|yy| {
                        let c = s.px(xx, yy);
                        c.0 * 0.3 + c.1 * 0.59 + c.2 * 0.11
                    })
                    .fold(0.0, f32::max)
            })
            .collect();
        let (a, b) = (
            ((mid.0 * w) as usize).saturating_sub(x0 as usize),
            ((mid.1 * w) as usize).saturating_sub(x0 as usize),
        );
        let top = col.get(a..b)?.iter().copied().fold(0.0, f32::max);
        if top < 90.0 {
            return None;
        }
        let at = a + col[a..b].iter().position(|c| *c == top)?;
        let lit = |i: &usize| col[*i] > top * 0.6;
        let gap = (0.011 * w) as usize;
        let mut l = at;
        while let Some(i) = (l.saturating_sub(gap)..l).find(lit) {
            l = i;
        }
        let mut e = at;
        while let Some(i) = (e + 1..(e + 1 + gap).min(col.len())).rev().find(lit) {
            e = i;
        }
        let side = 0.0045 * h;
        let (l, e) = (x0 as f64 + l as f64, x0 as f64 + e as f64 + 1.0);
        let t = self
            .eyes
            .one(
                s,
                [
                    (l - side) as i32,
                    ((y - 0.0045) * h).round() as i32,
                    (e + side).ceil() as i32,
                    ((y + 0.014) * h).round() as i32,
                ],
            )
            .ok()?;
        Some((
            Line {
                x: l / w,
                y,
                w: (e - l) / w,
                h: 0.009,
                ..Default::default()
            },
            t,
        ))
    }

    fn known_with_tongue(&self, at: &Line, t: &[String], use_tongue: bool) -> Option<Line> {
        let v: Vec<Line> = t
            .first()
            .filter(|s| !s.is_empty())
            .map(|s| Line {
                s: s.clone(),
                ..at.clone()
            })
            .into_iter()
            .collect();
        let v = self.translate_lines(v, use_tongue);
        v.into_iter()
            .find(|l| l.s.chars().any(char::is_alphabetic))
    }

    /// Second look at the hero's name above the bottom-center portrait.
    pub fn hero_name_line(&self, s: &Shot) -> Option<Line> {
        self.hero_name_line_with_tongue(s, true)
    }

    /// Second look at the hero's name above the bottom-center portrait with optional `Tongue` translation.
    pub fn hero_name_line_with_tongue(&self, s: &Shot, use_tongue: bool) -> Option<Line> {
        let (at, t) = self.placed(s, 0.8525, (0.27, 0.41), (0.312, 0.352))?;
        if use_tongue {
            if let Some(n) = self
                .tongue
                .as_ref()
                .filter(|k| k.lang == "zh")
                .and_then(|k| k.hero(t.first()?))
            {
                return Some(Line {
                    s: n.to_uppercase(),
                    raw: t[0].clone(),
                    ..at
                });
            }
        }
        self.known_with_tongue(&at, &t, use_tongue)
    }

    /// Second look at the stage banner at top-center ("UP NEXT: STAGE 1-2" / "接下来: ...").
    pub fn stage_line(&self, s: &Shot) -> Option<Line> {
        self.stage_line_with_tongue(s, true)
    }

    /// Second look at the stage banner at top-center with optional `Tongue` translation.
    pub fn stage_line_with_tongue(&self, s: &Shot, use_tongue: bool) -> Option<Line> {
        let (at, t) = self.placed(s, 0.0667, (0.39, 0.61), (0.465, 0.535))?;
        self.known_with_tongue(&at, &t, use_tongue)
    }
}
