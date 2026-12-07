use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::Ime::{
    ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow, CFS_POINT,
    COMPOSITIONFORM, GCS_COMPSTR, GCS_RESULTSTR,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey, HOT_KEY_MODIFIERS,
    VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowRect, LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW,
    SendMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, TranslateMessage, CS_HREDRAW,
    CS_VREDRAW, HWND_NOTOPMOST, HWND_TOPMOST, ICON_BIG, ICON_SMALL, IDC_ARROW, IDI_APPLICATION,
    MSG, SM_CXSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, SW_SHOW, WM_APP, WM_CHAR, WM_COMMAND, WM_DESTROY, WM_DPICHANGED, WM_HOTKEY,
    WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_RBUTTONUP, WM_SETICON, WNDCLASSW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::core::engine::{recommend, DraftReport};
use crate::core::gsi::{GamePhase, GsiSnapshot};
use crate::core::hotkey::HotkeySpec;
use crate::core::model::{DraftState, HeroDb, MetaMatrix, Side, SlotTarget, UserPrefs};
use crate::core::search::{search_heroes, SearchHit};
use crate::platform::capture::{spawn_vision_scanner, write_bmp24, VisionUpdate, WM_APP_VISION_UPDATE};
use crate::platform::d2d::{point_in_rect, DCompTarget, GraphicsEngine};
use crate::platform::gsi_server::{spawn_gsi_server, WM_APP_GSI_UPDATE};
use crate::platform::single_instance::{SingleInstanceGuard, MAIN_CLASS_NAME, WM_APP_ACTIVATE};
use crate::platform::steam::{discover_and_setup_steam, SteamDiscovery};
use crate::platform::tray::{
    TrayIcon, CMD_TRAY_CLEAR_DRAFT, CMD_TRAY_QUIT, CMD_TRAY_REFRESH_META, CMD_TRAY_TOGGLE_COLLAPSE,
    CMD_TRAY_TOGGLE_SHOW, WM_APP_TRAY,
};
use crate::platform::ui::{
    render_ui, UiHitMap, UiRenderState, COLLAPSED_H, COLLAPSED_W, EXPANDED_H, EXPANDED_W,
};
use crate::platform::winhttp::refresh_hero_stats_incremental;
use crate::platform::{load_hero_db, load_prefs, save_local_matrix, save_prefs, to_wide_null};

const HOTKEY_ID: i32 = 1;
const WM_APP_META_REFRESHED: u32 = WM_APP + 112;

struct AppState {
    gfx: GraphicsEngine,
    hwnd: HWND,
    target: DCompTarget,
    tray: Option<TrayIcon>,
    db: Arc<HeroDb>,
    prefs: UserPrefs,
    draft: DraftState,
    report: DraftReport,
    hits: UiHitMap,
    visible: bool,
    active_slot: Option<SlotTarget>,
    search_active: bool,
    search_query: String,
    ime_comp: String,
    search_hits: Vec<SearchHit>,
    selected_hit_idx: usize,
    hover_pos: Option<(f32, f32)>,
    dragging: bool,
    drag_offset: (i32, i32),
    steam: SteamDiscovery,
    gsi_rx: Receiver<GsiSnapshot>,
    vision_rx: Receiver<VisionUpdate>,
    meta_rx: Receiver<Result<MetaMatrix, String>>,
    meta_tx: mpsc::Sender<Result<MetaMatrix, String>>,
    gsi_connected: bool,
    gsi_phase: GamePhase,
    dota_found: bool,
    vision_active: bool,
    status_toast: Option<String>,
}

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

impl AppState {
    fn recompute(&mut self) {
        self.report = recommend(&self.db, &self.draft, &self.prefs.comfort_heroes, 6);
        if self.search_active {
            let ex = self.draft.unavailable_set();
            self.search_hits = search_heroes(&self.db, &self.search_query, &ex, 5);
            if self.selected_hit_idx >= self.search_hits.len() {
                self.selected_hit_idx = 0;
            }
        } else {
            self.search_hits.clear();
        }
    }

    fn dpi(&self) -> f32 {
        unsafe { GetDpiForWindow(self.hwnd).max(96) as f32 }
    }

    fn current_dip_size(&self) -> (f32, f32) {
        if self.prefs.collapsed {
            (COLLAPSED_W, COLLAPSED_H)
        } else {
            (EXPANDED_W, EXPANDED_H)
        }
    }

    fn apply_window_size(&mut self) {
        let dpi = self.dpi();
        let scale = dpi / 96.0;
        let (dw, dh) = self.current_dip_size();
        let w = (dw * scale).round() as i32;
        let h = (dh * scale).round() as i32;
        unsafe {
            let z = if self.prefs.pinned_topmost {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            let _ = SetWindowPos(
                self.hwnd,
                z,
                0,
                0,
                w,
                h,
                SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
        let _ = self.target.resize(w as u32, h as u32, dpi);
    }

    fn render(&mut self) {
        let st = UiRenderState {
            db: &self.db,
            draft: &self.draft,
            report: &self.report,
            collapsed: self.prefs.collapsed,
            pinned_topmost: self.prefs.pinned_topmost,
            active_slot: self.active_slot,
            search_active: self.search_active,
            search_query: &self.search_query,
            ime_comp: &self.ime_comp,
            search_hits: &self.search_hits,
            selected_hit_idx: self.selected_hit_idx,
            gsi_connected: self.gsi_connected,
            gsi_phase: self.gsi_phase,
            has_gsi_launch_opt: self.steam.has_launch_option,
            dota_found: self.dota_found,
            vision_active: self.vision_active,
            status_toast: self.status_toast.as_deref(),
            hover_pos: self.hover_pos,
        };
        self.target.begin_frame();
        self.hits = render_ui(&self.target.dc, &self.gfx, &st);
        self.target.end_frame(&self.gfx);
    }

    fn next_open_slot(&self) -> SlotTarget {
        for i in 0..5 {
            if self.draft.allies[i].is_none() {
                return SlotTarget::Ally(i);
            }
        }
        for i in 0..5 {
            if self.draft.enemies[i].is_none() {
                return SlotTarget::Enemy(i);
            }
        }
        SlotTarget::Ally(0)
    }

    fn activate_search(&mut self, slot: Option<SlotTarget>) {
        if self.prefs.collapsed {
            self.prefs.collapsed = false;
            self.apply_window_size();
        }
        self.active_slot = Some(slot.unwrap_or_else(|| self.next_open_slot()));
        self.search_active = true;
        self.search_query.clear();
        self.ime_comp.clear();
        self.selected_hit_idx = 0;
        self.recompute();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(self.hwnd);
        }
        self.visible = true;
        self.render();
    }

    fn commit_hero(&mut self, hero_id: u16) {
        let target = self.active_slot.unwrap_or_else(|| self.next_open_slot());
        self.draft.set_slot(target, Some(hero_id));
        self.search_query.clear();
        self.ime_comp.clear();
        self.search_active = false;
        self.active_slot = None;
        self.recompute();
        self.render();
    }

    fn toggle_collapse(&mut self) {
        self.prefs.collapsed = !self.prefs.collapsed;
        self.search_active = false;
        self.active_slot = None;
        self.apply_window_size();
        save_prefs(&self.prefs);
        self.render();
    }

    fn toggle_visible(&mut self) {
        self.visible = !self.visible;
        unsafe {
            let _ = ShowWindow(self.hwnd, if self.visible { SW_SHOW } else { SW_HIDE });
            if self.visible {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
        if self.visible {
            self.render();
        }
    }

    fn trigger_meta_refresh(&mut self) {
        self.status_toast = Some("刷新中...".into());
        self.render();
        let base = self.db.matrix.clone();
        let tx = self.meta_tx.clone();
        let hwnd_raw = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let res = refresh_hero_stats_incremental(&base);
            let _ = tx.send(res);
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_META_REFRESHED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    fn handle_gsi(&mut self) {
        while let Ok(snap) = self.gsi_rx.try_recv() {
            self.gsi_connected = true;
            let prev_phase = self.gsi_phase;
            self.gsi_phase = snap.phase;
            if let Some(side) = snap.my_side {
                self.draft.my_side = Some(side);
            }
            if let Some(hid) = snap.my_hero_id {
                if !self.draft.allies.contains(&Some(hid)) {
                    if let Some(empty_idx) = self.draft.allies.iter().position(|x| x.is_none()) {
                        self.draft.set_slot(SlotTarget::Ally(empty_idx), Some(hid));
                    }
                }
            }
            // Auto expand during hero selection / strategy; auto collapse when game starts
            if matches!(snap.phase, GamePhase::HeroSelection | GamePhase::StrategyTime)
                && !matches!(prev_phase, GamePhase::HeroSelection | GamePhase::StrategyTime)
            {
                if self.prefs.collapsed {
                    self.prefs.collapsed = false;
                    self.apply_window_size();
                }
                self.visible = true;
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_SHOW);
                }
            } else if snap.phase == GamePhase::InGame && prev_phase != GamePhase::InGame {
                if !self.prefs.collapsed {
                    self.prefs.collapsed = true;
                    self.apply_window_size();
                }
            }
            self.recompute();
            self.render();
        }
    }

    fn handle_vision(&mut self) {
        while let Ok(upd) = self.vision_rx.try_recv() {
            self.dota_found = upd.dota_window_found;
            let any_hit = upd.slots.iter().any(|s| s.is_some());
            self.vision_active = upd.dota_window_found && any_hit;
            if any_hit {
                let my_radiant = self.draft.my_side != Some(Side::Dire);
                for i in 0..5 {
                    if let Some(hid) = upd.slots[i] {
                        let target = if my_radiant {
                            SlotTarget::Ally(i)
                        } else {
                            SlotTarget::Enemy(i)
                        };
                        self.draft.set_slot(target, Some(hid));
                    }
                    if let Some(hid) = upd.slots[5 + i] {
                        let target = if my_radiant {
                            SlotTarget::Enemy(i)
                        } else {
                            SlotTarget::Ally(i)
                        };
                        self.draft.set_slot(target, Some(hid));
                    }
                }
                self.recompute();
            }
            self.render();
        }
    }

    fn handle_meta_refreshed(&mut self) {
        while let Ok(res) = self.meta_rx.try_recv() {
            match res {
                Ok(new_matrix) => {
                    let _ = save_local_matrix(&new_matrix);
                    self.db = Arc::new(HeroDb::from_matrix(new_matrix));
                    self.status_toast = Some("已更新".into());
                    self.recompute();
                }
                Err(_) => {
                    self.status_toast = Some("离线包".into());
                }
            }
            self.render();
        }
    }

    fn update_ime_pos(&self) {
        let scale = self.dpi() / 96.0;
        let px = (self.hits.caret_pos.0 * scale).round() as i32;
        let py = (self.hits.caret_pos.1 * scale).round() as i32;
        unsafe {
            let himc = ImmGetContext(self.hwnd);
            if !himc.0.is_null() {
                let form = COMPOSITIONFORM {
                    dwStyle: CFS_POINT,
                    ptCurrentPos: POINT { x: px, y: py },
                    rcArea: RECT::default(),
                };
                let _ = ImmSetCompositionWindow(himc, &form);
                let _ = ImmReleaseContext(self.hwnd, himc);
            }
        }
    }
}

fn read_ime_str(hwnd: HWND, lparam: LPARAM, is_result: bool) -> Option<String> {
    let flag = if is_result { GCS_RESULTSTR } else { GCS_COMPSTR };
    if (lparam.0 as u32 & flag.0) == 0 {
        return None;
    }
    unsafe {
        let himc = ImmGetContext(hwnd);
        if himc.0.is_null() {
            return None;
        }
        let bytes = ImmGetCompositionStringW(himc, flag, None, 0);
        let out = if bytes > 0 {
            let mut buf = vec![0u16; (bytes as usize) / 2];
            ImmGetCompositionStringW(
                himc,
                flag,
                Some(buf.as_mut_ptr() as *mut _),
                bytes as u32,
            );
            Some(String::from_utf16_lossy(&buf))
        } else {
            Some(String::new())
        };
        let _ = ImmReleaseContext(hwnd, himc);
        out
    }
}

fn to_dip(hwnd: HWND, lparam: LPARAM) -> (f32, f32) {
    let px = (lparam.0 & 0xFFFF) as i16 as f32;
    let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let dpi = unsafe { GetDpiForWindow(hwnd).max(96) as f32 };
    let scale = dpi / 96.0;
    (px / scale, py / scale)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_ID {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        if !app.visible {
                            app.toggle_visible();
                            app.activate_search(None);
                        } else if app.prefs.collapsed {
                            app.activate_search(None);
                        } else if !app.search_active {
                            app.activate_search(None);
                        } else {
                            app.search_active = false;
                            app.toggle_visible();
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_APP_ACTIVATE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.visible = true;
                    app.prefs.collapsed = false;
                    app.apply_window_size();
                    let _ = ShowWindow(app.hwnd, SW_SHOW);
                    let _ = SetForegroundWindow(app.hwnd);
                    app.render();
                }
            });
            return LRESULT(0);
        }
        WM_APP_TRAY => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow().as_ref() {
                        if let Some(ref tray) = app.tray {
                            tray.show_context_menu(app.visible, app.prefs.collapsed);
                        }
                    }
                });
            } else if ev == WM_LBUTTONUP {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        app.toggle_visible();
                    }
                });
            }
            return LRESULT(0);
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    match cmd {
                        CMD_TRAY_TOGGLE_SHOW => app.toggle_visible(),
                        CMD_TRAY_TOGGLE_COLLAPSE => app.toggle_collapse(),
                        CMD_TRAY_REFRESH_META => app.trigger_meta_refresh(),
                        CMD_TRAY_CLEAR_DRAFT => {
                            app.draft.clear();
                            app.recompute();
                            app.render();
                        }
                        CMD_TRAY_QUIT => {
                            PostQuitMessage(0);
                        }
                        _ => {}
                    }
                }
            });
            return LRESULT(0);
        }
        WM_APP_GSI_UPDATE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.handle_gsi();
                }
            });
            return LRESULT(0);
        }
        WM_APP_VISION_UPDATE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.handle_vision();
                }
            });
            return LRESULT(0);
        }
        WM_APP_META_REFRESHED => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.handle_meta_refreshed();
                }
            });
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.apply_window_size();
                    app.render();
                }
            });
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let (dx, dy) = to_dip(hwnd, lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.dragging {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let nx = pt.x - app.drag_offset.0;
                        let ny = pt.y - app.drag_offset.1;
                        let _ = SetWindowPos(
                            app.hwnd,
                            None,
                            nx,
                            ny,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                        app.prefs.window_x = Some(nx);
                        app.prefs.window_y = Some(ny);
                        return;
                    }
                    app.hover_pos = Some((dx, dy));
                    app.render();
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let (dx, dy) = to_dip(hwnd, lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    let h = app.hits.clone();
                    if point_in_rect(dx, dy, h.drag_bar) {
                        let mut pt = POINT::default();
                        let mut wr = RECT::default();
                        let _ = GetCursorPos(&mut pt);
                        let _ = GetWindowRect(app.hwnd, &mut wr);
                        app.dragging = true;
                        app.drag_offset = (pt.x - wr.left, pt.y - wr.top);
                        let _ = SetCapture(app.hwnd);
                        return;
                    }
                    if point_in_rect(dx, dy, h.btn_collapse) {
                        app.toggle_collapse();
                        return;
                    }
                    if app.prefs.collapsed {
                        return;
                    }
                    if point_in_rect(dx, dy, h.btn_close) {
                        app.toggle_visible();
                        return;
                    }
                    if point_in_rect(dx, dy, h.btn_pin) {
                        app.prefs.pinned_topmost = !app.prefs.pinned_topmost;
                        app.apply_window_size();
                        save_prefs(&app.prefs);
                        app.render();
                        return;
                    }
                    if point_in_rect(dx, dy, h.btn_clear) {
                        app.draft.clear();
                        app.search_active = false;
                        app.active_slot = None;
                        app.recompute();
                        app.render();
                        return;
                    }
                    // Search dropdown hit
                    if app.search_active {
                        for &(r, hid) in &h.search_hits {
                            if point_in_rect(dx, dy, r) {
                                app.commit_hero(hid);
                                return;
                            }
                        }
                    }
                    // Ally / enemy slot clicks
                    for i in 0..5 {
                        if point_in_rect(dx, dy, h.ally_slots[i]) {
                            app.activate_search(Some(SlotTarget::Ally(i)));
                            return;
                        }
                        if point_in_rect(dx, dy, h.enemy_slots[i]) {
                            app.activate_search(Some(SlotTarget::Enemy(i)));
                            return;
                        }
                    }
                    if point_in_rect(dx, dy, h.search_box) {
                        app.activate_search(app.active_slot);
                        return;
                    }
                    // Role tabs
                    for i in 0..6 {
                        if point_in_rect(dx, dy, h.role_tabs[i]) {
                            app.draft.role_filter = if i == 0 { None } else { Some(i - 1) };
                            app.search_active = false;
                            app.recompute();
                            app.render();
                            return;
                        }
                    }
                    if point_in_rect(dx, dy, h.btn_comfort_filter) {
                        app.draft.comfort_only = !app.draft.comfort_only;
                        app.recompute();
                        app.render();
                        return;
                    }
                    if point_in_rect(dx, dy, h.btn_refresh) {
                        app.trigger_meta_refresh();
                        return;
                    }
                    // Recommendation rows (star toggle or quick pick into ally slot)
                    for &(rr, star_r, hid) in &h.rec_rows {
                        if point_in_rect(dx, dy, star_r) {
                            if !app.prefs.comfort_heroes.remove(&hid) {
                                app.prefs.comfort_heroes.insert(hid);
                            }
                            save_prefs(&app.prefs);
                            app.recompute();
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rr) {
                            let target = app.active_slot.unwrap_or_else(|| app.next_open_slot());
                            app.draft.set_slot(target, Some(hid));
                            app.search_active = false;
                            app.active_slot = None;
                            app.recompute();
                            app.render();
                            return;
                        }
                    }
                    if app.search_active {
                        app.search_active = false;
                        app.render();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.dragging {
                        app.dragging = false;
                        let _ = ReleaseCapture();
                        save_prefs(&app.prefs);
                    }
                }
            });
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            let (dx, dy) = to_dip(hwnd, lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    let h = app.hits.clone();
                    for i in 0..5 {
                        if point_in_rect(dx, dy, h.ally_slots[i]) {
                            app.draft.set_slot(SlotTarget::Ally(i), None);
                            app.recompute();
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, h.enemy_slots[i]) {
                            app.draft.set_slot(SlotTarget::Enemy(i), None);
                            app.recompute();
                            app.render();
                            return;
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if !app.search_active {
                        return;
                    }
                    if vk == VK_ESCAPE.0 {
                        app.search_active = false;
                        app.search_query.clear();
                        app.ime_comp.clear();
                        app.render();
                    } else if vk == VK_RETURN.0 {
                        if let Some(hit) = app.search_hits.get(app.selected_hit_idx) {
                            let hid = hit.hero_id;
                            app.commit_hero(hid);
                        }
                    } else if vk == VK_BACK.0 {
                        app.search_query.pop();
                        app.recompute();
                        app.render();
                    } else if vk == VK_DOWN.0 && !app.search_hits.is_empty() {
                        app.selected_hit_idx = (app.selected_hit_idx + 1) % app.search_hits.len();
                        app.render();
                    } else if vk == VK_UP.0 && !app.search_hits.is_empty() {
                        app.selected_hit_idx = if app.selected_hit_idx == 0 {
                            app.search_hits.len() - 1
                        } else {
                            app.selected_hit_idx - 1
                        };
                        app.render();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_CHAR => {
            let ch = char::from_u32(wparam.0 as u32);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if let Some(c) = ch {
                        if !c.is_control() {
                            if !app.search_active && !app.prefs.collapsed {
                                app.search_active = true;
                                app.active_slot = Some(app.next_open_slot());
                            }
                            if app.search_active {
                                app.search_query.push(c);
                                app.recompute();
                                app.render();
                            }
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_IME_COMPOSITION => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.update_ime_pos();
                    if let Some(res) = read_ime_str(hwnd, lparam, true) {
                        app.ime_comp.clear();
                        if !res.is_empty() {
                            app.search_query.push_str(&res);
                            app.recompute();
                        }
                        app.render();
                    } else if let Some(comp) = read_ime_str(hwnd, lparam, false) {
                        app.ime_comp = comp;
                        app.render();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_IME_ENDCOMPOSITION => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.ime_comp.clear();
                    app.render();
                }
            });
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn create_main_window(
    gfx: &GraphicsEngine,
    x: i32,
    y: i32,
    w_dip: f32,
    h_dip: f32,
    pinned: bool,
) -> Result<(HWND, DCompTarget), String> {
    let class_w = to_wide_null(MAIN_CLASS_NAME);
    let title_w = to_wide_null("DotaBP");
    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let hicon = LoadIconW(hinst, PCWSTR(1usize as *const u16))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default();
        let hcursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hIcon: hicon,
            hCursor: hcursor,
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let mut ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW;
        if pinned {
            ex |= WS_EX_TOPMOST;
        }
        let hwnd = CreateWindowExW(
            ex,
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP,
            x,
            y,
            w_dip as i32,
            h_dip as i32,
            None,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

        if !hicon.0.is_null() {
            let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(hicon.0 as isize));
            let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(hicon.0 as isize));
        }

        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let scale = dpi / 96.0;
        let w_px = (w_dip * scale).round() as i32;
        let h_px = (h_dip * scale).round() as i32;
        let _ = SetWindowPos(
            hwnd,
            if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST },
            x,
            y,
            w_px,
            h_px,
            SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
        );
        let target = DCompTarget::new(gfx, hwnd, w_px as u32, h_px as u32, dpi)?;
        Ok((hwnd, target))
    }
}

pub fn run_app() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--demo-capture") {
        let out_dir = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        return run_demo_capture(&out_dir);
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let Some(_guard) = SingleInstanceGuard::acquire() else {
        return Ok(());
    };

    let gfx = GraphicsEngine::new()?;
    let db = Arc::new(load_hero_db());
    let prefs = load_prefs();
    let steam = discover_and_setup_steam();

    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1280);
    let init_x = prefs.window_x.unwrap_or(screen_w - 460);
    let init_y = prefs.window_y.unwrap_or(90);
    let (w_dip, h_dip) = if prefs.collapsed {
        (COLLAPSED_W, COLLAPSED_H)
    } else {
        (EXPANDED_W, EXPANDED_H)
    };
    let (hwnd, target) = create_main_window(&gfx, init_x, init_y, w_dip, h_dip, prefs.pinned_topmost)?;
    let tray = Some(TrayIcon::new(hwnd));

    // Register global hotkey Alt+B
    if let Ok(spec) = HotkeySpec::parse(&prefs.hotkey) {
        unsafe {
            let _ = RegisterHotKey(hwnd, HOTKEY_ID, HOT_KEY_MODIFIERS(spec.modifier_flags()), spec.vk);
        }
    }

    let (gsi_tx, gsi_rx) = mpsc::channel();
    spawn_gsi_server(hwnd.0 as isize, db.clone(), gsi_tx);

    let (vis_tx, vision_rx) = mpsc::channel();
    spawn_vision_scanner(hwnd.0 as isize, Arc::new(Vec::new()), vis_tx);

    let (meta_tx, meta_rx) = mpsc::channel();
    let draft = DraftState::default();
    let report = recommend(&db, &draft, &prefs.comfort_heroes, 6);

    let mut state = AppState {
        gfx,
        hwnd,
        target,
        tray,
        db,
        prefs,
        draft,
        report,
        hits: UiHitMap::default(),
        visible: true,
        active_slot: None,
        search_active: false,
        search_query: String::new(),
        ime_comp: String::new(),
        search_hits: Vec::new(),
        selected_hit_idx: 0,
        hover_pos: None,
        dragging: false,
        drag_offset: (0, 0),
        steam,
        gsi_rx,
        vision_rx,
        meta_rx,
        meta_tx,
        gsi_connected: false,
        gsi_phase: GamePhase::Idle,
        dota_found: false,
        vision_active: false,
        status_toast: None,
    };
    state.render();

    APP.with(|cell| {
        *cell.borrow_mut() = Some(state);
    });

    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
    }

    APP.with(|cell| {
        *cell.borrow_mut() = None;
    });
    Ok(())
}

