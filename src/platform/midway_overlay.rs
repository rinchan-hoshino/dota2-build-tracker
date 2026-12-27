//! Window 1: Full-screen transparent, 100% click-through DirectComposition overlay
//! tracking the Dota 2 client area for Mode 2 (Midway of Madness).
//!
//! Strictly enforces:
//! - Always `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST`
//! - NEVER excludes itself from display-affinity screen capture
//! - Zero mouse interference (`WM_NCHITTEST` -> `HTTRANSPARENT`, `WM_MOUSEACTIVATE` -> `MA_NOACTIVATE`)
//! - ZERO top-center hero-selection black strip (hero-pick recs live inside Window 2)
//! - ZERO `1-2-3` purchase order numbers, zero achievement UI

use crate::core::midway::mom_engine::{RewardOverlayState, SkillUpHint};
use crate::core::midway::mom_place::{PixelRect, Place};
use crate::core::midway::shop::{HighlightKind, NormRect, OverlayScene};
use crate::core::midway::vision::ShopGeometry;
use crate::platform::d2d::{
    draw_text_simple, fill_chamfer_rect, fill_rect, rgba, stroke_dashed_rect, stroke_rect,
    DCompTarget, GraphicsEngine,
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
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, HTTRANSPARENT, HWND_TOPMOST, MA_NOACTIVATE, SWP_NOACTIVATE,
    SWP_NOOWNERZORDER, SWP_SHOWWINDOW, SW_HIDE, WM_MOUSEACTIVATE, WM_NCHITTEST, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const OVERLAY_CLASS_NAME: &str = "FulcrumMidwayOverlayClass";

// Spec §3 semantic overlay palette (Forged-Iron dark backing + high-contrast semantic frames)
const GOLD_FRAME: D2D1_COLOR_F = rgba(216, 183, 114, 0.96); // #D8B772
const GOLD_FILL: D2D1_COLOR_F = rgba(216, 183, 114, 0.11);
const ANTIQUE_FRAME: D2D1_COLOR_F = rgba(196, 134, 245, 0.96);
const ANTIQUE_BADGE_BG: D2D1_COLOR_F = rgba(46, 22, 68, 0.94);

const TEAL_FRAME: D2D1_COLOR_F = rgba(56, 178, 172, 0.96); // #38B2AC
const TEAL_FILL: D2D1_COLOR_F = rgba(56, 178, 172, 0.10);

const VIOLET_FRAME: D2D1_COLOR_F = rgba(167, 139, 250, 0.96); // #A78BFA
const VIOLET_FILL: D2D1_COLOR_F = rgba(167, 139, 250, 0.13);

const PIN_DASH_FRAME: D2D1_COLOR_F = rgba(196, 162, 98, 0.86);
const PIN_FILL: D2D1_COLOR_F = rgba(24, 22, 18, 0.22);

const AMBER_FILLER_FRAME: D2D1_COLOR_F = rgba(216, 168, 86, 0.78);
const REROLL_HALO: D2D1_COLOR_F = rgba(184, 151, 88, 0.92); // #B89758
const REROLL_WASH: D2D1_COLOR_F = rgba(184, 151, 88, 0.16);

const REWARD_CARD_BG: D2D1_COLOR_F = rgba(18, 22, 30, 0.94); // #12161E 94%
const REWARD_PILL_BG: D2D1_COLOR_F = rgba(18, 22, 30, 0.88); // #12161E 88%
const EMERALD_BORDER: D2D1_COLOR_F = rgba(62, 142, 99, 0.96); // #3E8E63
const EMERALD_TEXT: D2D1_COLOR_F = rgba(74, 222, 128, 1.0); // #4ADE80
const BRONZE_MUTED_BORDER: D2D1_COLOR_F = rgba(91, 75, 48, 0.92); // #5B4B30
const SKILL_BORDER: D2D1_COLOR_F = rgba(184, 151, 88, 0.96); // #B89758

const PILL_BG: D2D1_COLOR_F = rgba(14, 17, 23, 0.93);
const TEXT_IVORY: D2D1_COLOR_F = rgba(238, 232, 218, 1.0);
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
        active: bool,
        dota_rect: Option<(i32, i32, u32, u32)>,
        scene: &OverlayScene,
    ) {
        // Spec §3.1: Hero selection overlay is COMPLETELY REMOVED from Window 1.
        let has_content =
            scene.shop_open || scene.reward.is_some() || scene.skill_hint.is_some();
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
    reward: &RewardOverlayState,
    w_dip: f32,
    h_dip: f32,
    f_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sub: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    if reward.cards.is_empty() {
        return;
    }

    // If walking away / skipping is optimal, render a crisp skip card centered above the middle card.
    if reward.skip {
        let mid = &reward.cards[reward.cards.len() / 2];
        let cx = mid.x * w_dip;
        let top_y = (mid.y * h_dip - 12.0 - 48.0).max(8.0);
        let cw = 186.0f32;
        let ch = 46.0f32;
        let card_r = D2D_RECT_F {
            left: (cx - cw * 0.5).clamp(8.0, (w_dip - cw - 8.0).max(8.0)),
            top: top_y,
            right: (cx + cw * 0.5).clamp(8.0 + cw, (w_dip - 8.0).max(8.0 + cw)),
            bottom: top_y + ch,
        };
        fill_chamfer_rect(dc, gfx, card_r, 4.0, REWARD_CARD_BG);
        stroke_rect(dc, card_r, GOLD_FRAME, 1.5);
        let line1 = D2D_RECT_F {
            left: card_r.left + 8.0,
            top: card_r.top + 4.0,
            right: card_r.right - 8.0,
            bottom: card_r.top + 23.0,
        };
        let line2 = D2D_RECT_F {
            left: card_r.left + 8.0,
            top: card_r.top + 23.0,
            right: card_r.right - 8.0,
            bottom: card_r.bottom - 4.0,
        };
        let skip_lbl = reward
            .skip_reason_zh
            .as_deref()
            .unwrap_or("建议跳过");
        draw_text_simple(dc, gfx, skip_lbl, f_bold, line1, GOLD_FRAME);
        draw_text_simple(dc, gfx, &reward.npc_zh, f_sub, line2, TEXT_MUTED);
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
            draw_text_simple(dc, gfx, "选这个", f_bold, l1_left, EMERALD_TEXT);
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
            let top = if reward.skip && idx == reward.cards.len() / 2 {
                (anchor_y - 12.0 - ph).max(60.0)
            } else {
                (anchor_y - 12.0 - ph).max(8.0)
            };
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

fn render_skill_up_pill(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    hint: &SkillUpHint,
    client_w: u32,
    client_h: u32,
    scale: f32,
    f_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_lead: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    let place = Place::of(PixelRect::new(0, 0, client_w as i32, client_h as i32));
    // Position cleanly to the left of the bottom-center Dota 2 hero portrait HUD via Place normalized coords.
    let (nx, ny) = place.mid_norm_to_screen(0.285, 0.895);
    let w_dip = client_w as f32 / scale;
    let h_dip = client_h as f32 / scale;

    let label = format!("学习 · {}", hint.ability_zh);
    let key_box_w = 24.0f32;
    let text_w = (label.chars().count() as f32 * 10.5 + 18.0).clamp(92.0, 210.0);
    let pill_w = key_box_w + text_w + 14.0;
    let pill_h = 34.0f32;

    let right = (nx * w_dip).clamp(pill_w + 8.0, (w_dip - 8.0).max(pill_w + 8.0));
    let left = right - pill_w;
    let top = (ny * h_dip - pill_h * 0.5).clamp(8.0, (h_dip - pill_h - 8.0).max(8.0));
    let pill_r = D2D_RECT_F {
        left,
        top,
        right,
        bottom: top + pill_h,
    };

    fill_chamfer_rect(dc, gfx, pill_r, 4.0, REWARD_CARD_BG);
    stroke_rect(dc, pill_r, SKILL_BORDER, 1.4);

    let key_r = D2D_RECT_F {
        left: pill_r.left + 6.0,
        top: pill_r.top + 6.0,
        right: pill_r.left + 6.0 + key_box_w,
        bottom: pill_r.bottom - 6.0,
    };
    fill_chamfer_rect(dc, gfx, key_r, 2.5, rgba(48, 38, 22, 0.96));
    stroke_rect(dc, key_r, GOLD_FRAME, 1.0);
    draw_text_simple(dc, gfx, &hint.key_label, f_bold, key_r, GOLD_FRAME);

    let lbl_r = D2D_RECT_F {
        left: key_r.right + 8.0,
        top: pill_r.top,
        right: pill_r.right - 6.0,
        bottom: pill_r.bottom,
    };
    draw_text_simple(dc, gfx, &label, f_lead, lbl_r, TEXT_IVORY);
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
    let Ok(f_lead) = gfx.create_text_format(
        11.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    // 1. Reward / Visitor Overlay (Crumpy / Door Prize / 17 Visitors) when shop is closed
    if !scene.shop_open {
        if let Some(ref reward) = scene.reward {
            render_reward_overlay(dc, gfx, reward, w_dip, h_dip, &f_bold, &f_sub);
            return;
        }
        // 2. Pure-GSI Skill-Up Pill beside bottom-center hero portrait (only when !shop_open && reward.is_none())
        if let Some(ref hint) = scene.skill_hint {
            render_skill_up_pill(dc, gfx, hint, client_w, client_h, scale, &f_bold, &f_lead);
        }
        return;
    }

    // 3. Shop phase highlight boxes (STRICTLY NO `1-2-3` purchase order numbers!)
    for b in &scene.boxes {
        let r = norm_to_dip_rect(&geom, b.rect, scale, true);
        let (frame_col, fill_col, dashed, stroke_w) = match b.kind {
            HighlightKind::TargetFinished => (
                if b.is_antique { ANTIQUE_FRAME } else { GOLD_FRAME },
                GOLD_FILL,
                false,
                2.2,
            ),
            HighlightKind::TargetPart => (TEAL_FRAME, TEAL_FILL, false, 2.0),
            HighlightKind::HighValueAugment => (VIOLET_FRAME, VIOLET_FILL, false, 2.2),
            HighlightKind::SuggestPin => (PIN_DASH_FRAME, PIN_FILL, true, 2.0),
            HighlightKind::EarlyFiller => (AMBER_FILLER_FRAME, rgba(216, 168, 86, 0.08), true, 1.6),
        };

        fill_rect(dc, r, fill_col);
        if dashed {
            stroke_dashed_rect(dc, gfx, r, frame_col, stroke_w);
        } else {
            stroke_rect(dc, r, frame_col, stroke_w);
        }

        // Top tag pill above the box
        let pill_w = (b.label_zh.chars().count() as f32 * 10.5 + 16.0).clamp(56.0, 180.0);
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

        // Optional secondary pill at bottom (e.g. affix name or missing gold)
        if let Some(ref raw_sub) = b.sub_label_zh {
            let clean_sub = if raw_sub.contains('_') {
                crate::core::midway::augment::sanitize_affix_label(raw_sub)
            } else {
                raw_sub.clone()
            };
            let sub = clean_sub.as_str();
            let sub_w = (sub.chars().count() as f32 * 9.5 + 14.0).clamp(52.0, 176.0);
            let sub_r = D2D_RECT_F {
                left: r.left,
                top: r.bottom + 2.0,
                right: r.left + sub_w,
                bottom: r.bottom + 20.0,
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
                "刷新商店"
            } else {
                &scene.reroll_label_zh
            };
            let badge = D2D_RECT_F {
                left: outer.right + 8.0,
                top: outer.top + 4.0,
                right: outer.right + 104.0,
                bottom: outer.bottom - 4.0,
            };
            fill_chamfer_rect(dc, gfx, badge, 3.0, PILL_BG);
            stroke_rect(dc, badge, REROLL_HALO, 1.1);
            draw_text_simple(dc, gfx, lbl, &f_bold, badge, GOLD_FRAME);
        }
    }

    // 5. Non-blocking partial unread pill in top-right of shop ONLY when unread > 0 for >= 1500ms
    if scene.occluded_hint {
        let anchor = norm_to_dip_rect(
            &geom,
            NormRect {
                x: 0.72,
                y: 0.04,
                w: 0.01,
                h: 0.01,
            },
            scale,
            true,
        );
        let tip_w = 186.0f32;
        let tip = D2D_RECT_F {
            left: (anchor.left - tip_w).max(8.0),
            top: anchor.top.max(8.0),
            right: anchor.left.max(8.0 + tip_w),
            bottom: anchor.top.max(8.0) + 22.0,
        };
        fill_chamfer_rect(dc, gfx, tip, 3.0, PILL_BG);
        stroke_rect(dc, tip, PIN_DASH_FRAME, 0.9);
        draw_text_simple(dc, gfx, "部分栏目未识别，移开遮挡", &f_sub, tip, TEXT_MUTED);
    }
}
