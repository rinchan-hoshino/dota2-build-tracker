//! Window 1: Full-screen transparent, 100% click-through DirectComposition overlay
//! tracking the Dota 2 client area for Mode 2 (Midway of Madness).
//!
//! Strictly enforces:
//! - Always `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST`
//! - NEVER excludes itself from display-affinity screen capture (`WDA_EXCLUDEFROMCAPTURE` forbidden)
//! - Zero mouse interference (`WM_NCHITTEST` -> `HTTRANSPARENT`, `WM_MOUSEACTIVATE` -> `MA_NOACTIVATE`)
//! - V2b 4-state closed frame visual hierarchy + bottom pure-black safe-zone 4-color legend strip
//! - 100% i18n typed formatters (zero bare CJK literals)

use crate::core::i18n::{
    format_dual_aug_verdict, format_overlay_tag, format_reroll_tag, format_reward_banner,
    format_reward_pick_prefix, format_reward_reason, format_skill_up_label, format_socket_hint,
    format_visitor_custody, shop_legend_labels, tr, visitor_option_name, Language, UiKey,
};
use crate::core::midway::mom_engine::{RewardOverlayState, SkillUpHint};
use crate::core::midway::mom_place::{PixelRect, Place};
use crate::core::midway::pregame::{
    resolve_hud_skill_rects, HeroPickGridOverlay, PerkTreeOverlay, SocketPickerKind,
    SocketPickerOverlay,
};
use crate::core::midway::shop::{HighlightKind, NormRect, OverlayScene, OverlayTag};
use crate::platform::d2d::{
    draw_text_simple, fill_chamfer_rect, fill_linear_gradient_v, fill_rect, rgba, stroke_circle,
    stroke_dashed_rect, stroke_rect, DCompTarget, GraphicsEngine,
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

const OVERLAY_CLASS_NAME: &str = "DbtMidwayOverlayClass";

// ============================================================================
// V2b §1.2 Exact 5-Dimensional Semantic Palette (4-State Closed Frames)
// ============================================================================

// L1 Primary Buy: amber bright gold `#F3C35A`, 2.6px solid + 10px warm outer glow
const PRIMARY_GOLD_FRAME: D2D1_COLOR_F = rgba(243, 195, 90, 0.98); // #F3C35A
const AMBER_STAR_FRAME: D2D1_COLOR_F = rgba(255, 184, 48, 0.98); // #FFB830 amber-gold skill star
const PRIMARY_GOLD_FILL: D2D1_COLOR_F = rgba(243, 195, 90, 0.12);
const PRIMARY_GOLD_BADGE_TOP: D2D1_COLOR_F = rgba(243, 195, 90, 0.98); // #F3C35A
const PRIMARY_GOLD_BADGE_BOT: D2D1_COLOR_F = rgba(217, 164, 56, 0.98); // #D9A438
const PRIMARY_GOLD_BADGE_TEXT: D2D1_COLOR_F = rgba(20, 14, 5, 1.0); // #140E05

// L1 Core Augment: crystal violet `#D977F8`, 2.4px solid + 9px violet outer glow
const CORE_AUG_FRAME: D2D1_COLOR_F = rgba(217, 119, 248, 0.98); // #D977F8
const CORE_AUG_FILL: D2D1_COLOR_F = rgba(217, 119, 248, 0.11);
const CORE_AUG_BADGE_BG: D2D1_COLOR_F = rgba(184, 76, 224, 0.96); // #B84CE0
const CORE_AUG_BADGE_BORDER: D2D1_COLOR_F = rgba(233, 168, 255, 0.98); // #E9A8FF
const PURE_WHITE: D2D1_COLOR_F = rgba(255, 255, 255, 1.0);

// L1 Pin / Unpin Management: forged bronze dashed `#D49B4B` / coral bronze dashed `#E06C5A`
const PIN_FRAME: D2D1_COLOR_F = rgba(212, 155, 75, 0.95); // #D49B4B
const PIN_SETTLED_FRAME: D2D1_COLOR_F = rgba(176, 134, 74, 0.78);
const PIN_FILL: D2D1_COLOR_F = rgba(212, 155, 75, 0.09);
const PIN_SETTLED_FILL: D2D1_COLOR_F = rgba(212, 155, 75, 0.05);
const PIN_BADGE_BG: D2D1_COLOR_F = rgba(58, 40, 20, 0.95); // #3A2814

const UNPIN_FRAME: D2D1_COLOR_F = rgba(224, 108, 90, 0.96); // #E06C5A
const UNPIN_FILL: D2D1_COLOR_F = rgba(224, 108, 90, 0.10);
const UNPIN_BADGE_BG: D2D1_COLOR_F = rgba(62, 26, 22, 0.95); // #3E1A16
const UNPIN_BADGE_TEXT: D2D1_COLOR_F = rgba(255, 155, 138, 1.0); // #FF9B8A

// L2 Kit Option: mist-teal `#68CCD4` (alpha 0.90), 1.8px complete 4-sided solid, STRICTLY ZERO glow
const KIT_OPT_FRAME: D2D1_COLOR_F = rgba(104, 204, 212, 0.90); // #68CCD4
const KIT_OPT_FILL: D2D1_COLOR_F = rgba(104, 204, 212, 0.08);
const KIT_OPT_BADGE_BG: D2D1_COLOR_F = rgba(12, 22, 28, 0.92);
const KIT_OPT_BADGE_TEXT: D2D1_COLOR_F = rgba(184, 242, 246, 1.0); // #B8F2F6

// Bottom pure-black safe-zone legend bar (`x: 2020..3050, y: 2052..2108` at 4K 3840x2160)
const LEGEND_BAR_BG: D2D1_COLOR_F = rgba(17, 13, 26, 0.90);
const LEGEND_BAR_BORDER: D2D1_COLOR_F = rgba(122, 97, 58, 0.95); // #7A613A
const LEGEND_GOLD_FILL: D2D1_COLOR_F = rgba(243, 195, 90, 0.18);
const LEGEND_VIOLET_FILL: D2D1_COLOR_F = rgba(217, 119, 248, 0.18);
const LEGEND_TEAL_FILL: D2D1_COLOR_F = rgba(104, 204, 212, 0.12);
const LEGEND_LABEL_TEXT: D2D1_COLOR_F = rgba(232, 226, 214, 0.96);

const SHOP_LEGEND_SAFE_RECT: NormRect = NormRect {
    x: 2020.0 / 3840.0,
    y: 2052.0 / 2160.0,
    w: (3050.0 - 2020.0) / 3840.0,
    h: (2108.0 - 2052.0) / 2160.0,
};

// Shared non-shop / banner accents
const REWARD_CARD_BG: D2D1_COLOR_F = rgba(18, 22, 30, 0.94); // #12161E 94%
const REWARD_PILL_BG: D2D1_COLOR_F = rgba(18, 22, 30, 0.88); // #12161E 88%
const EMERALD_TEXT: D2D1_COLOR_F = rgba(74, 222, 128, 1.0); // #4ADE80
const EMERALD_WASH: D2D1_COLOR_F = rgba(74, 222, 128, 0.12);
const BRONZE_MUTED_BORDER: D2D1_COLOR_F = rgba(91, 75, 48, 0.92); // #5B4B30
const DARK_HALO: D2D1_COLOR_F = rgba(10, 12, 16, 0.80);
const PILL_BG: D2D1_COLOR_F = rgba(17, 13, 26, 0.93);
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
        let title_w = to_wide_null("Dota 2 Build Tracker Overlay");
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

/// Map full-screen 16:9 normalized shop coordinates directly to DIP using `Place`.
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

fn inflate_rect(r: D2D_RECT_F, pad: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left - pad,
        top: r.top - pad,
        right: r.right + pad,
        bottom: r.bottom + pad,
    }
}

