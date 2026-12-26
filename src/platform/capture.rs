use crate::core::rpg::catalog::RpgCatalogDb;
use crate::core::rpg::shop_solver::{
    AffixPolarity, ComponentCardKind, ShopAugmentObs, ShopBoardObservation, ShopColumnObs,
    ShopComponentObs, ShopExtraLifeObs, ShopFlashDealObs, ShopRerollObs, TrioCardKind,
    TrioCardObservation, ICON_CONFIDENCE_THRESHOLD,
};
use crate::core::rpg::vision_layout::{
    detect_discount_badge, detect_polarity_band, detect_rpg_scene, match_shop_item_by_title,
    match_trio_by_title, segment_column_components, shop_board_layout, trio_popup_layout,
    RpgScreenScene,
};
use crate::core::vision::{
    crop_rgb24, scan_draft_header, top_bar_ban_rects, top_bar_slot_rects, HeroTemplate,
    IconFeature, PixelRect, RpgIconKind, RpgIconMatcher,
};
use crate::platform::ocr::OfflineOcr;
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

fn match_item_icon_or_title(
    frame_rgb: &[u8],
    fw: usize,
    fh: usize,
    icon_rect: PixelRect,
    title_rect: PixelRect,
    catalog: &RpgCatalogDb,
    matcher: &RpgIconMatcher,
    ocr: &OfflineOcr,
) -> (Option<String>, f32) {
    if let Some(sub) = crop_rgb24(frame_rgb, fw, fh, icon_rect) {
        if let Some(feat) =
            IconFeature::from_rgb24(&sub, icon_rect.w as usize, icon_rect.h as usize)
        {
            if let Some((id, score)) = matcher.match_item_icon(&feat, ICON_CONFIDENCE_THRESHOLD) {
                return (Some(id.to_string()), score);
            }
        }
    }
    if let Some((fb_id, fb_conf)) = crop_rgb24(frame_rgb, fw, fh, title_rect)
        .and_then(|sub| ocr.read_text_rgb24(&sub, title_rect.w, title_rect.h))
        .and_then(|txt| match_shop_item_by_title(catalog, &txt))
    {
        return (Some(fb_id), fb_conf);
    }
    (None, 0.0)
}

