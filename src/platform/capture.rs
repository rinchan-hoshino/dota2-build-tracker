use crate::core::midway::data::MidwayDb;
use crate::core::midway::shop::{
    NormRect, ObservedAugment, ObservedColumn, ObservedPart, RawShopFrame,
};
use crate::core::midway::vision::{
    detect_augment_strip_tier, extract_icon_fp_rgb24, extract_shop_sign_sig, match_affix_ocr,
    match_icon_fp, match_item_name_ocr, parse_round_from_ocr, roi_sample_hash_rgb24,
    ItemIconTemplate, ShopGeometry, ShopSignWatch,
};
use crate::core::vision::{
    is_bgra_client_black_frame, scan_draft_header, top_bar_ban_rects, CaptureFallbackState,
    HeroTemplate,
};
use crate::platform::to_wide_null;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HSTRING, PCWSTR};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP, HDC, SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, GetForegroundWindow, GetWindowRect, IsIconic, PostMessageW,
    PW_RENDERFULLCONTENT, WM_APP,
};

pub const WM_APP_VISION_UPDATE: u32 = WM_APP + 111;
pub const WM_APP_MIDWAY_VISION: u32 = WM_APP + 114;

#[derive(Debug, Clone)]
pub struct VisionUpdate {
    pub dota_window_found: bool,
    pub picks: [Option<u16>; 10], // 0..5 Radiant, 5..10 Dire
    pub bans: Vec<u16>,
}

#[derive(Debug, Clone)]
pub struct MidwayVisionUpdate {
    pub dota_window_found: bool,
    pub dota_foreground: bool,
    pub dota_client_rect: Option<(i32, i32, u32, u32)>,
    pub shop_frame: Option<RawShopFrame>,
    pub teammates: Option<Vec<String>>,
    pub teammate_auras: Option<Vec<String>>,
    pub detected_round: Option<i32>,
}

/// Reusable per-thread GDI surface for single-capture-per-tick vision scanning.
/// Prefers window-scoped `PrintWindow(dota_hwnd, hdc_mem, PW_RENDERFULLCONTENT)` with 24-point
/// black-frame detection, automatically falling back to a single client-area `BitBlt` (with a
/// 20-frame cooldown after 2 consecutive black frames) when Flip Model D3D/Vulkan returns black.
/// Always slices all ROIs in-memory and strictly unselects `hbm` from `hdc_mem` before `GetDIBits`.
pub struct WindowCaptureSurface {
    hdc_mem: HDC,
    hbm: HBITMAP,
    win_w: u32,
    win_h: u32,
    client_dx: i32,
    client_dy: i32,
    bgra: Vec<u8>,
    fallback: CaptureFallbackState,
}

impl Default for WindowCaptureSurface {
    fn default() -> Self {
        Self {
            hdc_mem: HDC::default(),
            hbm: HBITMAP::default(),
            win_w: 0,
            win_h: 0,
            client_dx: 0,
            client_dy: 0,
            bgra: Vec::new(),
            fallback: CaptureFallbackState::default(),
        }
    }
}

impl Drop for WindowCaptureSurface {
    fn drop(&mut self) {
        self.release();
    }
}

impl WindowCaptureSurface {
    fn release(&mut self) {
        unsafe {
            if !self.hbm.is_invalid() {
                let _ = DeleteObject(self.hbm);
                self.hbm = HBITMAP::default();
            }
            if !self.hdc_mem.is_invalid() {
                let _ = DeleteDC(self.hdc_mem);
                self.hdc_mem = HDC::default();
            }
        }
        self.win_w = 0;
        self.win_h = 0;
    }

    fn ensure_size(&mut self, w: u32, h: u32) -> bool {
        if w == 0 || h == 0 {
            return false;
        }
        if self.win_w == w
            && self.win_h == h
            && !self.hdc_mem.is_invalid()
            && !self.hbm.is_invalid()
        {
            return true;
        }
        self.release();
        unsafe {
            let hdc_screen = GetDC(HWND::default());
            if hdc_screen.is_invalid() {
                return false;
            }
            let hdc_mem = CreateCompatibleDC(hdc_screen);
            if hdc_mem.is_invalid() {
                let _ = ReleaseDC(HWND::default(), hdc_screen);
                return false;
            }
            let hbm = CreateCompatibleBitmap(hdc_screen, w as i32, h as i32);
            let _ = ReleaseDC(HWND::default(), hdc_screen);
            if hbm.is_invalid() {
                let _ = DeleteDC(hdc_mem);
                return false;
            }
            self.hdc_mem = hdc_mem;
            self.hbm = hbm;
            self.win_w = w;
            self.win_h = h;
            self.bgra.resize((w as usize) * (h as usize) * 4, 0);
            true
        }
    }