/// Multi-pass concentric outer glow approximation for L1 frames (`PrimaryBuy`, `CoreAugment`, `Pin/Unpin`).
/// Never called for `KitOption` (L2 strictly zero outer glow).
fn draw_outer_glow(
    dc: &ID2D1DeviceContext,
    rect: D2D_RECT_F,
    r_u8: u8,
    g_u8: u8,
    b_u8: u8,
    peak_alpha: f32,
    spread_dip: f32,
) {
    if spread_dip <= 0.5 || peak_alpha <= 0.01 {
        return;
    }
    let rings: [(f32, f32, f32); 3] = [
        (spread_dip * 0.18, spread_dip * 0.24, peak_alpha * 0.72),
        (spread_dip * 0.44, spread_dip * 0.30, peak_alpha * 0.38),
        (spread_dip * 0.76, spread_dip * 0.36, peak_alpha * 0.16),
    ];
    for (pad, width, alpha) in rings {
        stroke_rect(
            dc,
            inflate_rect(rect, pad),
            rgba(r_u8, g_u8, b_u8, alpha),
            width.max(1.2),
        );
    }
}

fn estimate_label_width(text: &str, font_px: f32) -> f32 {
    let units: f32 = text
        .chars()
        .map(|ch| {
            if ch.is_ascii() {
                0.62
            } else {
                1.05
            }
        })
        .sum();
    units * font_px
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
    (w_dip, h_dip): (f32, f32),
    f_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sub: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    if reward.cards.is_empty() {
        return;
    }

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
        let skip_lbl = reward
            .banner
            .map(|b| format_reward_banner(lang, b))
            .unwrap_or_else(|| tr(lang, UiKey::OverlaySkipReward).to_string());
        let cw = (estimate_label_width(&skip_lbl, 11.5) + 34.0).clamp(180.0, 360.0);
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
        stroke_rect(dc, card_r, PRIMARY_GOLD_FRAME, 2.0);
        draw_text_simple(dc, gfx, &skip_lbl, f_bold, card_r, PRIMARY_GOLD_FRAME);
    }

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

    let any_star_fenced = reward.cards.iter().any(|c| c.star_fenced);

    for (idx, card) in reward.cards.iter().enumerate() {
        let is_winner = reward.pick_idx == Some(idx);
        let cx = card.x * w_dip;
        let anchor_y = card.y * h_dip;
        let col_cap = (card.card_w * w_dip - 8.0).max(80.0).min(max_slot_w);
        let reason_txt = format_reward_reason(lang, &card.reason);

        if is_winner {
            let opt_name = if lang == Language::ZhCn && !card.name_zh.is_empty() {
                card.name_zh.clone()
            } else {
                visitor_option_name(lang, &card.id)
            };
            let delta_txt = format_delta(card.win_delta);
            let (win_prefix, frame_col, glow_rgb) = if card.is_starred {
                (
                    tr(lang, UiKey::OverlayStarredSouvPick),
                    PRIMARY_GOLD_FRAME,
                    (243u8, 195u8, 90u8),
                )
            } else if any_star_fenced {
                (
                    tr(lang, UiKey::OverlayDataBest),
                    EMERALD_TEXT,
                    (79u8, 209u8, 136u8),
                )
            } else {
                (
                    format_reward_pick_prefix(lang),
                    PRIMARY_GOLD_FRAME,
                    (243u8, 195u8, 90u8),
                )
            };
            let line1_txt = format!("{win_prefix} · {delta_txt}");
            let line2_txt = if reason_txt.is_empty() {
                opt_name
            } else if reason_txt.starts_with('→') {
                format!("{opt_name} {reason_txt}")
            } else {
                format!("{opt_name} · {reason_txt}")
            };
            let max_win_w = col_cap.clamp(124.0, 270.0);
            let est_w = estimate_label_width(&line1_txt, 11.5)
                .max(estimate_label_width(&line2_txt, 10.0))
                .add_pad(26.0)
                .clamp(124.0, max_win_w);
            let ch = 46.0f32;
            let left = (cx - est_w * 0.5).clamp(8.0, (w_dip - est_w - 8.0).max(8.0));
            let top = (anchor_y - 22.0 - ch).max(8.0);
            let card_r = D2D_RECT_F {
                left,
                top,
                right: left + est_w,
                bottom: top + ch,
            };

            draw_outer_glow(dc, card_r, glow_rgb.0, glow_rgb.1, glow_rgb.2, 0.30, 8.0);
            fill_chamfer_rect(dc, gfx, card_r, 4.0, REWARD_CARD_BG);
            stroke_rect(dc, card_r, frame_col, 2.4);

            let l1 = D2D_RECT_F {
                left: card_r.left + 8.0,
                top: card_r.top + 4.0,
                right: card_r.right - 8.0,
                bottom: card_r.top + 23.0,
            };
            draw_text_simple(dc, gfx, &line1_txt, f_bold, l1, frame_col);

            let l2 = D2D_RECT_F {
                left: card_r.left + 8.0,
                top: card_r.top + 23.0,
                right: card_r.right - 8.0,
                bottom: card_r.bottom - 4.0,
            };
            draw_text_simple(dc, gfx, &line2_txt, f_sub, l2, TEXT_MUTED);
        } else {
            let delta_txt = format_delta(card.win_delta);
            let star_prefix = if card.is_starred {
                if card.is_global_star {
                    format!("#{} · ", tr(lang, UiKey::OverlayStarredAug).trim_start_matches('★'))
                } else {
                    format!("{} · ", tr(lang, UiKey::OverlayStarredAug))
                }
            } else {
                String::new()
            };
            let pill_txt = if reason_txt.is_empty() {
                format!("{star_prefix}{delta_txt}")
            } else if reason_txt.starts_with('→') {
                format!("{star_prefix}{delta_txt} {reason_txt}")
            } else {
                format!("{star_prefix}{delta_txt} · {reason_txt}")
            };
            let max_pill_w = col_cap.clamp(76.0, 210.0);
            let pw = (estimate_label_width(&pill_txt, 10.0) + 18.0).clamp(76.0, max_pill_w);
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
            if card.is_starred {
                stroke_rect(dc, pill_r, PRIMARY_GOLD_FRAME, 1.5);
            } else {
                stroke_rect(dc, pill_r, BRONZE_MUTED_BORDER, 1.0);
            }
            let txt_col = if card.is_starred {
                PRIMARY_GOLD_FRAME
            } else if card.win_delta < 0.0 {
                TEXT_CRIMSON
            } else {
                TEXT_MUTED
            };
            draw_text_simple(dc, gfx, &pill_txt, f_sub, pill_r, txt_col);
        }
    }
}

