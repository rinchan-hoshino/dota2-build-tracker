//! Window 1: Full-screen transparent, 100% click-through DirectComposition overlay
//! tracking the Dota 2 client area for Mode 2 (Midway of Madness).
//!
//! Strictly enforces:
//! - Always `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST` + `WDA_EXCLUDEFROMCAPTURE`
//! - Zero mouse interference (`WM_NCHITTEST` -> `HTTRANSPARENT`, `WM_MOUSEACTIVATE` -> `MA_NOACTIVATE`)
//! - Completely hidden & cleared during combat phase or whenever Mode 1 is active
//! - Zero 1-2-3 purchase order numbers, zero achievement UI, zero reroll hints unless strictly Locked.

use crate::core::midway::shop::{HighlightKind, NormRect, OverlayScene};
use crate::core::midway::vision::ShopGeometry;
use crate::platform::d2d::{
    draw_text_simple, fill_chamfer_rect, fill_circle, fill_rect, rgba, stroke_dashed_rect,
    stroke_rect, DCompTarget, GraphicsEngine,
};
use crate::platform::to_wide_null;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowDisplayAffinity,
    SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, HTTRANSPARENT, HWND_TOPMOST, MA_NOACTIVATE,
    SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_SHOWWINDOW, SW_HIDE, WDA_EXCLUDEFROMCAPTURE,
    WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const OVERLAY_CLASS_NAME: &str = "FulcrumMidwayOverlayClass";

// Distinct high-contrast overlay palette (Forged-Iron dark pill backing + crisp semantic frames)
const GOLD_FRAME: D2D1_COLOR_F = rgba(232, 190, 94, 0.96);
const GOLD_FILL: D2D1_COLOR_F = rgba(232, 190, 94, 0.11);
const ANTIQUE_FRAME: D2D1_COLOR_F = rgba(196, 134, 245, 0.96);
const ANTIQUE_BADGE_BG: D2D1_COLOR_F = rgba(52, 24, 78, 0.94);

const TEAL_FRAME: D2D1_COLOR_F = rgba(56, 208, 184, 0.96);
const TEAL_FILL: D2D1_COLOR_F = rgba(56, 208, 184, 0.10);

const VIOLET_FRAME: D2D1_COLOR_F = rgba(182, 108, 250, 0.96);
const VIOLET_FILL: D2D1_COLOR_F = rgba(182, 108, 250, 0.13);

const PIN_DASH_FRAME: D2D1_COLOR_F = rgba(214, 182, 110, 0.80);
const PIN_FILL: D2D1_COLOR_F = rgba(24, 22, 18, 0.22);

const AMBER_FILLER_FRAME: D2D1_COLOR_F = rgba(224, 168, 86, 0.74);
const REROLL_HALO: D2D1_COLOR_F = rgba(196, 158, 92, 0.90);
const REROLL_WASH: D2D1_COLOR_F = rgba(196, 158, 92, 0.16);

const PILL_BG: D2D1_COLOR_F = rgba(12, 14, 18, 0.92);
const TEXT_IVORY: D2D1_COLOR_F = rgba(238, 232, 218, 1.0);
const TEXT_SUB: D2D1_COLOR_F = rgba(206, 196, 176, 0.96);

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => return LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub struct MidwayOverlayWindow {
    pub hwnd: HWND,
    pub target: DCompTarget,
    pub visible: bool,
    pub client_rect: (i32, i32, u32, u32),
}