    /// Read top-down BGRA32 pixels from `self.hbm` into `self.bgra`.
    /// Caller MUST ensure `self.hbm` is NOT currently selected into `self.hdc_mem` (MSDN requirement).
    unsafe fn read_dibits(&mut self, w: u32, h: u32) -> bool {
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let lines = GetDIBits(
            self.hdc_mem,
            self.hbm,
            0,
            h,
            Some(self.bgra.as_mut_ptr() as *mut _),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        lines > 0
    }

    /// Fallback: capture `dota_hwnd`'s client rect once from desktop screen DC via `BitBlt`.
    unsafe fn capture_client_bitblt(
        &mut self,
        client_screen_origin: POINT,
        client_w: u32,
        client_h: u32,
    ) -> bool {
        if !self.ensure_size(client_w, client_h) {
            return false;
        }
        self.client_dx = 0;
        self.client_dy = 0;

        let hdc_screen = GetDC(HWND::default());
        if hdc_screen.is_invalid() {
            return false;
        }
        let old = SelectObject(self.hdc_mem, self.hbm);
        let blt_ok = BitBlt(
            self.hdc_mem,
            0,
            0,
            client_w as i32,
            client_h as i32,
            hdc_screen,
            client_screen_origin.x,
            client_screen_origin.y,
            SRCCOPY,
        )
        .is_ok();
        SelectObject(self.hdc_mem, old);
        let _ = ReleaseDC(HWND::default(), hdc_screen);

        blt_ok && self.read_dibits(client_w, client_h)
    }

    /// Capture `hwnd`'s surface once per scan tick into the reusable BGRA scratch buffer.
    /// Tries `PrintWindow(PW_RENDERFULLCONTENT)` first (with 24-point black-frame detection) and
    /// falls back to single-frame client-area `BitBlt` if `PrintWindow` fails or returns black.
    pub fn capture_window(&mut self, hwnd: HWND, client_screen_origin: POINT) -> bool {
        unsafe {
            let mut win_rect = RECT::default();
            let mut client_rect = RECT::default();
            if GetWindowRect(hwnd, &mut win_rect).is_err()
                || GetClientRect(hwnd, &mut client_rect).is_err()
            {
                return false;
            }
            let win_w = (win_rect.right - win_rect.left).max(0) as u32;
            let win_h = (win_rect.bottom - win_rect.top).max(0) as u32;
            let client_w = (client_rect.right - client_rect.left).max(0) as u32;
            let client_h = (client_rect.bottom - client_rect.top).max(0) as u32;
            if win_w == 0 || win_h == 0 || client_w == 0 || client_h == 0 {
                return false;
            }

            if self.fallback.begin_tick(hwnd.0 as usize) {
                if self.ensure_size(win_w, win_h) {
                    self.client_dx = client_screen_origin.x - win_rect.left;
                    self.client_dy = client_screen_origin.y - win_rect.top;

                    let old = SelectObject(self.hdc_mem, self.hbm);
                    let pw_ok =
                        PrintWindow(hwnd, self.hdc_mem, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT))
                            .as_bool();
                    // Unselect bitmap from DC before GetDIBits (MSDN requirement)
                    SelectObject(self.hdc_mem, old);

                    let valid_non_black = pw_ok
                        && self.read_dibits(win_w, win_h)
                        && !is_bgra_client_black_frame(
                            &self.bgra,
                            win_w,
                            win_h,
                            self.client_dx,
                            self.client_dy,
                            client_w,
                            client_h,
                        );
                    if let Some(entered_fallback) =
                        self.fallback.record_print_window_result(valid_non_black)
                    {
                        if entered_fallback {
                            eprintln!(
                                "[fulcrum::capture] PrintWindow returned consecutive black frames; switching to single-frame client BitBlt fallback (20-frame cooldown)"
                            );
                        } else {
                            eprintln!(
                                "[fulcrum::capture] PrintWindow recovered non-black frame; resuming window-scoped capture"
                            );
                        }
                    }
                    if valid_non_black {
                        return true;
                    }
                } else {
                    let _ = self.fallback.record_print_window_result(false);
                }
            }

            self.capture_client_bitblt(client_screen_origin, client_w, client_h)
        }
    }