trait F32Pad {
    fn add_pad(self, p: f32) -> f32;
}
impl F32Pad for f32 {
    fn add_pad(self, p: f32) -> f32 {
        self + p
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
        let frame_col = if badge.starred {
            PRIMARY_GOLD_FRAME
        } else if is_top1 {
            EMERALD_TEXT
        } else {
            PRIMARY_GOLD_FRAME
        };
        let wash_col = if badge.starred {
            PRIMARY_GOLD_FILL
        } else if is_top1 {
            EMERALD_WASH
        } else {
            PRIMARY_GOLD_FILL
        };

        let outer = inflate_rect(r, 1.5);
        if badge.starred {
            draw_outer_glow(dc, outer, 243, 195, 90, 0.30, 6.0);
        }
        fill_rect(dc, r, wash_col);
        stroke_rect(dc, outer, frame_col, if is_top1 || badge.starred { 2.4 } else { 2.0 });

        let disp_badge = if badge.starred {
            format!("★ {}", badge.badge_text)
        } else {
            badge.badge_text.clone()
        };
        let pill_w = (estimate_label_width(&disp_badge, 11.0) + 14.0).clamp(52.0, 112.0);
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
        draw_text_simple(dc, gfx, &disp_badge, f_bold, pill, frame_col);
    }
}