impl MidwayOverlayWindow {
    pub fn create(gfx: &GraphicsEngine) -> Result<Self, String> {
        let class_w = to_wide_null(OVERLAY_CLASS_NAME);
        let title_w = to_wide_null("Fulcrum Midway Overlay");
        unsafe {
            let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(overlay_wndproc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let ex = WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_TOOLWINDOW
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_NOACTIVATE
                | WS_EX_TOPMOST;
            let hwnd = CreateWindowExW(
                ex,
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                WS_POPUP,
                0,
                0,
                1280,
                720,
                None,
                None,
                hinst,
                None,
            )
            .map_err(|e| format!("CreateWindowExW overlay failed: {e}"))?;

            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            let _ = ShowWindow(hwnd, SW_HIDE);

            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            let target = DCompTarget::new(gfx, hwnd, 1280, 720, dpi)?;
            Ok(Self {
                hwnd,
                target,
                visible: false,
                client_rect: (0, 0, 1280, 720),
            })
        }
    }

    pub fn hide_and_clear(&mut self, gfx: &GraphicsEngine) {
        if self.visible {
            self.target.begin_frame();
            self.target.end_frame(gfx);
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }

    pub fn sync_and_render(
        &mut self,
        gfx: &GraphicsEngine,
        active: bool,
        dota_rect: Option<(i32, i32, u32, u32)>,
        scene: &OverlayScene,
    ) {
        let has_content = scene.shop_open || !scene.hero_pick_recs.is_empty();
        let Some((x, y, w, h)) = dota_rect else {
            self.hide_and_clear(gfx);
            return;
        };
        if !active || !has_content || w < 640 || h < 360 {
            self.hide_and_clear(gfx);
            return;
        }

        unsafe {
            if self.client_rect != (x, y, w, h) || !self.visible {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    x,
                    y,
                    w as i32,
                    h as i32,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                );
                let dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
                let _ = self.target.resize(w, h, dpi);
                self.client_rect = (x, y, w, h);
                self.visible = true;
            }
        }

        let dpi = self.target.dpi;
        self.target.begin_frame();
        render_midway_overlay(&self.target.dc, gfx, scene, w, h, dpi);
        self.target.end_frame(gfx);
    }
}

impl Drop for MidwayOverlayWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.0.is_null() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

fn norm_to_dip_rect(geom: &ShopGeometry, r: NormRect, scale: f32, is_shop: bool) -> D2D_RECT_F {
    let (px, py, pw, ph) = geom.to_client_px(r, is_shop);
    let inv = 1.0 / scale.max(0.5);
    D2D_RECT_F {
        left: px as f32 * inv,
        top: py as f32 * inv,
        right: (px as f32 + pw as f32) * inv,
        bottom: (py as f32 + ph as f32) * inv,
    }
}

/// Pure Direct2D rendering routine for `OverlayScene` (also usable offscreen for verification captures).
pub fn render_midway_overlay(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    scene: &OverlayScene,
    client_w: u32,
    client_h: u32,
    dpi: f32,
) {
    let scale = (dpi / 96.0).max(0.5);
    let geom = ShopGeometry::from_client(client_w, client_h);
    let w_dip = client_w as f32 / scale;
    let _h_dip = client_h as f32 / scale;

    let Ok(f_bold) = gfx.create_text_format(
        11.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_sub) = gfx.create_text_format(
        10.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_lead) = gfx.create_text_format(
        11.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    // 1. Hero Selection Top 3 lightweight floating badges (ZERO achievements UI!)
    if !scene.shop_open && !scene.hero_pick_recs.is_empty() {
        let card_w = 216.0f32;
        let card_h = 34.0f32;
        let start_x = (w_dip * 0.5 - card_w * 1.5 - 10.0).max(24.0);
        let y = 52.0f32;
        for (i, rec) in scene.hero_pick_recs.iter().take(3).enumerate() {
            let x = start_x + i as f32 * (card_w + 10.0);
            let r = D2D_RECT_F {
                left: x,
                top: y,
                right: x + card_w,
                bottom: y + card_h,
            };
            fill_chamfer_rect(dc, gfx, r, 4.0, PILL_BG);
            stroke_rect(dc, r, GOLD_FRAME, 1.4);
            let badge = D2D_RECT_F {
                left: x + 6.0,
                top: y + 6.0,
                right: x + 44.0,
                bottom: y + card_h - 6.0,
            };
            fill_rect(dc, badge, rgba(46, 37, 20, 0.96));
            draw_text_simple(dc, gfx, &format!("推荐{}", i + 1), &f_sub, badge, GOLD_FRAME);
            let title_r = D2D_RECT_F {
                left: x + 50.0,
                top: y + 2.0,
                right: x + card_w - 6.0,
                bottom: y + 18.0,
            };
            let sub_r = D2D_RECT_F {
                left: x + 50.0,
                top: y + 17.0,
                right: x + card_w - 6.0,
                bottom: y + 32.0,
            };
            draw_text_simple(dc, gfx, &rec.zh, &f_lead, title_r, TEXT_IVORY);
            draw_text_simple(dc, gfx, &rec.reason_zh, &f_sub, sub_r, TEXT_SUB);
        }
        return;
    }

    if !scene.shop_open {
        return;
    }

    // 2. Shop phase highlight boxes (STRICTLY NO 1-2-3 purchase order numbers!)
    for b in &scene.boxes {
        let r = norm_to_dip_rect(&geom, b.rect, scale, true);
        let (frame_col, fill_col, dashed, stroke_w) = match b.kind {
            HighlightKind::TargetFinished => (
                if b.is_antique { ANTIQUE_FRAME } else { GOLD_FRAME },
                GOLD_FILL,
                false,
                2.6,
            ),
            HighlightKind::TargetPart => (TEAL_FRAME, TEAL_FILL, false, 2.2),
            HighlightKind::HighValueAugment => (VIOLET_FRAME, VIOLET_FILL, false, 2.4),
            HighlightKind::SuggestPin => (PIN_DASH_FRAME, PIN_FILL, true, 2.0),
            HighlightKind::EarlyFiller => (AMBER_FILLER_FRAME, rgba(224, 168, 86, 0.08), true, 1.6),
        };

        fill_rect(dc, r, fill_col);
        if dashed {
            stroke_dashed_rect(dc, gfx, r, frame_col, stroke_w);
        } else {
            stroke_rect(dc, r, frame_col, stroke_w);
        }

        // Top tag pill above the box
        let pill_w = (b.label_zh.chars().count() as f32 * 10.5 + 16.0).clamp(54.0, 164.0);
        let pill_h = 20.0f32;
        let pill = D2D_RECT_F {
            left: r.left,
            top: (r.top - pill_h - 3.0).max(4.0),
            right: r.left + pill_w,
            bottom: (r.top - 3.0).max(4.0 + pill_h),
        };
        let pill_bg = if b.is_antique { ANTIQUE_BADGE_BG } else { PILL_BG };
        fill_chamfer_rect(dc, gfx, pill, 3.0, pill_bg);
        stroke_rect(dc, pill, frame_col, 1.0);
        draw_text_simple(dc, gfx, &b.label_zh, &f_bold, pill, frame_col);

        // Optional secondary pill at bottom (e.g. "优质强化" / missing gold / affix name)
        if let Some(ref raw_sub) = b.sub_label_zh {
            let clean_sub = if raw_sub.contains('_') {
                crate::core::midway::augment::sanitize_affix_label(raw_sub)
            } else {
                raw_sub.clone()
            };
            let sub = clean_sub.as_str();
            let sub_w = (sub.chars().count() as f32 * 9.5 + 14.0).clamp(52.0, 168.0);
            let sub_r = D2D_RECT_F {
                left: r.left,
                top: r.bottom + 2.0,
                right: r.left + sub_w,
                bottom: r.bottom + 20.0,
            };
            let sub_col = if sub.contains("强化") {
                VIOLET_FRAME
            } else {
                TEXT_SUB
            };
            fill_chamfer_rect(dc, gfx, sub_r, 2.5, PILL_BG);
            stroke_rect(dc, sub_r, sub_col, 0.9);
            draw_text_simple(dc, gfx, sub, &f_sub, sub_r, sub_col);
        }
    }

    // 3. Reroll soft bronze halo (STRICTLY gated by ShopStabilizer Locked + 0 hits)
    if scene.show_reroll_hint {
        if let Some(rr) = scene.reroll_rect {
            let r = norm_to_dip_rect(&geom, rr, scale, true);
            let outer = D2D_RECT_F {
                left: r.left - 3.0,
                top: r.top - 3.0,
                right: r.right + 3.0,
                bottom: r.bottom + 3.0,
            };
            fill_rect(dc, outer, REROLL_WASH);
            stroke_rect(dc, outer, REROLL_HALO, 2.0);
            let lbl = if scene.reroll_label_zh.is_empty() {
                "可刷新"
            } else {
                &scene.reroll_label_zh
            };
            let badge = D2D_RECT_F {
                left: outer.right + 8.0,
                top: outer.top + 4.0,
                right: outer.right + 102.0,
                bottom: outer.bottom - 4.0,
            };
            fill_chamfer_rect(dc, gfx, badge, 3.0, PILL_BG);
            stroke_rect(dc, badge, REROLL_HALO, 1.1);
            draw_text_simple(dc, gfx, lbl, &f_bold, badge, GOLD_FRAME);
        }
    }

    // 4. Subtle 6px corner scanning dot when Scanning / Unstable (positioned via ShopGeometry, zero hardcoded pixel offset)
    if scene.show_scanning_dot {
        let dot_rect = norm_to_dip_rect(
            &geom,
            NormRect {
                x: 0.72,
                y: 0.022,
                w: 0.008,
                h: 0.008,
            },
            scale,
            true,
        );
        let dot_x = dot_rect.left;
        let dot_y = dot_rect.top;
        fill_circle(dc, dot_x, dot_y, 3.5, GOLD_FRAME);
        if scene.occluded_hint {
            let tip = D2D_RECT_F {
                left: (dot_x - 196.0).max(8.0),
                top: (dot_y - 10.0).max(4.0),
                right: (dot_x - 10.0).max(196.0),
                bottom: (dot_y + 10.0).max(24.0),
            };
            fill_chamfer_rect(dc, gfx, tip, 3.0, PILL_BG);
            stroke_rect(dc, tip, PIN_DASH_FRAME, 0.9);
            draw_text_simple(dc, gfx, "栏目被遮挡，移开鼠标即可识别", &f_sub, tip, TEXT_SUB);
        }
    }
}
