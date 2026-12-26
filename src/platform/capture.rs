use crate::core::rpg::catalog::RpgCatalogDb;
use crate::core::rpg::shop_solver::{ShopBoardObservation, TrioCardObservation};
use crate::core::rpg::vision_layout::{
    assemble_shop_board_from_ocr, assemble_trio_from_ocr, detect_rpg_scene, shop_board_layout,
    shop_ocr_panel_rect, trio_ocr_panel_rect, trio_popup_layout, RpgScreenScene,
};
use crate::core::vision::{
    scan_draft_header, scan_rpg_party_heroes, top_bar_ban_rects, top_bar_slot_rects, HeroTemplate,
    PixelRect, RpgIconMatcher,
};
use crate::platform::ocr::{OcrLang, OfflineOcr};
use crate::platform::to_wide_null;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, GetForegroundWindow, GetWindowRect, IsIconic, PostMessageW, WM_APP,
};

pub const WM_APP_VISION_UPDATE: u32 = WM_APP + 111;
pub const WM_APP_RPG_VISION_UPDATE: u32 = WM_APP + 114;

#[derive(Debug, Clone)]
pub struct VisionUpdate {
    pub dota_window_found: bool,
    pub picks: [Option<u16>; 10], // 0..5 Radiant, 5..10 Dire
    pub bans: Vec<u16>,
}

/// Pure passive GDI screen capture of a screen rectangle into tightly packed RGB24.
/// Zero game memory access, zero DLL injection.
pub fn capture_screen_rgb24(x: i32, y: i32, w: u32, h: u32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 {
        return None;
    }
    unsafe {
        let hdc_screen = GetDC(HWND::default());
        if hdc_screen.is_invalid() {
            return None;
        }
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let hbm = CreateCompatibleBitmap(hdc_screen, w as i32, h as i32);
        let old = SelectObject(hdc_mem, hbm);

        let ok = BitBlt(
            hdc_mem,
            0,
            0,
            w as i32,
            h as i32,
            hdc_screen,
            x,
            y,
            SRCCOPY,
        )
        .is_ok();

        let mut rgb = Vec::new();
        if ok {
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
            let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
            let lines = GetDIBits(
                hdc_mem,
                hbm,
                0,
                h,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            if lines > 0 {
                rgb.reserve((w as usize) * (h as usize) * 3);
                for px in bgra.chunks_exact(4) {
                    rgb.push(px[2]); // R
                    rgb.push(px[1]); // G
                    rgb.push(px[0]); // B
                }
            }
        }

        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(hdc_mem);
        let _ = ReleaseDC(HWND::default(), hdc_screen);

        if rgb.len() == (w as usize) * (h as usize) * 3 {
            Some(rgb)
        } else {
            None
        }
    }
}

/// Capture an entire window rectangle from the DWM desktop composition into a 24-bit BMP file.
pub fn save_window_bmp(hwnd: HWND, out_path: &Path) -> Result<(), String> {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut r).map_err(|e| format!("GetWindowRect failed: {e}"))?;
    }
    let w = (r.right - r.left).max(1) as u32;
    let h = (r.bottom - r.top).max(1) as u32;
    let rgb = capture_screen_rgb24(r.left, r.top, w, h)
        .ok_or_else(|| "capture_screen_rgb24 returned None".to_string())?;
    write_bmp24(out_path, w, h, &rgb)
}

