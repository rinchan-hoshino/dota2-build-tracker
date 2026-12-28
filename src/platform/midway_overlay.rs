//! Window 1: Full-screen transparent, 100% click-through DirectComposition overlay
//! tracking the Dota 2 client area for Mode 2 (Midway of Madness).
//!
//! Strictly enforces:
//! - Always `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST`
//! - NEVER excludes itself from display-affinity screen capture
//! - Zero mouse interference (`WM_NCHITTEST` -> `HTTRANSPARENT`, `WM_MOUSEACTIVATE` -> `MA_NOACTIVATE`)
//! - ZERO top-center hero-selection black strip (hero-pick recs live inside Window 2)
//! - ZERO `1-2-3` purchase order numbers, zero achievement UI

use crate::core::i18n::{tr, Language, UiKey};
use crate::core::midway::mom_engine::{RewardOverlayState, SkillUpHint};
use crate::core::midway::mom_place::{PixelRect, Place};
use crate::core::midway::pregame::{
    resolve_hud_skill_rects, HeroPickGridOverlay, PerkTreeOverlay, SocketPickerKind,
    SocketPickerOverlay,
};
use crate::core::midway::shop::{HighlightKind, NormRect, OverlayScene};
use crate::platform::d2d::{
    draw_text_simple, fill_chamfer_rect, fill_rect, rgba, stroke_circle, stroke_dashed_rect,
    stroke_rect, DCompTarget, GraphicsEngine,
};
use crate::platform::to_wide_null;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, HTTRANSPARENT, HWND_TOPMOST, MA_NOACTIVATE, SWP_NOACTIVATE,
    SWP_NOOWNERZORDER, SWP_SHOWWINDOW, SW_HIDE, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const OVERLAY_CLASS_NAME: &str = "FulcrumMidwayOverlayClass";

// Spec §3 semantic overlay palette (Forged-Iron dark backing + high-contrast semantic frames)
const GOLD_FRAME: D2D1_COLOR_F = rgba(232, 197, 116, 0.98); // Primary bright gold
const GOLD_FILL: D2D1_COLOR_F = rgba(232, 197, 116, 0.13);
const GOLD_FRAME_SEC: D2D1_COLOR_F = rgba(176, 154, 108, 0.72); // Secondary muted gold
const GOLD_FILL_SEC: D2D1_COLOR_F = rgba(176, 154, 108, 0.05);
const ANTIQUE_FRAME: D2D1_COLOR_F = rgba(196, 134, 245, 0.96);
const ANTIQUE_FRAME_SEC: D2D1_COLOR_F = rgba(162, 126, 198, 0.72);
const ANTIQUE_BADGE_BG: D2D1_COLOR_F = rgba(46, 22, 68, 0.94);

const TEAL_FRAME: D2D1_COLOR_F = rgba(56, 196, 188, 0.98); // Primary bright teal
const TEAL_FILL: D2D1_COLOR_F = rgba(56, 196, 188, 0.12);
const TEAL_FRAME_SEC: D2D1_COLOR_F = rgba(76, 148, 144, 0.68); // Secondary muted teal
const TEAL_FILL_SEC: D2D1_COLOR_F = rgba(76, 148, 144, 0.05);


const VIOLET_FRAME: D2D1_COLOR_F = rgba(167, 139, 250, 0.96); // #A78BFA
const VIOLET_FILL: D2D1_COLOR_F = rgba(167, 139, 250, 0.13);

const PIN_DASH_FRAME: D2D1_COLOR_F = rgba(196, 162, 98, 0.88);
const PIN_DASH_FRAME_SEC: D2D1_COLOR_F = rgba(164, 142, 98, 0.64);
const PIN_FILL: D2D1_COLOR_F = rgba(24, 22, 18, 0.22);

const UNPIN_DASH_FRAME: D2D1_COLOR_F = rgba(240, 128, 108, 0.94); // soft coral-amber unpin warning
const UNPIN_FILL: D2D1_COLOR_F = rgba(240, 128, 108, 0.11);

const AMBER_FILLER_FRAME: D2D1_COLOR_F = rgba(216, 168, 86, 0.78);
const REROLL_HALO: D2D1_COLOR_F = rgba(184, 151, 88, 0.92); // #B89758
const REROLL_WASH: D2D1_COLOR_F = rgba(184, 151, 88, 0.16);

const REWARD_CARD_BG: D2D1_COLOR_F = rgba(18, 22, 30, 0.94); // #12161E 94%
const REWARD_PILL_BG: D2D1_COLOR_F = rgba(18, 22, 30, 0.88); // #12161E 88%
const EMERALD_BORDER: D2D1_COLOR_F = rgba(62, 142, 99, 0.96); // #3E8E63
const EMERALD_TEXT: D2D1_COLOR_F = rgba(74, 222, 128, 1.0); // #4ADE80
const EMERALD_WASH: D2D1_COLOR_F = rgba(74, 222, 128, 0.12);
const BRONZE_MUTED_BORDER: D2D1_COLOR_F = rgba(91, 75, 48, 0.92); // #5B4B30
const BRIGHT_GOLD: D2D1_COLOR_F = rgba(232, 197, 116, 0.98); // #E8C574
const BRIGHT_GOLD_WASH: D2D1_COLOR_F = rgba(232, 197, 116, 0.14);
const DARK_HALO: D2D1_COLOR_F = rgba(10, 12, 16, 0.80);

