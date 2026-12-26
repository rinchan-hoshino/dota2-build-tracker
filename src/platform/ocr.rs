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

use crate::core::rpg::vision_layout::{
    parse_price_text, parse_price_with_base, parse_reroll_text, parse_visual_gold,
    repair_zh_ocr_text,
};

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

    fn recognize_with(engine: &OcrEngine, rgb: &[u8], w: u32, h: u32) -> Option<String> {
        if w == 0 || h == 0 || rgb.len() < (w as usize) * (h as usize) * 3 {
            return None;
        }

        // Convert RGB24 -> premultiplied BGRA8 for Windows SoftwareBitmap
        let mut bgra = Vec::with_capacity((w as usize) * (h as usize) * 4);
        for px in rgb.chunks_exact(3) {
            bgra.push(px[2]); // B
            bgra.push(px[1]); // G
            bgra.push(px[0]); // R
            bgra.push(255);   // A
        }

        let writer = DataWriter::new().ok()?;
        writer.WriteBytes(&bgra).ok()?;
        let ibuf = writer.DetachBuffer().ok()?;

        let sb = SoftwareBitmap::CreateCopyFromBuffer(
            &ibuf,
            BitmapPixelFormat::Bgra8,
            w as i32,
            h as i32,
        )
        .ok()?;

        let op = engine.RecognizeAsync(&sb).ok()?;
        let result = op.get().ok()?;
        let text = result.Text().ok()?.to_string();
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    /// Run offline Windows OCR on a tightly packed RGB24 image buffer `(w, h)`,
    /// preferring `zh-Hans-CN` for Chinese titles and repairing split radicals.
    pub fn read_text_rgb24(&self, rgb: &[u8], w: u32, h: u32) -> Option<String> {
        let engine = self.zh_engine.as_ref().or(self.en_engine.as_ref())?;
        let raw = Self::recognize_with(engine, rgb, w, h)?;
        let repaired = repair_zh_ocr_text(&raw);
        let trimmed = repaired.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    /// Read and strictly parse a shop card price ROI.
    /// Prefers the `en-US` engine for clean digit/comma recognition, falling back to `zh-Hans-CN`.
    /// Returns `None` on failure or low confidence.
    pub fn read_price_rgb24(&self, rgb: &[u8], w: u32, h: u32) -> Option<(u32, f32)> {
        if let Some(en) = self.en_engine.as_ref() {
            if let Some(raw) = Self::recognize_with(en, rgb, w, h) {
                if let Some(parsed) = parse_price_text(&raw) {
                    return Some(parsed);
                }
            }
        }
        let zh = self.zh_engine.as_ref()?;
        let raw = Self::recognize_with(zh, rgb, w, h)?;
        parse_price_text(&raw)
    }

    /// Read both final price and optional base/original price (e.g. `450 ▲ 560` or `1,400 ▼ 1,120`).
    pub fn read_price_with_base_rgb24(
        &self,
        rgb: &[u8],
        w: u32,
        h: u32,
    ) -> Option<(u32, Option<u32>, f32)> {
        if let Some(en) = self.en_engine.as_ref() {
            if let Some(raw) = Self::recognize_with(en, rgb, w, h) {
                if let Some(parsed) = parse_price_with_base(&raw) {
                    return Some(parsed);
                }
            }
        }
        let zh = self.zh_engine.as_ref()?;
        let raw = Self::recognize_with(zh, rgb, w, h)?;
        parse_price_with_base(&raw)
    }

    /// Read bottom-center reroll button (`刷新商店免费 (1)` vs paid cost).
    pub fn read_reroll_rgb24(&self, rgb: &[u8], w: u32, h: u32) -> Option<(u8, Option<u32>)> {
        if let Some(zh) = self.zh_engine.as_ref() {
            if let Some(raw) = Self::recognize_with(zh, rgb, w, h) {
                let (free, paid) = parse_reroll_text(&raw);
                if free > 0 || paid.is_some() {
                    return Some((free, paid));
                }
            }
        }
        if let Some(en) = self.en_engine.as_ref() {
            if let Some(raw) = Self::recognize_with(en, rgb, w, h) {
                let (free, paid) = parse_reroll_text(&raw);
                if free > 0 || paid.is_some() {
                    return Some((free, paid));
                }
            }
        }
        None
    }

    /// Read bottom-center visual gold counter as GSI-disconnected read-only fallback.
    pub fn read_visual_gold_rgb24(&self, rgb: &[u8], w: u32, h: u32) -> Option<u32> {
        if let Some(en) = self.en_engine.as_ref() {
            if let Some(raw) = Self::recognize_with(en, rgb, w, h) {
                if let Some(v) = parse_visual_gold(&raw) {
                    return Some(v);
                }
            }
        }
        let zh = self.zh_engine.as_ref()?;
        let raw = Self::recognize_with(zh, rgb, w, h)?;
        parse_visual_gold(&raw)
    }
}

impl Default for OfflineOcr {
    fn default() -> Self {
        Self::new()
    }
}
