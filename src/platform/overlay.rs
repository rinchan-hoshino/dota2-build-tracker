//! DirectComposition click-through in-place overlay window for Fulcrum Mode 2.
//! Strictly read-only, 100% click-through (`WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST
//! | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`), never steals Dota 2 focus, and clears immediately
//! during combat.

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowDisplayAffinity,
    SetWindowPos, ShowWindow, CS_HREDRAW, CS_VREDRAW, HTTRANSPARENT, HWND_TOPMOST, SWP_NOACTIVATE,
    SWP_NOOWNERZORDER, SWP_SHOWWINDOW, SW_HIDE, WDA_EXCLUDEFROMCAPTURE, WM_NCHITTEST, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::core::rpg::shop_solver::{OverlayBadge, OverlayBadgeStyle};
use crate::core::vision::PixelRect;
use crate::platform::d2d::{
    draw_text_simple, fill_chamfer_rect, rgba, stroke_chamfer_rect, DCompTarget, GraphicsEngine,
};
use crate::platform::to_wide_null;

// Strictly shared Forged-Iron & Weathered-Bronze Palette (Spec §1.4)
const BG_OBSIDIAN: D2D1_COLOR_F = rgba(11, 13, 16, 0.98);
const BG_SLATE_1: D2D1_COLOR_F = rgba(19, 22, 28, 1.0);
const BRONZE_GOLD: D2D1_COLOR_F = rgba(184, 151, 88, 1.0);
const BRONZE_DIM: D2D1_COLOR_F = rgba(111, 90, 53, 1.0);
const BRONZE_WELL: D2D1_COLOR_F = rgba(34, 29, 20, 0.96);
const RADIANT: D2D1_COLOR_F = rgba(62, 142, 99, 1.0);
const RADIANT_WELL: D2D1_COLOR_F = rgba(18, 35, 27, 0.96);
const DIRE: D2D1_COLOR_F = rgba(158, 50, 45, 1.0);
const DIRE_WELL: D2D1_COLOR_F = rgba(36, 18, 19, 0.96);
const TEXT_IVORY: D2D1_COLOR_F = rgba(230, 223, 209, 1.0);
const TEXT_ASH: D2D1_COLOR_F = rgba(156, 150, 137, 1.0);
const TEXT_IRON: D2D1_COLOR_F = rgba(100, 97, 91, 1.0);
const WIN_POS: D2D1_COLOR_F = rgba(78, 168, 116, 1.0);
const WIN_NEG: D2D1_COLOR_F = rgba(196, 85, 78, 1.0);

const OVERLAY_CLASS_NAME: &str = "FulcrumRpgOverlayClass";

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Independent transparent full-client-area click-through DirectComposition overlay.
pub struct OverlayWindow {
    hwnd: HWND,
    target: DCompTarget,
    visible: bool,
    last_bounds: (i32, i32, u32, u32),
}

impl OverlayWindow {
    pub fn new(gfx: &GraphicsEngine) -> Result<Self, String> {
        unsafe {
            let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
            let class_w = to_wide_null(OVERLAY_CLASS_NAME);
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(overlay_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let title_w = to_wide_null("Fulcrum RPG Overlay");
            let ex_style = WS_EX_TRANSPARENT
                | WS_EX_LAYERED
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE
                | WS_EX_NOREDIRECTIONBITMAP;

            let hwnd = CreateWindowExW(
                ex_style,
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                WS_POPUP,
                0,
                0,
                64,
                64,
                HWND::default(),
                None,
                hinst,
                None,
            )
            .map_err(|e| format!("CreateWindowExW overlay failed: {e}"))?;

            // Keep overlay badges invisible to our own GDI screen capture to avoid self-occlusion.
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);

            let target = DCompTarget::new(gfx, hwnd, 64, 64, 96.0)?;
            let _ = ShowWindow(hwnd, SW_HIDE);

            Ok(Self {
                hwnd,
                target,
                visible: false,
                last_bounds: (0, 0, 64, 64),
            })
        }
    }

    /// Immediately clear transparent surface and hide the overlay (used in Combat or when Dota 2 is unfocused).
    pub fn clear_and_hide(&mut self, gfx: &GraphicsEngine) {
        if !self.visible {
            return;
        }
        self.target.begin_frame();
        unsafe {
            self.target.dc.Clear(Some(&rgba(0, 0, 0, 0.0)));
        }
        self.target.end_frame(gfx);
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.visible = false;
    }

