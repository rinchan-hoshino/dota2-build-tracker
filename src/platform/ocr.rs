//! Windows 10/11 native offline OCR wrapper (`Windows.Media.Ocr`) for reading
//! Dark Carnival shop card prices and fallback titles.
//! Uses dual engines (`zh-Hans-CN` for Chinese titles/items + `en-US` for clean digits/prices),
//! with safe fallback to user profile languages and zero cloud uploads or external model files.
//! Any failure or low confidence strictly returns `None` so `shop_solver` renders `?`.

use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

use crate::core::rpg::vision_layout::{OcrLineBox, OcrWordBox};
use crate::core::vision::{crop_rgb24, PixelRect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrLang {
    ZhHans,
    EnUs,
}

fn bilinear_upscale_2x_rgb24(src: &[u8], w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    let sw = w as usize;
    let sh = h as usize;
    let dw = sw * 2;
    let dh = sh * 2;
    let mut dst = vec![0u8; dw * dh * 3];
    for dy in 0..dh {
        let fy = (dy as f32 + 0.5) * 0.5 - 0.5;
        let y0 = (fy.floor().max(0.0) as usize).min(sh.saturating_sub(1));
        let y1 = (y0 + 1).min(sh.saturating_sub(1));
        let wy = (fy - y0 as f32).clamp(0.0, 1.0);
        let wy0 = 1.0 - wy;
        for dx in 0..dw {
            let fx = (dx as f32 + 0.5) * 0.5 - 0.5;
            let x0 = (fx.floor().max(0.0) as usize).min(sw.saturating_sub(1));
            let x1 = (x0 + 1).min(sw.saturating_sub(1));
            let wx = (fx - x0 as f32).clamp(0.0, 1.0);
            let wx0 = 1.0 - wx;

            let i00 = (y0 * sw + x0) * 3;
            let i10 = (y0 * sw + x1) * 3;
            let i01 = (y1 * sw + x0) * 3;
            let i11 = (y1 * sw + x1) * 3;
            let di = (dy * dw + dx) * 3;

            for c in 0..3 {
                let top = src[i00 + c] as f32 * wx0 + src[i10 + c] as f32 * wx;
                let bot = src[i01 + c] as f32 * wx0 + src[i11 + c] as f32 * wx;
                dst[di + c] = (top * wy0 + bot * wy).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    (dw as u32, dh as u32, dst)
}

fn invert_luma_rgb24(rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgb.len());
    for px in rgb.chunks_exact(3) {
        let luma = ((77u32 * px[0] as u32 + 150u32 * px[1] as u32 + 29u32 * px[2] as u32) >> 8) as u8;
        let inv = 255u8.saturating_sub(luma);
        out.push(inv);
        out.push(inv);
        out.push(inv);
    }
    out
}

pub struct OfflineOcr {
    zh_engine: Option<OcrEngine>,
    en_engine: Option<OcrEngine>,
}

fn try_create_language_engine(tags: &[&str]) -> Option<OcrEngine> {
    for &tag in tags {
        let Ok(lang) = Language::CreateLanguage(&HSTRING::from(tag)) else {
            continue;
        };
        if OcrEngine::IsLanguageSupported(&lang).unwrap_or(false) {
            if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                return Some(engine);
            }
        }
    }
    None
}

impl OfflineOcr {
    /// Initialize dual Windows native offline OCR engines (`zh-Hans-CN` + `en-US`).
    /// Gracefully falls back to default user profile languages if a language pack is missing,
    /// and never panics when Windows OCR is unavailable.
    pub fn new() -> Self {
        let zh_engine = try_create_language_engine(&["zh-Hans-CN", "zh-Hans", "zh-CN"])
            .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok());
        let en_engine = try_create_language_engine(&["en-US", "en-GB"])
            .or_else(|| {
                if zh_engine.is_none() {
                    OcrEngine::TryCreateFromUserProfileLanguages().ok()
                } else {
                    None
                }
            });
        Self {
            zh_engine,
            en_engine,
        }
    }

    pub fn is_available(&self) -> bool {
        self.zh_engine.is_some() || self.en_engine.is_some()
    }

    fn recognize_lines_with(
        engine: &OcrEngine,
        rgb: &[u8],
        w: u32,
        h: u32,
        roi_x: f32,
        roi_y: f32,
        scale: f32,
    ) -> Vec<OcrLineBox> {
        if w == 0 || h == 0 || rgb.len() < (w as usize) * (h as usize) * 3 {
            return Vec::new();
        }

        let mut bgra = Vec::with_capacity((w as usize) * (h as usize) * 4);
        for px in rgb.chunks_exact(3) {
            bgra.push(px[2]); // B
            bgra.push(px[1]); // G
            bgra.push(px[0]); // R
            bgra.push(255); // A
        }

        let Ok(writer) = DataWriter::new() else {
            return Vec::new();
        };
        if writer.WriteBytes(&bgra).is_err() {
            return Vec::new();
        }
        let Ok(ibuf) = writer.DetachBuffer() else {
            return Vec::new();
        };
        let Ok(sb) = SoftwareBitmap::CreateCopyFromBuffer(
            &ibuf,
            BitmapPixelFormat::Bgra8,
            w as i32,
            h as i32,
        ) else {
            return Vec::new();
        };
        let Ok(op) = engine.RecognizeAsync(&sb) else {
            return Vec::new();
        };
        let Ok(result) = op.get() else {
            return Vec::new();
        };
        let Ok(lines) = result.Lines() else {
            return Vec::new();
        };

        let inv_scale = 1.0 / scale.max(1.0);
        let mut out = Vec::new();
        for line in lines {
            let line_text = line.Text().map(|s| s.to_string()).unwrap_or_default();
            let mut word_boxes = Vec::new();
            let mut min_x = f32::INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut max_y = f32::NEG_INFINITY;

            if let Ok(words) = line.Words() {
                for word in words {
                    let wt = word.Text().map(|s| s.to_string()).unwrap_or_default();
                    let Ok(br) = word.BoundingRect() else {
                        continue;
                    };
                    let wx = roi_x + br.X * inv_scale;
                    let wy = roi_y + br.Y * inv_scale;
                    let ww = br.Width * inv_scale;
                    let wh = br.Height * inv_scale;
                    min_x = min_x.min(wx);
                    min_y = min_y.min(wy);
                    max_x = max_x.max(wx + ww);
                    max_y = max_y.max(wy + wh);
                    word_boxes.push(OcrWordBox {
                        text: wt,
                        x: wx,
                        y: wy,
                        w: ww,
                        h: wh,
                    });
                }
            }

            if !word_boxes.is_empty() && min_x.is_finite() {
                out.push(OcrLineBox {
                    text: line_text,
                    words: word_boxes,
                    x: min_x,
                    y: min_y,
                    w: (max_x - min_x).max(1.0),
                    h: (max_y - min_y).max(1.0),
                });
            }
        }
        out
    }

    /// Whole-panel single-call WinRT OCR with automatic 2× bilinear upscaling when `roi.w < 2000`
    /// (preventing the <36px height cliff on 1080p) and optional inverted-luminance preprocessing
    /// (`en-US` Pass 2 for crisp rightmost final prices).
    pub fn recognize_lines_in_rect(
        &self,
        frame_rgb: &[u8],
        fw: u32,
        fh: u32,
        roi: PixelRect,
        lang: OcrLang,
        invert_luma: bool,
    ) -> Vec<OcrLineBox> {
        let engine = match lang {
            OcrLang::ZhHans => self.zh_engine.as_ref().or(self.en_engine.as_ref()),
            OcrLang::EnUs => self.en_engine.as_ref().or(self.zh_engine.as_ref()),
        };
        let Some(engine) = engine else {
            return Vec::new();
        };
        let Some(cropped) = crop_rgb24(frame_rgb, fw as usize, fh as usize, roi) else {
            return Vec::new();
        };

        let (buf, w, h, scale) = if roi.w < 2000 && roi.w * 2 <= 9600 && roi.h * 2 <= 9600 {
            let (uw, uh, up) = bilinear_upscale_2x_rgb24(&cropped, roi.w, roi.h);
            (up, uw, uh, 2.0f32)
        } else {
            (cropped, roi.w, roi.h, 1.0f32)
        };

        let prepared = if invert_luma {
            invert_luma_rgb24(&buf)
        } else {
            buf
        };

        Self::recognize_lines_with(
            engine,
            &prepared,
            w,
            h,
            roi.x as f32,
            roi.y as f32,
            scale,
        )
    }
}

impl Default for OfflineOcr {
    fn default() -> Self {
        Self::new()
    }
}