/// Direct 8x8 Strange Exchange perk tree overlay:
/// zero hardcoded banner text; renders only bright gold rings + `1..N` numbered order badges.
fn render_perk_tree_overlay(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    tree: &PerkTreeOverlay,
    w_dip: f32,
    h_dip: f32,
    f_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    if tree.steps.is_empty() {
        return;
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

        stroke_circle(dc, cx, cy, rad + 2.0, DARK_HALO, 1.6);
        stroke_circle(dc, cx, cy, rad, PRIMARY_GOLD_FRAME, 2.5);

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
        stroke_rect(dc, badge, PRIMARY_GOLD_FRAME, 1.1);
        draw_text_simple(
            dc,
            gfx,
            &step.order.to_string(),
            f_bold,
            badge,
            PRIMARY_GOLD_FRAME,
        );
    }
}

/// Direct 3x3 augment socket-picker modal overlay (V2b §1.2):
/// - `BestItem` / `AnySocket`: single `#F3C35A` 2.6px closed bright-gold frame + localized short tag
/// - `Unusable`: zero cell frame, compact pill beside close button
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

    let base_picker_label = format_socket_hint(lang, &picker.tag);
    let dual_txt = picker
        .dual_badge
        .as_ref()
        .and_then(|v| format_dual_aug_verdict(lang, v));
    let disp_picker_label = if let Some(dual) = dual_txt {
        format!("{base_picker_label} · {dual}")
    } else if picker.is_starred {
        format!("{} · {base_picker_label}", tr(lang, UiKey::OverlayStarredAug))
    } else {
        base_picker_label
    };
    let pill_w = (estimate_label_width(&disp_picker_label, 10.5) + 18.0).clamp(72.0, 310.0);
    let pill_h = 20.0f32;

    match picker.kind {
        SocketPickerKind::BestItem | SocketPickerKind::AnySocket => {
            if picker.is_starred {
                draw_outer_glow(dc, r, 217, 119, 248, 0.34, 9.0);
                fill_rect(dc, r, CORE_AUG_FILL);
                stroke_rect(dc, r, PRIMARY_GOLD_FRAME, 2.6);
                stroke_rect(dc, inflate_rect(r, -2.0), CORE_AUG_FRAME, 1.2);
            } else {
                draw_outer_glow(dc, r, 243, 195, 90, 0.34, 9.0);
                fill_rect(dc, r, PRIMARY_GOLD_FILL);
                stroke_rect(dc, r, PRIMARY_GOLD_FRAME, 2.6);
            }
            let left = r.left.clamp(4.0, (w_dip - pill_w - 4.0).max(4.0));
            let top = (r.top - pill_h - 3.0).max(4.0);
            let pill = D2D_RECT_F {
                left,
                top,
                right: left + pill_w,
                bottom: top + pill_h,
            };
            if picker.is_starred {
                fill_chamfer_rect(dc, gfx, pill, 2.5, CORE_AUG_BADGE_BG);
                stroke_rect(dc, pill, PRIMARY_GOLD_FRAME, 1.2);
                draw_text_simple(dc, gfx, &disp_picker_label, f_sub, pill, PRIMARY_GOLD_FRAME);
            } else {
                fill_linear_gradient_v(dc, pill, PRIMARY_GOLD_BADGE_TOP, PRIMARY_GOLD_BADGE_BOT);
                stroke_rect(dc, pill, PRIMARY_GOLD_FRAME, 1.0);
                draw_text_simple(dc, gfx, &disp_picker_label, f_sub, pill, PRIMARY_GOLD_BADGE_TEXT);
            }
        }
        SocketPickerKind::Unusable => {
            let left = r.left.clamp(4.0, (w_dip - pill_w - 4.0).max(4.0));
            let top = ((r.top + r.bottom - pill_h) * 0.5)
                .clamp(4.0, (h_dip - pill_h - 4.0).max(4.0));
            let pill = D2D_RECT_F {
                left,
                top,
                right: left + pill_w,
                bottom: top + pill_h,
            };
            fill_chamfer_rect(dc, gfx, pill, 2.5, PILL_BG);
            stroke_rect(dc, pill, BRONZE_MUTED_BORDER, 1.0);
            draw_text_simple(dc, gfx, &disp_picker_label, f_sub, pill, TEXT_MUTED);
        }
    }
}

