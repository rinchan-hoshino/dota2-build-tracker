//! Main GPUI 0.3.0 application shell for Dota 2 Build Tracker (DBT) Window 2.
//!
//! Orchestrates:
//! - Window 2 (GPUI Forged Bronze Theater / Obsidian Iron main overlay panel)
//! - Window 1 (DirectComposition `MidwayOverlayWindow` HUD — untouched)
//! - Window 3 (Pure USER32/GDI `LWA_ALPHA = 1` Layered hit-test shell HWND — intercepts ONLY
//!   the `[ClickThrough]` exit button when click-through is ON and forwards hover/press/click
//!   into GPUI Window 2 for sole visual rendering, enforcing the click-through iron rule)
//! - Hidden `Win32EventBridge` (`MAIN_CLASS_NAME`) receiving GSI, vision, Midway vision,
//!   updater, OpenDota meta refresh, single-instance activation, and global `Alt+B` hotkey.
//!
//! All user-visible strings route through `crate::core::i18n`; zero bare CJK, zero Emoji,
//! zero `WDA_EXCLUDEFROMCAPTURE`.

use std::cell::RefCell;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Once};
use std::task::{Context as TaskContext, Poll};
use std::time::{Duration, Instant};

use gpui::{
    div, point, prelude::FluentBuilder, px, size, App, AppContext, Bounds, Context, Entity,
    Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, ScrollHandle,
    Styled, Subscription, Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations,
    WindowKind, WindowOptions,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::Root;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, FillRect, GetMonitorInfoW, GetStockObject, MonitorFromPoint, BLACK_BRUSH,
    HBRUSH, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, IsWindow, LoadCursorW,
    MessageBoxW, PostMessageW, RegisterClassW, SetCursor, SetLayeredWindowAttributes, SetWindowPos,
    ShowWindow, CS_HREDRAW, CS_VREDRAW, HTCLIENT, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST,
    IDC_HAND, LWA_ALPHA, MA_NOACTIVATE, MB_ICONERROR, MB_OK, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, WM_CANCELMODE, WM_CAPTURECHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
const WM_MOUSELEAVE: u32 = 0x02A3;

use crate::core::engine::{recommend_i18n, DraftReport};
use crate::core::gsi::{apply_gsi_snapshot, GamePhase, GsiSnapshot};
use crate::core::hotkey::HotkeySpec;
use crate::core::i18n::{
    archetype_guide, archetype_name, hero_name, tr, Language, LanguagePref, UiKey,
};
use crate::core::midway::data::MidwayDb;
use crate::core::midway::models_sync::ModelSyncStatus;
use crate::core::midway::mom_engine::MidwayCaptureCtx;
use crate::core::midway::ocr_nn::resolve_models_dir;
use crate::core::midway::recommend::{MidwaySectionId, MidwayViewTransientState};
use crate::core::midway::{search_midway_heroes, MidwaySession};
use crate::core::model::{
    AppMode, DraftAction, DraftMode, DraftState, HeroDb, MetaMatrix, Side,
    SlotTarget, SyncSource, UserPrefs,
};
use crate::core::search::{search_heroes, SearchHit};
use crate::core::ui_nav::{
    ClickThroughPressMachine, CombatCollapseController, CtFloatingButton, CtPlacementKey,
    CtWindowSyncTracker, NavRect, WindowShellState, GSI_LAUNCH_OPTION,
};
use crate::core::updater::{UpdateState, REPO_URL, UPDATE_POLL_INTERVAL_SECS};
use crate::core::vision::build_hero_templates_from_atlas;
use crate::platform::capture::{
    spawn_midway_vision_scanner, spawn_vision_scanner, MidwayVisionUpdate, VisionUpdate,
};
use crate::platform::d2d::GraphicsEngine;
use crate::platform::gpui_assets::GpuiAssetCache;
use crate::platform::gpui_bevel::panorama_armor_shell;
use crate::platform::gpui_chrome::{
    ct_floating_rect_dip, render_about_modal, render_collapsed_strip, render_footer_status,
    render_settings_popover, render_top_bar, ChromeAction, CtBoundsCallback, TopBarProps,
    COLLAPSED_H, COLLAPSED_W, EXPANDED_H, EXPANDED_W, MIDWAY_COLLAPSED_H, MIDWAY_COLLAPSED_W,
};
use crate::platform::gpui_draft::{render_draft_body, DraftUiAction, DraftViewProps};
use crate::platform::gpui_midway::{render_midway_body, MidwayAction, MidwayViewProps};
use crate::platform::gpui_theme::PanoramaTheme;
use crate::platform::gsi_server::spawn_gsi_server;
use crate::platform::midway_overlay::MidwayOverlayWindow;
use crate::platform::single_instance::{wait_for_old_process_if_requested, SingleInstanceGuard};
use crate::platform::steam::{discover_and_setup_steam, SteamDiscovery};
use crate::platform::updater::{
    apply_staged_update_and_relaunch, cleanup_update_artifacts, spawn_periodic_update_checker,
    spawn_update_check, spawn_update_download, UpdateEvent,
};
use crate::platform::win32_hwnd_glue::{
    clear_move_event_queued, extract_hwnd_raw, install_event_sender, notify_floating_ct_clicked,
    notify_floating_ct_state, strip_dwm_frame_and_rounding, BridgeEvent, GpuiHwndGlue,
    Win32EventBridge, WM_APP_META_REFRESHED,
};
use crate::platform::winhttp::refresh_hero_stats_incremental;
use crate::platform::{
    copy_text_to_clipboard, data_dir, load_hero_db, load_midway_db, load_prefs,
    open_url_in_browser, save_local_matrix, save_prefs, to_wide_null,
};

const CT_BTN_CLASS_NAME: &str = "DbtClickThroughBtnClass";

/// One-shot cooperative yield future so `bridge_rx` micro-batches never starve GPUI's
/// 10ms `MAIN_TASK_TIMEOUT` or the Win32 message pump.
struct YieldOnce(bool);

impl YieldOnce {
    #[inline]
    fn new() -> Self {
        Self(false)
    }
}

impl Future for YieldOnce {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<()> {
        if self.0 {
            Poll::Ready(())
        } else {
            self.0 = true;
            cx.waker().wake_by_ref();
            Poll::Pending
        }
    }
}

struct CtBtnState {
    hwnd: HWND,
    hovered_btn: Option<CtFloatingButton>,
    pressed_inside: bool,
    tracking_leave: bool,
    press: ClickThroughPressMachine,
    tracker: CtWindowSyncTracker,
}

thread_local! {
    static CT_BTN_STATE: RefCell<Option<CtBtnState>> = const { RefCell::new(None) };
}

fn is_ct_btn_window_alive() -> bool {
    CT_BTN_STATE.with(|slot| {
        slot.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|st| st.hwnd))
            .is_some_and(|hwnd| !hwnd.0.is_null() && unsafe { IsWindow(hwnd).as_bool() })
    })
}

fn create_click_through_btn_window(
    owner_hwnd: HWND,
    pinned: bool,
) -> Result<HWND, String> {
    let class_w = to_wide_null(CT_BTN_CLASS_NAME);
    let title_w = to_wide_null("DbtClickThroughBtn");
    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let hcursor = LoadCursorW(None, IDC_HAND).unwrap_or_default();
        let black_brush = HBRUSH(GetStockObject(BLACK_BRUSH).0);
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(ct_btn_wndproc),
            hInstance: hinst.into(),
            hCursor: hcursor,
            hbrBackground: black_brush,
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        // Pure USER32/GDI Layered hit-test shell (`bAlpha = 1/255`):
        // - NO DirectComposition twin renderer or redirectionless surface
        // - NO WS_EX_TRANSPARENT (100% solid mouse interception over Win2 & Dota 2)
        // - NEVER WDA_EXCLUDEFROMCAPTURE (always OBS/QQ capture-friendly)
        let mut ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if pinned {
            ex |= WS_EX_TOPMOST;
        }
        let ct_hwnd = CreateWindowExW(
            ex,
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP,
            0,
            0,
            1,
            1,
            owner_hwnd,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("CreateWindowExW (ct_btn) failed: {e}"))?;

        strip_dwm_frame_and_rounding(ct_hwnd);
        SetLayeredWindowAttributes(ct_hwnd, COLORREF(0), 1, LWA_ALPHA)
            .map_err(|e| format!("SetLayeredWindowAttributes (ct_btn) failed: {e}"))?;

        let st = CtBtnState {
            hwnd: ct_hwnd,
            hovered_btn: None,
            pressed_inside: false,
            tracking_leave: false,
            press: ClickThroughPressMachine::default(),
            tracker: CtWindowSyncTracker::default(),
        };
        CT_BTN_STATE.with(|slot| {
            *slot.borrow_mut() = Some(st);
        });
        Ok(ct_hwnd)
    }
}