    /// Align overlay to Dota 2 client area and render active shop/trio badges.
    pub fn update(
        &mut self,
        gfx: &GraphicsEngine,
        origin_x: i32,
        origin_y: i32,
        client_w: u32,
        client_h: u32,
        badges: &[OverlayBadge],
        reroll_rect: Option<PixelRect>,
    ) {
        if badges.is_empty() && reroll_rect.is_none() || client_w < 320 || client_h < 200 {
            self.clear_and_hide(gfx);
            return;
        }

        let bounds = (origin_x, origin_y, client_w, client_h);
        if bounds != self.last_bounds || !self.visible {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    origin_x,
                    origin_y,
                    client_w as i32,
                    client_h as i32,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                );
            }
            if bounds.2 != self.last_bounds.2 || bounds.3 != self.last_bounds.3 {
                let _ = self.target.resize(client_w, client_h, 96.0);
            }
            self.last_bounds = bounds;
            self.visible = true;
        }

        let ui_scale = (client_h as f32 / 1080.0).clamp(0.85, 2.5);
        self.target.begin_frame();
        render_overlay_badges(&self.target.dc, gfx, badges, reroll_rect, 1.0, ui_scale);
        self.target.end_frame(gfx);
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Draw all Mode 2 forged-iron bronze/emerald/crimson/iron overlay badges directly onto a D2D device context.
/// `coord_scale` scales `PixelRect` coordinates (1.0 when drawing in physical client pixels),
/// while `ui_scale` scales badge pill sizes, strokes, and typography (e.g. `2.0` on 4K `3840×2160`).
/// Shared by live `OverlayWindow` and `--demo-capture` offscreen verification.
pub fn render_overlay_badges(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    badges: &[OverlayBadge],
    reroll_rect: Option<PixelRect>,
    coord_scale: f32,
    ui_scale: f32,
) {
    let Ok(fmt_action) = gfx.create_text_format(
        11.5 * ui_scale,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(fmt_reason) = gfx.create_text_format(
        10.0 * ui_scale,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    for b in badges {
        let rx = b.rect.x as f32 * coord_scale;
        let ry = b.rect.y as f32 * coord_scale;
        let rw = b.rect.w as f32 * coord_scale;
        let rh = b.rect.h as f32 * coord_scale;
        let card_r = D2D_RECT_F {
            left: rx,
            top: ry,
            right: rx + rw,
            bottom: ry + rh,
        };

        let (pill_bg, pill_border, action_fg, reason_bg, reason_fg) = match b.style {
            OverlayBadgeStyle::EmeraldFinish => {
                (RADIANT_WELL, RADIANT, WIN_POS, BG_OBSIDIAN, WIN_POS)
            }
            OverlayBadgeStyle::BronzePrimary => {
                (BRONZE_WELL, BRONZE_GOLD, BRONZE_GOLD, BG_OBSIDIAN, TEXT_IVORY)
            }
            OverlayBadgeStyle::BronzeLock => {
                (BG_SLATE_1, BRONZE_DIM, TEXT_IVORY, BG_OBSIDIAN, TEXT_ASH)
            }
            OverlayBadgeStyle::CrimsonAvoid => {
                (DIRE_WELL, DIRE, WIN_NEG, BG_OBSIDIAN, WIN_NEG)
            }
            OverlayBadgeStyle::IronUncertain => {
                (BG_SLATE_1, TEXT_IRON, TEXT_ASH, BG_OBSIDIAN, TEXT_IRON)
            }
        };

        // Small target rects (e.g. column pin button or narrow reroll button) get a crisp frame
        // and non-overlapping callout pills placed neatly above/below without clamping panics.
        let is_compact_target = rw < 96.0 * ui_scale || rh < 48.0 * ui_scale;

        // Optional 2px chamfered card highlight frame (used on `合!`, `限时特惠`, `买强化`, and `主推`)
        if b.highlight_card || is_compact_target {
            let stroke_w = if b.highlight_card { 2.2 } else { 1.6 } * ui_scale;
            stroke_chamfer_rect(dc, gfx, card_r, 5.0 * ui_scale, pill_border, stroke_w);
        } else if matches!(b.style, OverlayBadgeStyle::CrimsonAvoid) {
            stroke_chamfer_rect(dc, gfx, card_r, 5.0 * ui_scale, DIRE, 1.3 * ui_scale);
        }

        // Top-left (or above-target for compact pin/reroll buttons) action badge
        let pill_w =
            ((b.action_label.chars().count() as f32 * 10.5 + 18.0).clamp(38.0, 116.0)) * ui_scale;
        let pill_h = 22.0 * ui_scale;
        let (pill_x, pill_y) = if is_compact_target {
            (
                (rx + (rw - pill_w) * 0.5).max(2.0),
                (ry - pill_h - 4.0 * ui_scale).max(2.0),
            )
        } else {
            (rx + 6.0 * ui_scale, (ry - 8.0 * ui_scale).max(2.0))
        };
        let pill_r = D2D_RECT_F {
            left: pill_x,
            top: pill_y,
            right: pill_x + pill_w,
            bottom: pill_y + pill_h,
        };
        fill_chamfer_rect(dc, gfx, pill_r, 4.0 * ui_scale, pill_bg);
        stroke_chamfer_rect(dc, gfx, pill_r, 4.0 * ui_scale, pill_border, 1.2 * ui_scale);
        draw_text_simple(dc, gfx, &b.action_label, &fmt_action, pill_r, action_fg);

        // Compact obsidian short-reason tag (<= 8 chars, never covers bottom-right price)
        if !b.short_reason.is_empty() {
            let desired_w = (b.short_reason.chars().count() as f32 * 10.0 + 16.0).clamp(52.0, 136.0);
            let max_w = if is_compact_target {
                136.0
            } else {
                ((rw / ui_scale.max(0.5)) * 0.68).max(56.0)
            };
            let tag_w = desired_w.min(max_w) * ui_scale;
            let tag_h = 20.0 * ui_scale;
            let (tag_x, tag_y) = if is_compact_target {
                (
                    (rx + (rw - tag_w) * 0.5).max(2.0),
                    ry + rh + 4.0 * ui_scale,
                )
            } else {
                (rx + 8.0 * ui_scale, ry + rh - tag_h - 8.0 * ui_scale)
            };
            let tag_r = D2D_RECT_F {
                left: tag_x,
                top: tag_y,
                right: tag_x + tag_w,
                bottom: tag_y + tag_h,
            };
            fill_chamfer_rect(dc, gfx, tag_r, 3.0 * ui_scale, reason_bg);
            stroke_chamfer_rect(dc, gfx, tag_r, 3.0 * ui_scale, pill_border, 1.0 * ui_scale);
            draw_text_simple(dc, gfx, &b.short_reason, &fmt_reason, tag_r, reason_fg);
        }
    }

    // Optional reroll button badge (`刷 · 本页无关`)
    if let Some(rr) = reroll_rect {
        let rx = rr.x as f32 * coord_scale;
        let ry = rr.y as f32 * coord_scale;
        let rw = rr.w as f32 * coord_scale;
        let rh = rr.h as f32 * coord_scale;
        let r_box = D2D_RECT_F {
            left: rx,
            top: ry,
            right: rx + rw,
            bottom: ry + rh,
        };
        stroke_chamfer_rect(dc, gfx, r_box, 4.0 * ui_scale, BRONZE_GOLD, 1.8 * ui_scale);
        let tag_r = D2D_RECT_F {
            left: rx + 4.0 * ui_scale,
            top: (ry - 22.0 * ui_scale).max(2.0),
            right: rx + 96.0 * ui_scale,
            bottom: (ry - 22.0 * ui_scale).max(2.0) + 20.0 * ui_scale,
        };
        fill_chamfer_rect(dc, gfx, tag_r, 3.0 * ui_scale, BRONZE_WELL);
        stroke_chamfer_rect(dc, gfx, tag_r, 3.0 * ui_scale, BRONZE_GOLD, 1.0 * ui_scale);
        draw_text_simple(dc, gfx, "刷 · 本页无关", &fmt_reason, tag_r, BRONZE_GOLD);
    }
}