    /// Slice a client-area ROI `(cx, cy, w, h)` from the last captured frame into tightly packed RGB24.
    pub fn slice_client_rgb24(&self, cx: i32, cy: i32, w: u32, h: u32) -> Option<Vec<u8>> {
        if w == 0 || h == 0 || self.win_w == 0 || self.win_h == 0 {
            return None;
        }
        let wx = cx + self.client_dx;
        let wy = cy + self.client_dy;
        if wx < 0 || wy < 0 {
            return None;
        }
        let x0 = wx as u32;
        let y0 = wy as u32;
        if x0.checked_add(w)? > self.win_w || y0.checked_add(h)? > self.win_h {
            return None;
        }
        let stride = (self.win_w as usize) * 4;
        let mut rgb = Vec::with_capacity((w as usize) * (h as usize) * 3);
        for row in 0..(h as usize) {
            let row_off = ((y0 as usize) + row) * stride + (x0 as usize) * 4;
            let row_slice = &self.bgra[row_off..row_off + (w as usize) * 4];
            for px in row_slice.chunks_exact(4) {
                rgb.push(px[2]); // R
                rgb.push(px[1]); // G
                rgb.push(px[0]); // B
            }
        }
        Some(rgb)
    }
}

/// Lightweight local WinRT OCR wrapper (`Windows.Media.Ocr`) initialized lazily on the scanner thread.
/// Prefers `zh-Hans-CN` with `en-US` and user-profile fallbacks. Used ONLY on small augment strips
/// (after color pre-filtering) and mouse-occluded shop column titles.
struct WinrtOcr {
    engines: Vec<OcrEngine>,
}

impl WinrtOcr {
    fn init() -> Self {
        let mut engines = Vec::new();
        for tag in ["zh-Hans-CN", "en-US"] {
            if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(tag)) {
                if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&lang) {
                    engines.push(eng);
                }
            }
        }
        if engines.is_empty() {
            if let Ok(eng) = OcrEngine::TryCreateFromUserProfileLanguages() {
                engines.push(eng);
            }
        }
        Self { engines }
    }

    fn recognize_rgb24(&self, rgb: &[u8], w: u32, h: u32) -> Option<String> {
        if self.engines.is_empty() || w < 8 || h < 8 || rgb.len() < (w as usize) * (h as usize) * 3
        {
            return None;
        }
        // Upscale tiny ROIs 2x with nearest-neighbor so WinRT OCR reads small Chinese/English glyphs cleanly
        let (ow, oh, bgra) = if w < 220 && h < 90 {
            let sw = w * 2;
            let sh = h * 2;
            let mut out = vec![0u8; (sw as usize) * (sh as usize) * 4];
            for y in 0..sh {
                let sy = (y / 2) as usize;
                for x in 0..sw {
                    let sx = (x / 2) as usize;
                    let src = (sy * w as usize + sx) * 3;
                    let dst = (y as usize * sw as usize + x as usize) * 4;
                    out[dst] = rgb[src + 2];
                    out[dst + 1] = rgb[src + 1];
                    out[dst + 2] = rgb[src];
                    out[dst + 3] = 255;
                }
            }
            (sw, sh, out)
        } else {
            let mut out = Vec::with_capacity((w as usize) * (h as usize) * 4);
            for px in rgb.chunks_exact(3) {
                out.push(px[2]);
                out.push(px[1]);
                out.push(px[0]);
                out.push(255);
            }
            (w, h, out)
        };

        let ibuf = CryptographicBuffer::CreateFromByteArray(&bgra).ok()?;
        let bmp = SoftwareBitmap::CreateCopyFromBuffer(
            &ibuf,
            BitmapPixelFormat::Bgra8,
            ow as i32,
            oh as i32,
        )
        .ok()?;

        for eng in &self.engines {
            if let Ok(op) = eng.RecognizeAsync(&bmp) {
                if let Ok(res) = op.get() {
                    if let Ok(txt) = res.Text() {
                        let s = txt.to_string();
                        if !s.trim().is_empty() {
                            return Some(s);
                        }
                    }
                }
            }
        }
        None
    }
}

fn crop_sub_rgb24(
    rgb: &[u8],
    img_w: u32,
    img_h: u32,
    rx: u32,
    ry: u32,
    rw: u32,
    rh: u32,
) -> Option<Vec<u8>> {
    if rw == 0 || rh == 0 || rx + rw > img_w || ry + rh > img_h {
        return None;
    }
    let mut out = Vec::with_capacity((rw as usize) * (rh as usize) * 3);
    for y in ry..(ry + rh) {
        let start = ((y * img_w + rx) * 3) as usize;
        let end = start + (rw as usize) * 3;
        if end > rgb.len() {
            return None;
        }
        out.extend_from_slice(&rgb[start..end]);
    }
    Some(out)
}

/// Map a 16:9 `NormRect` inside the full client area into local coordinates within a captured ROI `(roi_x, roi_y, roi_w, roi_h)`.
fn norm_to_roi_local(
    geom: &ShopGeometry,
    r: NormRect,
    roi_x: i32,
    roi_y: i32,
    roi_w: u32,
    roi_h: u32,
) -> Option<(u32, u32, u32, u32)> {
    let (px, py, pw, ph) = geom.to_client_px(r, true);
    let lx = px - roi_x;
    let ly = py - roi_y;
    if lx < 0 || ly < 0 {
        return None;
    }
    let lx = lx as u32;
    let ly = ly as u32;
    if lx >= roi_w || ly >= roi_h {
        return None;
    }
    let lw = pw.min(roi_w - lx);
    let lh = ph.min(roi_h - ly);
    if lw < 8 || lh < 8 {
        return None;
    }
    Some((lx, ly, lw, lh))
}