pub fn write_bmp24(path: &Path, w: u32, h: u32, rgb: &[u8]) -> Result<(), String> {
    let row_stride = ((w * 3 + 3) & !3) as usize;
    let pixel_bytes = row_stride * (h as usize);
    let file_size = 54 + pixel_bytes;

    let mut out = Vec::with_capacity(file_size);
    // BITMAPFILEHEADER (14 bytes)
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    // BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes()); // bottom-up
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    let pad = row_stride - (w as usize) * 3;
    for y in (0..h as usize).rev() {
        let row = &rgb[y * (w as usize) * 3..(y + 1) * (w as usize) * 3];
        for px in row.chunks_exact(3) {
            out.push(px[2]); // B
            out.push(px[1]); // G
            out.push(px[0]); // R
        }
        for _ in 0..pad {
            out.push(0);
        }
    }
    std::fs::write(path, out).map_err(|e| format!("write bmp failed: {e}"))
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

            if !templates.is_empty() {
                // Capture only the top draft header strip (y = 0..ban_bottom) in one lightweight BitBlt
                let pick_rects = top_bar_slot_rects(cw, ch);
                let ban_rects = top_bar_ban_rects(cw, ch);
                let header_h = (ban_rects[0].y + ban_rects[0].h + 4).min(ch);
                let _ = pick_rects;
                if let Some(header_rgb) =
                    capture_screen_rgb24(origin.x, origin.y, cw, header_h)
                {
                    // Pass header_rgb with full cw x ch geometry (all slot/ban rects lie within y < header_h)
                    let padded = header_rgb;
                    let needed = (cw as usize) * (header_h as usize) * 3;
                    if padded.len() == needed {
                        // Scan pick & ban rects directly against the captured header strip
                        let scan = scan_draft_header(&padded, cw, ch, &templates, 0.72);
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

/// Immediate rescan signal woken by `Alt+R` or UI `[重扫]` button.
pub struct RpgRescanSignal {
    lock: Mutex<bool>,
    cv: Condvar,
}

impl RpgRescanSignal {
    pub fn new() -> Self {
        Self {
            lock: Mutex::new(false),
            cv: Condvar::new(),
        }
    }

    pub fn trigger(&self) {
        if let Ok(mut guard) = self.lock.lock() {
            *guard = true;
            self.cv.notify_one();
        }
    }

    /// Returns `true` if woken explicitly by `trigger()`, `false` on timeout.
    fn wait_timeout(&self, dur: Duration) -> bool {
        if let Ok(mut guard) = self.lock.lock() {
            if *guard {
                *guard = false;
                return true;
            }
            let (mut g, _) = self
                .cv
                .wait_timeout(guard, dur)
                .unwrap_or_else(|e| e.into_inner());
            let manual = *g;
            *g = false;
            return manual;
        }
        false
    }
}

impl Default for RpgRescanSignal {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone)]
pub struct RpgVisionUpdate {
    pub dota_foreground: bool,
    pub client_origin: (i32, i32),
    pub client_size: (u32, u32),
    pub scene: RpgScreenScene,
    pub shop_board: Option<ShopBoardObservation>,
    pub trio_cards: Vec<TrioCardObservation>,
    pub party_heroes: [Option<u16>; 4],
}

/// Fast FNV-1a stride hash over a panel ROI to skip redundant OCR/NCC scans when pixels are unchanged.
fn hash_roi_rgb24(frame_rgb: &[u8], fw: usize, fh: usize, rect: PixelRect) -> u64 {
    let x0 = (rect.x as usize).min(fw);
    let y0 = (rect.y as usize).min(fh);
    let x1 = ((rect.x + rect.w) as usize).min(fw);
    let y1 = ((rect.y + rect.h) as usize).min(fh);
    let mut h: u64 = 0xcbf29ce484222325;
    let step_x = ((x1.saturating_sub(x0)) / 64).max(1);
    let step_y = ((y1.saturating_sub(y0)) / 48).max(1);
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            let idx = (y * fw + x) * 3;
            if idx + 2 < frame_rgb.len() {
                // Quantize to upper 5 bits to ignore minor temporal dithering
                let r = (frame_rgb[idx] & 0xF8) as u64;
                let g = (frame_rgb[idx + 1] & 0xF8) as u64;
                let b = (frame_rgb[idx + 2] & 0xF8) as u64;
                let px = (r << 16) | (g << 8) | b;
                h ^= px;
                h = h.wrapping_mul(0x100000001b3);
            }
            x += step_x;
        }
        y += step_y;
    }
    h
}

/// Full v2.2 4-column Dark Carnival shop board observation extractor:
/// Runs exactly 2 whole-panel WinRT OCR passes (`zh-Hans-CN` raw + `en-US` invert_luma)
/// with `OcrWord.BoundingRect` spatial slotting and dynamic purple-wood segmentation.
pub fn scan_shop_board_v2(
    frame_rgb: &[u8],
    cw: u32,
    ch: u32,
    catalog: &RpgCatalogDb,
    matcher: &RpgIconMatcher,
    ocr: &OfflineOcr,
) -> ShopBoardObservation {
    let roi = shop_ocr_panel_rect(cw, ch);
    let zh_lines = ocr.recognize_lines_in_rect(frame_rgb, cw, ch, roi, OcrLang::ZhHans, false);
    let en_lines = ocr.recognize_lines_in_rect(frame_rgb, cw, ch, roi, OcrLang::EnUs, true);
    assemble_shop_board_from_ocr(frame_rgb, cw, ch, &zh_lines, &en_lines, catalog, matcher)
}

/// Full v2.2 3-pick-1 souvenir/affix popup extractor:
/// Runs exactly 1 whole-popup `zh-Hans-CN` WinRT OCR pass with 3-column spatial slotting.
pub fn scan_trio_popup_v2(
    frame_rgb: &[u8],
    cw: u32,
    ch: u32,
    catalog: &RpgCatalogDb,
    matcher: &RpgIconMatcher,
    ocr: &OfflineOcr,
) -> Vec<TrioCardObservation> {
    let roi = trio_ocr_panel_rect(cw, ch);
    let zh_lines = ocr.recognize_lines_in_rect(frame_rgb, cw, ch, roi, OcrLang::ZhHans, false);
    assemble_trio_from_ocr(frame_rgb, cw, ch, &zh_lines, catalog, matcher)
}

/// Background Mode 2 passive RPG vision scanner:
/// - Active only when `rpg_mode_active` is true;
/// - Throttled to `2 Hz` (500 ms) when Shop/Trio is visible and `0.7 Hz` (~1430 ms) during Combat;
/// - Uses panel ROI frame hashing to avoid redundant OCR/NCC on unchanged frames;
/// - Immediately wakes and bypasses cache on `rescan_signal.trigger()` (`Alt+R`);
/// - Never blocks the main UI thread and strictly uses read-only GDI `BitBlt` + local NCC + offline Windows OCR.
pub fn spawn_rpg_vision_scanner(
    hwnd_raw: isize,
    catalog: Arc<RpgCatalogDb>,
    matcher: Arc<RpgIconMatcher>,
    hero_templates: Arc<Vec<HeroTemplate>>,
    rpg_mode_active: Arc<AtomicBool>,
    rescan_signal: Arc<RpgRescanSignal>,
    tx: Sender<RpgVisionUpdate>,
) {
    std::thread::spawn(move || {
        let title_w = to_wide_null("Dota 2");
        let ocr = OfflineOcr::new();
        let mut last_scene = RpgScreenScene::Combat;
        let mut last_fg = false;
        let mut last_panel_hash: Option<u64> = None;
        let mut last_party: [Option<u16>; 4] = [None; 4];

        loop {
            let sleep_ms = match (rpg_mode_active.load(Ordering::Relaxed), last_scene) {
                (false, _) => 1430,
                (true, RpgScreenScene::Shop(_) | RpgScreenScene::TrioPopup) => 500, // 2 Hz
                (true, RpgScreenScene::Combat) => 1430,                             // ~0.7 Hz
            };
            let manual_rescan = rescan_signal.wait_timeout(Duration::from_millis(sleep_ms));
            if manual_rescan {
                last_panel_hash = None;
            }

            if !rpg_mode_active.load(Ordering::Relaxed) {
                if last_fg || last_scene != RpgScreenScene::Combat {
                    last_fg = false;
                    last_scene = RpgScreenScene::Combat;
                    last_panel_hash = None;
                    let _ = tx.send(RpgVisionUpdate {
                        dota_foreground: false,
                        client_origin: (0, 0),
                        client_size: (0, 0),
                        scene: RpgScreenScene::Combat,
                        shop_board: None,
                        trio_cards: Vec::new(),
                        party_heroes: [None; 4],
                    });
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_RPG_VISION_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                continue;
            }

            let dota_hwnd = unsafe { FindWindowW(PCWSTR::null(), PCWSTR(title_w.as_ptr())).ok() };
            let Some(dh) = dota_hwnd.filter(|h| !h.0.is_null()) else {
                if last_fg {
                    last_fg = false;
                    last_scene = RpgScreenScene::Combat;
                    last_panel_hash = None;
                    let _ = tx.send(RpgVisionUpdate {
                        dota_foreground: false,
                        client_origin: (0, 0),
                        client_size: (0, 0),
                        scene: RpgScreenScene::Combat,
                        shop_board: None,
                        trio_cards: Vec::new(),
                        party_heroes: [None; 4],
                    });
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_RPG_VISION_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                continue;
            };

            let fg_hwnd = unsafe { GetForegroundWindow() };
            let self_hwnd = HWND(hwnd_raw as *mut _);
            // Keep scanning when either Dota 2 OR Fulcrum itself is foreground (so clicking
            // the Fulcrum sidebar or `Alt+R 重扫` never hides the overlay or skips scanning).
            let is_fg =
                (fg_hwnd == dh || fg_hwnd == self_hwnd) && !unsafe { IsIconic(dh).as_bool() };
            if !is_fg {
                if last_fg {
                    last_fg = false;
                    last_scene = RpgScreenScene::Combat;
                    last_panel_hash = None;
                    let _ = tx.send(RpgVisionUpdate {
                        dota_foreground: false,
                        client_origin: (0, 0),
                        client_size: (0, 0),
                        scene: RpgScreenScene::Combat,
                        shop_board: None,
                        trio_cards: Vec::new(),
                        party_heroes: [None; 4],
                    });
                    unsafe {
                        let _ = PostMessageW(
                            HWND(hwnd_raw as *mut _),
                            WM_APP_RPG_VISION_UPDATE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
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

            let Some(frame_rgb) = capture_screen_rgb24(origin.x, origin.y, cw, ch) else {
                continue;
            };

            let party_heroes = scan_rpg_party_heroes(&frame_rgb, cw, ch, &hero_templates, 0.50);
            let party_changed = party_heroes != last_party && party_heroes.iter().any(|p| p.is_some());
            if party_changed {
                last_party = party_heroes;
            }

            let scene = detect_rpg_scene(&frame_rgb, cw, ch, &matcher);
            let prev_scene = last_scene;
            last_fg = true;
            last_scene = scene;

            // Frame-hash cache check for Shop & Trio scenes to prevent redundant OCR
            let panel_hash = match scene {
                RpgScreenScene::Shop(_) => {
                    let b = shop_board_layout(cw, ch);
                    Some(hash_roi_rgb24(&frame_rgb, cw as usize, ch as usize, b.panel_rect))
                }
                RpgScreenScene::TrioPopup => {
                    let t = trio_popup_layout(cw, ch);
                    Some(hash_roi_rgb24(&frame_rgb, cw as usize, ch as usize, t.panel_rect))
                }
                RpgScreenScene::Combat => None,
            };

            if !manual_rescan
                && !party_changed
                && scene == prev_scene
                && panel_hash.is_some()
                && panel_hash == last_panel_hash
            {
                continue;
            }
            last_panel_hash = panel_hash;

            let (shop_board, trio_cards) = match scene {
                RpgScreenScene::Combat => (None, Vec::new()),
                RpgScreenScene::Shop(_) => (
                    Some(scan_shop_board_v2(
                        &frame_rgb, cw, ch, &catalog, &matcher, &ocr,
                    )),
                    Vec::new(),
                ),
                RpgScreenScene::TrioPopup => (
                    None,
                    scan_trio_popup_v2(&frame_rgb, cw, ch, &catalog, &matcher, &ocr),
                ),
            };

            let _ = tx.send(RpgVisionUpdate {
                dota_foreground: true,
                client_origin: (origin.x, origin.y),
                client_size: (cw, ch),
                scene,
                shop_board,
                trio_cards,
                party_heroes,
            });
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_RPG_VISION_UPDATE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    });
}
