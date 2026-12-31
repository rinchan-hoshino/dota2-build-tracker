//! Thin Win32 HWND glue for GPUI Window 2 overlay duty + hidden Win32 event bridge.
//!
//! Decouples DBT's `windows 0.58` Win32 integration from GPUI's internal `windows 0.62`
//! by passing raw `isize` HWND handles obtained via `raw_window_handle::HasWindowHandle`.
//!
//! Guarantees:
//! - Zero focus stealing (`WS_EX_NOACTIVATE` + `WM_MOUSEACTIVATE -> MA_NOACTIVATE`),
//!   temporarily lifted only while an in-panel search input actively captures IME typing.
//! - Zero DWM 1px white border / system corner rounding (`DWMWCP_DONOTROUND`, `DWMWA_COLOR_NONE`).
//! - OBS / QQ / screenshot capture always allowed (NEVER calls `WDA_EXCLUDEFROMCAPTURE`).
//! - Hidden `MAIN_CLASS_NAME` bridge window preserves single-instance activation, global
//!   `Alt+B` hotkey, and zero-change `WM_APP_*` routing from GSI / vision / updater threads.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use async_channel::Sender;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, ReleaseCapture, SetFocus, UnregisterHotKey, HOT_KEY_MODIFIERS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos,
    GetSystemMetrics, GetWindowLongW, GetWindowRect, IsWindowVisible, LoadIconW,
    RegisterClassW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowLongW,
    SetWindowPos, SetWindowTextW, ShowWindow, GWL_EXSTYLE, GWLP_WNDPROC, HTCAPTION,
    HWND_NOTOPMOST, HWND_TOPMOST,
    ICON_BIG, ICON_SMALL, MA_NOACTIVATE, SM_CXSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNOACTIVATE,
    WINDOWPOS, WM_APP, WM_DPICHANGED, WM_HOTKEY, WM_MOUSEACTIVATE, WM_NCLBUTTONDOWN, WM_SETICON,
    WM_WINDOWPOSCHANGED, WNDCLASSW, WNDPROC, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_WINDOWEDGE, WS_POPUP,
};

use crate::core::hotkey::HotkeySpec;
use crate::core::ui_nav::{
    compute_click_through_exstyle, compute_topmost_changed, windowposchanged_affects_geometry,
};
use crate::platform::capture::{WM_APP_MIDWAY_VISION, WM_APP_VISION_UPDATE};
use crate::platform::gsi_server::WM_APP_GSI_UPDATE;
use crate::platform::single_instance::{MAIN_CLASS_NAME, WM_APP_ACTIVATE};
use crate::platform::to_wide_null;
use crate::platform::updater::WM_APP_UPDATE_EVENT;

/// Custom Win32 message ID for OpenDota meta matrix refresh completion.
pub const WM_APP_META_REFRESHED: u32 = WM_APP + 112;
/// Registered global hotkey ID on the hidden bridge window.
pub const BRIDGE_HOTKEY_ID: i32 = 1;
/// Sentinel value for `DWMWA_BORDER_COLOR` to disable the Windows 11 1px border completely.
const DWMWA_COLOR_NONE_VALUE: u32 = 0xFFFFFFFE;

/// Events delivered from Win32 window procedures into the GPUI main loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeEvent {
    GsiUpdate,
    VisionUpdate,
    MidwayVisionUpdate,
    UpdateEvent,
    MetaRefreshed,
    ActivateInstance,
    HotkeyPressed,
    MainWindowMovedOrResized,
    FloatingClickThroughClicked,
    FloatingClickThroughState { hovered: bool, pressed: bool },
}

static ALLOW_ACTIVATE: AtomicBool = AtomicBool::new(false);
static ORIG_GPUI_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static MOVE_EVENT_QUEUED: AtomicBool = AtomicBool::new(false);

/// Clear the in-flight move/resize coalescing token right before draining the event on the UI thread.
pub fn clear_move_event_queued() {
    MOVE_EVENT_QUEUED.store(false, Ordering::Release);
}