const PILL_BG: D2D1_COLOR_F = rgba(14, 17, 23, 0.93);
const TEXT_MUTED: D2D1_COLOR_F = rgba(203, 210, 220, 0.96); // #CBD2DC
const TEXT_CRIMSON: D2D1_COLOR_F = rgba(235, 118, 118, 0.96);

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
        lang: Language,
        active: bool,
        dota_rect: Option<(i32, i32, u32, u32)>,
        scene: &OverlayScene,
    ) {
        let has_content = scene.shop_open
            || scene.reward.is_some()
            || scene.socket_picker.is_some()
            || scene.skill_hint.is_some()
            || scene.hero_pick_grid.is_some()
            || scene.perk_tree.is_some();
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
        render_midway_overlay(&self.target.dc, gfx, lang, scene, w, h, dpi);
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

/// Map full-screen 16:9 normalized shop coordinates directly to DIP using `Place` (ZERO secondary compression!).
fn shop_norm_to_dip_rect(
    place: &Place,
    r: NormRect,
    w_dip: f32,
    h_dip: f32,
) -> D2D_RECT_F {
    let (x0, y0) = place.shop_norm_to_screen(r.x as f64, r.y as f64);
    let (x1, y1) = place.shop_norm_to_screen((r.x + r.w) as f64, (r.y + r.h) as f64);
    D2D_RECT_F {
        left: x0 * w_dip,
        top: y0 * h_dip,
        right: x1 * w_dip,
        bottom: y1 * h_dip,
    }
}

fn format_delta(v: f32) -> String {
    if v >= 0.0 {
        format!("+{v:.1}%")
    } else {
        format!("{v:.1}%")
    }
}

fn render_reward_overlay(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    lang: Language,
    reward: &RewardOverlayState,
    w_dip: f32,
    h_dip: f32,
    f_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sub: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    if reward.cards.is_empty() {
        return;
    }

    // If walking away / skipping is optimal, render an independent dark-iron & gold banner
    // centered cleanly ABOVE all three reward cards (NEVER pasted onto the middle card's portrait!).
    if reward.skip {
        let min_x = reward
            .cards
            .iter()
            .map(|c| c.x * w_dip)
            .fold(f32::INFINITY, f32::min);
        let max_x = reward
            .cards
            .iter()
            .map(|c| c.x * w_dip)
            .fold(f32::NEG_INFINITY, f32::max);
        let min_y = reward
            .cards
            .iter()
            .map(|c| c.y * h_dip)
            .fold(f32::INFINITY, f32::min);
        let cx = (min_x + max_x) * 0.5;
        let skip_lbl = if lang.is_zh() {
            reward
                .skip_reason_zh
                .as_deref()
                .unwrap_or_else(|| tr(lang, UiKey::OverlaySkipReward))
        } else {
            tr(lang, UiKey::OverlaySkipReward)
        };
        let cw = (skip_lbl.chars().count() as f32 * 11.5 + 36.0).clamp(220.0, 360.0);
        let ch = 34.0f32;
        let top_y = (min_y - 96.0 - ch).max(12.0);
        let left = (cx - cw * 0.5).clamp(8.0, (w_dip - cw - 8.0).max(8.0));
        let card_r = D2D_RECT_F {
            left,
            top: top_y,
            right: left + cw,
            bottom: top_y + ch,
        };
        fill_chamfer_rect(dc, gfx, card_r, 4.0, REWARD_CARD_BG);
        stroke_rect(dc, card_r, GOLD_FRAME, 1.6);
        draw_text_simple(dc, gfx, skip_lbl, f_bold, card_r, GOLD_FRAME);
    }

    // Compute minimum horizontal center-to-center spacing so adjacent cards NEVER collide.
    let mut xs_dip: Vec<f32> = reward.cards.iter().map(|c| c.x * w_dip).collect();
    xs_dip.sort_by(|a, b| a.total_cmp(b));
    let min_spacing_dip = xs_dip
        .windows(2)
        .map(|w| w[1] - w[0])
        .fold(f32::INFINITY, f32::min);
    let max_slot_w = if min_spacing_dip.is_finite() {
        (min_spacing_dip - 10.0).max(80.0)
    } else {
        (w_dip * 0.22).max(120.0)
    };

    for (idx, card) in reward.cards.iter().enumerate() {
        let is_winner = reward.pick_idx == Some(idx);
        let cx = card.x * w_dip;
        let anchor_y = card.y * h_dip;
        let col_cap = (card.card_w * w_dip - 8.0).max(80.0).min(max_slot_w);

        if is_winner {
            let line2_txt = if card.why_zh.is_empty() {
                card.name_zh.clone()
            } else {
                format!("{} · {}", card.name_zh, card.why_zh)
            };
            let max_win_w = col_cap.clamp(112.0, 240.0);
            let est_w = (line2_txt.chars().count() as f32 * 9.5 + 24.0).clamp(112.0, max_win_w);
            let ch = 46.0f32;
            let left = (cx - est_w * 0.5).clamp(8.0, (w_dip - est_w - 8.0).max(8.0));
            // Elevate winning card 10 DIP above normal pills to guarantee clean separation.
            let top = (anchor_y - 22.0 - ch).max(8.0);
            let card_r = D2D_RECT_F {
                left,
                top,
                right: left + est_w,
                bottom: top + ch,
            };

            fill_chamfer_rect(dc, gfx, card_r, 4.0, REWARD_CARD_BG);
            stroke_rect(dc, card_r, EMERALD_BORDER, 1.5);

            // Line 1: `选这个` (#4ADE80) + win delta (#D8B772)
            let delta_txt = format_delta(card.win_delta);
            let l1_left = D2D_RECT_F {
                left: card_r.left + 10.0,
                top: card_r.top + 4.0,
                right: card_r.left + est_w * 0.52,
                bottom: card_r.top + 23.0,
            };
            let l1_right = D2D_RECT_F {
                left: card_r.left + est_w * 0.48,
                top: card_r.top + 4.0,
                right: card_r.right - 10.0,
                bottom: card_r.top + 23.0,
            };
            let pick_lbl = lang.pick10([
                "选这个", "選這個", "Pick", "Выбрать", "これを選択",
                "선택", "Wählen", "Choisir", "Elegir", "Escolher",
            ]);
            draw_text_simple(dc, gfx, pick_lbl, f_bold, l1_left, EMERALD_TEXT);
            draw_text_simple(dc, gfx, &delta_txt, f_bold, l1_right, GOLD_FRAME);

            // Line 2: `名称 · N 局` (#CBD2DC)
            let l2 = D2D_RECT_F {
                left: card_r.left + 8.0,
                top: card_r.top + 23.0,
                right: card_r.right - 8.0,
                bottom: card_r.bottom - 4.0,
            };
            draw_text_simple(dc, gfx, &line2_txt, f_sub, l2, TEXT_MUTED);
        } else {
            // Non-winning card: compact forged-iron pill (`h = 24 DIP`)
            let delta_txt = format_delta(card.win_delta);
            let pill_txt = if card.why_zh.is_empty() {
                delta_txt
            } else {
                format!("{delta_txt} · {}", card.why_zh)
            };
            let max_pill_w = col_cap.clamp(76.0, 180.0);
            let pw = (pill_txt.chars().count() as f32 * 8.0 + 18.0).clamp(76.0, max_pill_w);
            let ph = 24.0f32;
            let left = (cx - pw * 0.5).clamp(8.0, (w_dip - pw - 8.0).max(8.0));
            let top = (anchor_y - 12.0 - ph).max(8.0);
            let pill_r = D2D_RECT_F {
                left,
                top,
                right: left + pw,
                bottom: top + ph,
            };
            fill_chamfer_rect(dc, gfx, pill_r, 3.0, REWARD_PILL_BG);
            stroke_rect(dc, pill_r, BRONZE_MUTED_BORDER, 1.0);
            let txt_col = if card.win_delta < 0.0 {
                TEXT_CRIMSON
            } else {
                TEXT_MUTED
            };
            draw_text_simple(dc, gfx, &pill_txt, f_sub, pill_r, txt_col);
        }
    }
}

fn render_hero_pick_grid_overlay(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    grid: &HeroPickGridOverlay,
    w_dip: f32,
    h_dip: f32,
    f_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    for badge in &grid.badges {
        let r = D2D_RECT_F {
            left: badge.rect.x * w_dip,
            top: badge.rect.y * h_dip,
            right: (badge.rect.x + badge.rect.w) * w_dip,
            bottom: (badge.rect.y + badge.rect.h) * h_dip,
        };
        let is_top1 = badge.rank == 1;
        let frame_col = if is_top1 { EMERALD_TEXT } else { BRIGHT_GOLD };
        let wash_col = if is_top1 { EMERALD_WASH } else { GOLD_FILL };

        // Outer crisp frame around portrait (zero face occlusion)
        let outer = D2D_RECT_F {
            left: r.left - 1.5,
            top: r.top - 1.5,
            right: r.right + 1.5,
            bottom: r.bottom + 1.5,
        };
        fill_rect(dc, r, wash_col);
        stroke_rect(dc, outer, frame_col, if is_top1 { 2.4 } else { 2.0 });

        // Compact `#1 +XX%` badge strictly ABOVE portrait top edge (never covers hero face!)
        let pill_w = (badge.badge_zh.chars().count() as f32 * 7.8 + 12.0).clamp(52.0, 96.0);
        let pill_h = 18.0f32;
        let cx = (r.left + r.right) * 0.5;
        let left = (cx - pill_w * 0.5).clamp(4.0, (w_dip - pill_w - 4.0).max(4.0));
        let top = (outer.top - pill_h - 3.0).max(4.0);
        let pill = D2D_RECT_F {
            left,
            top,
            right: left + pill_w,
            bottom: top + pill_h,
        };
        fill_chamfer_rect(dc, gfx, pill, 2.5, REWARD_CARD_BG);
        stroke_rect(dc, pill, frame_col, 1.1);
        draw_text_simple(dc, gfx, &badge.badge_zh, f_bold, pill, frame_col);
    }
}

fn render_perk_tree_overlay(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    tree: &PerkTreeOverlay,
    w_dip: f32,
    h_dip: f32,
    f_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sub: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    if tree.steps.is_empty() {
        return;
    }

    // Compact summary pill inside the modal's empty left header (left of title, clear of bronze border & Row 0)
    if tree.available_points > 0 {
        let lbl = format!("剩余 {} 点 · 按 1→{} 顺序点亮", tree.available_points, tree.steps.len());
        let pw = (lbl.chars().count() as f32 * 9.5 + 24.0).clamp(180.0, 320.0);
        let ph = 24.0f32;
        let place = Place::of(PixelRect::new(
            0,
            0,
            w_dip.round().max(1.0) as i32,
            h_dip.round().max(1.0) as i32,
        ));
        let (ax, ay) = crate::core::midway::pregame::perk_summary_pill_anchor(&place);
        let left = (ax * w_dip).clamp(8.0, (w_dip - pw - 8.0).max(8.0));
        let top = (ay * h_dip - ph * 0.5).clamp(12.0, (h_dip - ph - 8.0).max(12.0));
        let pill = D2D_RECT_F {
            left,
            top,
            right: left + pw,
            bottom: top + ph,
        };
        fill_chamfer_rect(dc, gfx, pill, 3.5, REWARD_CARD_BG);
        stroke_rect(dc, pill, BRIGHT_GOLD, 1.2);
        draw_text_simple(dc, gfx, &lbl, f_sub, pill, BRIGHT_GOLD);
    }

    for step in &tree.steps {
        let r = D2D_RECT_F {
            left: step.rect.x * w_dip,
            top: step.rect.y * h_dip,
            right: (step.rect.x + step.rect.w) * w_dip,
            bottom: (step.rect.y + step.rect.h) * h_dip,
        };
        let cx = (r.left + r.right) * 0.5;
        let cy = (r.top + r.bottom) * 0.5;
        let rad = ((r.right - r.left).min(r.bottom - r.top) * 0.505).max(10.0);

        // Dark outer contrast halo + bright gold ring
        stroke_circle(dc, cx, cy, rad + 2.0, DARK_HALO, 1.6);
        stroke_circle(dc, cx, cy, rad, BRIGHT_GOLD, 2.5);

        // Numbered order badge (`1`, `2`, `3`, ...) at top-right of the circle
        let bw = if step.order >= 10 { 20.0 } else { 16.0 };
        let bh = 16.0f32;
        let bx = (cx + rad * 0.42).clamp(4.0, (w_dip - bw - 4.0).max(4.0));
        let by = (cy - rad * 1.05).clamp(4.0, (h_dip - bh - 4.0).max(4.0));
        let badge = D2D_RECT_F {
            left: bx,
            top: by,
            right: bx + bw,
            bottom: by + bh,
        };
        fill_chamfer_rect(dc, gfx, badge, 2.5, REWARD_CARD_BG);
        stroke_rect(dc, badge, BRIGHT_GOLD, 1.1);
        draw_text_simple(dc, gfx, &step.order.to_string(), f_bold, badge, BRIGHT_GOLD);
    }
}

/// Direct 3×3 augment socket-picker modal overlay (`选择槽孔应用这个强化至`):
/// - `BestItem`: bright gold frame (`BRIGHT_GOLD` 2.4px + `GOLD_FILL`) + compact outside top-left pill `推荐镶嵌 · {why_zh}`
/// - `AnySocket`: teal frame (`TEAL_FRAME` 2.0px + `TEAL_FILL`) + compact outside top-left pill `任意空槽 · 优先成品`
/// - `Unusable`: zero cell frame, soft pill on right side of title bar `暂不建议 · {reason}`
fn render_socket_picker_overlay(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    picker: &SocketPickerOverlay,
    w_dip: f32,
    h_dip: f32,
    f_sub: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    lang: Language,
) {
    let r = D2D_RECT_F {
        left: picker.rect.x * w_dip,
        top: picker.rect.y * h_dip,
        right: (picker.rect.x + picker.rect.w) * w_dip,
        bottom: (picker.rect.y + picker.rect.h) * h_dip,
    };

    let disp_picker_label: &str = match picker.label_zh.as_str() {
        "先装入 · 合成自动继承" => tr(lang, UiKey::OverlayPreSocketInherit),
        "先留着 · 等出目标装再装" => tr(lang, UiKey::OverlayReserveForItem),
        other if lang != Language::ZhCn && other.starts_with("先留着 · 等出") => {
            tr(lang, UiKey::OverlayReserveForItem)
        }
        other if lang != Language::ZhCn && other.starts_with("先装入 · 继承给") => {
            tr(lang, UiKey::OverlayPreSocketInherit)
        }
        other => other,
    };

    let pill_w = (disp_picker_label.chars().count() as f32 * 10.2 + 16.0).clamp(86.0, 220.0);
    let pill_h = 19.0f32;

    match picker.kind {
        SocketPickerKind::BestItem => {
            fill_rect(dc, r, GOLD_FILL);
            stroke_rect(dc, r, BRIGHT_GOLD, 2.4);
            let left = r.left.clamp(4.0, (w_dip - pill_w - 4.0).max(4.0));
            let top = (r.top - pill_h - 2.0).max(4.0);
            let pill = D2D_RECT_F {
                left,
                top,
                right: left + pill_w,
                bottom: top + pill_h,
            };
            fill_chamfer_rect(dc, gfx, pill, 2.5, REWARD_CARD_BG);
            stroke_rect(dc, pill, BRIGHT_GOLD, 1.2);
            draw_text_simple(dc, gfx, disp_picker_label, f_sub, pill, BRIGHT_GOLD);
        }
        SocketPickerKind::AnySocket => {
            fill_rect(dc, r, TEAL_FILL);
            stroke_rect(dc, r, TEAL_FRAME, 2.0);
            let left = r.left.clamp(4.0, (w_dip - pill_w - 4.0).max(4.0));
            let top = (r.top - pill_h - 2.0).max(4.0);
            let pill = D2D_RECT_F {
                left,
                top,
                right: left + pill_w,
                bottom: top + pill_h,
            };
            fill_chamfer_rect(dc, gfx, pill, 2.5, REWARD_CARD_BG);
            stroke_rect(dc, pill, TEAL_FRAME, 1.1);
            draw_text_simple(dc, gfx, disp_picker_label, f_sub, pill, TEAL_FRAME);
        }
        SocketPickerKind::Unusable => {
            let left = r.left.clamp(4.0, (w_dip - pill_w - 4.0).max(4.0));
            let top = ((r.top + r.bottom - pill_h) * 0.5).clamp(4.0, (h_dip - pill_h - 4.0).max(4.0));
            let pill = D2D_RECT_F {
                left,
                top,
                right: left + pill_w,
                bottom: top + pill_h,
            };
            fill_chamfer_rect(dc, gfx, pill, 2.5, PILL_BG);
            stroke_rect(dc, pill, BRONZE_MUTED_BORDER, 1.0);
            draw_text_simple(dc, gfx, disp_picker_label, f_sub, pill, TEXT_MUTED);
        }
    }
}

/// Direct bottom-HUD Q/W/E/R skill-up highlight (`ability_points > 0` ONLY; 0 points = zero drawing).
/// Anchors to live-detected Dota 2 gold `+` buttons when available, highlights ONLY the single
/// clickable gold `+` button (matching original single-box design) and places `↑ 加点` cleanly ABOVE it.
#[allow(clippy::too_many_arguments)]
fn render_skill_up_direct(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    lang: Language,
    hint: &SkillUpHint,
    hud_plus_buttons: &[NormRect],
    place: &Place,
    w_dip: f32,
    h_dip: f32,
    f_sub: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    if !hint.ready_now {
        return;
    }
    let Some((_icon_nr, plus_nr)) = resolve_hud_skill_rects(
        place,
        hint.slot_index,
        hint.total_slots,
        hint.key_label == "R",
        hud_plus_buttons,
    ) else {
        return;
    };

    // Single crisp gold frame around the clickable `+` upgrade button above the skill icon
    let pr = D2D_RECT_F {
        left: plus_nr.x * w_dip - 1.5,
        top: plus_nr.y * h_dip - 1.5,
        right: (plus_nr.x + plus_nr.w) * w_dip + 1.5,
        bottom: (plus_nr.y + plus_nr.h) * h_dip + 1.5,
    };
    fill_rect(dc, pr, BRIGHT_GOLD_WASH);
    stroke_rect(dc, pr, BRIGHT_GOLD, 2.2);

    // Compact `↑ 加点` tag strictly ABOVE the gold `+` button top edge (never covers `+` or `Q/W/E/R`!)
    let skill_lbl = tr(lang, UiKey::OverlaySkillUp);
    let pill_w = (skill_lbl.chars().count() as f32 * 8.5 + 14.0).clamp(50.0, 88.0);
    let pill_h = 18.0f32;
    let cx = (pr.left + pr.right) * 0.5;
    let left = (cx - pill_w * 0.5).clamp(4.0, (w_dip - pill_w - 4.0).max(4.0));
    let top = (pr.top - pill_h - 4.0).max(4.0);
    let pill = D2D_RECT_F {
        left,
        top,
        right: left + pill_w,
        bottom: top + pill_h,
    };
    fill_chamfer_rect(dc, gfx, pill, 2.5, REWARD_CARD_BG);
    stroke_rect(dc, pill, BRIGHT_GOLD, 1.1);
    draw_text_simple(dc, gfx, skill_lbl, f_sub, pill, BRIGHT_GOLD);
}

/// Pure Direct2D rendering routine for `OverlayScene` (also usable offscreen for verification captures).
pub fn render_midway_overlay(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    lang: Language,
    scene: &OverlayScene,
    client_w: u32,
    client_h: u32,
    dpi: f32,
) {
    let scale = (dpi / 96.0).max(0.5);
    let place = Place::of(PixelRect::new(0, 0, client_w as i32, client_h as i32));
    let w_dip = client_w as f32 / scale;
    let h_dip = client_h as f32 / scale;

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

    // 1. Non-shop overlays: Reward / Hero Pick Grid / 8×8 Perk Tree / Bottom HUD Skill-Up
    if !scene.shop_open {
        if let Some(ref reward) = scene.reward {
            render_reward_overlay(dc, gfx, lang, reward, w_dip, h_dip, &f_bold, &f_sub);
            return;
        }
        if let Some(ref grid) = scene.hero_pick_grid {
            render_hero_pick_grid_overlay(dc, gfx, grid, w_dip, h_dip, &f_bold);
            return;
        }
        if let Some(ref tree) = scene.perk_tree {
            render_perk_tree_overlay(dc, gfx, tree, w_dip, h_dip, &f_bold, &f_sub);
            return;
        }
        if let Some(ref picker) = scene.socket_picker {
            render_socket_picker_overlay(dc, gfx, picker, w_dip, h_dip, &f_sub, lang);
            return;
        }
        // Pure-GSI Skill-Up direct highlight on bottom HUD Q/W/E/R icon (`ability_points > 0` only)
        if let Some(ref hint) = scene.skill_hint {
            render_skill_up_direct(
                dc,
                gfx,
                lang,
                hint,
                &scene.hud_plus_buttons,
                &place,
                w_dip,
                h_dip,
                &f_sub,
            );
        }
        return;
    }

    // 3. Shop phase highlight boxes (full-screen 16:9 Place mapping, ZERO secondary compression,
    //    and STRICTLY NO `1-2-3` purchase order numbers!)
    for b in &scene.boxes {
        let r = shop_norm_to_dip_rect(&place, b.rect, w_dip, h_dip);
        let (frame_col, fill_col, dashed, stroke_w) = match b.kind {
            HighlightKind::TargetFinished => (
                if b.is_antique {
                    if b.secondary { ANTIQUE_FRAME_SEC } else { ANTIQUE_FRAME }
                } else if b.secondary {
                    GOLD_FRAME_SEC
                } else {
                    GOLD_FRAME
                },
                if b.secondary { GOLD_FILL_SEC } else { GOLD_FILL },
                false,
                if b.secondary { 1.35 } else { 2.4 },
            ),
            HighlightKind::TargetPart => (
                if b.secondary { TEAL_FRAME_SEC } else { TEAL_FRAME },
                if b.secondary { TEAL_FILL_SEC } else { TEAL_FILL },
                false,
                if b.secondary { 1.35 } else { 2.2 },
            ),
            HighlightKind::HighValueAugment => (VIOLET_FRAME, VIOLET_FILL, false, 2.2),
            HighlightKind::SuggestPin => (
                if b.secondary { PIN_DASH_FRAME_SEC } else { PIN_DASH_FRAME },
                PIN_FILL,
                true,
                if b.secondary { 1.35 } else { 2.0 },
            ),
            HighlightKind::SuggestUnpin => (UNPIN_DASH_FRAME, UNPIN_FILL, true, 2.0),
            HighlightKind::EarlyFiller => (AMBER_FILLER_FRAME, rgba(216, 168, 86, 0.08), true, 1.4),
        };

        fill_rect(dc, r, fill_col);
        if dashed {
            stroke_dashed_rect(dc, gfx, r, frame_col, stroke_w);
        } else {
            stroke_rect(dc, r, frame_col, stroke_w);
        }

        // Top tag pill aligned inside/above the top edge of the box (localized for 10 languages)
        let owned_disp_label: String;
        let disp_label: &str = if let Some(rest) = b.label_zh.strip_prefix("特惠魔晶 ") {
            owned_disp_label = format!("{} {rest}", tr(lang, UiKey::OverlayLtoShard));
            &owned_disp_label
        } else if let Some(rest) = b.label_zh.strip_prefix("魔晶 ") {
            owned_disp_label = format!("{} {rest}", tr(lang, UiKey::OverlayShard));
            &owned_disp_label
        } else {
            match b.label_zh.as_str() {
                "锁定此列" => tr(lang, UiKey::OverlayPinColumn),
                "锁定" => tr(lang, UiKey::OverlayPin),
                "已锁" => tr(lang, UiKey::OverlayPinned),
                "先锁 · 留后期" => tr(lang, UiKey::OverlayPinForLate),
                "已锁 · 留后期" => tr(lang, UiKey::OverlayPinnedForLate),
                "建议解锁" => tr(lang, UiKey::OverlaySuggestUnpin),
                "可合成" => tr(lang, UiKey::OverlayCraftable),
                "魔晶" => tr(lang, UiKey::OverlayShard),
                other => other,
            }
        };
        let pill_w = (disp_label.chars().count() as f32 * 10.5 + 16.0).clamp(56.0, 210.0);
        let pill_h = 19.0f32;
        let pill = D2D_RECT_F {
            left: r.left,
            top: (r.top - pill_h - 2.0).max(4.0),
            right: r.left + pill_w,
            bottom: (r.top - 2.0).max(4.0 + pill_h),
        };
        let pill_bg = if b.is_antique {
            ANTIQUE_BADGE_BG
        } else {
            PILL_BG
        };
        fill_chamfer_rect(dc, gfx, pill, 3.0, pill_bg);
        stroke_rect(dc, pill, frame_col, if b.secondary { 0.85 } else { 1.0 });
        draw_text_simple(dc, gfx, disp_label, &f_bold, pill, frame_col);

        // Track right edge of top pill so optional secondary pill stays clear.
        let pill_right_edge = pill.right;

        // Optional secondary pill: placed cleanly on the TOP border (beside the main pill) or
        // top-right inside edge so it NEVER covers the card's bottom price (`2,400`, `总计: 2,875`)!
        if let Some(ref raw_sub) = b.sub_label_zh {
            let clean_sub = if raw_sub.contains('_') {
                crate::core::midway::augment::sanitize_affix_label(raw_sub)
            } else {
                raw_sub.clone()
            };
            let sub = clean_sub.as_str();
            let box_w = (r.right - r.left).max(40.0);
            let sub_w = (sub.chars().count() as f32 * 9.0 + 12.0).clamp(48.0, (box_w - 6.0).max(48.0));
            let sub_h = 17.0f32;
            let fits_top_row = pill_right_edge + 4.0 + sub_w <= r.right;
            let sub_top = if fits_top_row {
                (r.top - sub_h - 2.0).max(4.0)
            } else {
                r.top + 3.0
            };
            let sub_r = D2D_RECT_F {
                left: if fits_top_row {
                    (r.right - sub_w).max(pill_right_edge + 4.0)
                } else {
                    (r.right - sub_w - 3.0).max(r.left + 3.0)
                },
                top: sub_top,
                right: if fits_top_row { r.right } else { r.right - 3.0 },
                bottom: sub_top + sub_h,
            };
            let sub_col = if sub.contains("强化") {
                VIOLET_FRAME
            } else {
                TEXT_MUTED
            };
            fill_chamfer_rect(dc, gfx, sub_r, 2.5, PILL_BG);
            stroke_rect(dc, sub_r, sub_col, 0.9);
            draw_text_simple(dc, gfx, sub, &f_sub, sub_r, sub_col);
        }
    }

    // 4. Reroll bronze halo (STRICTLY gated by unread == 0 and 0 buyable/pinnable hits)
    if scene.show_reroll_hint {
        if let Some(rr) = scene.reroll_rect {
            let r = shop_norm_to_dip_rect(&place, rr, w_dip, h_dip);
            let outer = D2D_RECT_F {
                left: r.left - 3.0,
                top: r.top - 3.0,
                right: r.right + 3.0,
                bottom: r.bottom + 3.0,
            };
            fill_rect(dc, outer, REROLL_WASH);
            stroke_rect(dc, outer, REROLL_HALO, 2.0);
            let lbl = if scene.reroll_label_zh.is_empty() || scene.reroll_label_zh == "刷新商店" {
                tr(lang, UiKey::OverlayReroll)
            } else if scene.reroll_label_zh.contains("免费") {
                tr(lang, UiKey::OverlayFreeReroll)
            } else if lang.is_zh() {
                &scene.reroll_label_zh
            } else {
                tr(lang, UiKey::OverlayReroll)
            };
            let badge_w = (lbl.chars().count() as f32 * 9.0 + 18.0).clamp(84.0, 140.0);
            let badge = D2D_RECT_F {
                left: outer.right + 8.0,
                top: outer.top + 4.0,
                right: outer.right + 8.0 + badge_w,
                bottom: outer.bottom - 4.0,
            };
            fill_chamfer_rect(dc, gfx, badge, 3.0, PILL_BG);
            stroke_rect(dc, badge, REROLL_HALO, 1.1);
            draw_text_simple(dc, gfx, lbl, &f_bold, badge, GOLD_FRAME);
        }
    }

    // 5. Non-blocking partial unread pill in top-right of shop ONLY when unread > 0 for >= 1500ms
    if scene.occluded_hint {
        let anchor = shop_norm_to_dip_rect(
            &place,
            NormRect {
                x: 0.78,
                y: 0.085,
                w: 0.01,
                h: 0.01,
            },
            w_dip,
            h_dip,
        );
        let occ_lbl = tr(lang, UiKey::OverlayOccludedHint);
        let tip_w = (occ_lbl.chars().count() as f32 * 9.0 + 20.0).clamp(160.0, 240.0);
        let tip = D2D_RECT_F {
            left: (anchor.left - tip_w).max(8.0),
            top: anchor.top.max(8.0),
            right: anchor.left.max(8.0 + tip_w),
            bottom: anchor.top.max(8.0) + 22.0,
        };
        fill_chamfer_rect(dc, gfx, tip, 3.0, PILL_BG);
        stroke_rect(dc, tip, PIN_DASH_FRAME, 0.9);
        draw_text_simple(dc, gfx, occ_lbl, &f_sub, tip, TEXT_MUTED);
    }

    // 5b. Final-shop minimal pill (`末关清仓`) at top-center of shop
    if scene.is_final_shop {
        let anchor = shop_norm_to_dip_rect(
            &place,
            NormRect {
                x: 0.455,
                y: 0.088,
                w: 0.09,
                h: 0.024,
            },
            w_dip,
            h_dip,
        );
        let final_lbl = tr(lang, UiKey::OverlayFinalShop);
        let pill_w = (final_lbl.chars().count() as f32 * 9.5 + 18.0).clamp(80.0, 148.0);
        let cx = (anchor.left + anchor.right) * 0.5;
        let tip = D2D_RECT_F {
            left: (cx - pill_w * 0.5).max(8.0),
            top: anchor.top.max(8.0),
            right: (cx + pill_w * 0.5).max(8.0 + pill_w),
            bottom: anchor.top.max(8.0) + 22.0,
        };
        fill_chamfer_rect(dc, gfx, tip, 3.0, PILL_BG);
        stroke_rect(dc, tip, GOLD_FRAME, 1.1);
        draw_text_simple(dc, gfx, final_lbl, &f_bold, tip, GOLD_FRAME);
    }

    // 5c. 0-Star empty-state bright-gold chamfered banner centered cleanly above main shop columns
    //     (vanishes immediately on >= 1 star; reroll hint is force-disabled while no_starred_targets).
    if scene.no_starred_targets {
        let anchor = shop_norm_to_dip_rect(
            &place,
            NormRect {
                x: 0.25,
                y: 0.118,
                w: 0.50,
                h: 0.028,
            },
            w_dip,
            h_dip,
        );
        let empty_lbl = tr(lang, UiKey::OverlayEmptyStar);
        let pill_w = (empty_lbl.chars().count() as f32 * 10.5 + 32.0).clamp(260.0, 420.0);
        let pill_h = 30.0f32;
        let cx = (anchor.left + anchor.right) * 0.5;
        let left = (cx - pill_w * 0.5).clamp(8.0, (w_dip - pill_w - 8.0).max(8.0));
        let top = anchor.top.max(8.0);
        let tip = D2D_RECT_F {
            left,
            top,
            right: left + pill_w,
            bottom: top + pill_h,
        };
        fill_chamfer_rect(dc, gfx, tip, 4.0, REWARD_CARD_BG);
        stroke_rect(dc, tip, BRIGHT_GOLD, 1.6);
        draw_text_simple(
            dc,
            gfx,
            empty_lbl,
            &f_bold,
            tip,
            BRIGHT_GOLD,
        );
    }

    // 5d. Subtle visitor item-custody pill (`访客寄存 · {item}`, localized prefix, zero round tags)
    if let Some(ref notice) = scene.held_visitor_notice_zh {
        let localized_notice = if let Some(rest) = notice.strip_prefix("访客寄存") {
            format!("{}{rest}", tr(lang, UiKey::OverlayVisitorCustody))
        } else {
            notice.clone()
        };
        let anchor = shop_norm_to_dip_rect(
            &place,
            NormRect {
                x: 0.72,
                y: 0.082,
                w: 0.16,
                h: 0.024,
            },
            w_dip,
            h_dip,
        );
        let pill_w = (localized_notice.chars().count() as f32 * 10.0 + 20.0).clamp(112.0, 240.0);
        let pill_h = 22.0f32;
        let left = anchor.left.clamp(8.0, (w_dip - pill_w - 8.0).max(8.0));
        let top = anchor.top.max(8.0);
        let tip = D2D_RECT_F {
            left,
            top,
            right: left + pill_w,
            bottom: top + pill_h,
        };
        fill_chamfer_rect(dc, gfx, tip, 3.0, PILL_BG);
        stroke_rect(dc, tip, GOLD_FRAME, 1.1);
        draw_text_simple(dc, gfx, &localized_notice, &f_bold, tip, GOLD_FRAME);
    }

    // 5e. Clean empty-shop save-gold pill (`本轮无目标 · 建议攒钱`) centered right above the bottom gold/reroll bar
    //     ONLY when shop is cleanly read (`unread == 0`), user has starred targets, 0 boxes & 0 reroll hint.
    if scene.save_gold_hint {
        let anchor = shop_norm_to_dip_rect(
            &place,
            NormRect {
                x: 0.40,
                y: 0.774,
                w: 0.20,
                h: 0.024,
            },
            w_dip,
            h_dip,
        );
        let save_lbl = tr(lang, UiKey::OverlaySaveGold);
        let pill_w = (save_lbl.chars().count() as f32 * 9.5 + 24.0).clamp(150.0, 260.0);
        let pill_h = 22.0f32;
        let cx = (anchor.left + anchor.right) * 0.5;
        let left = (cx - pill_w * 0.5).clamp(8.0, (w_dip - pill_w - 8.0).max(8.0));
        let top = anchor.top.max(8.0);
        let tip = D2D_RECT_F {
            left,
            top,
            right: left + pill_w,
            bottom: top + pill_h,
        };
        fill_chamfer_rect(dc, gfx, tip, 3.0, PILL_BG);
        stroke_rect(dc, tip, PIN_DASH_FRAME, 1.0);
        draw_text_simple(dc, gfx, save_lbl, &f_sub, tip, TEXT_MUTED);
    }
}