/// Passive background scanner that locates a running Dota 2 window and scans its top draft header
/// (10 pick portrait slots + 10 ban strip slots) at ~2 Hz during Hero Selection (zero memory read).
pub fn spawn_vision_scanner(
    hwnd_raw: isize,
    templates: Arc<Vec<HeroTemplate>>,
    hero_selection_active: Arc<AtomicBool>,
    tx: Sender<VisionUpdate>,
) {
    std::thread::spawn(move || {
        let title_w = to_wide_null("Dota 2");
        let mut surface = WindowCaptureSurface::default();
        let mut last_found = false;
        let mut last_picks = [None; 10];
        let mut last_bans: Vec<u16> = Vec::new();
        loop {
            let interval_ms = if hero_selection_active.load(Ordering::Relaxed) {
                500 // ~2 Hz during active hero selection
            } else {
                1500
            };
            std::thread::sleep(Duration::from_millis(interval_ms));

            let dota_hwnd = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title_w.as_ptr())).ok() };
            let Some(dh) = dota_hwnd.filter(|h| !h.0.is_null()) else {
                if last_found {
                    last_found = false;
                    last_picks = [None; 10];
                    last_bans.clear();
                    let _ = tx.send(VisionUpdate {
                        dota_window_found: false,
                        picks: [None; 10],
                        bans: Vec::new(),
                    });
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_VISION_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                continue;
            };
            if unsafe { IsIconic(dh).as_bool() } {
                continue;
            }
            let mut cr = RECT::default();
            if unsafe { GetClientRect(dh, &mut cr) }.is_err() {
                continue;
            }
            let cw = (cr.right - cr.left).max(0) as u32;
            let ch = (cr.bottom - cr.top).max(0) as u32;
            if cw < 800 || ch < 450 {
                continue;
            }
            let mut origin = POINT { x: 0, y: 0 };
            unsafe {
                let _ = ClientToScreen(dh, &mut origin);
            }

            let mut detected_picks = [None; 10];
            let mut detected_bans = Vec::new();

            if !templates.is_empty() && surface.capture_window(dh, origin) {
                // Slice only the top draft header strip (y = 0..ban_bottom) from the single PrintWindow frame
                let ban_rects = top_bar_ban_rects(cw, ch);
                let header_h = (ban_rects[0].y + ban_rects[0].h + 4).min(ch);
                if let Some(header_rgb) = surface.slice_client_rgb24(0, 0, cw, header_h) {
                    let needed = (cw as usize) * (header_h as usize) * 3;
                    if header_rgb.len() == needed {
                        let scan = scan_draft_header(&header_rgb, cw, ch, &templates, 0.72);
                        detected_picks = scan.picks;
                        detected_bans = scan.bans;
                    }
                }
            }

            if !last_found || detected_picks != last_picks || detected_bans != last_bans {
                last_found = true;
                last_picks = detected_picks;
                last_bans = detected_bans.clone();
                let _ = tx.send(VisionUpdate {
                    dota_window_found: true,
                    picks: detected_picks,
                    bans: detected_bans,
                });
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_VISION_UPDATE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
    });
}