/// Disable Windows 11 automatic rounded corners and 1px DWM border on a frameless overlay HWND.
/// Used by both Window 2 (`GpuiHwndGlue`) and Window 3 (`ct_btn_hwnd`) so circular/rounded
/// DirectComposition surfaces render with zero grey/white DWM outline.
pub fn strip_dwm_frame_and_rounding(hwnd: HWND) {
    unsafe {
        let corner_pref: u32 = DWMWCP_DONOTROUND.0 as u32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        let border_none: u32 = DWMWA_COLOR_NONE_VALUE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_none as *const u32 as *const _,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

thread_local! {
    static EVENT_TX: RefCell<Option<Sender<BridgeEvent>>> = const { RefCell::new(None) };
}

fn emit_event(ev: BridgeEvent) {
    EVENT_TX.with(|slot| {
        if let Some(tx) = slot.borrow().as_ref() {
            let _ = tx.try_send(ev);
        }
    });
}

/// Install the thread-local channel sender used by Win32 WndProcs on the main UI thread.
pub fn install_event_sender(tx: Sender<BridgeEvent>) {
    EVENT_TX.with(|slot| {
        *slot.borrow_mut() = Some(tx);
    });
}

/// Extract the raw Win32 `HWND` as `isize` from a GPUI `Window`.
pub fn extract_hwnd_raw(window: &gpui::Window) -> Option<isize> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Wrapper around the GPUI Window 2 raw Win32 HWND.
#[derive(Debug, Clone, Copy)]
pub struct GpuiHwndGlue {
    raw: isize,
}

impl GpuiHwndGlue {
    pub fn new(raw: isize) -> Self {
        Self { raw }
    }

    pub fn raw(self) -> isize {
        self.raw
    }

    pub fn hwnd(self) -> HWND {
        HWND(self.raw as *mut _)
    }

    /// Apply overlay extended styles, strip DWM border/rounding, set app icon, and subclass
    /// `WM_MOUSEACTIVATE` / `WM_WINDOWPOSCHANGED` / `WM_DPICHANGED`.
    pub fn configure_overlay(self, topmost: bool, click_through: bool) {
        let hwnd = self.hwnd();
        unsafe {
            let mut ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            ex |= WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0;
            ex &= !(WS_EX_WINDOWEDGE.0 | WS_EX_DLGMODALFRAME.0 | WS_EX_CLIENTEDGE.0);
            if topmost {
                ex |= WS_EX_TOPMOST.0;
            } else {
                ex &= !WS_EX_TOPMOST.0;
            }
            if let Some(ct_ex) = compute_click_through_exstyle(ex, click_through) {
                ex = ct_ex;
            }
            SetWindowLongW(hwnd, GWL_EXSTYLE, ex as i32);

            strip_dwm_frame_and_rounding(hwnd);

            // Apply embedded dbt.ico (resource ID 1) and explicit Win32 window title for OBS/task capture.
            let win_title = to_wide_null("Dota 2 Build Tracker");
            let _ = SetWindowTextW(hwnd, PCWSTR(win_title.as_ptr()));
            if let Ok(hinst) = GetModuleHandleW(None) {
                if let Ok(icon) = LoadIconW(hinst, PCWSTR(std::ptr::without_provenance::<u16>(1))) {
                    let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(icon.0 as isize));
                    let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(icon.0 as isize));
                }
            }

            let z = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
            let _ = SetWindowPos(
                hwnd,
                z,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );

            // Subclass WndProc once to enforce MA_NOACTIVATE and emit move/resize notifications.
            if ORIG_GPUI_WNDPROC.load(Ordering::Acquire) == 0 {
                let prev = SetWindowLongPtrW(
                    hwnd,
                    GWLP_WNDPROC,
                    gpui_overlay_subclass_proc as *const () as isize,
                );
                ORIG_GPUI_WNDPROC.store(prev, Ordering::Release);
            }
        }
    }

    /// Update `WS_EX_NOACTIVATE` and `ALLOW_ACTIVATE` without synchronously sending `WM_ACTIVATE`.
    /// Call [`Self::focus_foreground`] from a deferred foreground task when enabling IME input.
    pub fn set_allow_activate_style(self, allow: bool) {
        ALLOW_ACTIVATE.store(allow, Ordering::Release);
        let hwnd = self.hwnd();
        unsafe {
            let mut ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if allow {
                ex &= !WS_EX_NOACTIVATE.0;
            } else {
                ex |= WS_EX_NOACTIVATE.0;
            }
            SetWindowLongW(hwnd, GWL_EXSTYLE, ex as i32);
        }
    }

    /// Bring the overlay to foreground focus for IME typing (call outside `AppCell` borrow).
    pub fn focus_foreground(self) {
        if !ALLOW_ACTIVATE.load(Ordering::Acquire) {
            return;
        }
        let hwnd = self.hwnd();
        unsafe {
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
        }
    }

    /// Control whether mouse clicks may activate the GPUI window (only true during IME search).
    pub fn set_allow_activate(self, allow: bool) {
        self.set_allow_activate_style(allow);
        if allow {
            self.focus_foreground();
        }
    }

    /// Toggle paired `WS_EX_LAYERED | WS_EX_TRANSPARENT` on Window 2 while preserving
    /// `WS_EX_NOREDIRECTIONBITMAP`. Strictly idempotent: performs 0 syscalls when unchanged.
    /// Call outside `AppCell` borrow (via `schedule_win32_shell_sync`).
    pub fn set_click_through(self, enabled: bool) -> bool {
        let hwnd = self.hwnd();
        unsafe {
            let cur = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let Some(next) = compute_click_through_exstyle(cur, enabled) else {
                return false;
            };
            SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32);
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            true
        }
    }

    /// Update `HWND_TOPMOST` / `HWND_NOTOPMOST` only when `WS_EX_TOPMOST` actually differs.
    /// Call outside `AppCell` borrow (via `schedule_win32_shell_sync`).
    pub fn set_topmost(self, topmost: bool) -> bool {
        let hwnd = self.hwnd();
        unsafe {
            let cur = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if !compute_topmost_changed(cur, topmost) {
                return false;
            }
            let z = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
            let _ = SetWindowPos(
                hwnd,
                z,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            true
        }
    }

    pub fn set_visible(self, visible: bool, topmost: bool) {
        unsafe {
            if visible {
                let _ = ShowWindow(self.hwnd(), SW_SHOWNOACTIVATE);
                if topmost {
                    let _ = SetWindowPos(
                        self.hwnd(),
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            } else {
                let _ = ShowWindow(self.hwnd(), SW_HIDE);
            }
        }
    }

    pub fn is_visible(self) -> bool {
        unsafe { IsWindowVisible(self.hwnd()).as_bool() }
    }

    pub fn dpi(self) -> f32 {
        unsafe { GetDpiForWindow(self.hwnd()).max(96) as f32 }
    }

    pub fn rect_and_dpi(self) -> (RECT, f32) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd(), &mut rc);
        }
        (rc, self.dpi())
    }

    /// Real physical client-area screen origin `(ox, oy)`, client size `(cw, ch)`, and DPI.
    /// Eliminates the `+8 DIP` Win10/11 `WS_THICKFRAME` invisible resize-border drift between
    /// `GetWindowRect` and GPUI's client-space layout coordinates.
    pub fn client_screen_rect_and_dpi(self) -> (POINT, SIZE, f32) {
        let hwnd = self.hwnd();
        let mut cr = RECT::default();
        let mut origin = POINT { x: 0, y: 0 };
        unsafe {
            let _ = GetClientRect(hwnd, &mut cr);
            let _ = ClientToScreen(hwnd, &mut origin);
        }
        let sz = SIZE {
            cx: (cr.right - cr.left).max(0),
            cy: (cr.bottom - cr.top).max(0),
        };
        (origin, sz, self.dpi())
    }

    /// Compute target physical `(x, y, w, h)` for a DIP resize without sending Win32 messages.
    /// Pair with [`Self::apply_pos_and_size`] on GPUI's foreground executor so `WM_SIZE`/`WM_MOVE`
    /// never re-enter while `AppCell` is mutably borrowed.
    pub fn plan_resize_dip_anchored(
        self,
        w_dip: f32,
        h_dip: f32,
        anchor_right: bool,
    ) -> (i32, i32, i32, i32) {
        let hwnd = self.hwnd();
        let scale = self.dpi() / 96.0;
        let pw = (w_dip * scale).round().max(1.0) as i32;
        let ph = (h_dip * scale).round().max(1.0) as i32;
        unsafe {
            let mut rc = RECT::default();
            let _ = GetWindowRect(hwnd, &mut rc);
            let mut x = if anchor_right { rc.right - pw } else { rc.left };
            let mut y = rc.top;
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let wa = mi.rcWork;
                x = x.clamp(wa.left, (wa.right - pw).max(wa.left));
                y = y.clamp(wa.top, (wa.bottom - ph).max(wa.top));
            }
            (x, y, pw, ph)
        }
    }

    /// Apply physical `(x, y, pw, ph)` via `SetWindowPos` (call outside `AppCell` borrow).
    pub fn apply_pos_and_size(self, x: i32, y: i32, pw: i32, ph: i32) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd(),
                HWND::default(),
                x,
                y,
                pw,
                ph,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    /// Resize the window in logical DIPs, keeping its top-right corner anchored when `anchor_right`
    /// is true (used when toggling between expanded panel and compact collapsed strip) and clamped
    /// to the active monitor work area.
    pub fn resize_dip_anchored(self, w_dip: f32, h_dip: f32, anchor_right: bool) -> (i32, i32) {
        let (x, y, pw, ph) = self.plan_resize_dip_anchored(w_dip, h_dip, anchor_right);
        self.apply_pos_and_size(x, y, pw, ph);
        (x, y)
    }

    /// Resize the window in logical DIPs, keeping its top-left corner inside the current monitor work area.
    pub fn resize_dip(self, w_dip: f32, h_dip: f32) {
        let _ = self.resize_dip_anchored(w_dip, h_dip, false);
    }

    /// Begin native Win32 caption drag on the frameless overlay window.
    /// Calls `DefWindowProcW` directly (bypassing GPUI's `WM_NCLBUTTONDOWN` handler) and MUST
    /// be invoked outside an active `AppCell` borrow (e.g. via `foreground_executor().spawn`).
    pub fn start_drag(self) {
        unsafe {
            let _ = ReleaseCapture();
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let lparam = LPARAM((((pt.y as i16) as u16 as isize) << 16) | ((pt.x as i16) as u16 as isize));
            let _ = DefWindowProcW(
                self.hwnd(),
                WM_NCLBUTTONDOWN,
                WPARAM(HTCAPTION as usize),
                lparam,
            );
        }
    }

    /// Position the window (or default to top-right with 20px margin if `saved_pos` is `None`),
    /// clamped strictly inside the nearest monitor work area so monitor layout changes can never
    /// place the overlay off-screen. Call outside `AppCell` borrow.
    pub fn set_initial_position(self, saved_pos: Option<(i32, i32)>, w_dip: f32, h_dip: f32) {
        let scale = self.dpi() / 96.0;
        let pw = (w_dip * scale).round().max(1.0) as i32;
        let ph = (h_dip * scale).round().max(1.0) as i32;
        let (mut x, mut y) = saved_pos.unwrap_or_else(|| unsafe {
            let sw = GetSystemMetrics(SM_CXSCREEN);
            ((sw - pw - 20).max(20), 40)
        });
        unsafe {
            let hmon = MonitorFromPoint(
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
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let wa = mi.rcWork;
                x = x.clamp(wa.left, (wa.right - pw).max(wa.left));
                y = y.clamp(wa.top, (wa.bottom - ph).max(wa.top));
            }
            let _ = SetWindowPos(
                self.hwnd(),
                HWND::default(),
                x,
                y,
                pw,
                ph,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

unsafe extern "system" fn gpui_overlay_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_MOUSEACTIVATE && !ALLOW_ACTIVATE.load(Ordering::Acquire) {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    let orig = ORIG_GPUI_WNDPROC.load(Ordering::Acquire);
    let res = if orig != 0 {
        let proc: WNDPROC = std::mem::transmute(orig);
        CallWindowProcW(proc, hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    };
    let should_emit_move = match msg {
        WM_WINDOWPOSCHANGED => {
            let wp = lparam.0 as *const WINDOWPOS;
            !wp.is_null() && windowposchanged_affects_geometry((*wp).flags.0)
        }
        WM_DPICHANGED => true,
        _ => false,
    };
    if should_emit_move && !MOVE_EVENT_QUEUED.swap(true, Ordering::AcqRel) {
        emit_event(BridgeEvent::MainWindowMovedOrResized);
    }
    res
}

/// Hidden main-thread Win32 message bridge window (`MAIN_CLASS_NAME`).
///
/// Receives `WM_APP_*` messages from background GSI, vision, updater, and single-instance
/// threads, plus the global `Alt+B` hotkey, and wakes the GPUI async loop via `async_channel`.
pub struct Win32EventBridge {
    hwnd: HWND,
    hotkey_registered: bool,
}

impl Win32EventBridge {
    pub fn create(hotkey: Option<HotkeySpec>) -> Result<Self, String> {
        let hinstance = unsafe { GetModuleHandleW(None) }
            .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
        let class_name = to_wide_null(MAIN_CLASS_NAME);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(bridge_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }
        let title = to_wide_null("Dota 2 Build Tracker");
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                -32000,
                -32000,
                1,
                1,
                HWND::default(),
                None,
                hinstance,
                None,
            )
        }
        .map_err(|e| format!("CreateWindowExW bridge failed: {e}"))?;

        let hotkey_registered = if let Some(spec) = hotkey {
            unsafe {
                RegisterHotKey(
                    hwnd,
                    BRIDGE_HOTKEY_ID,
                    HOT_KEY_MODIFIERS(spec.modifier_flags()),
                    spec.vk,
                )
                .is_ok()
            }
        } else {
            false
        };

        Ok(Self {
            hwnd,
            hotkey_registered,
        })
    }

    pub fn hwnd_raw(&self) -> isize {
        self.hwnd.0 as isize
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn hotkey_registered(&self) -> bool {
        self.hotkey_registered
    }
}

impl Drop for Win32EventBridge {
    fn drop(&mut self) {
        unsafe {
            if self.hotkey_registered {
                let _ = UnregisterHotKey(self.hwnd, BRIDGE_HOTKEY_ID);
            }
            if !self.hwnd.0.is_null() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn bridge_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_GSI_UPDATE => {
            emit_event(BridgeEvent::GsiUpdate);
            LRESULT(0)
        }
        WM_APP_VISION_UPDATE => {
            emit_event(BridgeEvent::VisionUpdate);
            LRESULT(0)
        }
        WM_APP_MIDWAY_VISION => {
            emit_event(BridgeEvent::MidwayVisionUpdate);
            LRESULT(0)
        }
        WM_APP_UPDATE_EVENT => {
            emit_event(BridgeEvent::UpdateEvent);
            LRESULT(0)
        }
        WM_APP_META_REFRESHED => {
            emit_event(BridgeEvent::MetaRefreshed);
            LRESULT(0)
        }
        WM_APP_ACTIVATE => {
            emit_event(BridgeEvent::ActivateInstance);
            LRESULT(0)
        }
        WM_HOTKEY if wparam.0 as i32 == BRIDGE_HOTKEY_ID => {
            emit_event(BridgeEvent::HotkeyPressed);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Emit a click event from the independent Window 3 (`ct_btn_hwnd`) into the GPUI event loop.
pub fn notify_floating_ct_clicked() {
    emit_event(BridgeEvent::FloatingClickThroughClicked);
}

/// Forward hover/press transitions from the transparent Window 3 hit-shell into GPUI so Window 2
/// renders `CtVisualState::{On, OnHover, OnPressed}` with zero duplicate D2D chrome.
pub fn notify_floating_ct_state(hovered: bool, pressed: bool) {
    emit_event(BridgeEvent::FloatingClickThroughState { hovered, pressed });
}
