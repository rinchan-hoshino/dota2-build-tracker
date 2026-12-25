//! Windows 10/11 native offline OCR wrapper (`Windows.Media.Ocr`) for reading
//! Dark Carnival shop card prices and optional fallback titles.
//! Zero cloud uploads, zero external model files. Any failure or low confidence
//! strictly returns `None` so `shop_solver` renders `?` (`ShopAction::Uncertain`).

use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

use crate::core::rpg::vision_layout::parse_price_text;

pub struct OfflineOcr {
    engine: Option<OcrEngine>,
}

impl OfflineOcr {
    /// Initialize Windows native offline OCR engine using user profile languages.
    /// Gracefully degrades to `None` if Windows OCR is unavailable on the host.
    pub fn new() -> Self {
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok();
        Self { engine }
    }

    pub fn is_available(&self) -> bool {
        self.engine.is_some()
    }

    /// Run offline Windows OCR on a tightly packed RGB24 image buffer `(w, h)`.
    pub fn read_text_rgb24(&self, rgb: &[u8], w: u32, h: u32) -> Option<String> {
        let engine = self.engine.as_ref()?;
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

    /// Read and strictly parse a shop card price ROI. Returns `None` on failure or low confidence.
    pub fn read_price_rgb24(&self, rgb: &[u8], w: u32, h: u32) -> Option<(u32, f32)> {
        let raw = self.read_text_rgb24(rgb, w, h)?;
        parse_price_text(&raw)
    }
}

impl Default for OfflineOcr {
    fn default() -> Self {
        Self::new()
    }
}