/// Full v2 4-column Dark Carnival shop board observation extractor (Spec §4.1–§4.3).
fn scan_shop_board_v2(
    frame_rgb: &[u8],
    cw: u32,
    ch: u32,
    catalog: &RpgCatalogDb,
    matcher: &RpgIconMatcher,
    ocr: &OfflineOcr,
) -> ShopBoardObservation {
    let fw = cw as usize;
    let fh = ch as usize;
    let layout = shop_board_layout(cw, ch);

    // 1. Columns 1..3 (headers + variable-height component stacks)
    let mut columns = Vec::with_capacity(3);
    for col in &layout.columns {
        let (col_item_id, col_icon_conf) = match_item_icon_or_title(
            frame_rgb,
            fw,
            fh,
            col.icon_rect,
            col.title_rect,
            catalog,
            matcher,
            ocr,
        );
        let (total_price, price_conf) = crop_rgb24(frame_rgb, fw, fh, col.price_rect)
            .and_then(|sub| ocr.read_price_rgb24(&sub, col.price_rect.w, col.price_rect.h))
            .map(|(p, c)| (Some(p), c))
            .unwrap_or((None, 0.0));

        let segmented = segment_column_components(frame_rgb, cw, ch, col);
        let mut components = Vec::with_capacity(segmented.len());
        for seg in segmented {
            if seg.is_owned || seg.kind == ComponentCardKind::Scroll {
                components.push(ShopComponentObs {
                    col_idx: seg.col_idx,
                    row_idx: seg.row_idx,
                    kind: seg.kind,
                    card_rect: seg.card_rect,
                    item_id: None,
                    icon_confidence: 0.0,
                    price: None,
                    base_price: None,
                    price_confidence: 0.0,
                    is_owned: seg.is_owned,
                    has_discount: seg.has_discount,
                    affix_polarity: seg.affix_polarity,
                    affix_text: None,
                });
                continue;
            }

            let (item_id, icon_conf) = match_item_icon_or_title(
                frame_rgb,
                fw,
                fh,
                seg.icon_rect,
                seg.title_rect,
                catalog,
                matcher,
                ocr,
            );
            let (price, base_price, p_conf) = crop_rgb24(frame_rgb, fw, fh, seg.price_rect)
                .and_then(|sub| {
                    ocr.read_price_with_base_rgb24(&sub, seg.price_rect.w, seg.price_rect.h)
                })
                .map(|(p, b, c)| (Some(p), b, c))
                .unwrap_or((None, None, 0.0));
            let affix_text = seg
                .affix_text_rect
                .and_then(|r| {
                    crop_rgb24(frame_rgb, fw, fh, r)
                        .and_then(|sub| ocr.read_text_rgb24(&sub, r.w, r.h))
                });

            components.push(ShopComponentObs {
                col_idx: seg.col_idx,
                row_idx: seg.row_idx,
                kind: seg.kind,
                card_rect: seg.card_rect,
                item_id,
                icon_confidence: icon_conf,
                price,
                base_price,
                price_confidence: p_conf,
                is_owned: false,
                has_discount: seg.has_discount,
                affix_polarity: seg.affix_polarity,
                affix_text,
            });
        }

        columns.push(ShopColumnObs {
            col_idx: col.col_idx,
            header_rect: col.header_rect,
            pin_rect: col.pin_rect,
            is_pinned: false,
            item_id: col_item_id,
            icon_confidence: col_icon_conf,
            total_price,
            price_confidence: price_conf,
            components,
        });
    }

    // 2. Column 4 Top Augment
    let aug_layout = layout.augment;
    let aug_pol = detect_polarity_band(frame_rgb, fw, fh, aug_layout.polarity_band_rect);
    let aug_rarity = match aug_pol {
        AffixPolarity::Positive(r) => Some(r),
        _ => None,
    };
    let aug_pos = crop_rgb24(frame_rgb, fw, fh, aug_layout.positive_rect).and_then(|sub| {
        ocr.read_text_rgb24(&sub, aug_layout.positive_rect.w, aug_layout.positive_rect.h)
    });
    let aug_curse = crop_rgb24(frame_rgb, fw, fh, aug_layout.curse_rect).and_then(|sub| {
        ocr.read_text_rgb24(&sub, aug_layout.curse_rect.w, aug_layout.curse_rect.h)
    });
    let (aug_price, aug_p_conf) = crop_rgb24(frame_rgb, fw, fh, aug_layout.price_rect)
        .and_then(|sub| ocr.read_price_rgb24(&sub, aug_layout.price_rect.w, aug_layout.price_rect.h))
        .map(|(p, c)| (Some(p), c))
        .unwrap_or((None, 0.0));
    let augment = if aug_price.is_some() || aug_pos.is_some() || aug_rarity.is_some() {
        Some(ShopAugmentObs {
            card_rect: aug_layout.card_rect,
            pin_rect: aug_layout.pin_rect,
            is_pinned: false,
            positive_text: aug_pos,
            rarity: aug_rarity,
            curse_text: aug_curse,
            price: aug_price,
            price_confidence: aug_p_conf,
        })
    } else {
        None
    };

    // 3. Column 4 Middle Flash Deals (x2)
    let mut flash_deals = Vec::with_capacity(2);
    for deal in &layout.flash_deals {
        let has_discount = detect_discount_badge(frame_rgb, fw, fh, deal.discount_badge_rect);
        let (item_id, icon_conf) = match_item_icon_or_title(
            frame_rgb,
            fw,
            fh,
            deal.icon_rect,
            deal.title_rect,
            catalog,
            matcher,
            ocr,
        );
        let (price, original_price, p_conf) = crop_rgb24(frame_rgb, fw, fh, deal.price_rect)
            .and_then(|sub| {
                ocr.read_price_with_base_rgb24(&sub, deal.price_rect.w, deal.price_rect.h)
            })
            .map(|(p, b, c)| (Some(p), b, c))
            .unwrap_or((None, None, 0.0));
        if item_id.is_some() || price.is_some() {
            flash_deals.push(ShopFlashDealObs {
                deal_idx: deal.deal_idx,
                card_rect: deal.card_rect,
                item_id,
                icon_confidence: icon_conf,
                price,
                original_price,
                price_confidence: p_conf,
                has_discount,
            });
        }
    }

    // 4. Column 4 Bottom Extra Life
    let life_layout = layout.extra_life;
    let (life_price, life_p_conf) = crop_rgb24(frame_rgb, fw, fh, life_layout.price_rect)
        .and_then(|sub| {
            ocr.read_price_rgb24(&sub, life_layout.price_rect.w, life_layout.price_rect.h)
        })
        .map(|(p, c)| (Some(p), c))
        .unwrap_or((None, 0.0));
    let extra_life = life_price.map(|p| ShopExtraLifeObs {
        card_rect: life_layout.card_rect,
        price: Some(p),
        price_confidence: life_p_conf,
        current_lives: None,
        max_lives: None,
    });

    // 5. Bottom-center visual gold & reroll button
    let visual_gold = crop_rgb24(frame_rgb, fw, fh, layout.visual_gold_rect).and_then(|sub| {
        ocr.read_visual_gold_rgb24(
            &sub,
            layout.visual_gold_rect.w,
            layout.visual_gold_rect.h,
        )
    });
    let (free_rerolls, paid_cost) = crop_rgb24(frame_rgb, fw, fh, layout.reroll_rect)
        .and_then(|sub| ocr.read_reroll_rgb24(&sub, layout.reroll_rect.w, layout.reroll_rect.h))
        .unwrap_or((0, Some(catalog.catalog.reroll_base_cost)));
    let reroll = Some(ShopRerollObs {
        button_rect: layout.reroll_rect,
        free_rerolls,
        paid_cost,
    });

    ShopBoardObservation {
        columns,
        augment,
        flash_deals,
        extra_life,
        reroll,
        visual_gold,
    }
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
                RpgScreenScene::TrioPopup => {
                    let layout = trio_popup_layout(cw, ch);
                    let hits = matcher.scan_trio_icons(
                        &frame_rgb,
                        cw,
                        ch,
                        &layout,
                        ICON_CONFIDENCE_THRESHOLD,
                    );
                    let mut cards = Vec::with_capacity(3);
                    for ((slot_idx, matched, mut conf), slot) in
                        hits.into_iter().zip(layout.cards.iter())
                    {
                        let (mut kind, mut id) = match matched {
                            Some((RpgIconKind::Affix, id)) => (TrioCardKind::Affix, Some(id)),
                            Some((_, id)) => (TrioCardKind::Souvenir, Some(id)),
                            None => (TrioCardKind::Souvenir, None),
                        };
                        // Safe OCR title fallback if icon NCC was below threshold
                        if id.is_none() {
                            if let Some((fb_kind, fb_id, fb_conf)) = crop_rgb24(
                                &frame_rgb,
                                cw as usize,
                                ch as usize,
                                slot.title_rect,
                            )
                            .and_then(|sub| {
                                ocr.read_text_rgb24(&sub, slot.title_rect.w, slot.title_rect.h)
                            })
                            .and_then(|txt| match_trio_by_title(&catalog, &txt))
                            {
                                kind = fb_kind;
                                id = Some(fb_id);
                                conf = fb_conf;
                            }
                        }
                        // Bottom red-bar curse OCR (Spec §4.1.E)
                        let curse_text = crop_rgb24(
                            &frame_rgb,
                            cw as usize,
                            ch as usize,
                            slot.curse_rect,
                        )
                        .and_then(|sub| {
                            ocr.read_text_rgb24(&sub, slot.curse_rect.w, slot.curse_rect.h)
                        });
                        cards.push(TrioCardObservation {
                            slot_idx,
                            screen_rect: slot.card_rect,
                            kind,
                            id,
                            confidence: conf,
                            curse_text,
                        });
                    }
                    (None, cards)
                }
            };

            let _ = tx.send(RpgVisionUpdate {
                dota_foreground: true,
                client_origin: (origin.x, origin.y),
                client_size: (cw, ch),
                scene,
                shop_board,
                trio_cards,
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
