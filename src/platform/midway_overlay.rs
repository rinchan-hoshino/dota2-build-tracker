//! Window 1: Full-screen transparent, 100% click-through DirectComposition overlay
//! tracking the Dota 2 client area for Mode 2 (Midway of Madness).
//!
//! Strictly enforces:
//! - Always `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST`
//! - NEVER excludes itself from display-affinity screen capture (`WDA_EXCLUDEFROMCAPTURE` forbidden)
//! - Zero mouse interference (`WM_NCHITTEST` -> `HTTRANSPARENT`, `WM_MOUSEACTIVATE` -> `MA_NOACTIVATE`)
//! - V2b 4-state closed frame visual hierarchy with zero bottom legend bar & zero floating pills
//! - 100% i18n typed formatters (zero bare CJK literals)

use crate::core::i18n::{
    format_held_visitor_note, format_overlay_tag, format_reroll_tag, format_reward_banner,
    format_reward_pick_prefix, format_reward_reason, format_save_gold_note,
    format_skill_up_label, format_socket_hint, tr, visitor_option_name, Language, UiKey,
};
use crate::core::midway::mom_engine::{RewardOverlayState, SkillUpHint};
use crate::core::midway::mom_place::{PixelRect, Place};
use crate::core::midway::overlay_layout::{
    compact_hero_pick_badge_text, hero_pick_badge_rect, reroll_badge_rect, reward_loser_pill_rect,
    reward_winner_card_rect, socket_picker_gear_badge_rect,
};
use crate::core::midway::pregame::{
    resolve_hud_skill_rects, shop_card_straddle_badge_rect, shop_empty_star_banner_rect,
    shop_pin_badge_rect, socket_picker_cell_badge_rect, socket_picker_hold_badge_rect,
    HeroPickGridOverlay, OverlayDipRect, PerkTreeOverlay, SocketHintTag, SocketPickerKind,
    SocketPickerOverlay,
};
use crate::core::midway::shop::{HighlightKind, NormRect, OverlayScene};
use crate::platform::d2d::{
    draw_text_simple, fill_chamfer_rect, fill_rect, fill_round_rect, rgba,
    stroke_circle, stroke_rect, stroke_round_rect, DCompTarget, GraphicsEngine,
};
use crate::platform::to_wide_null;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, RegisterClassW, SetWindowPos,
    ShowWindow, CS_HREDRAW, CS_VREDRAW, HTTRANSPARENT, HWND_TOPMOST, MA_NOACTIVATE,
    SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_SHOWWINDOW, SW_HIDE, WM_DPICHANGED, WM_MOUSEACTIVATE,
    WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const OVERLAY_CLASS_NAME: &str = "DbtMidwayOverlayClass";

// Original-tool minimalist shop palette bound to Catfood 2.0 `FULCRUM_DOTA_DARK` tokens:
// - Buy / Finish / Reroll: crisp bright emerald frame + solid pill (dark ink)
// - Pin: compact violet/lavender solid pill (`+4 DIP` right of pin icon, ZERO column box!)
// - Unpin: compact gold/amber solid pill (`+4 DIP` right of pin icon, ZERO column box!)
// - Save note: quiet obsidian single-line pill with gold border left of gold readout
const CATFOOD_P: crate::core::catfood_tokens::ModePalette =
    crate::core::catfood_tokens::FULCRUM_DOTA_DARK.palette;
const BUY_GREEN_FRAME: D2D1_COLOR_F = crate::platform::d2d::from_token_alpha(CATFOOD_P.ok, 0.98);
const BUY_GREEN_PILL_BG: D2D1_COLOR_F = crate::platform::d2d::from_token_alpha(CATFOOD_P.ok, 0.96);
const PIN_LAVENDER_FRAME: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.violet, 0.92);
const PIN_LAVENDER_PILL_BG: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.violet, 0.96);
const UNPIN_AMBER_PILL_BG: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.warn, 0.96);
const CURSED_RED_FRAME: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.danger, 0.98);
const CURSED_RED_PILL_BG: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.danger_line, 0.96);
const RISK_AMBER_FRAME: D2D1_COLOR_F = rgba(251, 146, 60, 0.98); // #FB923C
const RISK_AMBER_PILL_BG: D2D1_COLOR_F = rgba(234, 88, 12, 0.96); // #EA580C
const LIGHT_INK: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.fg_primary, 0.98);
const DARK_INK: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.fg_on_accent, 1.0);
const SAVE_NOTE_BG: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.bg_surface_1, 0.92);
const SAVE_NOTE_BORDER: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.warn, 0.85);
const HELD_BANNER_BORDER: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.violet, 0.90);