/// Direct bottom-HUD Q/W/E/R skill-up highlight (`ability_points > 0` ONLY; 0 points = zero drawing).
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

    let pr = D2D_RECT_F {
        left: plus_nr.x * w_dip - 1.5,
        top: plus_nr.y * h_dip - 1.5,
        right: (plus_nr.x + plus_nr.w) * w_dip + 1.5,
        bottom: (plus_nr.y + plus_nr.h) * h_dip + 1.5,
    };
    let frame_col = if hint.is_starred_prio {
        draw_outer_glow(dc, pr, 255, 184, 48, 0.34, 6.0);
        AMBER_STAR_FRAME
    } else {
        PRIMARY_GOLD_FRAME
    };
    fill_rect(dc, pr, PRIMARY_GOLD_FILL);
    stroke_rect(dc, pr, frame_col, if hint.is_starred_prio { 2.6 } else { 2.2 });

    let skill_lbl = format_skill_up_label(lang, hint);
    let pill_w = (estimate_label_width(&skill_lbl, 10.0) + 16.0).clamp(50.0, 148.0);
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
    stroke_rect(dc, pill, frame_col, 1.2);
    draw_text_simple(dc, gfx, &skill_lbl, f_sub, pill, frame_col);
}

/// V2b §1.3 Shop bottom pure-black safe-zone 4-color mini closed-frame legend strip.
/// Positioned strictly in the 4K `x: 2020..3050, y: 2052..2108` empty band (0% overlap with shop UI).
fn render_shop_legend_strip(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    lang: Language,
    place: &Place,
    w_dip: f32,
    h_dip: f32,
) {
    let Ok(f_legend) = gfx.create_text_format(
        10.5,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    let bar = shop_norm_to_dip_rect(place, SHOP_LEGEND_SAFE_RECT, w_dip, h_dip);
    let bar_w = bar.right - bar.left;
    let bar_h = bar.bottom - bar.top;
    if bar_w < 160.0 || bar_h < 14.0 {
        return;
    }

    fill_chamfer_rect(dc, gfx, bar, 3.0, LEGEND_BAR_BG);
    stroke_rect(dc, bar, LEGEND_BAR_BORDER, 1.0);

    let labels = shop_legend_labels(lang);
    let slot_w = (bar_w - 16.0) / 4.0;
    let swatch_w = 14.0f32;
    let swatch_h = 10.0f32;
    let mid_y = (bar.top + bar.bottom) * 0.5;

    let swatches: [(D2D1_COLOR_F, Option<D2D1_COLOR_F>, f32, bool); 4] = [
        (PRIMARY_GOLD_FRAME, Some(LEGEND_GOLD_FILL), 2.0, false),
        (CORE_AUG_FRAME, Some(LEGEND_VIOLET_FILL), 2.0, false),
        (PIN_FRAME, None, 1.8, true),
        (KIT_OPT_FRAME, Some(LEGEND_TEAL_FILL), 1.8, false),
    ];

    for (i, label) in labels.iter().enumerate() {
        let slot_left = bar.left + 8.0 + i as f32 * slot_w;
        let est_text_w = estimate_label_width(label, 10.5);
        let group_w = (swatch_w + 6.0 + est_text_w).min(slot_w - 4.0);
        let gx = slot_left + ((slot_w - group_w) * 0.5).max(0.0);

        let sw_rect = D2D_RECT_F {
            left: gx,
            top: mid_y - swatch_h * 0.5,
            right: gx + swatch_w,
            bottom: mid_y + swatch_h * 0.5,
        };
        let (frame_col, fill_opt, stroke_w, dashed) = swatches[i];
        if let Some(fill_col) = fill_opt {
            fill_rect(dc, sw_rect, fill_col);
        }
        if dashed {
            stroke_dashed_rect(dc, gfx, sw_rect, frame_col, stroke_w);
        } else {
            stroke_rect(dc, sw_rect, frame_col, stroke_w);
        }

        let txt_rect = D2D_RECT_F {
            left: sw_rect.right + 6.0,
            top: bar.top,
            right: (slot_left + slot_w - 2.0).max(sw_rect.right + 20.0),
            bottom: bar.bottom,
        };
        draw_text_simple(dc, gfx, label, &f_legend, txt_rect, LEGEND_LABEL_TEXT);
    }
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

    // 1. Non-shop overlays: Reward / Hero Pick Grid / 8x8 Perk Tree / 3x3 Socket Picker / Skill-Up
    if !scene.shop_open {
        if let Some(ref reward) = scene.reward {
            render_reward_overlay(dc, gfx, lang, reward, (w_dip, h_dip), &f_bold, &f_sub);
            return;
        }
        if let Some(ref grid) = scene.hero_pick_grid {
            render_hero_pick_grid_overlay(dc, gfx, grid, w_dip, h_dip, &f_bold);
            return;
        }
        if let Some(ref tree) = scene.perk_tree {
            render_perk_tree_overlay(dc, gfx, tree, w_dip, h_dip, &f_bold);
            return;
        }
        if let Some(ref picker) = scene.socket_picker {
            render_socket_picker_overlay(dc, gfx, picker, w_dip, h_dip, &f_sub, lang);
            return;
        }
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

    // 2. V2b 4-state closed highlight frames (with v0.5 `◆底材`, `★收藏` gold-violet, and `★收藏首选` gold souvenir)
    for b in &scene.boxes {
        let r = shop_norm_to_dip_rect(&place, b.rect, w_dip, h_dip);
        let base_label = format_overlay_tag(lang, &b.tag);
        let dual_label = b
            .aug_verdict
            .as_ref()
            .and_then(|v| format_dual_aug_verdict(lang, v));
        let disp_label = if let Some(dual) = dual_label {
            if b.is_starred {
                dual
            } else {
                format!("{base_label} · {dual}")
            }
        } else if b.is_starred {
            if matches!(b.tag, OverlayTag::Souvenir) {
                tr(lang, UiKey::OverlayStarredSouvPick).to_string()
            } else {
                format!("{} {base_label}", tr(lang, UiKey::OverlayStarredAug))
            }
        } else {
            base_label
        };
        let pill_w = (estimate_label_width(&disp_label, 11.5) + 16.0).clamp(48.0, 340.0);
        let pill_h = 20.0f32;
        let pill = D2D_RECT_F {
            left: r.left.clamp(4.0, (w_dip - pill_w - 4.0).max(4.0)),
            top: (r.top - pill_h - 2.0).max(4.0),
            right: r.left.clamp(4.0, (w_dip - pill_w - 4.0).max(4.0)) + pill_w,
            bottom: (r.top - 2.0).max(4.0 + pill_h),
        };

        match b.kind {
            HighlightKind::PrimaryBuy => {
                if b.is_starred {
                    // Starred attached augment on a target part: gold-violet hybrid frame `★收藏`
                    draw_outer_glow(dc, r, 243, 195, 90, 0.38, 10.0);
                    fill_rect(dc, r, CORE_AUG_FILL);
                    stroke_rect(dc, r, PRIMARY_GOLD_FRAME, 2.6);
                    stroke_rect(dc, inflate_rect(r, -2.0), CORE_AUG_FRAME, 1.2);

                    fill_chamfer_rect(dc, gfx, pill, 2.5, CORE_AUG_BADGE_BG);
                    stroke_rect(dc, pill, PRIMARY_GOLD_FRAME, 1.2);
                    draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, PRIMARY_GOLD_FRAME);
                } else {
                    draw_outer_glow(dc, r, 243, 195, 90, 0.38, 10.0);
                    fill_rect(dc, r, PRIMARY_GOLD_FILL);
                    stroke_rect(dc, r, PRIMARY_GOLD_FRAME, 2.6);

                    fill_linear_gradient_v(dc, pill, PRIMARY_GOLD_BADGE_TOP, PRIMARY_GOLD_BADGE_BOT);
                    stroke_rect(dc, pill, PRIMARY_GOLD_FRAME, 1.0);
                    draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, PRIMARY_GOLD_BADGE_TEXT);
                }
            }
            HighlightKind::CoreAugment => {
                if b.is_starred && matches!(b.tag, OverlayTag::Souvenir) {
                    // Starred shop souvenir: bright gold `★收藏首选` frame
                    draw_outer_glow(dc, r, 243, 195, 90, 0.36, 9.0);
                    fill_rect(dc, r, PRIMARY_GOLD_FILL);
                    stroke_rect(dc, r, PRIMARY_GOLD_FRAME, 2.5);

                    fill_linear_gradient_v(dc, pill, PRIMARY_GOLD_BADGE_TOP, PRIMARY_GOLD_BADGE_BOT);
                    stroke_rect(dc, pill, PRIMARY_GOLD_FRAME, 1.0);
                    draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, PRIMARY_GOLD_BADGE_TEXT);
                } else if b.is_starred {
                    // Starred shop augment: gold-violet hybrid frame `★收藏`
                    draw_outer_glow(dc, r, 243, 195, 90, 0.34, 9.0);
                    fill_rect(dc, r, CORE_AUG_FILL);
                    stroke_rect(dc, r, PRIMARY_GOLD_FRAME, 2.5);
                    stroke_rect(dc, inflate_rect(r, -2.0), CORE_AUG_FRAME, 1.2);

                    fill_chamfer_rect(dc, gfx, pill, 2.5, CORE_AUG_BADGE_BG);
                    stroke_rect(dc, pill, PRIMARY_GOLD_FRAME, 1.2);
                    draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, PRIMARY_GOLD_FRAME);
                } else {
                    draw_outer_glow(dc, r, 217, 119, 248, 0.34, 9.0);
                    fill_rect(dc, r, CORE_AUG_FILL);
                    stroke_rect(dc, r, CORE_AUG_FRAME, 2.4);

                    fill_chamfer_rect(dc, gfx, pill, 2.5, CORE_AUG_BADGE_BG);
                    stroke_rect(dc, pill, CORE_AUG_BADGE_BORDER, 1.0);
                    draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, PURE_WHITE);
                }
            }
            HighlightKind::SuggestPin => {
                if b.pinned_settled {
                    fill_rect(dc, r, PIN_SETTLED_FILL);
                    stroke_dashed_rect(dc, gfx, r, PIN_SETTLED_FRAME, 1.4);

                    fill_chamfer_rect(dc, gfx, pill, 2.5, PIN_BADGE_BG);
                    stroke_rect(dc, pill, PIN_SETTLED_FRAME, 0.9);
                    draw_text_simple(dc, gfx, &disp_label, &f_sub, pill, PRIMARY_GOLD_FRAME);
                } else {
                    draw_outer_glow(dc, r, 212, 155, 75, 0.18, 5.0);
                    fill_rect(dc, r, PIN_FILL);
                    stroke_dashed_rect(dc, gfx, r, PIN_FRAME, 2.2);

                    fill_chamfer_rect(dc, gfx, pill, 2.5, PIN_BADGE_BG);
                    stroke_rect(dc, pill, PRIMARY_GOLD_FRAME, 1.0);
                    draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, PRIMARY_GOLD_FRAME);
                }
            }
            HighlightKind::SuggestUnpin => {
                draw_outer_glow(dc, r, 224, 108, 90, 0.18, 5.0);
                fill_rect(dc, r, UNPIN_FILL);
                stroke_dashed_rect(dc, gfx, r, UNPIN_FRAME, 2.0);

                fill_chamfer_rect(dc, gfx, pill, 2.5, UNPIN_BADGE_BG);
                stroke_rect(dc, pill, UNPIN_FRAME, 1.0);
                draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, UNPIN_BADGE_TEXT);
            }
            HighlightKind::KitOption => {
                // Strictly ZERO outer glow; complete 4-sided 1.8px solid mist-teal frame
                fill_rect(dc, r, KIT_OPT_FILL);
                stroke_rect(dc, r, KIT_OPT_FRAME, 1.8);

                fill_chamfer_rect(dc, gfx, pill, 2.5, KIT_OPT_BADGE_BG);
                stroke_rect(dc, pill, KIT_OPT_FRAME, 1.0);
                draw_text_simple(dc, gfx, &disp_label, &f_sub, pill, KIT_OPT_BADGE_TEXT);
            }
        }
    }

    // 3. Reroll bright-gold L1 frame (gated by unread == 0, 0 mandatory buys, rollable target)
    if scene.show_reroll_hint {
        if let Some(rr) = scene.reroll_rect {
            let r = shop_norm_to_dip_rect(&place, rr, w_dip, h_dip);
            let outer = inflate_rect(r, 2.5);
            draw_outer_glow(dc, outer, 243, 195, 90, 0.34, 9.0);
            fill_rect(dc, outer, PRIMARY_GOLD_FILL);
            stroke_rect(dc, outer, PRIMARY_GOLD_FRAME, 2.6);

            let formatted = format_reroll_tag(lang, scene.reroll_tag);
            let lbl = if formatted.is_empty() {
                tr(lang, UiKey::OverlayReroll)
            } else {
                formatted.as_str()
            };
            let badge_w = (estimate_label_width(lbl, 11.0) + 18.0).clamp(72.0, 160.0);
            let badge = D2D_RECT_F {
                left: outer.right + 8.0,
                top: outer.top + 3.0,
                right: outer.right + 8.0 + badge_w,
                bottom: outer.bottom - 3.0,
            };
            fill_linear_gradient_v(dc, badge, PRIMARY_GOLD_BADGE_TOP, PRIMARY_GOLD_BADGE_BOT);
            stroke_rect(dc, badge, PRIMARY_GOLD_FRAME, 1.0);
            draw_text_simple(dc, gfx, lbl, &f_bold, badge, PRIMARY_GOLD_BADGE_TEXT);
        }
    }

    // 4. Non-blocking partial unread pill in top-right ONLY when unread > 0 for >= 1500ms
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
        let tip_w = (estimate_label_width(occ_lbl, 10.0) + 20.0).clamp(150.0, 260.0);
        let tip = D2D_RECT_F {
            left: (anchor.left - tip_w).max(8.0),
            top: anchor.top.max(8.0),
            right: anchor.left.max(8.0 + tip_w),
            bottom: anchor.top.max(8.0) + 22.0,
        };
        fill_chamfer_rect(dc, gfx, tip, 3.0, PILL_BG);
        stroke_rect(dc, tip, PIN_FRAME, 0.9);
        draw_text_simple(dc, gfx, occ_lbl, &f_sub, tip, TEXT_MUTED);
    }

    // 4b. Final-shop minimal pill at top-center of shop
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
        let pill_w = (estimate_label_width(final_lbl, 11.0) + 18.0).clamp(80.0, 156.0);
        let cx = (anchor.left + anchor.right) * 0.5;
        let tip = D2D_RECT_F {
            left: (cx - pill_w * 0.5).max(8.0),
            top: anchor.top.max(8.0),
            right: (cx + pill_w * 0.5).max(8.0 + pill_w),
            bottom: anchor.top.max(8.0) + 22.0,
        };
        fill_chamfer_rect(dc, gfx, tip, 3.0, PILL_BG);
        stroke_rect(dc, tip, PRIMARY_GOLD_FRAME, 1.1);
        draw_text_simple(dc, gfx, final_lbl, &f_bold, tip, PRIMARY_GOLD_FRAME);
    }

    // 4c. 0-Star empty-state bright-gold chamfered banner centered cleanly above main shop columns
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
        let pill_w = (estimate_label_width(empty_lbl, 11.5) + 32.0).clamp(240.0, 440.0);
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
        stroke_rect(dc, tip, PRIMARY_GOLD_FRAME, 1.6);
        draw_text_simple(dc, gfx, empty_lbl, &f_bold, tip, PRIMARY_GOLD_FRAME);
    }

    // 4d. Visitor item-custody pill (`format_visitor_custody` across all 10 languages)
    if let Some(ref item_id) = scene.held_visitor_item_id {
        let localized_notice = format_visitor_custody(lang, item_id);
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
        let pill_w = (estimate_label_width(&localized_notice, 11.0) + 20.0).clamp(112.0, 260.0);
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
        stroke_rect(dc, tip, PRIMARY_GOLD_FRAME, 1.1);
        draw_text_simple(dc, gfx, &localized_notice, &f_bold, tip, PRIMARY_GOLD_FRAME);
    }

    // 4e. Save-gold micro-pill above bottom gold/reroll bar when 0 hits & reroll blocked/unneeded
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
        let pill_w = (estimate_label_width(save_lbl, 10.0) + 24.0).clamp(150.0, 280.0);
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
        stroke_rect(dc, tip, PIN_FRAME, 1.0);
        draw_text_simple(dc, gfx, save_lbl, &f_sub, tip, TEXT_MUTED);
    }

    // 5. V2b §1.3 Bottom pure-black safe-zone 4-color mini closed-frame legend strip
    render_shop_legend_strip(dc, gfx, lang, &place, w_dip, h_dip);
}