fn destroy_click_through_btn_window() {
    let hwnd_opt = CT_BTN_STATE.with(|slot| slot.borrow_mut().take().map(|s| s.hwnd));
    if let Some(hwnd) = hwnd_opt {
        if !hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

unsafe extern "system" fn ct_btn_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.0.is_null() {
                let brush = HBRUSH(GetStockObject(BLACK_BRUSH).0);
                let _ = FillRect(hdc, &ps.rcPaint, brush);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            let inside = GetClientRect(hwnd, &mut rc).is_ok()
                && px >= rc.left
                && px < rc.right
                && py >= rc.top
                && py < rc.bottom;
            let mut need_track = false;
            let mut state_changed: Option<(bool, bool)> = None;
            CT_BTN_STATE.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if !st.tracking_leave {
                            st.tracking_leave = true;
                            need_track = true;
                        }
                        let next_hov = if inside {
                            Some(CtFloatingButton::ClickThrough)
                        } else {
                            None
                        };
                        let next_pressed_inside = st.press.ct_btn_pressed && inside;
                        if st.hovered_btn != next_hov || st.pressed_inside != next_pressed_inside {
                            st.hovered_btn = next_hov;
                            st.pressed_inside = next_pressed_inside;
                            state_changed =
                                Some((st.hovered_btn.is_some(), st.pressed_inside));
                        }
                    }
                }
            });
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            if let Some((hov, prs)) = state_changed {
                notify_floating_ct_state(hov, prs);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let mut state_changed = false;
            CT_BTN_STATE.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_leave = false;
                        if st.hovered_btn.is_some() || st.pressed_inside {
                            st.hovered_btn = None;
                            st.pressed_inside = false;
                            state_changed = true;
                        }
                    }
                }
            });
            if state_changed {
                notify_floating_ct_state(false, false);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let hit_code = (lparam.0 & 0xFFFF) as u32;
            if hit_code == HTCLIENT {
                if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(cur);
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            let inside = GetClientRect(hwnd, &mut rc).is_ok()
                && px >= rc.left
                && px < rc.right
                && py >= rc.top
                && py < rc.bottom;
            let mut need_capture = false;
            let mut state_changed = false;
            if inside {
                CT_BTN_STATE.with(|slot| {
                    if let Ok(mut guard) = slot.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            need_capture = st
                                .press
                                .on_ct_floating_down(CtFloatingButton::ClickThrough);
                            if st.hovered_btn != Some(CtFloatingButton::ClickThrough)
                                || !st.pressed_inside
                            {
                                st.hovered_btn = Some(CtFloatingButton::ClickThrough);
                                st.pressed_inside = true;
                                state_changed = true;
                            }
                        }
                    }
                });
            }
            if need_capture {
                let _ = SetCapture(hwnd);
            }
            if state_changed {
                notify_floating_ct_state(true, true);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let px = (lparam.0 & 0xFFFF) as i16 as i32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut rc = RECT::default();
            let inside = GetClientRect(hwnd, &mut rc).is_ok()
                && px >= rc.left
                && px < rc.right
                && py >= rc.top
                && py < rc.bottom;
            let mut release_capture = false;
            let mut triggered = false;
            let mut state_changed: Option<(bool, bool)> = None;
            CT_BTN_STATE.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.press.ct_btn_pressed {
                            release_capture = true;
                        }
                        let hit = if inside {
                            Some(CtFloatingButton::ClickThrough)
                        } else {
                            None
                        };
                        let was_pressed_inside = st.pressed_inside;
                        st.pressed_inside = false;
                        if st.press.on_ct_floating_up(hit).is_some() {
                            st.hovered_btn = None;
                            st.tracking_leave = false;
                            triggered = true;
                            state_changed = Some((false, false));
                        } else if was_pressed_inside {
                            st.hovered_btn = hit;
                            state_changed = Some((hit.is_some(), false));
                        }
                    }
                }
            });
            if release_capture {
                let _ = ReleaseCapture();
            }
            if let Some((hov, prs)) = state_changed {
                notify_floating_ct_state(hov, prs);
            }
            if triggered {
                notify_floating_ct_clicked();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            let mut state_changed: Option<(bool, bool)> = None;
            CT_BTN_STATE.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let was_pressed = st.pressed_inside;
                        st.press.on_ct_btn_cancel();
                        st.pressed_inside = false;
                        if was_pressed {
                            state_changed = Some((st.hovered_btn.is_some(), false));
                        }
                    }
                }
            });
            if let Some((hov, prs)) = state_changed {
                notify_floating_ct_state(hov, prs);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct BootstrapRuntime {
    gfx: Rc<GraphicsEngine>,
    bridge: Win32EventBridge,
    bridge_rx: async_channel::Receiver<BridgeEvent>,
    assets: Arc<GpuiAssetCache>,
    db: Arc<HeroDb>,
    midway_db: Arc<MidwayDb>,
    prefs: UserPrefs,
    steam: SteamDiscovery,
    gsi_rx: Receiver<GsiSnapshot>,
    vision_rx: Receiver<VisionUpdate>,
    midway_vision_rx: Receiver<MidwayVisionUpdate>,
    meta_tx: Sender<Result<MetaMatrix, String>>,
    meta_rx: Receiver<Result<MetaMatrix, String>>,
    update_tx: Sender<UpdateEvent>,
    update_rx: Receiver<UpdateEvent>,
    hero_selection_flag: Arc<AtomicBool>,
    bp_capture_suppressed: Arc<AtomicBool>,
    midway_active_flag: Arc<AtomicBool>,
    model_download_approved: Arc<AtomicBool>,
    midway_shared_ctx: Arc<Mutex<MidwayCaptureCtx>>,
    midway_overlay: Option<MidwayOverlayWindow>,
    single_instance: Option<SingleInstanceGuard>,
    initial_model_status: ModelSyncStatus,
}

pub struct DbtView {
    gfx: Rc<GraphicsEngine>,
    _bridge: Win32EventBridge,
    bridge_hwnd_raw: isize,
    glue: GpuiHwndGlue,
    assets: Arc<GpuiAssetCache>,

    // Core databases & session state
    db: Arc<HeroDb>,
    midway_db: Arc<MidwayDb>,
    prefs: UserPrefs,
    steam: SteamDiscovery,
    shell: WindowShellState,
    combat_collapse: CombatCollapseController,
    app_mode: AppMode,
    manual_mode_pinned: bool,
    current_match_id: Option<String>,
    started_at: Instant,

    // Mode 1 (Ranked Draft BP)
    draft: DraftState,
    report: DraftReport,
    rec_tab: DraftAction,
    active_slot: Option<SlotTarget>,
    search_query: String,
    search_hits: Vec<SearchHit>,
    selected_hit_idx: usize,
    draft_search_input: Entity<InputState>,

    // Mode 2 (Midway of Madness)
    midway_session: MidwaySession,
    midway_overlay: Option<MidwayOverlayWindow>,
    midway_shared_ctx: Arc<Mutex<MidwayCaptureCtx>>,
    midway_active_flag: Arc<AtomicBool>,
    model_download_approved: Arc<AtomicBool>,
    midway_transient: MidwayViewTransientState,
    midway_scroll: ScrollHandle,
    hero_search_input: Entity<InputState>,

    // Shared Chrome / Modal / Sync state
    settings_open: bool,
    about_open: bool,
    gsi_connected: bool,
    gsi_phase: GamePhase,
    gsi_opt_copied: bool,
    dota_found: bool,
    dota_foreground: bool,
    dota_client_rect: Option<(i32, i32, u32, u32)>,
    vision_active: bool,
    model_sync_status: ModelSyncStatus,
    update_state: UpdateState,
    auto_restart_after_download: bool,
    status_toast: Option<String>,
    last_saved_pos: Option<(i32, i32)>,
    win32_sync_pending: bool,
    pending_initial_pos: Option<(Option<(i32, i32)>, f32, f32)>,
    pending_pos_size: Option<(i32, i32, i32, i32, bool)>,
    pending_focus_ime: bool,
    ct_floating_hovered: bool,
    ct_floating_pressed: bool,
    ct_measured_rect_dip: Option<(bool, NavRect)>,

    // Background worker channels & flags
    gsi_rx: Receiver<GsiSnapshot>,
    vision_rx: Receiver<VisionUpdate>,
    midway_vision_rx: Receiver<MidwayVisionUpdate>,
    meta_tx: Sender<Result<MetaMatrix, String>>,
    meta_rx: Receiver<Result<MetaMatrix, String>>,
    update_tx: Sender<UpdateEvent>,
    update_rx: Receiver<UpdateEvent>,
    hero_selection_flag: Arc<AtomicBool>,
    bp_capture_suppressed: Arc<AtomicBool>,
    single_instance: Option<SingleInstanceGuard>,

    _subscriptions: Vec<Subscription>,
}

impl Drop for DbtView {
    fn drop(&mut self) {
        destroy_click_through_btn_window();
    }
}

impl DbtView {
    fn new(
        rt: BootstrapRuntime,
        glue: GpuiHwndGlue,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let lang = rt.prefs.resolved_language();
        let shell = WindowShellState {
            visible: true,
            collapsed: rt.prefs.collapsed,
            click_through: false,
            dragging: false,
            search_active: false,
            pinned_topmost: rt.prefs.pinned_topmost,
            opacity_preset: rt.prefs.opacity_preset,
        };
        let combat_collapse = CombatCollapseController {
            auto_collapse_enabled: rt.prefs.combat_auto_collapse,
            user_manual_collapsed: shell.collapsed,
            ..CombatCollapseController::default()
        };

        let draft = DraftState::default();
        let report = recommend_i18n(&rt.db, &draft, &rt.prefs.comfort_heroes, 5, lang);
        let midway_session = MidwaySession::new_with_prefs(
            &rt.midway_db,
            rt.prefs.midway_prefs.clone(),
            rt.prefs.midway_early_fill,
        );

        let draft_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(lang, UiKey::DraftSearchHint))
        });
        let hero_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr(lang, UiKey::MidwaySearchHeroHint))
        });

        let sub_draft = cx.subscribe_in(
            &draft_search_input,
            window,
            Self::on_draft_search_input_event,
        );
        let sub_midway = cx.subscribe_in(
            &hero_search_input,
            window,
            Self::on_midway_search_input_event,
        );

        let saved_pos = match (rt.prefs.window_x, rt.prefs.window_y) {
            (Some(x), Some(y)) => Some((x, y)),
            _ => None,
        };
        let (init_w, init_h) = if shell.collapsed {
            (COLLAPSED_W, COLLAPSED_H)
        } else {
            (EXPANDED_W, EXPANDED_H)
        };
        glue.configure_overlay(shell.pinned_topmost, false);

        let _ = create_click_through_btn_window(glue.hwnd(), shell.pinned_topmost);

        let bridge_hwnd_raw = rt.bridge.hwnd_raw();
        let bridge_rx = rt.bridge_rx;

        // Drive Win32EventBridge messages into the GPUI UI loop in bounded micro-batches (<= 16),
        // coalescing duplicate moves and yielding via `YieldOnce` so GPUI's 10ms foreground budget
        // and the Win32 message pump can never be starved.
        let view_weak = cx.entity().downgrade();
        window
            .spawn(cx, async move |cx| {
                while let Ok(first) = bridge_rx.recv().await {
                    let mut batch = Vec::with_capacity(16);
                    batch.push(first);
                    while batch.len() < 16 {
                        match bridge_rx.try_recv() {
                            Ok(ev) => batch.push(ev),
                            Err(_) => break,
                        }
                    }
                    let mut saw_move = false;
                    let mut deduped = Vec::with_capacity(batch.len());
                    for ev in batch {
                        if ev == BridgeEvent::MainWindowMovedOrResized {
                            saw_move = true;
                        } else {
                            deduped.push(ev);
                        }
                    }
                    if saw_move {
                        clear_move_event_queued();
                        deduped.push(BridgeEvent::MainWindowMovedOrResized);
                    }
                    let keep_going = cx
                        .update(|window, app| {
                            if let Some(view) = view_weak.upgrade() {
                                view.update(app, |this, cx| {
                                    for ev in deduped {
                                        this.handle_bridge_event(ev, window, cx);
                                    }
                                });
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                    if !keep_going {
                        break;
                    }
                    if !bridge_rx.is_empty() {
                        YieldOnce::new().await;
                    }
                }
            })
            .detach();

        let mut this = Self {
            gfx: rt.gfx,
            _bridge: rt.bridge,
            bridge_hwnd_raw,
            glue,
            assets: rt.assets,
            db: rt.db,
            midway_db: rt.midway_db,
            prefs: rt.prefs,
            steam: rt.steam,
            shell,
            combat_collapse,
            app_mode: AppMode::DraftBp,
            manual_mode_pinned: false,
            current_match_id: None,
            started_at: Instant::now(),
            draft,
            report,
            rec_tab: DraftAction::Pick,
            active_slot: None,
            search_query: String::new(),
            search_hits: Vec::new(),
            selected_hit_idx: 0,
            draft_search_input,
            midway_session,
            midway_overlay: rt.midway_overlay,
            midway_shared_ctx: rt.midway_shared_ctx,
            midway_active_flag: rt.midway_active_flag,
            model_download_approved: rt.model_download_approved,
            midway_transient: MidwayViewTransientState::default(),
            midway_scroll: ScrollHandle::new(),
            hero_search_input,
            settings_open: false,
            about_open: false,
            gsi_connected: false,
            gsi_phase: GamePhase::Idle,
            gsi_opt_copied: false,
            dota_found: false,
            dota_foreground: false,
            dota_client_rect: None,
            vision_active: false,
            model_sync_status: rt.initial_model_status,
            update_state: UpdateState::Idle,
            auto_restart_after_download: false,
            status_toast: None,
            last_saved_pos: saved_pos,
            win32_sync_pending: false,
            pending_initial_pos: Some((saved_pos, init_w, init_h)),
            pending_pos_size: None,
            pending_focus_ime: false,
            ct_floating_hovered: false,
            ct_floating_pressed: false,
            ct_measured_rect_dip: None,
            gsi_rx: rt.gsi_rx,
            vision_rx: rt.vision_rx,
            midway_vision_rx: rt.midway_vision_rx,
            meta_tx: rt.meta_tx,
            meta_rx: rt.meta_rx,
            update_tx: rt.update_tx,
            update_rx: rt.update_rx,
            hero_selection_flag: rt.hero_selection_flag,
            bp_capture_suppressed: rt.bp_capture_suppressed,
            single_instance: rt.single_instance,
            _subscriptions: vec![sub_draft, sub_midway],
        };
        this.sync_midway_capture_ctx();
        this.schedule_win32_shell_sync(cx);
        this
    }

    fn lang(&self) -> Language {
        self.prefs.resolved_language()
    }

    fn now_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    fn sync_prefs_from_shell(&mut self) {
        self.prefs.collapsed = self.shell.collapsed;
        self.prefs.click_through = false;
        self.prefs.pinned_topmost = self.shell.pinned_topmost;
        self.prefs.opacity_preset = self.shell.opacity_preset;
        self.prefs.combat_auto_collapse = self.combat_collapse.auto_collapse_enabled;
        self.prefs.midway_prefs = self.midway_session.midway_prefs.clone();
        self.prefs.midway_prefs.prune_empty_buckets();
        self.prefs.midway_stars.clear();
        self.prefs.midway_early_fill = self.midway_session.early_fill_enabled;
    }

    fn midway_collapsed_guide(&self) -> Option<(String, Option<String>, String)> {
        if self.app_mode != AppMode::Midway {
            return None;
        }
        let guide_zh = self.midway_session.active_guide_zh(&self.midway_db);
        if guide_zh.trim().is_empty() {
            return None;
        }
        let lang = self.lang();
        let hero_str = if let Some(h) = self.midway_db.hero(&self.midway_session.hero_npc) {
            hero_name(lang, &h.npc, &h.zh, &h.en)
        } else {
            self.midway_session
                .hero_npc
                .trim_start_matches("npc_dota_hero_")
                .to_string()
        };
        let arch_zh = self.midway_session.active_archetype_name_zh(&self.midway_db);
        let arch_loc = if arch_zh.trim().is_empty() {
            None
        } else {
            Some(archetype_name(
                lang,
                &self.midway_session.selected_archetype_id,
                arch_zh,
            ))
        };
        let guide_loc = archetype_guide(
            lang,
            &self.midway_session.selected_archetype_id,
            guide_zh,
            "",
        );
        Some((hero_str, arch_loc, guide_loc))
    }

    fn current_dip_size(&self) -> (f32, f32) {
        if self.shell.collapsed {
            if self.midway_collapsed_guide().is_some() {
                (MIDWAY_COLLAPSED_W, MIDWAY_COLLAPSED_H)
            } else {
                (COLLAPSED_W, COLLAPSED_H)
            }
        } else {
            (EXPANDED_W, EXPANDED_H)
        }
    }

    fn apply_window_size_anchored(&mut self, anchor_right: bool, cx: &mut Context<Self>) {
        let (w, h) = self.current_dip_size();
        let (x, y, pw, ph) = self.glue.plan_resize_dip_anchored(w, h, anchor_right);
        self.prefs.window_x = Some(x);
        self.prefs.window_y = Some(y);
        self.last_saved_pos = Some((x, y));
        self.pending_pos_size = Some((x, y, pw, ph, false));
        self.schedule_win32_shell_sync(cx);
    }

    /// Single-flight asynchronous Win32 shell sync (coalesces all same-tick mutations into one
    /// foreground task executed strictly outside GPUI's `AppCell` borrow):
    /// 1. Position / resize Window 2 first (eliminating collapse/expand jump on Window 3)
    /// 2. Sync Window 2 visibility / topmost / IME focus
    /// 3. Guard Window 3 liveness & sync Window 2 `WS_EX_LAYERED | WS_EX_TRANSPARENT`
    /// 4. Read fresh `rect_and_dpi()` and run dual-key idempotent `CtWindowSyncTracker` on Window 3
    fn schedule_win32_shell_sync(&mut self, cx: &mut Context<Self>) {
        if self.win32_sync_pending {
            return;
        }
        self.win32_sync_pending = true;
        cx.spawn(async move |this, cx| {
            struct Win32ShellSyncSnapshot {
                glue: GpuiHwndGlue,
                initial_pos: Option<(Option<(i32, i32)>, f32, f32)>,
                pos_size: Option<(i32, i32, i32, i32, bool)>,
                visible: bool,
                pinned_topmost: bool,
                click_through: bool,
                focus_ime: bool,
                collapsed: bool,
                measured_ct_rect_dip: Option<NavRect>,
            }

            let Ok(snap) = this.update(cx, |this, _cx| {
                this.win32_sync_pending = false;
                let measured = this
                    .ct_measured_rect_dip
                    .and_then(|(c, r)| (c == this.shell.collapsed).then_some(r));
                Win32ShellSyncSnapshot {
                    glue: this.glue,
                    initial_pos: this.pending_initial_pos.take(),
                    pos_size: this.pending_pos_size.take(),
                    visible: this.shell.visible,
                    pinned_topmost: this.shell.pinned_topmost,
                    click_through: this.shell.effective_click_through(),
                    focus_ime: std::mem::take(&mut this.pending_focus_ime),
                    collapsed: this.shell.collapsed,
                    measured_ct_rect_dip: measured,
                }
            }) else {
                return;
            };

            // Strictly outside AppCell borrow from here onward.
            // 1. Apply Window 2 initial placement or deferred move/resize.
            let mut forced_show = false;
            if let Some((saved_pos, w_dip, h_dip)) = snap.initial_pos {
                snap.glue.set_initial_position(saved_pos, w_dip, h_dip);
            } else if let Some((x, y, pw, ph, bring_to_top)) = snap.pos_size {
                if bring_to_top {
                    forced_show = true;
                    let z = if snap.pinned_topmost {
                        HWND_TOPMOST
                    } else {
                        HWND_TOP
                    };
                    unsafe {
                        let _ = SetWindowPos(
                            snap.glue.hwnd(),
                            z,
                            x,
                            y,
                            pw,
                            ph,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                } else {
                    snap.glue.apply_pos_and_size(x, y, pw, ph);
                }
            }

            // 2. Sync Window 2 visibility, topmost Z-order, and optional IME focus.
            if forced_show || snap.glue.is_visible() != snap.visible {
                snap.glue.set_visible(snap.visible, snap.pinned_topmost);
            }
            let _ = snap.glue.set_topmost(snap.pinned_topmost);
            if snap.focus_ime && snap.visible {
                snap.glue.focus_foreground();
            }

            // 3. Survival guard: only enable Win2 click-through when Win3 is alive & healthy.
            let mut want_ct = snap.visible && snap.click_through;
            let mut ct_failed = false;
            if want_ct && !is_ct_btn_window_alive() {
                want_ct = false;
                ct_failed = true;
            }
            let _ = snap.glue.set_click_through(want_ct);

            // 4. Sync Window 3 using REAL client-area screen origin + GPUI prepaint bounds
            //    (with real client-width fallback on first frame — zero hardcoded window widths).
            let (origin, client_sz, dpi) = snap.glue.client_screen_rect_and_dpi();
            let scale = (dpi / 96.0).max(0.5);
            let btn = snap
                .measured_ct_rect_dip
                .unwrap_or_else(|| ct_floating_rect_dip(client_sz.cx as f32 / scale, snap.collapsed));
            let bx = origin.x + (btn.left * scale).round() as i32;
            let by = origin.y + (btn.top * scale).round() as i32;
            let bw = ((btn.right - btn.left) * scale).round().max(1.0) as u32;
            let bh = ((btn.bottom - btn.top) * scale).round().max(1.0) as u32;

            CT_BTN_STATE.with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let placement = CtPlacementKey {
                            visible: want_ct,
                            x: bx,
                            y: by,
                            w: bw,
                            h: bh,
                            topmost: snap.pinned_topmost,
                            dpi_bits: dpi.to_bits(),
                        };
                        let plan = st.tracker.plan(placement);

                        if plan.hide_window {
                            st.hovered_btn = None;
                            st.pressed_inside = false;
                            st.tracking_leave = false;
                            st.press.on_ct_btn_cancel();
                            unsafe {
                                let _ = ShowWindow(st.hwnd, SW_HIDE);
                            }
                            return;
                        }

                        if let Some(swp) = plan.set_window_pos {
                            let z = if swp.topmost {
                                HWND_TOPMOST
                            } else {
                                HWND_NOTOPMOST
                            };
                            unsafe {
                                let _ = SetWindowPos(
                                    st.hwnd,
                                    z,
                                    swp.x,
                                    swp.y,
                                    swp.w,
                                    swp.h,
                                    SET_WINDOW_POS_FLAGS(swp.flags),
                                );
                            }
                        }
                    }
                }
            });

            // 5. Fallback safety: if Win3 creation/liveness failed, immediately restore interactive Win2.
            if ct_failed {
                let _ = snap.glue.set_click_through(false);
                CT_BTN_STATE.with(|slot| {
                    if let Ok(mut guard) = slot.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.tracker.reset();
                            st.hovered_btn = None;
                            st.pressed_inside = false;
                            st.tracking_leave = false;
                            st.press.on_ct_btn_cancel();
                            unsafe {
                                let _ = ShowWindow(st.hwnd, SW_HIDE);
                            }
                        }
                    }
                });
                let _ = this.update(cx, |this, cx| {
                    if this.shell.click_through {
                        this.shell.click_through = false;
                        this.sync_prefs_from_shell();
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    fn sync_midway_capture_ctx(&self) {
        if let Ok(mut g) = self.midway_shared_ctx.lock() {
            self.midway_session.sync_capture_ctx(&self.midway_db, &mut g);
        }
    }

    fn sync_midway_overlay(&mut self) {
        let active = self.app_mode == AppMode::Midway && self.dota_foreground;
        let lang = self.lang();
        if let Some(ref mut ov) = self.midway_overlay {
            ov.sync_and_render(
                &self.gfx,
                lang,
                active,
                self.dota_client_rect,
                &self.midway_session.overlay,
            );
        }
    }

    fn recompute_draft(&mut self) {
        self.report = recommend_i18n(
            &self.db,
            &self.draft,
            &self.prefs.comfort_heroes,
            5,
            self.lang(),
        );
        if self.shell.search_active && self.app_mode == AppMode::DraftBp {
            let ex = self.draft.unavailable_set();
            self.search_hits = search_heroes(&self.db, &self.search_query, &ex, 5);
            if self.selected_hit_idx >= self.search_hits.len() {
                self.selected_hit_idx = 0;
            }
        } else {
            self.search_hits.clear();
        }
    }

    fn close_search_popovers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_active = self.shell.search_active || self.midway_transient.hero_picker_open;
        self.shell.search_active = false;
        self.active_slot = None;
        self.search_query.clear();
        self.search_hits.clear();
        self.selected_hit_idx = 0;
        self.midway_transient.hero_picker_open = false;
        self.midway_transient.hero_query.clear();
        if was_active {
            self.draft_search_input
                .update(cx, |s, cx| s.set_value("", window, cx));
            self.hero_search_input
                .update(cx, |s, cx| s.set_value("", window, cx));
            self.glue.set_allow_activate_style(false);
        }
    }

    fn open_draft_slot_search(
        &mut self,
        slot: SlotTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shell.collapsed {
            self.shell.collapsed = false;
            self.combat_collapse.on_manual_expand();
            self.sync_prefs_from_shell();
            self.apply_window_size_anchored(true, cx);
        }
        self.settings_open = false;
        self.about_open = false;
        self.active_slot = Some(slot);
        self.shell.search_active = true;
        self.search_query.clear();
        self.selected_hit_idx = 0;
        self.draft_search_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.recompute_draft();
        self.glue.set_allow_activate_style(true);
        let focus_handle = self.draft_search_input.focus_handle(cx);
        window.focus(&focus_handle, cx);
        self.shell.visible = true;
        self.pending_focus_ime = true;
        self.schedule_win32_shell_sync(cx);
        cx.notify();
    }

    fn open_midway_hero_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shell.collapsed {
            self.shell.collapsed = false;
            self.combat_collapse.on_manual_expand();
            self.sync_prefs_from_shell();
            self.apply_window_size_anchored(true, cx);
        }
        self.settings_open = false;
        self.about_open = false;
        self.midway_transient.hero_picker_open = true;
        self.midway_transient.hero_query.clear();
        self.shell.search_active = true;
        self.hero_search_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.glue.set_allow_activate_style(true);
        let focus_handle = self.hero_search_input.focus_handle(cx);
        window.focus(&focus_handle, cx);
        self.shell.visible = true;
        self.pending_focus_ime = true;
        self.schedule_win32_shell_sync(cx);
        cx.notify();
    }

    fn next_open_slot_for(&self, action: DraftAction) -> SlotTarget {
        let side = self.draft.perspective_side();
        match (action, side) {
            (DraftAction::Ban, Side::Radiant) => self
                .draft
                .radiant_bans
                .iter()
                .position(|x| x.is_none())
                .map(SlotTarget::RadiantBan)
                .unwrap_or(SlotTarget::RadiantBan(0)),
            (DraftAction::Ban, Side::Dire) => self
                .draft
                .dire_bans
                .iter()
                .position(|x| x.is_none())
                .map(SlotTarget::DireBan)
                .unwrap_or(SlotTarget::DireBan(0)),
            (DraftAction::Pick, Side::Radiant) => self
                .draft
                .radiant_picks
                .iter()
                .position(|x| x.is_none())
                .map(SlotTarget::RadiantPick)
                .unwrap_or(SlotTarget::RadiantPick(0)),
            (DraftAction::Pick, Side::Dire) => self
                .draft
                .dire_picks
                .iter()
                .position(|x| x.is_none())
                .map(SlotTarget::DirePick)
                .unwrap_or(SlotTarget::DirePick(0)),
        }
    }

    fn commit_draft_hero(&mut self, hero_id: u16, window: &mut Window, cx: &mut Context<Self>) {
        let target = self
            .active_slot
            .unwrap_or_else(|| self.next_open_slot_for(self.draft.active_action()));
        self.draft.set_slot(target, Some(hero_id));
        self.close_search_popovers(window, cx);
        self.recompute_draft();
        cx.notify();
    }

    fn select_midway_hero(&mut self, npc: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.midway_session.select_hero(&self.midway_db, npc);
        self.midway_transient.reset_for_hero();
        self.midway_session.expanded_kit_idx = None;
        self.sync_midway_capture_ctx();
        self.close_search_popovers(window, cx);
        self.sync_midway_overlay();
        cx.notify();
    }

    fn set_app_mode(
        &mut self,
        mode: AppMode,
        manual: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if manual {
            self.manual_mode_pinned = true;
        }
        if self.app_mode == mode {
            return;
        }
        self.app_mode = mode;
        self.close_search_popovers(window, cx);
        self.midway_active_flag
            .store(mode == AppMode::Midway, Ordering::Relaxed);
        if self.shell.collapsed {
            self.apply_window_size_anchored(true, cx);
        } else if self.shell.effective_click_through() {
            self.schedule_win32_shell_sync(cx);
        }
        self.sync_midway_overlay();
        cx.notify();
    }

    fn toggle_click_through(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prev_collapsed = self.shell.collapsed;
        self.shell.toggle_click_through();
        if !self.shell.effective_click_through() {
            self.ct_floating_hovered = false;
            self.ct_floating_pressed = false;
        }
        self.close_search_popovers(window, cx);
        if prev_collapsed != self.shell.collapsed {
            self.apply_window_size_anchored(true, cx);
        }
        self.sync_prefs_from_shell();
        self.schedule_win32_shell_sync(cx);
        save_prefs(&self.prefs);
        cx.notify();
    }

    fn toggle_collapse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prev_collapsed = self.shell.collapsed;
        if prev_collapsed {
            self.combat_collapse.on_manual_expand();
        } else {
            self.combat_collapse.on_manual_collapse();
        }
        self.shell.collapsed = self.combat_collapse.is_collapsed();
        self.close_search_popovers(window, cx);
        self.settings_open = false;
        self.about_open = false;
        self.sync_prefs_from_shell();
        self.apply_window_size_anchored(prev_collapsed != self.shell.collapsed, cx);
        save_prefs(&self.prefs);
        cx.notify();
    }

    fn apply_combat_state(
        &mut self,
        now_in_combat: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.combat_collapse.on_combat_state(now_in_combat) {
            let prev_collapsed = self.shell.collapsed;
            self.shell.collapsed = self.combat_collapse.is_collapsed();
            if self.shell.collapsed {
                self.close_search_popovers(window, cx);
                self.settings_open = false;
                self.about_open = false;
            }
            self.apply_window_size_anchored(prev_collapsed != self.shell.collapsed, cx);
            cx.notify();
        }
    }

    fn set_language_pref(
        &mut self,
        pref: LanguagePref,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.prefs.language == pref {
            return;
        }
        self.prefs.language = pref;
        let lang = self.lang();
        self.draft_search_input
            .update(cx, |s, cx| s.set_placeholder(tr(lang, UiKey::DraftSearchHint), window, cx));
        self.hero_search_input
            .update(cx, |s, cx| s.set_placeholder(tr(lang, UiKey::MidwaySearchHeroHint), window, cx));
        save_prefs(&self.prefs);
        self.recompute_draft();
        self.sync_midway_overlay();
        self.schedule_win32_shell_sync(cx);
        cx.notify();
    }

    fn copy_gsi_launch_option(&mut self, cx: &mut Context<Self>) {
        if copy_text_to_clipboard(self.glue.hwnd(), GSI_LAUNCH_OPTION) {
            self.gsi_opt_copied = true;
            cx.notify();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(2000)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.gsi_opt_copied {
                        this.gsi_opt_copied = false;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    fn trigger_meta_refresh(&mut self, cx: &mut Context<Self>) {
        let lang = self.lang();
        self.status_toast = Some(tr(lang, UiKey::StatusRefreshing).to_string());
        cx.notify();
        let base = self.db.matrix.clone();
        let tx = self.meta_tx.clone();
        let bridge_raw = self.bridge_hwnd_raw;
        std::thread::spawn(move || {
            let res = refresh_hero_stats_incremental(&base);
            let _ = tx.send(res);
            unsafe {
                let _ = PostMessageW(
                    HWND(bridge_raw as *mut _),
                    WM_APP_META_REFRESHED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    fn apply_ready_update_now(&mut self, staged_path: &std::path::Path, cx: &mut Context<Self>) {
        let lang = self.lang();
        self.update_state = UpdateState::Installing;
        self.status_toast = Some(tr(lang, UiKey::UpdateInstallingRestart).to_string());
        let res = apply_staged_update_and_relaunch(staged_path, || {
            self.single_instance.take();
        });
        match res {
            Ok(()) => {
                destroy_click_through_btn_window();
                cx.quit();
            }
            Err(err_key) => {
                if self.single_instance.is_none() {
                    self.single_instance = SingleInstanceGuard::acquire();
                }
                let msg = tr(lang, err_key).to_string();
                self.status_toast = Some(msg.clone());
                self.update_state = UpdateState::Failed(msg);
                cx.notify();
            }
        }
    }

    fn trigger_update_action(&mut self, cx: &mut Context<Self>) {
        let lang = self.lang();
        let bridge_raw = self.bridge_hwnd_raw;
        let tx = self.update_tx.clone();
        match self.update_state.clone() {
            UpdateState::ReadyToRestart { staged_path, .. } => {
                self.apply_ready_update_now(&staged_path, cx);
            }
            UpdateState::Downloading { .. } => {
                // Already pre-downloading in background: arm immediate restart once verified.
                self.auto_restart_after_download = true;
                self.status_toast = Some(tr(lang, UiKey::DownloadingUpdate).to_string());
                cx.notify();
            }
            UpdateState::Available(manifest) => {
                self.auto_restart_after_download = true;
                self.update_state = UpdateState::Downloading {
                    received: 0,
                    total: manifest.exe_size,
                };
                self.status_toast = Some(tr(lang, UiKey::DownloadingUpdate).to_string());
                cx.notify();
                spawn_update_download(bridge_raw, tx, manifest, false);
            }
            UpdateState::Checking | UpdateState::Installing => {}
            UpdateState::Idle | UpdateState::UpToDate | UpdateState::Failed(_) => {
                self.auto_restart_after_download = false;
                self.update_state = UpdateState::Checking;
                self.status_toast = Some(tr(lang, UiKey::CheckingUpdates).to_string());
                cx.notify();
                spawn_update_check(bridge_raw, tx, 0, false);
            }
        }
    }

    fn on_draft_search_input_event(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.search_query = state.read(cx).value().to_string();
                self.selected_hit_idx = 0;
                self.recompute_draft();
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                if let Some(hit) = self
                    .search_hits
                    .get(self.selected_hit_idx)
                    .or_else(|| self.search_hits.first())
                {
                    let hid = hit.hero_id;
                    self.commit_draft_hero(hid, window, cx);
                }
            }
            _ => {}
        }
    }

    fn on_midway_search_input_event(
        &mut self,
        state: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.midway_transient.hero_query = state.read(cx).value().to_string();
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let hits =
                    search_midway_heroes(&self.midway_db, &self.midway_transient.hero_query);
                if let Some(first) = hits.first() {
                    let npc = first.npc.clone();
                    self.midway_session.manual_hero_preview = true;
                    self.select_midway_hero(&npc, window, cx);
                }
            }
            _ => {}
        }
    }

    fn handle_chrome_action(
        &mut self,
        action: ChromeAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            ChromeAction::SetMode(mode) => self.set_app_mode(mode, true, window, cx),
            ChromeAction::ToggleClickThrough => self.toggle_click_through(window, cx),
            ChromeAction::TogglePinTop => {
                self.shell.pinned_topmost = !self.shell.pinned_topmost;
                self.sync_prefs_from_shell();
                self.schedule_win32_shell_sync(cx);
                save_prefs(&self.prefs);
                cx.notify();
            }
            ChromeAction::ToggleSettings => {
                self.close_search_popovers(window, cx);
                self.about_open = false;
                self.settings_open = !self.settings_open;
                cx.notify();
            }
            ChromeAction::ToggleCollapse => self.toggle_collapse(window, cx),
            ChromeAction::CloseApp => {
                destroy_click_through_btn_window();
                cx.quit();
            }
            ChromeAction::StartDrag => {
                if !self.shell.effective_click_through() {
                    let glue = self.glue;
                    cx.foreground_executor()
                        .spawn(async move {
                            glue.start_drag();
                        })
                        .detach();
                }
            }
            ChromeAction::SetOpacity(preset) => {
                self.shell.opacity_preset = preset;
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                cx.notify();
            }
            ChromeAction::SetLanguage(pref) => self.set_language_pref(pref, window, cx),
            ChromeAction::ToggleCombatAutoCollapse => {
                let prev_collapsed = self.shell.collapsed;
                let next_enabled = !self.combat_collapse.auto_collapse_enabled;
                let changed = self.combat_collapse.set_auto_collapse_enabled(next_enabled);
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                if changed {
                    self.shell.collapsed = self.combat_collapse.is_collapsed();
                    self.settings_open = false;
                    self.about_open = false;
                    self.apply_window_size_anchored(prev_collapsed != self.shell.collapsed, cx);
                }
                cx.notify();
            }
            ChromeAction::ResetPanel => {
                self.settings_open = false;
                if self.app_mode == AppMode::DraftBp {
                    self.draft.clear();
                    self.close_search_popovers(window, cx);
                    self.recompute_draft();
                } else {
                    // Reset only current-match manual overrides; never wipe persisted stars.
                    let now = self.now_ms();
                    self.midway_session.reset_match_overrides(&self.midway_db, now);
                    self.midway_transient.reset_for_hero();
                    self.midway_session.show_other = false;
                    self.midway_session.expanded_kit_idx = None;
                    self.close_search_popovers(window, cx);
                    self.sync_midway_overlay();
                }
                cx.notify();
            }
            ChromeAction::RefreshMeta => {
                self.settings_open = false;
                self.trigger_meta_refresh(cx);
            }
            ChromeAction::TriggerUpdate => {
                self.settings_open = false;
                self.trigger_update_action(cx);
            }
            ChromeAction::DownloadModels => {
                let lang = self.lang();
                self.model_download_approved.store(true, Ordering::Relaxed);
                self.model_sync_status = ModelSyncStatus::Syncing;
                self.status_toast = Some(tr(lang, UiKey::SyncingModels).to_string());
                cx.notify();
            }
            ChromeAction::OpenAbout => {
                self.settings_open = false;
                self.about_open = true;
                cx.notify();
            }
            ChromeAction::CloseAbout => {
                self.about_open = false;
                cx.notify();
            }
            ChromeAction::CloseSettings => {
                self.settings_open = false;
                cx.notify();
            }
            ChromeAction::OpenGithub => {
                open_url_in_browser(REPO_URL);
            }
            ChromeAction::OpenUrl(url) => {
                open_url_in_browser(url);
            }
        }
    }

    fn handle_midway_action(
        &mut self,
        action: MidwayAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.now_ms();
        match action {
            MidwayAction::OpenHeroPicker => {
                if self.midway_transient.hero_picker_open {
                    self.close_search_popovers(window, cx);
                    cx.notify();
                } else {
                    self.open_midway_hero_picker(window, cx);
                }
            }
            MidwayAction::CloseHeroPicker => {
                self.close_search_popovers(window, cx);
                cx.notify();
            }
            MidwayAction::SelectHero(npc) => {
                self.midway_session.manual_hero_preview = true;
                self.select_midway_hero(&npc, window, cx);
            }
            MidwayAction::BackToHeroPicks => {
                self.midway_session.manual_hero_preview = false;
                cx.notify();
            }
            MidwayAction::SelectArchetype(arch_id) => {
                self.midway_session
                    .select_archetype_id(&self.midway_db, &arch_id);
                self.midway_transient.reset_for_archetype();
                self.midway_session.expanded_kit_idx = None;
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::AcceptSwitchHint => {
                self.midway_session.accept_switch_hint(&self.midway_db);
                self.midway_transient.reset_for_archetype();
                self.midway_session.expanded_kit_idx = None;
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::DismissSwitchHint => {
                self.midway_session.dismiss_switch_hint();
                cx.notify();
            }
            MidwayAction::ToggleSection(sec_id) => {
                let now_open = self.midway_transient.toggle(sec_id);
                if sec_id == MidwaySectionId::OtherPool {
                    self.midway_session.show_other = now_open;
                }
                if now_open && sec_id != MidwaySectionId::Kits {
                    // Gently ensure newly expanded lower sections reveal >= 120 DIP content
                    let cur_off = self.midway_scroll.offset();
                    let max_y = f32::from(self.midway_scroll.max_offset().y).abs();
                    if max_y > 0.0 {
                        let next_y = (f32::from(cur_off.y) - 120.0).max(-max_y);
                        self.midway_scroll.set_offset(point(cur_off.x, px(next_y)));
                    }
                }
                cx.notify();
            }
            MidwayAction::ToggleShowAllKits => {
                self.midway_transient.show_all_kits = !self.midway_transient.show_all_kits;
                cx.notify();
            }
            MidwayAction::ToggleShowAllAugments => {
                self.midway_transient.show_all_augments = !self.midway_transient.show_all_augments;
                cx.notify();
            }
            MidwayAction::SetItemsMode(mode) => {
                self.midway_session.set_items_mode(&self.midway_db, mode);
                self.midway_transient.kits_open = true;
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::ImportActiveKitToCustom => {
                self.midway_session
                    .import_active_kit_to_custom(&self.midway_db);
                self.midway_transient.kits_open = true;
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::ClearCustomItems => {
                self.midway_session.clear_custom_items(&self.midway_db);
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::SetAugmentsMode(mode) => {
                self.midway_session.set_augments_mode(&self.midway_db, mode);
                self.midway_transient.augments_open = true;
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::SetSkillMode(mode) => {
                self.midway_session.set_skill_mode(&self.midway_db, mode);
                self.midway_transient.skill_route_open = true;
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::ToggleAugmentStar(aug_key) => {
                self.midway_session
                    .toggle_augment_star(&self.midway_db, &aug_key);
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::MoveSkillPrio { skill_key, delta } => {
                self.midway_session
                    .move_skill_prio(&self.midway_db, &skill_key, delta);
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::ResetSkillPrio => {
                self.midway_session.reset_skill_prio(&self.midway_db);
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::SelectKit(kit_idx) => {
                self.midway_session.select_kit(&self.midway_db, kit_idx);
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::ToggleExpandKit(idx) => {
                self.midway_session.toggle_expand_kit(idx);
                self.midway_transient.focused_slot_idx = 0;
                self.midway_transient.preview_flex_item_id = None;
                self.midway_transient.recipe_drill_item_id = None;
                cx.notify();
            }
            MidwayAction::FocusKitSlot { kit_idx, slot_idx } => {
                self.midway_session.expanded_kit_idx = Some(kit_idx);
                self.midway_transient.focused_slot_idx = slot_idx.min(5);
                self.midway_transient.preview_flex_item_id = None;
                self.midway_transient.recipe_drill_item_id = None;
                cx.notify();
            }
            MidwayAction::PreviewFlexItem { kit_idx, item_id } => {
                self.midway_session.expanded_kit_idx = Some(kit_idx);
                self.midway_transient.preview_flex_item_id = Some(item_id);
                self.midway_transient.recipe_drill_item_id = None;
                cx.notify();
            }
            MidwayAction::DrillRecipeItem(item_opt) => {
                self.midway_transient.recipe_drill_item_id = item_opt;
                cx.notify();
            }
            MidwayAction::ToggleItemStar(item_id) => {
                self.midway_session.toggle_star(&self.midway_db, &item_id);
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::ToggleExpandItem(item_id) => {
                self.midway_session.toggle_expand_item(&item_id);
                self.midway_session.recompute(&self.midway_db, now);
                cx.notify();
            }
            MidwayAction::CycleRecipeVariant(item_id) => {
                self.midway_session
                    .cycle_recipe_variant(&self.midway_db, &item_id);
                self.sync_midway_overlay();
                cx.notify();
            }
            MidwayAction::SelectOtherCategory(cat) => {
                self.midway_session.select_other_category(cat);
                cx.notify();
            }
        }
    }

    fn handle_draft_action(
        &mut self,
        action: DraftUiAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            DraftUiAction::ToggleDraftMode => {
                self.draft.mode = match self.draft.mode {
                    DraftMode::AllPick => DraftMode::CaptainsMode,
                    DraftMode::CaptainsMode => DraftMode::AllPick,
                };
                self.recompute_draft();
                cx.notify();
            }
            DraftUiAction::SwitchPerspective => {
                let next = self.draft.perspective_side().opposite();
                self.draft.spectator_perspective = Some(next);
                self.recompute_draft();
                cx.notify();
            }
            DraftUiAction::ResetDraft => {
                self.draft.clear();
                self.close_search_popovers(window, cx);
                self.recompute_draft();
                cx.notify();
            }
            DraftUiAction::CopyGsiOption => {
                self.copy_gsi_launch_option(cx);
            }
            DraftUiAction::OpenSlotSearch(target) => {
                self.open_draft_slot_search(target, window, cx);
            }
            DraftUiAction::ClearSlot(target) => {
                self.draft.set_slot(target, None);
                self.recompute_draft();
                cx.notify();
            }
            DraftUiAction::CloseSearch => {
                self.close_search_popovers(window, cx);
                cx.notify();
            }
            DraftUiAction::SelectSearchHit(hid) => {
                self.commit_draft_hero(hid, window, cx);
            }
            DraftUiAction::SetRoleFilter(role) => {
                self.draft.role_filter = role;
                self.recompute_draft();
                cx.notify();
            }
            DraftUiAction::ToggleComfortOnly => {
                self.draft.comfort_only = !self.draft.comfort_only;
                self.recompute_draft();
                cx.notify();
            }
            DraftUiAction::SetRecTab(tab) => {
                self.rec_tab = tab;
                cx.notify();
            }
            DraftUiAction::ApplyRecommendation(hid, act) => {
                if act == DraftAction::Ban && self.draft.mode == DraftMode::AllPick {
                    self.draft.add_ap_ban(hid);
                } else {
                    let target = self.next_open_slot_for(act);
                    self.draft.set_slot(target, Some(hid));
                }
                self.recompute_draft();
                cx.notify();
            }
            DraftUiAction::ToggleComfortHero(hid) => {
                if !self.prefs.comfort_heroes.remove(&hid) {
                    self.prefs.comfort_heroes.insert(hid);
                }
                save_prefs(&self.prefs);
                self.recompute_draft();
                cx.notify();
            }
        }
    }

    fn handle_bridge_event(
        &mut self,
        ev: BridgeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            BridgeEvent::GsiUpdate => self.handle_gsi(window, cx),
            BridgeEvent::VisionUpdate => self.handle_vision(cx),
            BridgeEvent::MidwayVisionUpdate => self.handle_midway_vision(window, cx),
            BridgeEvent::UpdateEvent => self.handle_update_events(cx),
            BridgeEvent::MetaRefreshed => self.handle_meta_refreshed(cx),
            BridgeEvent::ActivateInstance => self.handle_activate_instance(window, cx),
            BridgeEvent::HotkeyPressed => self.handle_hotkey(window, cx),
            BridgeEvent::MainWindowMovedOrResized => self.handle_window_moved(cx),
            BridgeEvent::FloatingClickThroughClicked => self.toggle_click_through(window, cx),
            BridgeEvent::FloatingClickThroughState { hovered, pressed } => {
                if self.ct_floating_hovered != hovered || self.ct_floating_pressed != pressed {
                    self.ct_floating_hovered = hovered;
                    self.ct_floating_pressed = pressed;
                    cx.notify();
                }
            }
        }
    }

    fn handle_gsi(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut dirty = false;
        while let Ok(snap) = self.gsi_rx.try_recv() {
            dirty = true;
            self.gsi_connected = true;
            let prev_phase = self.gsi_phase;
            self.gsi_phase = snap.phase;

            if snap.match_id.is_some() && snap.match_id != self.current_match_id {
                self.current_match_id = snap.match_id.clone();
                self.manual_mode_pinned = false;
                let now = self.now_ms();
                self.midway_session
                    .reset_match_overrides(&self.midway_db, now);
            }

            if !self.manual_mode_pinned {
                if snap.is_dark_carnival() {
                    self.set_app_mode(AppMode::Midway, false, window, cx);
                } else if snap.phase != GamePhase::Idle && snap.custom_game_name.is_none() {
                    self.set_app_mode(AppMode::DraftBp, false, window, cx);
                }
            }

            let in_hero_sel = matches!(
                snap.phase,
                GamePhase::HeroSelection | GamePhase::StrategyTime
            );
            self.hero_selection_flag.store(
                self.app_mode == AppMode::DraftBp && in_hero_sel && !snap.is_spectator,
                Ordering::Relaxed,
            );
            self.bp_capture_suppressed
                .store(snap.is_spectator || !in_hero_sel, Ordering::Relaxed);

            apply_gsi_snapshot(&mut self.draft, &snap);

            if snap.is_dark_carnival() || self.app_mode == AppMode::Midway {
                let now = self.now_ms();
                self.midway_session.apply_gsi(&self.midway_db, &snap, now);
                self.sync_midway_capture_ctx();
                self.sync_midway_overlay();
            }

            let newly_entered = in_hero_sel
                && !matches!(
                    prev_phase,
                    GamePhase::HeroSelection | GamePhase::StrategyTime
                );
            self.shell.on_gsi_hero_selection(newly_entered);
            if newly_entered {
                self.schedule_win32_shell_sync(cx);
            }
            if self.app_mode == AppMode::DraftBp {
                self.apply_combat_state(snap.is_game_in_progress(), window, cx);
            } else if !snap.is_game_in_progress() {
                self.apply_combat_state(self.midway_session.in_combat, window, cx);
            }
            self.recompute_draft();
        }
        if dirty {
            cx.notify();
        }
    }

    fn handle_vision(&mut self, cx: &mut Context<Self>) {
        let mut dirty = false;
        while let Ok(upd) = self.vision_rx.try_recv() {
            self.dota_found = upd.dota_window_found;
            if self.draft.sync_source == SyncSource::GsiSpectator {
                continue;
            }
            let any_hit = upd.picks.iter().any(|s| s.is_some()) || !upd.bans.is_empty();
            self.vision_active = upd.dota_window_found && any_hit;
            if any_hit {
                self.draft.sync_source = SyncSource::VisionAuto;
                for i in 0..5 {
                    if let Some(hid) = upd.picks[i] {
                        self.draft.set_slot(SlotTarget::RadiantPick(i), Some(hid));
                    }
                    if let Some(hid) = upd.picks[5 + i] {
                        self.draft.set_slot(SlotTarget::DirePick(i), Some(hid));
                    }
                }
                for &bid in &upd.bans {
                    self.draft.add_ap_ban(bid);
                }
                self.recompute_draft();
            }
            dirty = true;
        }
        if dirty {
            cx.notify();
        }
    }

    fn handle_midway_vision(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut dirty = false;
        while let Ok(upd) = self.midway_vision_rx.try_recv() {
            self.dota_found = upd.dota_window_found;
            self.dota_foreground = upd.dota_foreground;
            self.dota_client_rect = upd.dota_client_rect;
            let now = self.now_ms();

            if upd.shop_closed_fast {
                self.midway_session.clear_shop_fast();
                dirty = true;
            }
            if let Some(btns) = upd.fast_hud_plus {
                if self.midway_session.apply_fast_hud_plus(&self.midway_db, btns) {
                    dirty = true;
                }
            }
            if let Some(status) = upd.model_sync_status {
                if self.model_sync_status != status {
                    self.model_sync_status = status;
                    dirty = true;
                }
            }
            if let Some(analysis) = upd.mom_analysis {
                self.midway_session
                    .apply_mom_analysis(&self.midway_db, analysis, now);
                if self.app_mode == AppMode::Midway {
                    self.apply_combat_state(self.midway_session.in_combat, window, cx);
                }
                dirty = true;
            }
            if let Some(mates) = upd.teammates {
                self.midway_session
                    .apply_teammates(&self.midway_db, mates, now);
                dirty = true;
            }
            if let Some(auras) = upd.teammate_auras {
                self.midway_session
                    .apply_detected_teammate_auras(&self.midway_db, &auras, now);
                dirty = true;
            }
            if dirty {
                self.sync_midway_capture_ctx();
                if self.shell.collapsed && self.app_mode == AppMode::Midway {
                    self.apply_window_size_anchored(true, cx);
                }
            }
            self.sync_midway_overlay();
        }
        if dirty && self.app_mode == AppMode::Midway {
            cx.notify();
        }
    }

    fn handle_meta_refreshed(&mut self, cx: &mut Context<Self>) {
        let lang = self.lang();
        let mut dirty = false;
        while let Ok(res) = self.meta_rx.try_recv() {
            dirty = true;
            match res {
                Ok(mut new_matrix) => {
                    if let Ok(embedded) =
                        serde_json::from_slice::<MetaMatrix>(crate::platform::EMBEDDED_META_JSON)
                    {
                        new_matrix.merge_missing_heroes_from(&embedded);
                    }
                    let _ = save_local_matrix(&new_matrix);
                    self.db = Arc::new(HeroDb::from_matrix(new_matrix));
                    self.status_toast = Some(tr(lang, UiKey::StatusUpdated).to_string());
                    self.recompute_draft();
                }
                Err(_) => {
                    self.status_toast = Some(tr(lang, UiKey::StatusOfflinePack).to_string());
                }
            }
        }
        if dirty {
            cx.notify();
        }
    }

    fn handle_update_events(&mut self, cx: &mut Context<Self>) {
        let lang = self.lang();
        let mut dirty = false;
        while let Ok(ev) = self.update_rx.try_recv() {
            dirty = true;
            match ev {
                UpdateEvent::CheckFinished { silent, outcome } => {
                    // Strict user-consent invariant: NEVER auto-download updates in background.
                    // Always surface `Available(manifest)` in-place in the footer version slot.
                    let (next_state, toast) =
                        self.update_state.apply_check_outcome(lang, silent, outcome);
                    if matches!(next_state, UpdateState::Available(_)) {
                        self.auto_restart_after_download = false;
                    }
                    self.update_state = next_state;
                    if let Some(t) = toast {
                        self.status_toast = Some(t);
                    }
                }
                UpdateEvent::DownloadProgress { received, total } => {
                    self.update_state = UpdateState::Downloading { received, total };
                }
                UpdateEvent::ReadyToInstall {
                    manifest,
                    staged_path,
                } => {
                    if self.auto_restart_after_download {
                        self.auto_restart_after_download = false;
                        self.apply_ready_update_now(&staged_path, cx);
                        return;
                    }
                    self.update_state = UpdateState::ReadyToRestart {
                        manifest,
                        staged_path,
                    };
                }
                UpdateEvent::DownloadFailed {
                    silent,
                    manifest,
                    err: err_key,
                } => {
                    self.auto_restart_after_download = false;
                    if silent {
                        // Silent background pre-download failed: keep Available(manifest) so user can retry on click.
                        self.update_state = UpdateState::Available(manifest);
                    } else {
                        let msg = tr(lang, err_key).to_string();
                        self.status_toast = Some(msg.clone());
                        self.update_state = UpdateState::Failed(msg);
                    }
                }
            }
        }
        if dirty {
            cx.notify();
        }
    }

    fn handle_hotkey(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prev_collapsed = self.shell.collapsed;
        self.shell.on_toggle_hotkey();
        if !self.shell.visible {
            self.close_search_popovers(window, cx);
            self.settings_open = false;
            self.about_open = false;
            self.schedule_win32_shell_sync(cx);
        } else {
            if prev_collapsed != self.shell.collapsed {
                self.combat_collapse.on_manual_expand();
                self.sync_prefs_from_shell();
                self.apply_window_size_anchored(true, cx);
                save_prefs(&self.prefs);
            } else {
                self.schedule_win32_shell_sync(cx);
            }
        }
        cx.notify();
    }

    fn handle_activate_instance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prev_collapsed = self.shell.collapsed;
        self.shell.on_activate_instance();
        self.combat_collapse.on_manual_expand();
        self.close_search_popovers(window, cx);
        self.sync_prefs_from_shell();
        let (w_dip, h_dip) = self.current_dip_size();
        let (x, y, pw, ph) =
            self.glue
                .plan_resize_dip_anchored(w_dip, h_dip, prev_collapsed != self.shell.collapsed);

        // Clamp restored window strictly inside active monitor work area and bring to front
        // asynchronously via single-flight Win32 shell sync outside `AppCell` borrow.
        let mut nx = x;
        let mut ny = y;
        unsafe {
            let mon = MonitorFromPoint(
                POINT {
                    x: x.saturating_add(pw / 2),
                    y: y.saturating_add(ph / 2),
                },
                MONITOR_DEFAULTTONEAREST,
            );
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                let wa = mi.rcWork;
                nx = x.clamp(wa.left, (wa.right - pw).max(wa.left));
                ny = y.clamp(wa.top, (wa.bottom - ph).max(wa.top));
            }
        }
        self.prefs.window_x = Some(nx);
        self.prefs.window_y = Some(ny);
        self.last_saved_pos = Some((nx, ny));
        self.pending_pos_size = Some((nx, ny, pw, ph, true));
        self.schedule_win32_shell_sync(cx);
        save_prefs(&self.prefs);
        cx.notify();
    }

    fn handle_window_moved(&mut self, cx: &mut Context<Self>) {
        if self.glue.is_visible() {
            let (wr, _) = self.glue.rect_and_dpi();
            if wr.left > -10000 && wr.top > -10000 {
                let pos = (wr.left, wr.top);
                if self.last_saved_pos != Some(pos) {
                    self.last_saved_pos = Some(pos);
                    self.prefs.window_x = Some(pos.0);
                    self.prefs.window_y = Some(pos.1);
                    save_prefs(&self.prefs);
                }
            }
        }
        if self.shell.visible && self.shell.effective_click_through() {
            self.schedule_win32_shell_sync(cx);
        }
    }

    fn handle_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev.keystroke.key.as_str() {
            "escape" => {
                if self.about_open {
                    self.about_open = false;
                    cx.notify();
                } else if self.settings_open {
                    self.settings_open = false;
                    cx.notify();
                } else if self.shell.search_active || self.midway_transient.hero_picker_open {
                    self.close_search_popovers(window, cx);
                    cx.notify();
                }
            }
            "down" => {
                if self.app_mode == AppMode::DraftBp
                    && self.shell.search_active
                    && !self.search_hits.is_empty()
                {
                    self.selected_hit_idx = (self.selected_hit_idx + 1) % self.search_hits.len();
                    cx.notify();
                }
            }
            "up" if self.app_mode == AppMode::DraftBp
                && self.shell.search_active
                && !self.search_hits.is_empty() =>
            {
                self.selected_hit_idx = if self.selected_hit_idx == 0 {
                    self.search_hits.len() - 1
                } else {
                    self.selected_hit_idx - 1
                };
                cx.notify();
            }
            _ => {}
        }
    }

    fn footer_left_status(&self) -> String {
        let lang = self.lang();
        if self.app_mode == AppMode::Midway {
            match self.model_sync_status {
                ModelSyncStatus::Syncing => tr(lang, UiKey::DownloadingUpdate).to_string(),
                ModelSyncStatus::Missing | ModelSyncStatus::Failed => {
                    tr(lang, UiKey::StatusModelMissing).to_string()
                }
                ModelSyncStatus::Ready => {
                    if self.gsi_connected || self.midway_session.live_match_active {
                        if let Some(h) = self.midway_db.hero(&self.midway_session.hero_npc) {
                            let hname = crate::core::i18n::hero_name(lang, &h.npc, &h.zh, &h.en);
                            format!("{} · {}", tr(lang, UiKey::StatusGsiLive), hname)
                        } else {
                            tr(lang, UiKey::StatusGsiLive).to_string()
                        }
                    } else {
                        tr(lang, UiKey::StatusWaitingGsi).to_string()
                    }
                }
            }
        } else {
            match self.draft.sync_source {
                SyncSource::GsiSpectator => tr(lang, UiKey::StatusSpectator).to_string(),
                SyncSource::GsiPlayer => tr(lang, UiKey::StatusGsiLive).to_string(),
                SyncSource::VisionAuto => tr(lang, UiKey::StatusVisionLive).to_string(),
                SyncSource::Waiting => tr(lang, UiKey::StatusWaitingGsi).to_string(),
            }
        }
    }
}

impl Render for DbtView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.lang();
        let ct_effective = self.shell.effective_click_through();
        let theme = PanoramaTheme::resolve_for_mode(
            self.app_mode,
            self.shell.opacity_preset,
            ct_effective,
        );

        let view_chrome = cx.entity().clone();
        let dispatch_chrome = move |act: ChromeAction, w: &mut Window, cx: &mut App| {
            view_chrome.update(cx, |this, cx| this.handle_chrome_action(act, w, cx));
        };

        let view_ct_bounds = cx.entity().downgrade();
        let on_ct_bounds: CtBoundsCallback = Arc::new(move |collapsed, rect, cx| {
            let _ = view_ct_bounds.update(cx, |this, cx| {
                let changed = match this.ct_measured_rect_dip {
                    Some((c, prev)) if c == collapsed => {
                        (prev.left - rect.left).abs() > 0.25
                            || (prev.top - rect.top).abs() > 0.25
                            || (prev.right - rect.right).abs() > 0.25
                            || (prev.bottom - rect.bottom).abs() > 0.25
                    }
                    _ => true,
                };
                if changed {
                    this.ct_measured_rect_dip = Some((collapsed, rect));
                    if this.shell.visible && this.shell.effective_click_through() {
                        this.schedule_win32_shell_sync(cx);
                    }
                }
            });
        });

        if self.shell.collapsed {
            let (mw_title, mw_arch, mw_guide) = match self.midway_collapsed_guide() {
                Some((t, a, g)) => (Some(t), a, Some(g)),
                None => (None, None, None),
            };
            let strip = render_collapsed_strip(
                lang,
                ct_effective,
                self.ct_floating_hovered,
                self.ct_floating_pressed,
                Some(on_ct_bounds),
                mw_title,
                mw_arch,
                mw_guide,
                &self.assets,
                &theme,
                dispatch_chrome,
            );
            return panorama_armor_shell(&theme, strip.into_any_element());
        }

        let top_bar = render_top_bar(
            &TopBarProps {
                lang,
                mode: self.app_mode,
                opacity: self.shell.opacity_preset,
                click_through: ct_effective,
                ct_hovered: self.ct_floating_hovered,
                ct_pressed: self.ct_floating_pressed,
                on_ct_bounds: Some(on_ct_bounds),
                pinned_topmost: self.shell.pinned_topmost,
                settings_open: self.settings_open,
                model_sync_status: self.model_sync_status,
                update_state: &self.update_state,
                assets: &self.assets,
            },
            &theme,
            dispatch_chrome.clone(),
        );

        let body = if self.app_mode == AppMode::Midway {
            let view_mw = cx.entity().clone();
            let dispatch_mw = move |act: MidwayAction, w: &mut Window, cx: &mut App| {
                view_mw.update(cx, |this, cx| this.handle_midway_action(act, w, cx));
            };
            render_midway_body(
                &MidwayViewProps {
                    lang,
                    hero_db: &self.db,
                    midway_db: &self.midway_db,
                    session: &self.midway_session,
                    assets: &self.assets,
                    transient: &self.midway_transient,
                    scroll_handle: &self.midway_scroll,
                    hero_search_input: &self.hero_search_input,
                },
                &theme,
                dispatch_mw,
            )
            .into_any_element()
        } else {
            let view_bp = cx.entity().clone();
            let dispatch_bp = move |act: DraftUiAction, w: &mut Window, cx: &mut App| {
                view_bp.update(cx, |this, cx| this.handle_draft_action(act, w, cx));
            };
            render_draft_body(
                &DraftViewProps {
                    lang,
                    db: &self.db,
                    draft: &self.draft,
                    report: &self.report,
                    comfort_heroes: &self.prefs.comfort_heroes,
                    assets: &self.assets,
                    gsi_connected: self.gsi_connected,
                    gsi_opt_present: self.steam.has_launch_option,
                    gsi_opt_copied: self.gsi_opt_copied,
                    active_slot: self.active_slot,
                    search_active: self.shell.search_active,
                    search_hits: &self.search_hits,
                    selected_hit_idx: self.selected_hit_idx,
                    rec_tab: self.rec_tab,
                    draft_search_input: &self.draft_search_input,
                },
                &theme,
                dispatch_bp,
            )
            .into_any_element()
        };

        let status_left = self.footer_left_status();
        let footer_connected = if self.app_mode == AppMode::Midway {
            self.gsi_connected || self.midway_session.live_match_active
        } else {
            self.gsi_connected || self.draft.sync_source != SyncSource::Waiting
        };
        let footer = render_footer_status(
            lang,
            footer_connected,
            &status_left,
            self.status_toast.as_deref(),
            &self.update_state,
            &theme,
            dispatch_chrome.clone(),
        );

        let inner = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(top_bar)
            .child(body)
            .child(footer)
            .when(self.settings_open, |d| {
                d.child(render_settings_popover(
                    lang,
                    self.app_mode,
                    self.prefs.language,
                    self.shell.opacity_preset,
                    ct_effective,
                    self.shell.pinned_topmost,
                    self.combat_collapse.auto_collapse_enabled,
                    &theme,
                    dispatch_chrome.clone(),
                ))
            })
            .when(self.about_open, |d| {
                d.child(render_about_modal(
                    lang,
                    &self.update_state,
                    &self.assets,
                    &theme,
                    dispatch_chrome.clone(),
                ))
            });

        panorama_armor_shell(&theme, inner.into_any_element())
    }
}

fn run_self_check_json(out_dir: &PathBuf) -> Result<(), String> {
    let _ = std::fs::create_dir_all(out_dir);
    let steam = discover_and_setup_steam();
    let db = load_hero_db();
    let report_json = serde_json::json!({
        "heroes_loaded": db.matrix.heroes.len(),
        "source": db.matrix.source,
        "updated_at": db.matrix.updated_at,
        "steam_path": steam.steam_path.as_ref().map(|p| p.to_string_lossy().to_string()),
        "dota_path": steam.dota_path.as_ref().map(|p| p.to_string_lossy().to_string()),
        "gsi_cfg_written": steam.gsi_cfg_written,
        "has_gsi_launch_option": steam.has_launch_option,
    });
    std::fs::write(
        out_dir.join("self_check.json"),
        serde_json::to_string_pretty(&report_json).unwrap_or_default(),
    )
    .map_err(|e| format!("write self_check.json failed: {e}"))
}

fn log_startup_error(msg: &str) {
    use std::io::Write;
    let path = data_dir().join("startup.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{secs}] pid={} {msg}", std::process::id());
    }
    eprintln!("DBT startup error: {msg}");
}

fn install_crash_panic_hook() {
    static PANIC_HOOK_ONCE: Once = Once::new();
    PANIC_HOOK_ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            use std::io::Write;
            let path = data_dir().join("crash.log");
            let truncate = std::fs::metadata(&path)
                .map(|m| m.len() > 256 * 1024)
                .unwrap_or(false);
            let mut opts = std::fs::OpenOptions::new();
            opts.create(true).write(true);
            if truncate {
                opts.truncate(true);
            } else {
                opts.append(true);
            }
            if let Ok(mut f) = opts.open(&path) {
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let thread_name = std::thread::current()
                    .name()
                    .unwrap_or("<unnamed>")
                    .to_string();
                let loc = info
                    .location()
                    .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                    .unwrap_or_else(|| "<unknown>".to_string());
                let msg = if let Some(s) = info.payload().downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = info.payload().downcast_ref::<String>() {
                    s.clone()
                } else {
                    "<non-string panic payload>".to_string()
                };
                let bt = std::backtrace::Backtrace::force_capture();
                let _ = writeln!(
                    f,
                    "[{secs}] pid={} v={} thread={thread_name} loc={loc} msg={msg}\n{bt}\n---",
                    std::process::id(),
                    env!("CARGO_PKG_VERSION"),
                );
                let _ = f.flush();
            }
            prev(info);
        }));
    });
}

fn is_headless_cli_mode() -> bool {
    std::env::args().any(|a| a == "--self-test" || a == "--demo-capture")
}

/// Present a native Win32 error dialog on fatal desktop startup failures so users never face
/// a silent double-click exit. Strictly suppressed in `--self-test` / `--demo-capture` modes.
fn show_startup_failure_dialog(detail: &str) {
    if is_headless_cli_mode() {
        return;
    }
    let log_path = data_dir().join("startup.log");
    let title = to_wide_null("Dota 2 Build Tracker (DBT) - Startup Failed");
    let body = to_wide_null(&format!(
        "Dota 2 Build Tracker (DBT v{}) failed to open its window and cannot start.\n\n\
         Reason:\n{}\n\n\
         Startup log:\n{}\n\n\
         Please download the latest release manually from:\n{}/releases",
        env!("CARGO_PKG_VERSION"),
        detail,
        log_path.display(),
        REPO_URL
    ));
    unsafe {
        let _ = MessageBoxW(
            HWND::default(),
            PCWSTR(body.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_ICONERROR | MB_OK,
        );
    }
}

pub fn run_app() -> Result<(), String> {
    install_crash_panic_hook();
    let res = run_app_inner();
    if let Err(ref e) = res {
        log_startup_error(e);
        show_startup_failure_dialog(e);
    }
    res
}

fn run_app_inner() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--demo-capture") {
        let out_dir = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        return run_self_check_json(&out_dir);
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    wait_for_old_process_if_requested(&args);
    cleanup_update_artifacts();
    let Some(guard) = SingleInstanceGuard::acquire() else {
        return Ok(());
    };

    let gfx = Rc::new(GraphicsEngine::new()?);
    let db = Arc::new(load_hero_db());
    let midway_db = Arc::new(load_midway_db());
    let prefs = load_prefs();
    let steam = discover_and_setup_steam();
    let assets = Arc::new(GpuiAssetCache::load_embedded());

    let (bridge_tx, bridge_rx) = async_channel::unbounded();
    install_event_sender(bridge_tx);
    let hotkey = HotkeySpec::parse(&prefs.hotkey).ok();
    let bridge = Win32EventBridge::create(hotkey)?;
    let bridge_hwnd_raw = bridge.hwnd_raw();

    let (gsi_tx, gsi_rx) = mpsc::channel();
    spawn_gsi_server(bridge_hwnd_raw, db.clone(), gsi_tx);

    let hero_templates = Arc::new(build_hero_templates_from_atlas(
        crate::platform::EMBEDDED_PORTRAIT_ATLAS,
    ));
    let hero_selection_flag = Arc::new(AtomicBool::new(false));
    let bp_capture_suppressed = Arc::new(AtomicBool::new(false));
    let midway_active_flag = Arc::new(AtomicBool::new(false));
    let (vis_tx, vision_rx) = mpsc::channel();
    spawn_vision_scanner(
        bridge_hwnd_raw,
        hero_templates,
        hero_selection_flag.clone(),
        midway_active_flag.clone(),
        bp_capture_suppressed.clone(),
        vis_tx,
    );

    let init_mw_session = MidwaySession::new(
        &midway_db,
        prefs.midway_stars.clone(),
        prefs.midway_early_fill,
    );
    let mut initial_capture_ctx = MidwayCaptureCtx::default();
    init_mw_session.sync_capture_ctx(&midway_db, &mut initial_capture_ctx);
    let midway_shared_ctx = Arc::new(Mutex::new(initial_capture_ctx));
    let model_download_approved = Arc::new(AtomicBool::new(false));
    let (mw_vis_tx, midway_vision_rx) = mpsc::channel();
    spawn_midway_vision_scanner(
        bridge_hwnd_raw,
        midway_db.clone(),
        midway_active_flag.clone(),
        model_download_approved.clone(),
        midway_shared_ctx.clone(),
        mw_vis_tx,
    );
    let midway_overlay = MidwayOverlayWindow::create(&gfx).ok();

    let (meta_tx, meta_rx) = mpsc::channel();
    let (update_tx, update_rx) = mpsc::channel();
    spawn_periodic_update_checker(
        bridge_hwnd_raw,
        update_tx.clone(),
        1_500,
        Duration::from_secs(UPDATE_POLL_INTERVAL_SECS),
    );

    let initial_model_status = if resolve_models_dir().is_some() {
        ModelSyncStatus::Ready
    } else {
        ModelSyncStatus::Missing
    };
    let (init_w, init_h) = if prefs.collapsed {
        (COLLAPSED_W, COLLAPSED_H)
    } else {
        (EXPANDED_W, EXPANDED_H)
    };

    let rt_slot = RefCell::new(Some(BootstrapRuntime {
        gfx,
        bridge,
        bridge_rx,
        assets,
        db,
        midway_db,
        prefs,
        steam,
        gsi_rx,
        vision_rx,
        midway_vision_rx,
        meta_tx,
        meta_rx,
        update_tx,
        update_rx,
        hero_selection_flag,
        bp_capture_suppressed,
        midway_active_flag,
        model_download_approved,
        midway_shared_ctx,
        midway_overlay,
        single_instance: Some(guard),
        initial_model_status,
    }));

    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        {
            // Override default gpui-component light Web input chrome so IME inputs sit
            // flush inside Panorama obsidian wells with zero white-flash artifacts.
            let c = &mut gpui_component::Theme::global_mut(cx).colors;
            c.background = gpui::rgba(0x0D0A1300).into();
            c.input = gpui::rgba(0x0D0A1300).into();
            c.border = gpui::rgba(0x8E704800).into();
            c.ring = gpui::rgb(0xE8BC66).into();
            c.foreground = gpui::rgb(0xF4EDE1).into();
            c.muted_foreground = gpui::rgb(0xA89987).into();
            c.caret = gpui::rgb(0xE8BC66).into();
            c.selection = gpui::rgba(0xE8BC6644).into();
        }
        let Some(rt) = rt_slot.borrow_mut().take() else {
            return;
        };
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(init_w), px(init_h)),
            ))),
            titlebar: None,
            focus: false,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            window_decorations: Some(WindowDecorations::Client),
            ..Default::default()
        };
        // GPUI 0.3.0 `cx.open_window` returns an async `Task` whose Drop CANCELS the window
        // creation request. Await it in a detached foreground task and quit cleanly on error so
        // DBT can never leave a windowless zombie process running.
        let open_task = cx.open_window(opts, move |window, cx| {
            let raw = extract_hwnd_raw(window).unwrap_or(0);
            let glue = GpuiHwndGlue::new(raw);
            let view = cx.new(|cx| DbtView::new(rt, glue, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        });
        cx.spawn(async move |cx: &mut gpui::AsyncApp| {
            if let Err(err) = open_task.await {
                let detail = format!("cx.open_window failed: {err:#}");
                log_startup_error(&detail);
                show_startup_failure_dialog(&detail);
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });

    Ok(())
}