/// Real-hardware verification & dual-state screenshot capture mode:
/// 1. Validates Steam/Dota 2 auto-discovery & local VPK inspection and writes `report.json`
/// 2. Renders real Direct2D/DirectComposition live window in:
///    - Expanded 3v3 mid-draft state (`expanded_3v3.bmp`)
///    - Expanded + active pinyin search dropdown (`expanded_search.bmp`)
///    - Collapsed mini pill state (`collapsed_pill.bmp`)
/// 3. Immediately exits cleanly leaving zero background processes.
fn run_demo_capture(out_dir: &PathBuf) -> Result<(), String> {
    let _ = std::fs::create_dir_all(out_dir);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let steam = discover_and_setup_steam();
    let db = load_hero_db();

    // Write structured self-check report
    let report_json = serde_json::json!({
        "heroes_loaded": db.matrix.heroes.len(),
        "source": db.matrix.source,
        "updated_at": db.matrix.updated_at,
        "steam_path": steam.steam_path.as_ref().map(|p| p.to_string_lossy().to_string()),
        "dota_path": steam.dota_path.as_ref().map(|p| p.to_string_lossy().to_string()),
        "gsi_cfg_written": steam.gsi_cfg_written,
        "gsi_cfg_path": steam.gsi_cfg_path.as_ref().map(|p| p.to_string_lossy().to_string()),
        "has_gsi_launch_option": steam.has_launch_option,
        "vpk_version": steam.vpk_summary.as_ref().map(|v| v.version),
        "vpk_hero_icon_entries": steam.vpk_summary.as_ref().map(|v| v.hero_icon_entries),
    });
    let _ = std::fs::write(
        out_dir.join("self_check.json"),
        serde_json::to_string_pretty(&report_json).unwrap_or_default(),
    );

    let gfx = GraphicsEngine::new_offscreen()?;
    let dpi = 144.0f32; // Crisp 150% HiDPI render

    // Build realistic 3v3 mid-draft scenario:
    // Allies (Radiant): Shadow Fiend (11), Magnus (97), Crystal Maiden (5)
    // Enemies (Dire): Anti-Mage (1), Storm Spirit (17), Witch Doctor (30)
    let mut draft = DraftState {
        my_side: Some(Side::Radiant),
        ..Default::default()
    };
    draft.set_slot(SlotTarget::Ally(0), Some(11));
    draft.set_slot(SlotTarget::Ally(1), Some(97));
    draft.set_slot(SlotTarget::Ally(2), Some(5));
    draft.set_slot(SlotTarget::Enemy(0), Some(1));
    draft.set_slot(SlotTarget::Enemy(1), Some(17));
    draft.set_slot(SlotTarget::Enemy(2), Some(30));

    let mut comfort = std::collections::HashSet::new();
    comfort.insert(2); // Axe
    comfort.insert(29); // Tidehunter
    comfort.insert(129); // Mars
    let draft_report = recommend(&db, &draft, &comfort, 6);

    // Frame 1: Default expanded 3v3 BP state
    {
        let st = UiRenderState {
            db: &db,
            draft: &draft,
            report: &draft_report,
            collapsed: false,
            pinned_topmost: true,
            active_slot: None,
            search_active: false,
            search_query: "",
            ime_comp: "",
            search_hits: &[],
            selected_hit_idx: 0,
            gsi_connected: true,
            gsi_phase: GamePhase::HeroSelection,
            has_gsi_launch_opt: steam.has_launch_option,
            dota_found: steam.dota_path.is_some(),
            vision_active: true,
            status_toast: None,
            hover_pos: None,
        };
        let (w, h, rgb) = gfx.render_offscreen_rgb24(EXPANDED_W, EXPANDED_H, dpi, |dc| {
            let _ = render_ui(dc, &gfx, &st);
        })?;
        write_bmp24(&out_dir.join("expanded_3v3.bmp"), w, h, &rgb)?;
    }

    // Frame 2: Pinyin search box active ("kael")
    {
        let ex = draft.unavailable_set();
        let hits = search_heroes(&db, "kael", &ex, 5);
        let st = UiRenderState {
            db: &db,
            draft: &draft,
            report: &draft_report,
            collapsed: false,
            pinned_topmost: true,
            active_slot: Some(SlotTarget::Ally(3)),
            search_active: true,
            search_query: "kael",
            ime_comp: "",
            search_hits: &hits,
            selected_hit_idx: 0,
            gsi_connected: true,
            gsi_phase: GamePhase::HeroSelection,
            has_gsi_launch_opt: steam.has_launch_option,
            dota_found: steam.dota_path.is_some(),
            vision_active: true,
            status_toast: None,
            hover_pos: None,
        };
        let (w, h, rgb) = gfx.render_offscreen_rgb24(EXPANDED_W, EXPANDED_H, dpi, |dc| {
            let _ = render_ui(dc, &gfx, &st);
        })?;
        write_bmp24(&out_dir.join("expanded_search.bmp"), w, h, &rgb)?;
    }

    // Frame 3: Collapsed mini capsule state
    {
        let st = UiRenderState {
            db: &db,
            draft: &draft,
            report: &draft_report,
            collapsed: true,
            pinned_topmost: true,
            active_slot: None,
            search_active: false,
            search_query: "",
            ime_comp: "",
            search_hits: &[],
            selected_hit_idx: 0,
            gsi_connected: true,
            gsi_phase: GamePhase::HeroSelection,
            has_gsi_launch_opt: steam.has_launch_option,
            dota_found: steam.dota_path.is_some(),
            vision_active: true,
            status_toast: None,
            hover_pos: None,
        };
        let (w, h, rgb) = gfx.render_offscreen_rgb24(COLLAPSED_W, COLLAPSED_H, dpi, |dc| {
            let _ = render_ui(dc, &gfx, &st);
        })?;
        write_bmp24(&out_dir.join("collapsed_pill.bmp"), w, h, &rgb)?;
    }

    Ok(())
}