// Non-shop overlays (Reward / Hero Pick / Perk Tree / Socket Picker / Skill Up)
const PRIMARY_GOLD_FRAME: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.accent_ink, 0.98);
const AMBER_STAR_FRAME: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.accent_hover, 0.98);
const PRIMARY_GOLD_FILL: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.accent_ink, 0.12);
const REWARD_CARD_BG: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.bg_surface_1, 0.94);
const REWARD_PILL_BG: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.bg_surface_1, 0.88);
const BRONZE_MUTED_BORDER: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.line_subtle, 0.92);
const DARK_HALO: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.bg_overlay, 0.80);
const PILL_BG: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.bg_canvas, 0.93);
const TEXT_MUTED: D2D1_COLOR_F =
    crate::platform::d2d::from_token_alpha(CATFOOD_P.fg_secondary, 0.96);

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => return LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_DPICHANGED => return LRESULT(0),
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
            || scene.visitor_item_picker.is_some()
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
            let cur_dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
            let dpi_changed = (cur_dpi - self.target.dpi).abs() > 0.5;
            if self.client_rect != (x, y, w, h) || !self.visible || dpi_changed {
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

        let cursor_norm = unsafe {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok() && ScreenToClient(self.hwnd, &mut pt).as_bool() {
                if pt.x >= 0 && pt.y >= 0 && (pt.x as u32) <= w && (pt.y as u32) <= h {
                    Some((pt.x as f32 / w.max(1) as f32, pt.y as f32 / h.max(1) as f32))
                } else {
                    None
                }
            } else {
                None
            }
        };

        let dpi = self.target.dpi;
        self.target.begin_frame();
        render_midway_overlay_with_cursor(
            &self.target.dc,
            gfx,
            lang,
            scene,
            w,
            h,
            dpi,
            cursor_norm,
        );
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

fn measure_label_width(
    gfx: &GraphicsEngine,
    text: &str,
    format: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) -> f32 {
    let (w, _) = gfx.measure_text(text, format, 1024.0);
    if w > 0.5 {
        w.ceil()
    } else {
        text.chars().count() as f32 * 8.0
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
        let cw = (measure_label_width(gfx, &skip_lbl, f_bold) + 30.0).clamp(180.0, 380.0);
        let ch = 34.0f32;
        let top_y = (min_y - 168.0 - ch).max(12.0);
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

    for (idx, card) in reward.cards.iter().enumerate() {
        let is_winner = reward.pick_idx == Some(idx);
        let cx = card.x * w_dip;
        let anchor_y = card.y * h_dip;
        let col_cap = (card.card_w * w_dip - 8.0).max(80.0).min(max_slot_w);
        let reason_txt = format_reward_reason(lang, &card.reason);

        if is_winner {
            // Single source of truth via `visitor_option_name`; preserve dynamic clown gold amounts in zh-CN.
            let opt_name = if lang == Language::ZhCn
                && card.id == "gold"
                && !card.name_zh.is_empty()
            {
                card.name_zh.clone()
            } else {
                visitor_option_name(lang, &card.id)
            };
            let (win_prefix, frame_col, glow_rgb) = (
                format_reward_pick_prefix(lang),
                PRIMARY_GOLD_FRAME,
                (243u8, 195u8, 90u8),
            );
            let line1_txt = win_prefix.to_string();
            let line2_txt = if reason_txt.is_empty() {
                opt_name
            } else if matches!(
                card.reason,
                crate::core::midway::mom_engine::RewardReasonTag::ClownTradeoff(
                    crate::core::midway::mom_engine::ClownEffectKind::SplashySwap { .. }
                )
            ) {
                let prefix = opt_name.split_whitespace().next().unwrap_or(&opt_name);
                format!("{prefix} · {reason_txt}")
            } else if reason_txt.starts_with('→') {
                format!("{opt_name} {reason_txt}")
            } else {
                format!("{opt_name} · {reason_txt}")
            };
            let max_win_w = col_cap.clamp(140.0, 320.0);
            let est_w = measure_label_width(gfx, &line1_txt, f_bold)
                .max(measure_label_width(gfx, &line2_txt, f_sub))
                .add_pad(24.0)
                .clamp(132.0, max_win_w);
            let ch = 44.0f32;
            let card_r = from_dip_rect(reward_winner_card_rect(
                cx, anchor_y, est_w, ch, w_dip, h_dip,
            ));

            draw_outer_glow(dc, card_r, glow_rgb.0, glow_rgb.1, glow_rgb.2, 0.30, 8.0);
            fill_chamfer_rect(dc, gfx, card_r, 4.0, REWARD_CARD_BG);
            stroke_rect(dc, card_r, frame_col, 2.4);

            let l1 = D2D_RECT_F {
                left: card_r.left + 8.0,
                top: card_r.top + 3.0,
                right: card_r.right - 8.0,
                bottom: card_r.top + 22.0,
            };
            draw_text_simple(dc, gfx, &line1_txt, f_bold, l1, frame_col);

            let l2 = D2D_RECT_F {
                left: card_r.left + 8.0,
                top: card_r.top + 22.0,
                right: card_r.right - 8.0,
                bottom: card_r.bottom - 3.0,
            };
            draw_text_simple(dc, gfx, &line2_txt, f_sub, l2, TEXT_MUTED);
        } else if !reason_txt.is_empty() {
            let pill_txt = reason_txt;
            let max_pill_w = col_cap.clamp(84.0, 240.0);
            let pw = (measure_label_width(gfx, &pill_txt, f_sub) + 18.0).clamp(84.0, max_pill_w);
            let ph = 24.0f32;
            let pill_r = from_dip_rect(reward_loser_pill_rect(
                cx, anchor_y, pw, ph, w_dip, h_dip,
            ));
            fill_chamfer_rect(dc, gfx, pill_r, 3.0, REWARD_PILL_BG);
            stroke_rect(dc, pill_r, BRONZE_MUTED_BORDER, 1.0);
            draw_text_simple(dc, gfx, &pill_txt, f_sub, pill_r, TEXT_MUTED);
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
    f_hero: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
) {
    for badge in &grid.badges {
        let r = D2D_RECT_F {
            left: badge.rect.x * w_dip,
            top: badge.rect.y * h_dip,
            right: (badge.rect.x + badge.rect.w) * w_dip,
            bottom: (badge.rect.y + badge.rect.h) * h_dip,
        };
        let is_top1 = badge.rank == 1;
        let frame_col = if is_top1 {
            PRIMARY_GOLD_FRAME
        } else {
            BRONZE_MUTED_BORDER
        };
        let wash_col = PRIMARY_GOLD_FILL;

        let outer = inflate_rect(r, 1.0);
        fill_rect(dc, r, wash_col);
        stroke_rect(dc, outer, frame_col, if is_top1 { 2.2 } else { 1.8 });

        let disp_badge = compact_hero_pick_badge_text(badge.rank, badge.score_delta);
        let desired_w = measure_label_width(gfx, &disp_badge, f_hero) + 8.0;
        let pill = from_dip_rect(hero_pick_badge_rect(to_dip_rect(r), desired_w, w_dip));
        fill_chamfer_rect(dc, gfx, pill, 2.0, REWARD_CARD_BG);
        stroke_rect(dc, pill, frame_col, 1.0);
        draw_text_simple(dc, gfx, &disp_badge, f_hero, pill, frame_col);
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

#[inline]
fn to_dip_rect(r: D2D_RECT_F) -> OverlayDipRect {
    OverlayDipRect::new(r.left, r.top, r.right, r.bottom)
}

#[inline]
fn from_dip_rect(r: OverlayDipRect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

#[inline]
fn scale_alpha(c: D2D1_COLOR_F, mult: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        a: (c.a * mult).clamp(0.0, 1.0),
        ..c
    }
}

/// Direct 3x3 augment socket-picker modal overlay (`DIVERGE_DESIGN.md` §4.5):
/// - `BestItem` / `AnySocket`: closed frame around target cell + bottom-right interior badge (zero cross-row overlap)
/// - `UpgradeSocket` / `CleanseSocket` / `ReplaceSocket`: concentric tight circle hugging the gear outer teeth
/// - `Unusable` (`HoldFor` / `FullHold` / `Unusable`): `1.8px` forged bronze guide frame on `[×]` close button
///   + right-aligned guidance pill flush left (`-6.0 DIP`) of `[×]` (`暂存→{item} · 先关窗`)
#[allow(clippy::too_many_arguments)]
fn render_socket_picker_overlay(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    picker: &SocketPickerOverlay,
    w_dip: f32,
    h_dip: f32,
    f_sub: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    lang: Language,
    cursor_norm: Option<(f32, f32)>,
) {
    let alpha_mult = crate::core::midway::hud_skill_snap::cursor_proximity_alpha(
        cursor_norm,
        picker.rect,
        0.018,
    );
    let r = D2D_RECT_F {
        left: picker.rect.x * w_dip,
        top: picker.rect.y * h_dip,
        right: (picker.rect.x + picker.rect.w) * w_dip,
        bottom: (picker.rect.y + picker.rect.h) * h_dip,
    };

    let base_picker_label = format_socket_hint(lang, &picker.tag);
    let mut disp_picker_label = if picker.is_starred {
        format!("{} · {base_picker_label}", tr(lang, UiKey::OverlayStarredAug))
    } else {
        base_picker_label
    };

    match picker.kind {
        SocketPickerKind::BestItem | SocketPickerKind::AnySocket => {
            if picker.tooltip_occluded {
                // Native Dota 2 hover tooltip is currently covering this cell: soften frame and skip badge
                // so stat text like `+20% Status Resistance` remains 100% readable.
                let faded = D2D1_COLOR_F { a: 0.25, ..BUY_GREEN_FRAME };
                stroke_round_rect(dc, r, 5.0, faded, 1.8);
                return;
            }
            stroke_round_rect(dc, r, 5.0, DARK_HALO, 4.2);
            stroke_round_rect(dc, r, 5.0, BUY_GREEN_FRAME, 2.6);
            let desired_w = (measure_label_width(gfx, &disp_picker_label, f_sub) + 14.0).clamp(52.0, 240.0);
            let pill = from_dip_rect(socket_picker_cell_badge_rect(to_dip_rect(r), desired_w));
            fill_round_rect(dc, pill, 4.0, BUY_GREEN_PILL_BG);
            stroke_round_rect(dc, pill, 4.0, DARK_INK, 1.2);
            draw_text_simple(dc, gfx, &disp_picker_label, f_sub, pill, DARK_INK);
        }
        SocketPickerKind::TransitionCarrier => {
            if picker.tooltip_occluded {
                let faded = D2D1_COLOR_F { a: 0.25, ..RISK_AMBER_FRAME };
                stroke_round_rect(dc, r, 5.0, faded, 1.8);
                return;
            }
            // Distinct amber/neutral frame for disposable non-core transition item (`过渡装·可卖清池`)
            stroke_round_rect(dc, r, 5.0, DARK_HALO, 4.2);
            stroke_round_rect(dc, r, 5.0, RISK_AMBER_FRAME, 2.5);
            let desired_w = (measure_label_width(gfx, &disp_picker_label, f_sub) + 14.0).clamp(72.0, 240.0);
            let pill = from_dip_rect(socket_picker_cell_badge_rect(to_dip_rect(r), desired_w));
            fill_round_rect(dc, pill, 4.0, UNPIN_AMBER_PILL_BG);
            stroke_round_rect(dc, pill, 4.0, DARK_INK, 1.2);
            draw_text_simple(dc, gfx, &disp_picker_label, f_sub, pill, DARK_INK);
        }
        SocketPickerKind::UpgradeSocket
        | SocketPickerKind::CleanseSocket
        | SocketPickerKind::ReplaceSocket => {
            let is_upgrade = picker.kind == SocketPickerKind::UpgradeSocket;
            let frame_col = if is_upgrade {
                PRIMARY_GOLD_FRAME
            } else {
                BUY_GREEN_FRAME
            };
            let pill_bg = if is_upgrade {
                PRIMARY_GOLD_FRAME
            } else {
                BUY_GREEN_PILL_BG
            };
            if picker.tooltip_occluded {
                let faded = D2D1_COLOR_F { a: 0.25, ..frame_col };
                let cx = (r.left + r.right) * 0.5;
                let cy = (r.top + r.bottom) * 0.5;
                let rad = ((r.right - r.left).min(r.bottom - r.top) * 0.50).max(7.0);
                stroke_circle(dc, cx, cy, rad, faded, 1.8);
                return;
            }
            let cx = (r.left + r.right) * 0.5;
            let cy = (r.top + r.bottom) * 0.5;
            let rad = ((r.right - r.left).min(r.bottom - r.top) * 0.50).max(7.0);
            stroke_circle(dc, cx, cy, rad + 1.8, scale_alpha(DARK_HALO, alpha_mult), 1.8);
            stroke_circle(dc, cx, cy, rad, scale_alpha(frame_col, alpha_mult), 2.4);
            let desired_w =
                (measure_label_width(gfx, &disp_picker_label, f_sub) + 14.0).clamp(52.0, 220.0);
            let cell_dip = picker
                .cell_rect
                .map(|cr| {
                    OverlayDipRect::new(
                        cr.x * w_dip,
                        cr.y * h_dip,
                        (cr.x + cr.w) * w_dip,
                        (cr.y + cr.h) * h_dip,
                    )
                })
                .unwrap_or_else(|| {
                    OverlayDipRect::new(
                        (r.left - 36.0).max(4.0),
                        (r.top - 10.0).max(4.0),
                        (r.right + 120.0).min(w_dip - 4.0),
                        (r.bottom + 24.0).min(h_dip - 4.0),
                    )
                });
            let pill = from_dip_rect(socket_picker_gear_badge_rect(
                to_dip_rect(r),
                cell_dip,
                desired_w,
                w_dip,
            ));
            fill_round_rect(dc, pill, 4.0, scale_alpha(pill_bg, alpha_mult));
            stroke_round_rect(dc, pill, 4.0, scale_alpha(DARK_INK, alpha_mult), 1.2);
            draw_text_simple(
                dc,
                gfx,
                &disp_picker_label,
                f_sub,
                pill,
                scale_alpha(DARK_INK, alpha_mult),
            );
        }
        SocketPickerKind::Unusable => {
            let is_pollution_hold = matches!(picker.tag, SocketHintTag::HoldAvoidPollution);
            if matches!(
                picker.tag,
                SocketHintTag::HoldFor { .. } | SocketHintTag::FullHold
            ) {
                disp_picker_label = format!(
                    "{disp_picker_label} · {}",
                    tr(lang, UiKey::OverlayCloseFirstSuffix)
                );
            }
            let frame_col = if is_pollution_hold {
                RISK_AMBER_FRAME
            } else {
                BRONZE_MUTED_BORDER
            };
            let text_col = if is_pollution_hold {
                RISK_AMBER_FRAME
            } else {
                PRIMARY_GOLD_FRAME
            };
            stroke_rect(dc, r, frame_col, if is_pollution_hold { 2.0 } else { 1.8 });
            let desired_w = (measure_label_width(gfx, &disp_picker_label, f_sub) + 18.0).clamp(84.0, 320.0);
            let pill = from_dip_rect(socket_picker_hold_badge_rect(
                to_dip_rect(r),
                desired_w,
                w_dip,
                h_dip,
            ));
            fill_chamfer_rect(dc, gfx, pill, 2.5, PILL_BG);
            stroke_rect(dc, pill, frame_col, 1.2);
            draw_text_simple(dc, gfx, &disp_picker_label, f_sub, pill, text_col);
        }
    }
}

/// Render backstage special-visitor `CHOOSE AN ITEM` 3×3 item-picker sub-modal
/// (Ditto / Smitty / Recycleseus / Rubick):
/// - If `recommend_leave == true`: highlights the right-hand `LEAVE` card with a crisp gold frame & badge.
/// - Otherwise: highlights `#1` (emerald/gold primary frame + top badge) and optional `#2` (subtle amber frame).
#[allow(clippy::too_many_arguments)]
fn render_visitor_item_picker_overlay(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    picker: &crate::core::midway::visitor_item_picker::VisitorItemPickerOverlay,
    w_dip: f32,
    h_dip: f32,
    f_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    f_sub: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    lang: Language,
) {
    use crate::core::midway::visitor_item_picker::VisitorItemModalKind;
    if picker.recommend_leave {
        let lr = D2D_RECT_F {
            left: picker.leave_rect.x * w_dip,
            top: picker.leave_rect.y * h_dip,
            right: (picker.leave_rect.x + picker.leave_rect.w) * w_dip,
            bottom: (picker.leave_rect.y + picker.leave_rect.h) * h_dip,
        };
        stroke_round_rect(dc, lr, 6.0, DARK_HALO, 4.6);
        stroke_round_rect(dc, lr, 6.0, PRIMARY_GOLD_FRAME, 2.8);
        let lbl = tr(lang, UiKey::OverlayVisitorLeave);
        let pill_w = (measure_label_width(gfx, lbl, f_bold) + 20.0).clamp(64.0, 180.0);
        let pill_h = 22.0f32;
        let cx = (lr.left + lr.right) * 0.5;
        let pill = D2D_RECT_F {
            left: (cx - pill_w * 0.5).clamp(4.0, (w_dip - pill_w - 4.0).max(4.0)),
            top: (lr.top - pill_h - 6.0).max(4.0),
            right: (cx - pill_w * 0.5).clamp(4.0, (w_dip - pill_w - 4.0).max(4.0)) + pill_w,
            bottom: (lr.top - 6.0).max(26.0),
        };
        fill_round_rect(dc, pill, 4.0, PRIMARY_GOLD_FRAME);
        stroke_round_rect(dc, pill, 4.0, DARK_INK, 1.2);
        draw_text_simple(dc, gfx, lbl, f_bold, pill, DARK_INK);
        return;
    }

    for mark in &picker.picks {
        let r = D2D_RECT_F {
            left: mark.rect.x * w_dip,
            top: mark.rect.y * h_dip,
            right: (mark.rect.x + mark.rect.w) * w_dip,
            bottom: (mark.rect.y + mark.rect.h) * h_dip,
        };
        let is_top = mark.rank == 1;
        let frame_col = if is_top {
            BUY_GREEN_FRAME
        } else {
            RISK_AMBER_FRAME
        };
        let pill_bg = if is_top {
            BUY_GREEN_PILL_BG
        } else {
            UNPIN_AMBER_PILL_BG
        };
        if mark.tooltip_occluded {
            let faded = D2D1_COLOR_F { a: 0.25, ..frame_col };
            stroke_round_rect(dc, r, 4.0, faded, 1.8);
            continue;
        }
        stroke_round_rect(dc, r, 4.0, DARK_HALO, 4.4);
        stroke_round_rect(dc, r, 4.0, frame_col, if is_top { 2.8 } else { 2.0 });

        let lbl = if is_top {
            match picker.kind {
                VisitorItemModalKind::Ditto => tr(lang, UiKey::OverlayVisitorDuplicateTop),
                VisitorItemModalKind::Smitty => tr(lang, UiKey::OverlayVisitorTuneTop),
                VisitorItemModalKind::Recycleseus => tr(lang, UiKey::OverlayVisitorScrapTop),
                VisitorItemModalKind::Rubick => tr(lang, UiKey::OverlayVisitorGiveTop),
            }
        } else {
            tr(lang, UiKey::OverlayVisitorDuplicateAlt)
        };
        let desired_w = (measure_label_width(gfx, lbl, f_sub) + 12.0).clamp(48.0, 140.0);
        let pill = if is_top {
            from_dip_rect(socket_picker_cell_badge_rect(to_dip_rect(r), desired_w))
        } else {
            // Place `#2` alt pill below the bottom edge so adjacent `#1` (top) and `#2` NEVER overlap.
            let pill_h = 16.0f32;
            let cx = (r.left + r.right) * 0.5;
            let left = (cx - desired_w * 0.5).clamp(4.0, (w_dip - desired_w - 4.0).max(4.0));
            let top = (r.bottom + 3.0).min(h_dip - pill_h - 4.0);
            D2D_RECT_F {
                left,
                top,
                right: left + desired_w,
                bottom: top + pill_h,
            }
        };
        fill_round_rect(dc, pill, 3.5, pill_bg);
        stroke_round_rect(dc, pill, 3.5, DARK_INK, 1.1);
        draw_text_simple(dc, gfx, lbl, f_sub, pill, DARK_INK);
    }
}

/// Direct bottom-HUD skill-up highlight (`ability_points > 0` ONLY; 0 points = zero drawing).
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
    cursor_norm: Option<(f32, f32)>,
) {
    if !hint.ready_now {
        return;
    }
    let Some((_icon_nr, plus_nr)) = resolve_hud_skill_rects(
        place,
        hint.slot_index,
        hint.total_slots,
        hint.is_ultimate_slot(),
        hud_plus_buttons,
    ) else {
        return;
    };

    let alpha_mult = crate::core::midway::hud_skill_snap::cursor_proximity_alpha(
        cursor_norm,
        plus_nr,
        0.022,
    );

    let pr = D2D_RECT_F {
        left: plus_nr.x * w_dip - 1.5,
        top: plus_nr.y * h_dip - 1.5,
        right: (plus_nr.x + plus_nr.w) * w_dip + 1.5,
        bottom: (plus_nr.y + plus_nr.h) * h_dip + 1.5,
    };
    let frame_col = if hint.is_starred_prio {
        if alpha_mult > 0.5 {
            draw_outer_glow(dc, pr, 255, 184, 48, 0.34, 6.0);
        }
        scale_alpha(AMBER_STAR_FRAME, alpha_mult)
    } else {
        scale_alpha(PRIMARY_GOLD_FRAME, alpha_mult)
    };
    fill_rect(dc, pr, scale_alpha(PRIMARY_GOLD_FILL, alpha_mult));
    stroke_rect(dc, pr, frame_col, if hint.is_starred_prio { 2.6 } else { 2.2 });

    let skill_lbl = format_skill_up_label(lang, hint);
    let pill_w = (measure_label_width(gfx, &skill_lbl, f_sub) + 16.0).clamp(50.0, 156.0);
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
    fill_chamfer_rect(dc, gfx, pill, 2.5, scale_alpha(REWARD_CARD_BG, alpha_mult));
    stroke_rect(dc, pill, frame_col, 1.2);
    draw_text_simple(dc, gfx, &skill_lbl, f_sub, pill, frame_col);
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
    render_midway_overlay_with_cursor(dc, gfx, lang, scene, client_w, client_h, dpi, None);
}

#[allow(clippy::too_many_arguments)]
pub fn render_midway_overlay_with_cursor(
    dc: &ID2D1DeviceContext,
    gfx: &GraphicsEngine,
    lang: Language,
    scene: &OverlayScene,
    client_w: u32,
    client_h: u32,
    dpi: f32,
    cursor_norm: Option<(f32, f32)>,
) {
    let scale = (dpi / 96.0).max(0.5);
    let place = Place::of(PixelRect::new(0, 0, client_w as i32, client_h as i32));
    let w_dip = client_w as f32 / scale;
    let h_dip = client_h as f32 / scale;

    let Ok(f_bold) = gfx.create_text_format_for_lang(
        lang,
        11.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_sub) = gfx.create_text_format_for_lang(
        lang,
        10.0,
        DWRITE_FONT_WEIGHT_SEMI_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };
    let Ok(f_hero) = gfx.create_text_format_for_lang(
        lang,
        9.5,
        DWRITE_FONT_WEIGHT_BOLD,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        false,
    ) else {
        return;
    };

    // 1. Top-level modals ALWAYS take strict priority over underlying shop layer!
    // (In-game clicking an augment inside the open shop overlays the 3×3 socket picker above the shop.)
    if let Some(ref picker) = scene.socket_picker {
        render_socket_picker_overlay(dc, gfx, picker, w_dip, h_dip, &f_sub, lang, cursor_norm);
        return;
    }
    if let Some(ref vis_picker) = scene.visitor_item_picker {
        render_visitor_item_picker_overlay(dc, gfx, vis_picker, w_dip, h_dip, &f_bold, &f_sub, lang);
        return;
    }
    if let Some(ref reward) = scene.reward {
        render_reward_overlay(dc, gfx, lang, reward, (w_dip, h_dip), &f_bold, &f_sub);
        return;
    }
    if let Some(ref grid) = scene.hero_pick_grid {
        render_hero_pick_grid_overlay(dc, gfx, grid, w_dip, h_dip, &f_hero);
        return;
    }
    if let Some(ref tree) = scene.perk_tree {
        render_perk_tree_overlay(dc, gfx, tree, w_dip, h_dip, &f_bold);
        return;
    }
    if !scene.shop_open {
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
                cursor_norm,
            );
        }
        return;
    }

    // 2. Shop marks:
    // - PrimaryBuy: bright green frame + solid pill
    // - SuggestPin: crisp lavender frame + `锁定` pill
    // - SuggestUnpin: compact amber `解锁` pill
    // - ExtraPin: amber-gold frame + `★自选` pill (pure mechanical reminder outside active kit)
    for b in &scene.boxes {
        let r = shop_norm_to_dip_rect(&place, b.rect, w_dip, h_dip);
        let disp_label = format_overlay_tag(lang, &b.tag);
        let desired_w = (measure_label_width(gfx, &disp_label, &f_bold) + 16.0).clamp(44.0, 200.0);
        let is_pin_kind = matches!(
            b.kind,
            HighlightKind::SuggestPin | HighlightKind::SuggestUnpin
        );
        let pin_btn = if is_pin_kind {
            let pin_half = 9.0_f32;
            if b.rect.y < 0.20 {
                // Top-row equipment column pin sits centered on the top edge of the header card
                let cx = (r.left + r.right) * 0.5;
                Some(OverlayDipRect::new(
                    cx - pin_half,
                    r.top - pin_half,
                    cx + pin_half,
                    r.top + pin_half,
                ))
            } else {
                // Right-column standalone augment pin sits at the top-right corner of the augment card
                Some(OverlayDipRect::new(
                    r.right - 22.0,
                    r.top - pin_half,
                    r.right - 4.0,
                    r.top + pin_half,
                ))
            }
        } else {
            None
        };
        let pill = from_dip_rect(if is_pin_kind {
            shop_pin_badge_rect(to_dip_rect(r), pin_btn, desired_w, w_dip)
        } else {
            shop_card_straddle_badge_rect(to_dip_rect(r), desired_w, w_dip, b.has_top_right_ribbon)
        });

        match b.kind {
            HighlightKind::PrimaryBuy => {
                stroke_round_rect(dc, r, 5.0, DARK_HALO, 4.4);
                stroke_round_rect(dc, r, 5.0, BUY_GREEN_FRAME, 2.6);
                fill_round_rect(dc, pill, 4.0, BUY_GREEN_PILL_BG);
                stroke_round_rect(dc, pill, 4.0, DARK_INK, 1.2);
                draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, DARK_INK);
            }
            HighlightKind::SuggestPin => {
                // Clear lavender card/header frame + solid `锁定` pill so players never miss a pin call!
                stroke_round_rect(dc, r, 5.0, DARK_HALO, 3.8);
                stroke_round_rect(dc, r, 5.0, PIN_LAVENDER_FRAME, 2.2);
                fill_round_rect(dc, pill, 4.0, PIN_LAVENDER_PILL_BG);
                stroke_round_rect(dc, pill, 4.0, DARK_INK, 1.2);
                draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, DARK_INK);
            }
            HighlightKind::SuggestUnpin => {
                fill_round_rect(dc, pill, 4.0, UNPIN_AMBER_PILL_BG);
                stroke_round_rect(dc, pill, 4.0, DARK_INK, 1.2);
                draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, DARK_INK);
            }
            HighlightKind::ExtraPin => {
                stroke_round_rect(dc, r, 5.0, DARK_HALO, 3.6);
                stroke_round_rect(dc, r, 5.0, AMBER_STAR_FRAME, 2.2);
                fill_round_rect(dc, pill, 4.0, AMBER_STAR_FRAME);
                stroke_round_rect(dc, pill, 4.0, DARK_INK, 1.2);
                draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, DARK_INK);
            }
            HighlightKind::OverpricedPartWarn => {
                // Distinct amber warning frame & pill (`配件·废词条溢价`) — never styled like clean green `PrimaryBuy`!
                stroke_round_rect(dc, r, 5.0, DARK_HALO, 4.0);
                stroke_round_rect(dc, r, 5.0, RISK_AMBER_FRAME, 2.4);
                fill_round_rect(dc, pill, 4.0, RISK_AMBER_PILL_BG);
                stroke_round_rect(dc, pill, 4.0, DARK_INK, 1.2);
                draw_text_simple(dc, gfx, &disp_label, &f_bold, pill, LIGHT_INK);
            }
        }
    }

    // 3. Reroll bright-green pill (strictly hidden whenever any unbought Buy/Finish remains on shelf!)
    if scene.show_reroll_hint {
        if let Some(rr) = scene.reroll_rect {
            let r = shop_norm_to_dip_rect(&place, rr, w_dip, h_dip);
            let outer = inflate_rect(r, 2.0);
            stroke_round_rect(dc, outer, 5.0, DARK_HALO, 4.2);
            stroke_round_rect(dc, outer, 5.0, BUY_GREEN_FRAME, 2.6);

            let formatted = format_reroll_tag(lang, scene.reroll_tag);
            let lbl = if formatted.is_empty() {
                tr(lang, UiKey::OverlayReroll)
            } else {
                formatted.as_str()
            };
            let badge_w = (measure_label_width(gfx, lbl, &f_bold) + 18.0).clamp(64.0, 160.0);
            let badge = from_dip_rect(reroll_badge_rect(to_dip_rect(outer), badge_w, w_dip));
            fill_round_rect(dc, badge, 4.0, BUY_GREEN_PILL_BG);
            stroke_round_rect(dc, badge, 4.0, DARK_INK, 1.2);
            draw_text_simple(dc, gfx, lbl, &f_bold, badge, DARK_INK);
        }
    }

    // 4. Optional quiet single-line save-gold note left of gold readout when 0 buys & 0 pins apply
    if let Some(ref save_item_id) = scene.save_for_item_id {
        let note = format_save_gold_note(lang, save_item_id);
        let note_w = (measure_label_width(gfx, &note, &f_sub) + 20.0).clamp(96.0, 260.0);
        let anchor = shop_norm_to_dip_rect(
            &place,
            NormRect { x: 0.405, y: 0.812, w: 0.01, h: 0.032 },
            w_dip,
            h_dip,
        );
        let pill = D2D_RECT_F {
            left: (anchor.left - note_w - 6.0).max(8.0),
            top: anchor.top,
            right: (anchor.left - 6.0).max(8.0 + note_w),
            bottom: anchor.bottom.max(anchor.top + 24.0),
        };
        fill_round_rect(dc, pill, 4.0, SAVE_NOTE_BG);
        stroke_round_rect(dc, pill, 4.0, SAVE_NOTE_BORDER, 1.2);
        draw_text_simple(dc, gfx, &note, &f_sub, pill, TEXT_MUTED);
    }

    // 5. 2-round visitor-custody reminder banner (Shifty) above shop frame
    if let Some(ref held_item_id) = scene.held_visitor_item_id {
        let held_lbl = format_held_visitor_note(lang, held_item_id);
        let frame_top_anchor = shop_norm_to_dip_rect(
            &place,
            NormRect {
                x: 0.20,
                y: 0.125,
                w: 0.60,
                h: 0.01,
            },
            w_dip,
            h_dip,
        );
        let pill_w = (measure_label_width(gfx, &held_lbl, &f_sub) + 28.0).clamp(180.0, 440.0);
        let pill_h = 26.0f32;
        let shop_cx = (frame_top_anchor.left + frame_top_anchor.right) * 0.5;
        let y_top = if scene.no_starred_targets {
            (frame_top_anchor.top - 40.0).max(8.0 + pill_h)
        } else {
            frame_top_anchor.top
        };
        let tip = from_dip_rect(shop_empty_star_banner_rect(
            y_top, shop_cx, pill_w, pill_h, w_dip,
        ));
        fill_round_rect(dc, tip, 4.0, SAVE_NOTE_BG);
        stroke_round_rect(dc, tip, 4.0, HELD_BANNER_BORDER, 1.5);
        draw_text_simple(dc, gfx, &held_lbl, &f_sub, tip, PIN_LAVENDER_PILL_BG);
    }

    // 6. 0-Star empty-state bright-gold banner strictly centered 6.0 DIP above the main shop wood frame.
    if scene.no_starred_targets {
        let frame_top_anchor = shop_norm_to_dip_rect(
            &place,
            NormRect {
                x: 0.20,
                y: 0.125,
                w: 0.60,
                h: 0.01,
            },
            w_dip,
            h_dip,
        );
        let empty_lbl = tr(lang, UiKey::OverlayEmptyStar);
        let pill_w = (measure_label_width(gfx, empty_lbl, &f_bold) + 32.0).clamp(240.0, 460.0);
        let pill_h = 28.0f32;
        let shop_cx = (frame_top_anchor.left + frame_top_anchor.right) * 0.5;
        let tip = from_dip_rect(shop_empty_star_banner_rect(
            frame_top_anchor.top,
            shop_cx,
            pill_w,
            pill_h,
            w_dip,
        ));
        fill_chamfer_rect(dc, gfx, tip, 4.0, REWARD_CARD_BG);
        stroke_rect(dc, tip, PRIMARY_GOLD_FRAME, 1.6);
        draw_text_simple(dc, gfx, empty_lbl, &f_bold, tip, PRIMARY_GOLD_FRAME);
    }
}