/// High-speed local-ROI scanner for Mode 2 (Midway of Madness):
/// - Sleeps at 0 CPU when `AppMode != Midway` or Dota 2 is not in foreground / minimized.
/// - Captures ONLY tiny target ROIs (vertical SHOP sign, shop core, top-left 3 teammates, bottom 6+3 inventory).
/// - Uses `roi_sample_hash_rgb24` to skip icon matching & OCR entirely in steady state.
/// - Runs local WinRT `Windows.Media.Ocr` ONLY on color-prefiltered augment strips, standalone offers, and
///   mouse-occluded column titles.
/// - Confirms teammates & teammate auras across 2 consecutive scans before emitting.
#[allow(clippy::too_many_arguments)]
pub fn spawn_midway_vision_scanner(
    hwnd_raw: isize,
    midway_db: Arc<MidwayDb>,
    item_templates: Arc<Vec<ItemIconTemplate>>,
    hero_templates: Arc<Vec<HeroTemplate>>,
    hero_id_to_npc: Arc<HashMap<u16, String>>,
    midway_active: Arc<AtomicBool>,
    shared_bag: Arc<Mutex<(Vec<String>, Instant)>>,
    shared_hero: Arc<Mutex<String>>,
    tx: Sender<MidwayVisionUpdate>,
) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let ocr = WinrtOcr::init();
        let title_w = to_wide_null("Dota 2");
        let start = Instant::now();

        let mut shop_watch = ShopSignWatch::default();
        let mut was_shop_open = false;
        let mut last_roi_hash: u64 = 0;
        let mut steady_hash_hits: u8 = 0;
        let mut last_rect: Option<(i32, i32, u32, u32)> = None;
        let mut last_fg = false;
        let mut periodic_tick: u32 = 0;
        let mut prev_mates: Vec<String> = Vec::new();
        let mut confirmed_mates: Vec<String> = Vec::new();
        let mut prev_auras: Vec<String> = Vec::new();
        let mut last_detected_round: Option<i32> = None;
        let mut surface = WindowCaptureSurface::default();

        loop {
            if !midway_active.load(Ordering::Relaxed) {
                if was_shop_open || last_fg {
                    was_shop_open = false;
                    last_fg = false;
                    shop_watch = ShopSignWatch::default();
                    last_roi_hash = 0;
                    steady_hash_hits = 0;
                    let _ = tx.send(MidwayVisionUpdate {
                        dota_window_found: false,
                        dota_foreground: false,
                        dota_client_rect: None,
                        shop_frame: Some(RawShopFrame {
                            shop_open: false,
                            ..Default::default()
                        }),
                        teammates: None,
                        teammate_auras: None,
                        detected_round: None,
                    });
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_MIDWAY_VISION,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                std::thread::sleep(Duration::from_millis(300));
                continue;
            }

            let dota_hwnd = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title_w.as_ptr())).ok() };
            let Some(dh) = dota_hwnd.filter(|h| !h.0.is_null()) else {
                if last_fg || was_shop_open || last_rect.is_some() {
                    last_fg = false;
                    was_shop_open = false;
                    last_rect = None;
                    let _ = tx.send(MidwayVisionUpdate {
                        dota_window_found: false,
                        dota_foreground: false,
                        dota_client_rect: None,
                        shop_frame: Some(RawShopFrame {
                            shop_open: false,
                            ..Default::default()
                        }),
                        teammates: None,
                        teammate_auras: None,
                        detected_round: None,
                    });
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_MIDWAY_VISION,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                std::thread::sleep(Duration::from_millis(350));
                continue;
            };

            let iconic = unsafe { IsIconic(dh).as_bool() };
            let fg = unsafe { GetForegroundWindow() };
            let is_fg = !iconic && (fg == dh || fg == HWND(hwnd_raw as *mut _));

            if !is_fg {
                if last_fg || was_shop_open {
                    last_fg = false;
                    was_shop_open = false;
                    shop_watch = ShopSignWatch::default();
                    last_roi_hash = 0;
                    steady_hash_hits = 0;
                    let _ = tx.send(MidwayVisionUpdate {
                        dota_window_found: true,
                        dota_foreground: false,
                        dota_client_rect: last_rect,
                        shop_frame: Some(RawShopFrame {
                            shop_open: false,
                            ..Default::default()
                        }),
                        teammates: None,
                        teammate_auras: None,
                        detected_round: None,
                    });
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_MIDWAY_VISION,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                std::thread::sleep(Duration::from_millis(350));
                continue;
            }

            let mut cr = RECT::default();
            if unsafe { GetClientRect(dh, &mut cr) }.is_err() {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            let cw = (cr.right - cr.left).max(0) as u32;
            let ch = (cr.bottom - cr.top).max(0) as u32;
            if cw < 800 || ch < 450 {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            let mut origin = POINT { x: 0, y: 0 };
            unsafe {
                let _ = ClientToScreen(dh, &mut origin);
            }
            let cur_rect = (origin.x, origin.y, cw, ch);
            let rect_changed = last_rect != Some(cur_rect) || !last_fg;
            last_rect = Some(cur_rect);
            last_fg = true;

            let geom = ShopGeometry::from_client(cw, ch);
            let now_ms = start.elapsed().as_millis() as u64;

            // Capture Dota 2's window surface AT MOST ONCE per tick; slice all ROIs in-memory
            let frame_captured = surface.capture_window(dh, origin);

            // 1. Ultra-fast vertical SHOP sign strips (<0.3ms in-memory slice)
            let (sx3, sy3, sw3, sh3) = geom.shop_sign_rect(false);
            let sig3 = if frame_captured {
                surface
                    .slice_client_rgb24(sx3, sy3, sw3, sh3)
                    .and_then(|rgb| extract_shop_sign_sig(&rgb, sw3, sh3))
            } else {
                None
            };
            let (sx4, sy4, sw4, sh4) = geom.shop_sign_rect(true);
            let sig4 = if frame_captured {
                surface
                    .slice_client_rgb24(sx4, sy4, sw4, sh4)
                    .and_then(|rgb| extract_shop_sign_sig(&rgb, sw4, sh4))
            } else {
                None
            };

            let shop_open = shop_watch.update(sig3.as_ref(), sig4.as_ref());
            let mut emitted_frame: Option<RawShopFrame> = None;
            let mut emitted_round: Option<i32> = None;

            // One-shot top-bar stage/round OCR when shop opens so R11 exit & R13+ thresholds stay automatic
            if frame_captured && shop_open && !was_shop_open {
                let (stx, sty, stw, sth) = geom.stage_roi();
                if let Some(st_rgb) = surface.slice_client_rgb24(stx, sty, stw, sth) {
                    if let Some(txt) = ocr.recognize_rgb24(&st_rgb, stw, sth) {
                        if let Some(r) = parse_round_from_ocr(&txt) {
                            if last_detected_round != Some(r) {
                                last_detected_round = Some(r);
                                emitted_round = Some(r);
                            }
                        }
                    }
                }
            }

            if shop_open {
                let cols = if shop_watch.four_columns { 4 } else { 3 };
                let (rx, ry, rw, rh) = geom.shop_core_roi(cols);
                if let Some(roi_rgb) =
                    frame_captured.then(|| surface.slice_client_rgb24(rx, ry, rw, rh)).flatten()
                {
                    let h = roi_sample_hash_rgb24(&roi_rgb, rw, rh);
                    if h != 0 && h == last_roi_hash && steady_hash_hits >= 2 {
                        // Steady-state locked shop: 0 icon matching & 0 OCR work!
                    } else {
                        if h != 0 && h == last_roi_hash {
                            steady_hash_hits = steady_hash_hits.saturating_add(1);
                        } else {
                            last_roi_hash = h;
                            steady_hash_hits = 1;
                        }

                        let hero_npc = shared_hero
                            .lock()
                            .ok()
                            .map(|g| g.clone())
                            .unwrap_or_default();
                        let header_rects = ShopGeometry::shop_header_rects(cols);
                        let mut columns = Vec::with_capacity(cols);

                        for (ci, &hr) in header_rects.iter().enumerate() {
                            // Fast icon template match (<0.1ms)
                            let mut col_item_id = norm_to_roi_local(&geom, hr, rx, ry, rw, rh)
                                .and_then(|(lx, ly, lw, lh)| {
                                    extract_icon_fp_rgb24(&roi_rgb, rw, rh, lx, ly, lw, lh)
                                })
                                .and_then(|(fp, mad)| match_icon_fp(&fp, mad, &item_templates))
                                .map(|m| m.item_id);

                            // Mouse-occluded header fallback: run WinRT OCR ONLY on this column's tiny title ROI
                            if col_item_id.is_none() {
                                let title_r = ShopGeometry::shop_header_title_rect(hr);
                                if let Some((tx0, ty0, tw, th)) =
                                    norm_to_roi_local(&geom, title_r, rx, ry, rw, rh)
                                {
                                    if let Some(sub) =
                                        crop_sub_rgb24(&roi_rgb, rw, rh, tx0, ty0, tw, th)
                                    {
                                        if let Some(txt) = ocr.recognize_rgb24(&sub, tw, th) {
                                            col_item_id = match_item_name_ocr(&midway_db, &txt);
                                        }
                                    }
                                }
                            }

                            let total_price = col_item_id
                                .as_deref()
                                .and_then(|id| midway_db.item(id))
                                .map(|it| it.cost)
                                .unwrap_or(0);

                            // Scan parts inside this column + color-prefiltered attached augment strips
                            let part_rects = ShopGeometry::shop_part_rects(ci, cols);
                            let mut parts = Vec::new();
                            for &pr in &part_rects {
                                let Some((lx, ly, lw, lh)) =
                                    norm_to_roi_local(&geom, pr, rx, ry, rw, rh)
                                else {
                                    continue;
                                };
                                let Some((fp, mad)) =
                                    extract_icon_fp_rgb24(&roi_rgb, rw, rh, lx, ly, lw, lh)
                                else {
                                    continue;
                                };
                                let Some(pm) = match_icon_fp(&fp, mad, &item_templates) else {
                                    continue;
                                };
                                let base_cost = midway_db
                                    .item(&pm.item_id)
                                    .map(|it| it.cost)
                                    .unwrap_or(0);

                                // <0.2ms color pre-filter before touching WinRT OCR
                                let aug_rect = ShopGeometry::part_augment_strip_rect(pr);
                                let mut augment_strip_detected = false;
                                let mut attached_aug = None;
                                if let Some((ax, ay, aw, ah)) =
                                    norm_to_roi_local(&geom, aug_rect, rx, ry, rw, rh)
                                {
                                    if let Some(est_tier) = detect_augment_strip_tier(
                                        &roi_rgb, rw, rh, ax, ay, aw, ah,
                                    ) {
                                        augment_strip_detected = true;
                                        if let Some(sub) =
                                            crop_sub_rgb24(&roi_rgb, rw, rh, ax, ay, aw, ah)
                                        {
                                            if let Some(txt) = ocr.recognize_rgb24(&sub, aw, ah) {
                                                if let Some((affix_id, tier, has_penalty)) =
                                                    match_affix_ocr(
                                                        &midway_db,
                                                        &txt,
                                                        &hero_npc,
                                                        est_tier,
                                                    )
                                                {
                                                    let prem = crate::core::midway::augment::AUG_PREMIUM
                                                        [(tier as usize).min(4)];
                                                    attached_aug = Some(ObservedAugment {
                                                        affix_id,
                                                        tier,
                                                        has_penalty,
                                                        price: base_cost + prem,
                                                        rect: aug_rect,
                                                    });
                                                }
                                            }
                                        }
                                    }
                                }

                                let part_price = attached_aug
                                    .as_ref()
                                    .map(|a| a.price)
                                    .unwrap_or(base_cost);
                                parts.push(ObservedPart {
                                    item_id: pm.item_id,
                                    price: part_price,
                                    owned: false,
                                    rect: pr,
                                    augment_strip_detected,
                                    augment: attached_aug,
                                });
                            }

                            columns.push(ObservedColumn {
                                slot_index: ci,
                                item_id: col_item_id,
                                total_price,
                                pinned: false,
                                header_rect: hr,
                                parts,
                            });
                        }

                        // Right-side standalone AUGMENTS offers (color pre-filtered before WinRT OCR)
                        let mut standalone_augments = Vec::new();
                        let mut pending_standalone_ocr = false;
                        for &ar in &ShopGeometry::standalone_augment_rects(cols) {
                            let Some((ax, ay, aw, ah)) =
                                norm_to_roi_local(&geom, ar, rx, ry, rw, rh)
                            else {
                                continue;
                            };
                            if let Some(est_tier) =
                                detect_augment_strip_tier(&roi_rgb, rw, rh, ax, ay, aw, ah)
                            {
                                let mut matched = false;
                                if let Some(sub) = crop_sub_rgb24(&roi_rgb, rw, rh, ax, ay, aw, ah)
                                {
                                    if let Some(txt) = ocr.recognize_rgb24(&sub, aw, ah) {
                                        if let Some((affix_id, tier, has_penalty)) =
                                            match_affix_ocr(&midway_db, &txt, &hero_npc, est_tier)
                                        {
                                            let prem = crate::core::midway::augment::AUG_PREMIUM
                                                [(tier as usize).min(4)];
                                            standalone_augments.push(ObservedAugment {
                                                affix_id,
                                                tier,
                                                has_penalty,
                                                price: (prem * 2).max(500),
                                                rect: ar,
                                            });
                                            matched = true;
                                        }
                                    }
                                }
                                if !matched {
                                    pending_standalone_ocr = true;
                                }
                            }
                        }

                        emitted_frame = Some(RawShopFrame {
                            shop_open: true,
                            expected_columns: cols,
                            columns,
                            standalone_augments,
                            pending_standalone_ocr,
                            reroll_cost: Some(100),
                            reroll_free_left: 0,
                            reroll_rect: Some(ShopGeometry::reroll_button_rect()),
                            timestamp_ms: now_ms,
                        });
                    }
                }
                was_shop_open = true;
            } else if was_shop_open {
                was_shop_open = false;
                last_roi_hash = 0;
                steady_hash_hits = 0;
                emitted_frame = Some(RawShopFrame {
                    shop_open: false,
                    timestamp_ms: now_ms,
                    ..Default::default()
                });
            }

            // 2. Periodic teammate portraits & bottom 6+3 inventory aura scan (2-frame confirmed)
            periodic_tick = periodic_tick.wrapping_add(1);
            let mut emitted_mates: Option<Vec<String>> = None;
            let mut emitted_auras: Option<Vec<String>> = None;

            if frame_captured && !shop_open && periodic_tick % 4 == 0 {
                // Top-left 3 teammate portraits strip
                let mate_rects = geom.teammate_portrait_rects();
                let top_w = (mate_rects[2].0 + mate_rects[2].2 as i32 + 8).min(cw as i32) as u32;
                let top_h = (mate_rects[0].1 + mate_rects[0].3 as i32 + 8).min(ch as i32) as u32;
                if top_w >= 100 && top_h >= 40 {
                    if let Some(top_rgb) = surface.slice_client_rgb24(0, 0, top_w, top_h) {
                        // Reuse full client coordinate space via a thin wrapper matching top-left strip
                        let mut found = Vec::new();
                        for (mx, my, mw, mh) in mate_rects {
                            if mx < 0 || my < 0 || mx as u32 + mw > top_w || my as u32 + mh > top_h
                            {
                                continue;
                            }
                            let pr = crate::core::vision::PixelRect {
                                x: mx as u32,
                                y: my as u32,
                                w: mw,
                                h: mh,
                            };
                            if let Some(crop) = crate::core::vision::crop_rgb24(
                                &top_rgb,
                                top_w as usize,
                                top_h as usize,
                                pr,
                            ) {
                                if let Some(feat) = crate::core::vision::PortraitFeature::from_rgb24(
                                    &crop,
                                    mw as usize,
                                    mh as usize,
                                ) {
                                    if let Some((hid, _)) =
                                        crate::core::vision::match_slot(&feat, &hero_templates, 0.70)
                                    {
                                        if let Some(npc) = hero_id_to_npc.get(&hid) {
                                            if !found.contains(npc) {
                                                found.push(npc.clone());
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if !found.is_empty() && found == prev_mates && found != confirmed_mates {
                            confirmed_mates = found.clone();
                            emitted_mates = Some(found);
                        } else {
                            prev_mates = found;
                        }
                    }
                }

                // Bottom 6+3 inventory slots (teammate aura detection when clicking a teammate).
                // Guarded against GSI latency false positives: skip when our bag is empty or changed <1.5s ago,
                // require >=2 recognized non-player items, and confirm across 2 consecutive scans.
                let (my_bag, bag_age) = shared_bag
                    .lock()
                    .ok()
                    .map(|g| (g.0.clone(), g.1.elapsed()))
                    .unwrap_or_else(|| (Vec::new(), Duration::ZERO));
                if !my_bag.is_empty() && bag_age >= Duration::from_millis(1500) {
                    let inv_rects = geom.bottom_inventory_rects();
                    let min_x = inv_rects.iter().map(|r| r.0).min().unwrap_or(0).max(0);
                    let min_y = inv_rects.iter().map(|r| r.1).min().unwrap_or(0).max(0);
                    let max_x = inv_rects
                        .iter()
                        .map(|r| r.0 + r.2 as i32)
                        .max()
                        .unwrap_or(0)
                        .min(cw as i32);
                    let max_y = inv_rects
                        .iter()
                        .map(|r| r.1 + r.3 as i32)
                        .max()
                        .unwrap_or(0)
                        .min(ch as i32);
                    let bw = (max_x - min_x).max(0) as u32;
                    let bh = (max_y - min_y).max(0) as u32;
                    if bw >= 80 && bh >= 60 {
                        if let Some(bar_rgb) = surface.slice_client_rgb24(min_x, min_y, bw, bh) {
                            let mut detected = Vec::new();
                            for (ix, iy, iw, ih) in inv_rects {
                                let lx = (ix - min_x).max(0) as u32;
                                let ly = (iy - min_y).max(0) as u32;
                                if lx + iw <= bw && ly + ih <= bh {
                                    if let Some((fp, mad)) =
                                        extract_icon_fp_rgb24(&bar_rgb, bw, bh, lx, ly, iw, ih)
                                    {
                                        if let Some(m) = match_icon_fp(&fp, mad, &item_templates) {
                                            detected.push(m.item_id);
                                        }
                                    }
                                }
                            }
                            let non_mine_count = detected
                                .iter()
                                .filter(|id| !my_bag.iter().any(|b| b == *id))
                                .count();
                            let mut auras = Vec::new();
                            if non_mine_count >= 2 {
                                for id in &detected {
                                    if let Some(g) = midway_db.aura_group_of(id) {
                                        if !auras.contains(&g.key) {
                                            auras.push(g.key.clone());
                                        }
                                    }
                                }
                            }
                            if !auras.is_empty() && auras == prev_auras {
                                emitted_auras = Some(auras.clone());
                            }
                            prev_auras = auras;
                        }
                    }
                } else {
                    prev_auras.clear();
                }
            }

            if rect_changed
                || emitted_frame.is_some()
                || emitted_mates.is_some()
                || emitted_auras.is_some()
                || emitted_round.is_some()
            {
                let _ = tx.send(MidwayVisionUpdate {
                    dota_window_found: true,
                    dota_foreground: true,
                    dota_client_rect: Some(cur_rect),
                    shop_frame: emitted_frame,
                    teammates: emitted_mates,
                    teammate_auras: emitted_auras,
                    detected_round: emitted_round,
                });
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_MIDWAY_VISION,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }

            let sleep_ms = if shop_open { 55 } else { 180 };
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }
    });
}
