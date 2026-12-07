use crate::core::vision::{
    scan_draft_header, top_bar_ban_rects, top_bar_slot_rects, HeroTemplate,
};
use crate::platform::to_wide_null;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, GetWindowRect, IsIconic, PostMessageW, WM_APP,
};

pub const WM_APP_VISION_UPDATE: u32 = WM_APP + 111;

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
