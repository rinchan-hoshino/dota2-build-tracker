use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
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
    GetAsyncKeyState, RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey,
    HOT_KEY_MODIFIERS, VK_BACK, VK_DOWN, VK_ESCAPE, VK_MENU, VK_RETURN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowLongW, GetWindowRect, KillTimer, LoadCursorW, LoadIconW, PostMessageW,
    PostQuitMessage, RegisterClassW, SendMessageW, SetForegroundWindow, SetTimer,
    SetWindowDisplayAffinity, SetWindowLongW, SetWindowPos, ShowWindow, TranslateMessage,
    CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, HTTRANSPARENT, HWND_NOTOPMOST, HWND_TOPMOST, ICON_BIG,
    ICON_SMALL, IDC_ARROW, IDI_APPLICATION, MSG, SM_CXSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW,
    WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_CHAR, WM_COMMAND, WM_DESTROY, WM_DPICHANGED, WM_HOTKEY,
    WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCHITTEST, WM_RBUTTONUP, WM_SETICON, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::core::engine::{recommend, DraftReport};
use crate::core::gsi::{apply_gsi_snapshot, parse_gsi_payload, GamePhase, GsiSnapshot};
use crate::core::hotkey::HotkeySpec;
use crate::core::model::{
    AppMode, DraftAction, DraftMode, DraftState, HeroDb, MetaMatrix, OpacityPreset, Side,
    SlotTarget, SyncSource, UserPrefs,
};
use crate::core::rpg::catalog::{RpgCatalog, RpgCatalogDb};
use crate::core::rpg::shop_solver::{
    solve_shop_v2, solve_trio, OverlayBadge, ShopSolveV2Result,
};
use crate::core::rpg::tracker::BuildTracker;
use crate::core::rpg::vision_layout::{shop_board_layout, RpgScreenScene};
use crate::core::rpg::{ModeRouter, RpgPhaseRouter, RpgPhaseView, RpgPopover};
use crate::core::search::{search_heroes, SearchHit};
use crate::core::ui_nav::{TopBarAction, GSI_LAUNCH_OPTION};
use crate::core::updater::UpdateState;
use crate::core::vision::{
    build_hero_templates_from_atlas, scan_rpg_party_heroes, RpgIconMatcher,
};
use crate::platform::capture::{
    scan_shop_board_v2, scan_trio_popup_v2, spawn_rpg_vision_scanner, spawn_vision_scanner,
    RpgRescanSignal, RpgVisionUpdate, VisionUpdate, WM_APP_RPG_VISION_UPDATE, WM_APP_VISION_UPDATE,
};
use crate::platform::ocr::OfflineOcr;
use crate::platform::d2d::{point_in_rect, rgba, DCompTarget, GraphicsEngine};
use crate::platform::gsi_server::{spawn_gsi_server, WM_APP_GSI_UPDATE};
use crate::platform::overlay::{render_overlay_badges, OverlayWindow};
use crate::platform::single_instance::{
    wait_for_old_process_if_requested, SingleInstanceGuard, MAIN_CLASS_NAME, WM_APP_ACTIVATE,
};
use crate::platform::steam::{discover_and_setup_steam, SteamDiscovery};
use crate::platform::tray::{
    TrayIcon, CMD_TRAY_CHECK_UPDATE, CMD_TRAY_CLEAR_DRAFT, CMD_TRAY_OPACITY_LIGHT,
    CMD_TRAY_OPACITY_STANDARD, CMD_TRAY_OPACITY_TRANSLUCENT, CMD_TRAY_QUIT, CMD_TRAY_REFRESH_META,
    CMD_TRAY_TOGGLE_CLICK_THROUGH, CMD_TRAY_TOGGLE_COLLAPSE, CMD_TRAY_TOGGLE_SHOW, WM_APP_TRAY,
};
use crate::platform::ui::{
    render_ui, UiHitMap, UiRenderState, COLLAPSED_H, COLLAPSED_W, EXPANDED_H, EXPANDED_W,
};
use crate::platform::ui_rpg::{
    render_rpg_ui, RpgTrioSummaryRow, RpgUiHitMap, RpgUiRenderState, ToolDrawerSection,
    RPG_SIDEBAR_H, RPG_SIDEBAR_W,
};
use crate::platform::updater::{
    apply_staged_update_and_relaunch, cleanup_update_artifacts, spawn_update_check,
    spawn_update_download, UpdateEvent, WM_APP_UPDATE_EVENT,
};
use crate::platform::winhttp::{
    refresh_hero_stats_incremental, refresh_rpg_catalog_incremental, DEFAULT_RPG_CATALOG_URL,
};
use crate::platform::{
    copy_text_to_clipboard, load_hero_db, load_prefs, load_rpg_catalog, save_local_matrix,
    save_local_rpg_catalog, save_prefs, to_wide_null,
};

const HOTKEY_ID: i32 = 1;
const HOTKEY_RESCAN_ID: i32 = 2;
const HOTKEY_CLICK_THROUGH_ID: i32 = 3;
const TIMER_ALT_POLL_ID: usize = 101;
const TIMER_ALT_POLL_MS: u32 = 50;
const TIMER_COPY_FEEDBACK_ID: usize = 102;
const TIMER_COPY_FEEDBACK_MS: u32 = 2_000;
const WM_APP_META_REFRESHED: u32 = WM_APP + 112;
const WM_APP_RPG_CATALOG_REFRESHED: u32 = WM_APP + 113;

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
    hero_selection_flag: Arc<AtomicBool>,
    meta_rx: Receiver<Result<MetaMatrix, String>>,
    meta_tx: mpsc::Sender<Result<MetaMatrix, String>>,
    gsi_connected: bool,
    gsi_phase: GamePhase,
    gsi_opt_copied: bool,
    alt_temp_interactive: bool,
    dota_found: bool,
    vision_active: bool,
    status_toast: Option<String>,
    // Mode 2 (Dark Carnival Act II / RPG Guide v2.0 phase-driven) state
    mode_router: ModeRouter,
    rpg_catalog: Arc<RpgCatalogDb>,
    rpg_tracker: BuildTracker,
    rpg_phase_router: RpgPhaseRouter,
    rpg_popover: RpgPopover,
    rpg_drawer_section: ToolDrawerSection,
    rpg_collapsed: bool,
    rpg_manual_collapse: bool,
    rpg_hits: RpgUiHitMap,
    rpg_only_unlocked: bool,
    rpg_chosen_allies: Vec<u16>,
    rpg_live_scene: RpgScreenScene,
    rpg_shop_result: Option<ShopSolveV2Result>,
    rpg_trio_summary: Vec<RpgTrioSummaryRow>,
    rpg_cat_rx: Receiver<Result<RpgCatalog, String>>,
    rpg_cat_tx: mpsc::Sender<Result<RpgCatalog, String>>,
    rpg_vision_rx: Receiver<RpgVisionUpdate>,
    rpg_mode_flag: Arc<AtomicBool>,
    rpg_rescan_signal: Arc<RpgRescanSignal>,
    rpg_overlay: Option<OverlayWindow>,
    single_instance: Option<SingleInstanceGuard>,
    update_state: UpdateState,
    update_rx: Receiver<UpdateEvent>,
    update_tx: mpsc::Sender<UpdateEvent>,
}

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

impl AppState {
    fn recompute(&mut self) {
        self.report = recommend(&self.db, &self.draft, &self.prefs.comfort_heroes, 5);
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
        if self.mode_router.current == AppMode::RpgGuide {
            return if self.rpg_collapsed {
                (COLLAPSED_W, COLLAPSED_H)
            } else {
                (RPG_SIDEBAR_W, RPG_SIDEBAR_H)
            };
        }
        if self.prefs.collapsed {
            (COLLAPSED_W, COLLAPSED_H)
        } else {
            (EXPANDED_W, EXPANDED_H)
        }
    }

    fn sync_rpg_phase(&mut self) {
        let prev = self.rpg_phase_router.current;
        let next = self
            .rpg_phase_router
            .update(self.rpg_tracker.hero_id, self.rpg_live_scene);
        if next != prev && next == RpgPhaseView::CombatCompact {
            self.rpg_popover = RpgPopover::None;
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
        self.target.begin_frame();
        if self.mode_router.current == AppMode::RpgGuide {
            let st = RpgUiRenderState {
                catalog: &self.rpg_catalog,
                tracker: &self.rpg_tracker,
                phase: self.rpg_phase_router.current,
                collapsed: self.rpg_collapsed,
                popover: self.rpg_popover,
                drawer_section: self.rpg_drawer_section,
                pinned_topmost: self.prefs.pinned_topmost,
                click_through: self.prefs.click_through,
                alt_temp_interactive: self.alt_temp_interactive,
                opacity_preset: self.prefs.opacity_preset,
                gsi_connected: self.gsi_connected,
                has_gsi_launch_opt: self.steam.has_launch_option,
                gsi_opt_copied: self.gsi_opt_copied,
                vision_ready: self.dota_found,
                difficulty_tier: self.prefs.rpg_difficulty_tier,
                unlocked_heroes: &self.prefs.rpg_unlocked_heroes,
                only_unlocked: self.rpg_only_unlocked,
                chosen_allies: &self.rpg_chosen_allies,
                shop_result: self.rpg_shop_result.as_ref(),
                trio_summary: &self.rpg_trio_summary,
                status_toast: self.status_toast.as_deref(),
                update_state: &self.update_state,
                hover_pos: self.hover_pos,
            };
            self.rpg_hits = render_rpg_ui(&self.target.dc, &self.gfx, &st);
        } else {
            let st = UiRenderState {
                db: &self.db,
                draft: &self.draft,
                report: &self.report,
                collapsed: self.prefs.collapsed,
                pinned_topmost: self.prefs.pinned_topmost,
                click_through: self.prefs.click_through,
                alt_temp_interactive: self.alt_temp_interactive,
                opacity_preset: self.prefs.opacity_preset,
                active_slot: self.active_slot,
                search_active: self.search_active,
                search_query: &self.search_query,
                ime_comp: &self.ime_comp,
                search_hits: &self.search_hits,
                selected_hit_idx: self.selected_hit_idx,
                gsi_connected: self.gsi_connected,
                gsi_phase: self.gsi_phase,
                has_gsi_launch_opt: self.steam.has_launch_option,
                gsi_opt_copied: self.gsi_opt_copied,
                dota_found: self.dota_found,
                vision_active: self.vision_active,
                status_toast: self.status_toast.as_deref(),
                update_state: &self.update_state,
                hover_pos: self.hover_pos,
            };
            self.hits = render_ui(&self.target.dc, &self.gfx, &st);
        }
        self.target.end_frame(&self.gfx);
    }

    fn effective_click_through(&self) -> bool {
        self.prefs.click_through && !self.alt_temp_interactive
    }

    fn apply_click_through_style(&self) {
        unsafe {
            let cur = GetWindowLongW(self.hwnd, GWL_EXSTYLE);
            let mut next = cur | (WS_EX_LAYERED.0 as i32);
            if self.effective_click_through() {
                next |= WS_EX_TRANSPARENT.0 as i32;
            } else {
                next &= !(WS_EX_TRANSPARENT.0 as i32);
            }
            if next != cur {
                let _ = SetWindowLongW(self.hwnd, GWL_EXSTYLE, next);
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    fn sync_alt_poll_timer(&self) {
        unsafe {
            if self.prefs.click_through {
                let _ = SetTimer(self.hwnd, TIMER_ALT_POLL_ID, TIMER_ALT_POLL_MS, None);
            } else {
                let _ = KillTimer(self.hwnd, TIMER_ALT_POLL_ID);
            }
        }
    }

    fn toggle_click_through(&mut self) {
        self.prefs.click_through = !self.prefs.click_through;
        self.alt_temp_interactive = false;
        self.apply_click_through_style();
        self.sync_alt_poll_timer();
        save_prefs(&self.prefs);
        self.render();
    }

    fn set_opacity_preset(&mut self, preset: OpacityPreset) {
        self.prefs.opacity_preset = preset;
        save_prefs(&self.prefs);
        self.render();
    }

    fn copy_gsi_launch_option(&mut self) {
        if copy_text_to_clipboard(self.hwnd, GSI_LAUNCH_OPTION) {
            self.gsi_opt_copied = true;
            unsafe {
                let _ = SetTimer(
                    self.hwnd,
                    TIMER_COPY_FEEDBACK_ID,
                    TIMER_COPY_FEEDBACK_MS,
                    None,
                );
            }
            self.render();
        }
    }

    fn handle_top_bar_action(&mut self, action: TopBarAction) {
        match action {
            TopBarAction::SwitchAppMode(target) => {
                if target != self.mode_router.current {
                    self.switch_app_mode(target, true);
                }
            }
            TopBarAction::TriggerUpdate => {
                self.trigger_update_action();
            }
            TopBarAction::ToggleToolDrawer => {
                self.rpg_popover = if self.rpg_popover == RpgPopover::ToolDrawer {
                    RpgPopover::None
                } else {
                    RpgPopover::ToolDrawer
                };
                self.render();
            }
            TopBarAction::ToggleDraftMode => {
                self.draft.mode = match self.draft.mode {
                    DraftMode::AllPick => DraftMode::CaptainsMode,
                    DraftMode::CaptainsMode => DraftMode::AllPick,
                };
                self.recompute();
                self.render();
            }
            TopBarAction::ToggleClickThrough => {
                self.toggle_click_through();
            }
            TopBarAction::TogglePin => {
                self.prefs.pinned_topmost = !self.prefs.pinned_topmost;
                self.apply_window_size();
                save_prefs(&self.prefs);
                self.render();
            }
            TopBarAction::ClearSession => {
                if self.mode_router.current == AppMode::RpgGuide {
                    self.rpg_tracker.reset();
                    self.rpg_phase_router.reset();
                    self.rpg_popover = RpgPopover::None;
                    self.rpg_chosen_allies.clear();
                    self.rpg_shop_result = None;
                    self.rpg_trio_summary.clear();
                    self.rpg_collapsed = false;
                    self.rpg_manual_collapse = false;
                    self.mode_router.reset_manual_lock();
                    self.apply_window_size();
                    self.render();
                } else {
                    self.draft.clear();
                    self.close_popover();
                    self.recompute();
                    self.render();
                }
            }
            TopBarAction::ToggleCollapse => {
                self.toggle_collapse();
            }
            TopBarAction::CloseWindow => {
                self.toggle_visible();
            }
            TopBarAction::DragWindow => {
                let mut pt = POINT::default();
                let mut wr = RECT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                    let _ = GetWindowRect(self.hwnd, &mut wr);
                    let _ = SetCapture(self.hwnd);
                }
                self.dragging = true;
                self.drag_offset = (pt.x - wr.left, pt.y - wr.top);
            }
        }
    }

    fn switch_app_mode(&mut self, mode: AppMode, manual: bool) {
        if manual {
            self.mode_router.set_manual(mode);
        } else {
            self.mode_router.current = mode;
        }
        self.prefs.app_mode = self.mode_router.current;
        save_prefs(&self.prefs);
        let is_rpg = self.mode_router.current == AppMode::RpgGuide;
        self.rpg_mode_flag.store(is_rpg, Ordering::Relaxed);
        if !is_rpg {
            if let Some(ref mut ov) = self.rpg_overlay {
                ov.clear_and_hide(&self.gfx);
            }
        }
        self.close_popover();
        self.apply_window_size();
        self.render();
    }

    fn trigger_rpg_catalog_refresh(&mut self) {
        self.status_toast = Some("更新中...".into());
        self.render();
        let tx = self.rpg_cat_tx.clone();
        let hwnd_raw = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            let res = refresh_rpg_catalog_incremental(DEFAULT_RPG_CATALOG_URL);
            let _ = tx.send(res);
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    WM_APP_RPG_CATALOG_REFRESHED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        });
    }

    fn handle_rpg_catalog_refreshed(&mut self) {
        while let Ok(res) = self.rpg_cat_rx.try_recv() {
            match res {
                Ok(new_cat) => {
                    let _ = save_local_rpg_catalog(&new_cat);
                    self.rpg_catalog = Arc::new(RpgCatalogDb::from_catalog(new_cat));
                    self.rpg_tracker.evaluate(&self.rpg_catalog);
                    self.status_toast = Some("已更新".into());
                }
                Err(_) => {
                    self.status_toast = Some("离线基线".into());
                }
            }
            self.render();
        }
    }

    fn next_open_slot_for_action(&self) -> SlotTarget {
        let side = self.draft.perspective_side();
        match (self.draft.active_action(), side) {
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

    fn open_slot_popover(&mut self, slot: SlotTarget) {
        if self.prefs.collapsed {
            self.prefs.collapsed = false;
            self.apply_window_size();
        }
        self.active_slot = Some(slot);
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

    fn close_popover(&mut self) {
        self.search_active = false;
        self.active_slot = None;
        self.search_query.clear();
        self.ime_comp.clear();
        self.search_hits.clear();
    }

    fn commit_hero(&mut self, hero_id: u16) {
        let target = self
            .active_slot
            .unwrap_or_else(|| self.next_open_slot_for_action());
        self.draft.set_slot(target, Some(hero_id));
        self.close_popover();
        self.recompute();
        self.render();
    }

    fn toggle_collapse(&mut self) {
        if self.mode_router.current == AppMode::RpgGuide {
            self.rpg_collapsed = !self.rpg_collapsed;
            self.rpg_manual_collapse = self.rpg_collapsed;
            if self.rpg_collapsed {
                self.rpg_popover = RpgPopover::None;
            }
            self.prefs.collapsed = self.rpg_collapsed;
        } else {
            self.prefs.collapsed = !self.prefs.collapsed;
        }
        self.close_popover();
        self.apply_window_size();
        save_prefs(&self.prefs);
        self.render();
    }

    fn toggle_visible(&mut self) {
        self.visible = !self.visible;
        if !self.visible {
            self.close_popover();
        }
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

            let mode_changed = self
                .mode_router
                .on_gsi(snap.custom_game_name.as_deref(), snap.phase);
            if let Some(ref rpg) = snap.rpg_state {
                self.rpg_tracker.sync_from_gsi(rpg, &self.rpg_catalog);
                self.sync_rpg_phase();
            }
            if mode_changed {
                let is_rpg = self.mode_router.current == AppMode::RpgGuide;
                self.rpg_mode_flag.store(is_rpg, Ordering::Relaxed);
                if !is_rpg {
                    if let Some(ref mut ov) = self.rpg_overlay {
                        ov.clear_and_hide(&self.gfx);
                    }
                }
                self.apply_window_size();
            }

            let in_hero_sel = matches!(snap.phase, GamePhase::HeroSelection | GamePhase::StrategyTime);
            self.hero_selection_flag
                .store(in_hero_sel && !snap.is_spectator && self.mode_router.current == AppMode::DraftBp, Ordering::Relaxed);

            apply_gsi_snapshot(&mut self.draft, &snap);

            // Auto show during hero selection / strategy; never auto-collapse into a pill
            if self.mode_router.current == AppMode::DraftBp
                && in_hero_sel
                && !matches!(prev_phase, GamePhase::HeroSelection | GamePhase::StrategyTime)
            {
                self.visible = true;
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_SHOW);
                }
            }
            self.recompute();
            self.render();
        }
    }

    fn handle_vision(&mut self) {
        while let Ok(upd) = self.vision_rx.try_recv() {
            self.dota_found = upd.dota_window_found;
            // Never overwrite full spectator GSI data with vision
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
                self.recompute();
            }
            self.render();
        }
    }

    fn handle_rpg_vision(&mut self) {
        while let Ok(upd) = self.rpg_vision_rx.try_recv() {
            if self.mode_router.current != AppMode::RpgGuide || !upd.dota_foreground {
                if let Some(ref mut ov) = self.rpg_overlay {
                    ov.clear_and_hide(&self.gfx);
                }
                self.rpg_live_scene = RpgScreenScene::Combat;
                self.rpg_shop_result = None;
                self.rpg_trio_summary.clear();
                self.sync_rpg_phase();
                continue;
            }

            self.dota_found = true;
            if let Some(self_hid) = upd.party_heroes[0] {
                if self.rpg_tracker.hero_id.is_none() && self.rpg_catalog.hero(self_hid).is_some() {
                    self.rpg_tracker.set_hero(self_hid, &self.rpg_catalog);
                }
            }
            let detected_allies: Vec<u16> = upd.party_heroes[1..4]
                .iter()
                .flatten()
                .copied()
                .filter(|&hid| Some(hid) != self.rpg_tracker.hero_id)
                .collect();
            if !detected_allies.is_empty() {
                self.rpg_chosen_allies = detected_allies;
            }
            self.rpg_live_scene = upd.scene;
            self.sync_rpg_phase();

            match upd.scene {
                RpgScreenScene::Combat => {
                    if let Some(ref mut ov) = self.rpg_overlay {
                        ov.clear_and_hide(&self.gfx);
                    }
                    self.rpg_shop_result = None;
                    self.rpg_trio_summary.clear();
                }
                RpgScreenScene::Shop(_) => {
                    self.rpg_trio_summary.clear();
                    self.rpg_tracker.difficulty_tier = self.prefs.rpg_difficulty_tier;
                    if let Some(ref board) = upd.shop_board {
                        let res = solve_shop_v2(
                            &self.rpg_catalog,
                            &self.rpg_tracker,
                            board,
                            self.rpg_tracker.gold,
                            self.rpg_catalog.catalog.reroll_base_cost,
                        );
                        if let Some(ref mut ov) = self.rpg_overlay {
                            ov.update(
                                &self.gfx,
                                upd.client_origin.0,
                                upd.client_origin.1,
                                upd.client_size.0,
                                upd.client_size.1,
                                &res.badges,
                                None,
                            );
                        }
                        self.rpg_shop_result = Some(res);
                    }
                }
                RpgScreenScene::TrioPopup => {
                    self.rpg_shop_result = None;
                    let decisions =
                        solve_trio(&self.rpg_catalog, &self.rpg_tracker, &upd.trio_cards);
                    self.rpg_trio_summary = decisions
                        .iter()
                        .map(|d| {
                            let card = upd.trio_cards.iter().find(|c| c.slot_idx == d.slot_idx);
                            let (zh_name, icon_id) = card
                                .and_then(|c| c.id.as_deref())
                                .and_then(|id| {
                                    self.rpg_catalog
                                        .souvenir(id)
                                        .map(|s| (s.zh_name.clone(), Some(s.icon_id)))
                                        .or_else(|| {
                                            self.rpg_catalog
                                                .affix(id)
                                                .map(|a| (a.zh_name.clone(), Some(a.icon_id)))
                                        })
                                })
                                .unwrap_or_else(|| ("未识清纪念品".into(), None));
                            RpgTrioSummaryRow {
                                slot_idx: d.slot_idx,
                                zh_name,
                                icon_id,
                                badge_text: d.badge_text.clone(),
                                reason: d.reason.clone(),
                                curse_note: d.curse_note.clone(),
                                rank: d.rank,
                            }
                        })
                        .collect();
                    let badges: Vec<OverlayBadge> = decisions.into_iter().map(|d| d.badge).collect();
                    if let Some(ref mut ov) = self.rpg_overlay {
                        ov.update(
                            &self.gfx,
                            upd.client_origin.0,
                            upd.client_origin.1,
                            upd.client_size.0,
                            upd.client_size.1,
                            &badges,
                            None,
                        );
                    }
                }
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

    fn trigger_update_action(&mut self) {
        if self.update_state.is_busy() {
            return;
        }
        let hwnd_raw = self.hwnd.0 as isize;
        let tx = self.update_tx.clone();
        if let UpdateState::Available(manifest) = self.update_state.clone() {
            self.update_state = UpdateState::Downloading {
                received: 0,
                total: manifest.exe_size,
            };
            self.status_toast = Some("下载更新中".into());
            self.render();
            spawn_update_download(hwnd_raw, tx, manifest);
        } else {
            self.update_state = UpdateState::Checking;
            self.status_toast = Some("检查更新中".into());
            self.render();
            spawn_update_check(hwnd_raw, tx, 0, false);
        }
    }

    fn handle_update_events(&mut self) {
        let mut dirty = false;
        while let Ok(ev) = self.update_rx.try_recv() {
            dirty = true;
            match ev {
                UpdateEvent::CheckFinished { silent, outcome } => match outcome {
                    Ok(Some(manifest)) => {
                        self.update_state = UpdateState::Available(manifest);
                        if !silent {
                            self.status_toast = Some("发现新版本".into());
                        }
                    }
                    Ok(None) => {
                        if silent {
                            self.update_state = UpdateState::Idle;
                        } else {
                            self.update_state = UpdateState::UpToDate;
                            self.status_toast = Some("已是最新版本".into());
                        }
                    }
                    Err(msg) => {
                        if silent {
                            self.update_state = UpdateState::Idle;
                        } else {
                            self.status_toast = Some(msg.clone());
                            self.update_state = UpdateState::Failed(msg);
                        }
                    }
                },
                UpdateEvent::DownloadProgress { received, total } => {
                    self.update_state = UpdateState::Downloading { received, total };
                }
                UpdateEvent::ReadyToInstall(staged_path) => {
                    self.update_state = UpdateState::Installing;
                    self.status_toast = Some("正在更新重启".into());
                    self.render();
                    let res = apply_staged_update_and_relaunch(&staged_path, || {
                        self.single_instance.take();
                    });
                    match res {
                        Ok(()) => {
                            unsafe {
                                PostQuitMessage(0);
                            }
                            return;
                        }
                        Err(msg) => {
                            if self.single_instance.is_none() {
                                self.single_instance = SingleInstanceGuard::acquire();
                            }
                            self.status_toast = Some(msg.clone());
                            self.update_state = UpdateState::Failed(msg);
                        }
                    }
                }
                UpdateEvent::DownloadFailed(msg) => {
                    self.status_toast = Some(msg.clone());
                    self.update_state = UpdateState::Failed(msg);
                }
            }
        }
        if dirty {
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
            let _ = KillTimer(hwnd, TIMER_ALT_POLL_ID);
            let _ = KillTimer(hwnd, TIMER_COPY_FEEDBACK_ID);
            PostQuitMessage(0);
            return LRESULT(0);
        }
        WM_NCHITTEST => {
            let mut pass_through = false;
            APP.with(|cell| {
                if let Some(app) = cell.borrow().as_ref() {
                    pass_through = app.effective_click_through();
                }
            });
            if pass_through {
                return LRESULT(HTTRANSPARENT as isize);
            }
        }
        WM_TIMER => {
            let tid = wparam.0;
            if tid == TIMER_ALT_POLL_ID {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        if !app.prefs.click_through {
                            let _ = KillTimer(hwnd, TIMER_ALT_POLL_ID);
                            if app.alt_temp_interactive {
                                app.alt_temp_interactive = false;
                                app.apply_click_through_style();
                                app.render();
                            }
                            return;
                        }
                        if app.dragging {
                            return;
                        }
                        let alt_down = GetAsyncKeyState(VK_MENU.0 as i32) < 0;
                        if alt_down != app.alt_temp_interactive {
                            app.alt_temp_interactive = alt_down;
                            app.apply_click_through_style();
                            app.render();
                        }
                    }
                });
                return LRESULT(0);
            } else if tid == TIMER_COPY_FEEDBACK_ID {
                let _ = KillTimer(hwnd, TIMER_COPY_FEEDBACK_ID);
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        if app.gsi_opt_copied {
                            app.gsi_opt_copied = false;
                            app.render();
                        }
                    }
                });
                return LRESULT(0);
            }
        }
        WM_HOTKEY => {
            let id = wparam.0 as i32;
            if id == HOTKEY_ID {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        if !app.visible {
                            app.toggle_visible();
                        } else if app.mode_router.current == AppMode::RpgGuide {
                            app.toggle_collapse();
                        } else if app.prefs.collapsed {
                            app.toggle_collapse();
                        } else {
                            app.toggle_visible();
                        }
                    }
                });
            } else if id == HOTKEY_RESCAN_ID {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        if app.mode_router.current == AppMode::RpgGuide {
                            app.rpg_tracker.evaluate(&app.rpg_catalog);
                            app.rpg_rescan_signal.trigger();
                            app.status_toast = Some("已重新识别".into());
                            app.render();
                        }
                    }
                });
            } else if id == HOTKEY_CLICK_THROUGH_ID {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        app.toggle_click_through();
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
                            tray.show_context_menu(
                                app.visible,
                                app.prefs.collapsed,
                                app.prefs.click_through,
                                app.prefs.opacity_preset,
                                &app.update_state,
                            );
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
                        CMD_TRAY_TOGGLE_CLICK_THROUGH => app.toggle_click_through(),
                        CMD_TRAY_OPACITY_STANDARD => {
                            app.set_opacity_preset(OpacityPreset::Standard);
                        }
                        CMD_TRAY_OPACITY_LIGHT => {
                            app.set_opacity_preset(OpacityPreset::LightGlass);
                        }
                        CMD_TRAY_OPACITY_TRANSLUCENT => {
                            app.set_opacity_preset(OpacityPreset::Translucent);
                        }
                        CMD_TRAY_REFRESH_META => app.trigger_meta_refresh(),
                        CMD_TRAY_CHECK_UPDATE => app.trigger_update_action(),
                        CMD_TRAY_CLEAR_DRAFT => {
                            app.draft.clear();
                            app.close_popover();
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
        WM_APP_RPG_VISION_UPDATE => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.handle_rpg_vision();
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
        WM_APP_RPG_CATALOG_REFRESHED => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.handle_rpg_catalog_refreshed();
                }
            });
            return LRESULT(0);
        }
        WM_APP_UPDATE_EVENT => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.handle_update_events();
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
                    if app.mode_router.current == AppMode::RpgGuide
                        && !app.rpg_collapsed
                        && matches!(app.rpg_popover, RpgPopover::None | RpgPopover::SlotRecipe(_))
                    {
                        let mut hov_slot = None;
                        for (idx, &sr) in app.rpg_hits.build_slot_rects.iter().enumerate() {
                            if point_in_rect(dx, dy, sr) {
                                hov_slot = Some(idx as u8);
                                break;
                            }
                        }
                        if let Some(idx) = hov_slot {
                            app.rpg_popover = RpgPopover::SlotRecipe(idx);
                        } else if matches!(app.rpg_popover, RpgPopover::SlotRecipe(_))
                            && !point_in_rect(dx, dy, app.rpg_hits.popover_rect)
                        {
                            app.rpg_popover = RpgPopover::None;
                        }
                    }
                    app.render();
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let (dx, dy) = to_dip(hwnd, lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.mode_router.current == AppMode::RpgGuide {
                        let rh = app.rpg_hits.clone();
                        // Button-first unified top-bar hit testing (zero overlap with drag_bar)
                        if let Some(act) = rh.top_bar.hit_test(dx, dy) {
                            app.handle_top_bar_action(act);
                            return;
                        }
                        if app.rpg_collapsed {
                            return;
                        }

                        // Handle active secondary popover interactions first; clicking outside dismisses
                        if app.rpg_popover != RpgPopover::None {
                            match app.rpg_popover {
                                RpgPopover::RouteSwitch => {
                                    for (r, aid) in &rh.popover_route_rows {
                                        if point_in_rect(dx, dy, *r) {
                                            app.rpg_tracker
                                                .manual_select_archetype(aid, &app.rpg_catalog);
                                            app.rpg_popover = RpgPopover::None;
                                            app.render();
                                            return;
                                        }
                                    }
                                    if point_in_rect(dx, dy, rh.popover_btn_pin_route) {
                                        app.rpg_tracker.toggle_pin(&app.rpg_catalog);
                                        app.render();
                                        return;
                                    }
                                }
                                RpgPopover::ToolDrawer => {
                                    if point_in_rect(dx, dy, rh.drawer_btn_click_through) {
                                        app.toggle_click_through();
                                        return;
                                    }
                                    for (idx, preset) in OpacityPreset::ALL.iter().enumerate() {
                                        if point_in_rect(dx, dy, rh.drawer_btn_opacity[idx]) {
                                            app.set_opacity_preset(*preset);
                                            return;
                                        }
                                    }
                                    if point_in_rect(dx, dy, rh.drawer_tab_souv) {
                                        app.rpg_drawer_section = ToolDrawerSection::ManualSouvenir;
                                        app.render();
                                        return;
                                    }
                                    if point_in_rect(dx, dy, rh.drawer_tab_affix) {
                                        app.rpg_drawer_section = ToolDrawerSection::ManualAffix;
                                        app.render();
                                        return;
                                    }
                                    if point_in_rect(dx, dy, rh.drawer_tab_pool) {
                                        app.rpg_drawer_section = ToolDrawerSection::HeroPool;
                                        app.render();
                                        return;
                                    }
                                    if point_in_rect(dx, dy, rh.drawer_btn_diff) {
                                        app.prefs.rpg_difficulty_tier =
                                            if app.prefs.rpg_difficulty_tier >= 5 { 4 } else { 5 };
                                        save_prefs(&app.prefs);
                                        app.render();
                                        return;
                                    }
                                    if point_in_rect(dx, dy, rh.drawer_btn_refresh) {
                                        app.trigger_rpg_catalog_refresh();
                                        return;
                                    }
                                    if point_in_rect(dx, dy, rh.drawer_btn_check_update) {
                                        app.trigger_update_action();
                                        return;
                                    }
                                    for (r, id, is_souv) in &rh.drawer_manual_items {
                                        if point_in_rect(dx, dy, *r) {
                                            if *is_souv {
                                                if app.rpg_tracker.owned_souvenirs.contains(id) {
                                                    app.rpg_tracker
                                                        .manual_remove_souvenir(id, &app.rpg_catalog);
                                                } else {
                                                    app.rpg_tracker
                                                        .manual_add_souvenir(id, &app.rpg_catalog);
                                                }
                                            } else if app.rpg_tracker.owned_affixes.contains(id) {
                                                app.rpg_tracker
                                                    .manual_remove_affix(id, &app.rpg_catalog);
                                            } else {
                                                app.rpg_tracker
                                                    .manual_add_affix(id, &app.rpg_catalog);
                                            }
                                            app.render();
                                            return;
                                        }
                                    }
                                    for &(r, hid) in &rh.drawer_hero_cells {
                                        if point_in_rect(dx, dy, r) {
                                            if !app.prefs.rpg_unlocked_heroes.remove(&hid) {
                                                app.prefs.rpg_unlocked_heroes.insert(hid);
                                            }
                                            save_prefs(&app.prefs);
                                            app.render();
                                            return;
                                        }
                                    }
                                }
                                RpgPopover::AllyPick(_) => {
                                    for &(r, hid) in &rh.ally_pick_cells {
                                        if point_in_rect(dx, dy, r) {
                                            if !app.rpg_chosen_allies.contains(&hid)
                                                && app.rpg_chosen_allies.len() < 3
                                            {
                                                app.rpg_chosen_allies.push(hid);
                                            }
                                            app.rpg_popover = RpgPopover::None;
                                            app.render();
                                            return;
                                        }
                                    }
                                }
                                RpgPopover::SlotRecipe(_) | RpgPopover::None => {}
                            }

                            // Allow clicking another 6-slot cell while SlotRecipe is open
                            for (idx, &sr) in rh.build_slot_rects.iter().enumerate() {
                                if point_in_rect(dx, dy, sr) {
                                    let target = RpgPopover::SlotRecipe(idx as u8);
                                    app.rpg_popover = if app.rpg_popover == target {
                                        RpgPopover::None
                                    } else {
                                        target
                                    };
                                    app.render();
                                    return;
                                }
                            }

                            if !point_in_rect(dx, dy, rh.popover_rect) {
                                app.rpg_popover = RpgPopover::None;
                                app.render();
                            }
                            return;
                        }

                        if point_in_rect(dx, dy, rh.btn_route_switch) {
                            app.rpg_popover = RpgPopover::RouteSwitch;
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_toggle_pin_route) {
                            app.rpg_tracker.toggle_pin(&app.rpg_catalog);
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_accept_pivot) {
                            app.rpg_tracker.accept_pivot();
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_dismiss_pivot) {
                            app.rpg_tracker.dismiss_pivot();
                            app.render();
                            return;
                        }
                        for (idx, &sr) in rh.build_slot_rects.iter().enumerate() {
                            if point_in_rect(dx, dy, sr) {
                                app.rpg_popover = RpgPopover::SlotRecipe(idx as u8);
                                app.render();
                                return;
                            }
                        }
                        for &(r, _slot_idx) in &rh.trio_manual_pick_btns {
                            if point_in_rect(dx, dy, r) {
                                app.rpg_drawer_section = ToolDrawerSection::ManualSouvenir;
                                app.rpg_popover = RpgPopover::ToolDrawer;
                                app.render();
                                return;
                            }
                        }
                        if point_in_rect(dx, dy, rh.btn_open_manual_entry) {
                            app.rpg_drawer_section = ToolDrawerSection::ManualSouvenir;
                            app.rpg_popover = RpgPopover::ToolDrawer;
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_only_unlocked) {
                            app.rpg_only_unlocked = !app.rpg_only_unlocked;
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_difficulty_toggle) {
                            app.prefs.rpg_difficulty_tier =
                                if app.prefs.rpg_difficulty_tier >= 5 { 4 } else { 5 };
                            save_prefs(&app.prefs);
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_manage_pool) {
                            app.rpg_drawer_section = ToolDrawerSection::HeroPool;
                            app.rpg_popover = RpgPopover::ToolDrawer;
                            app.render();
                            return;
                        }
                        for (idx, &ar) in rh.ally_slots.iter().enumerate() {
                            if point_in_rect(dx, dy, ar) {
                                if idx < app.rpg_chosen_allies.len() {
                                    app.rpg_chosen_allies.remove(idx);
                                } else {
                                    app.rpg_popover = RpgPopover::AllyPick(idx as u8);
                                }
                                app.render();
                                return;
                            }
                        }
                        for &(r, hid) in &rh.pick_rec_rows {
                            if point_in_rect(dx, dy, r) {
                                app.rpg_tracker.set_hero(hid, &app.rpg_catalog);
                                app.sync_rpg_phase();
                                app.render();
                                return;
                            }
                        }
                        if point_in_rect(dx, dy, rh.btn_copy_gsi_opt) {
                            app.copy_gsi_launch_option();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_rescan) {
                            app.rpg_tracker.evaluate(&app.rpg_catalog);
                            app.rpg_rescan_signal.trigger();
                            app.status_toast = Some("已重新识别".into());
                            app.render();
                            return;
                        }
                        return;
                    }

                    let h = app.hits.clone();
                    // Button-first unified top-bar hit testing for Mode 1
                    if let Some(act) = h.top_bar.hit_test(dx, dy) {
                        app.handle_top_bar_action(act);
                        return;
                    }
                    if app.prefs.collapsed {
                        return;
                    }

                    // Inline override popover hit or click-outside close
                    if app.search_active {
                        for &(r, hid) in &h.search_hits {
                            if point_in_rect(dx, dy, r) {
                                app.commit_hero(hid);
                                return;
                            }
                        }
                        if point_in_rect(dx, dy, h.popover_rect) {
                            return;
                        }
                        app.close_popover();
                        app.render();
                        return;
                    }

                    if point_in_rect(dx, dy, h.btn_copy_gsi_opt) {
                        app.copy_gsi_launch_option();
                        return;
                    }
                    if point_in_rect(dx, dy, h.btn_switch_side) {
                        let next = app.draft.perspective_side().opposite();
                        app.draft.spectator_perspective = Some(next);
                        app.recompute();
                        app.render();
                        return;
                    }

                    // Click-to-override on any Pick or Ban slot
                    for i in 0..5 {
                        if point_in_rect(dx, dy, h.radiant_picks[i]) {
                            app.open_slot_popover(SlotTarget::RadiantPick(i));
                            return;
                        }
                        if point_in_rect(dx, dy, h.dire_picks[i]) {
                            app.open_slot_popover(SlotTarget::DirePick(i));
                            return;
                        }
                    }
                    for i in 0..7 {
                        if point_in_rect(dx, dy, h.radiant_bans[i]) {
                            app.open_slot_popover(SlotTarget::RadiantBan(i));
                            return;
                        }
                        if point_in_rect(dx, dy, h.dire_bans[i]) {
                            app.open_slot_popover(SlotTarget::DireBan(i));
                            return;
                        }
                    }

                    // Role tabs (in Pick mode)
                    for i in 0..6 {
                        if point_in_rect(dx, dy, h.role_tabs[i]) {
                            app.draft.role_filter = if i == 0 { None } else { Some(i - 1) };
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

                    // Recommendation rows (star toggle or quick apply)
                    for &(rr, star_r, hid) in &h.rec_rows {
                        if app.report.action_mode == DraftAction::Pick && point_in_rect(dx, dy, star_r) {
                            if !app.prefs.comfort_heroes.remove(&hid) {
                                app.prefs.comfort_heroes.insert(hid);
                            }
                            save_prefs(&app.prefs);
                            app.recompute();
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rr) {
                            let target = app.next_open_slot_for_action();
                            app.draft.set_slot(target, Some(hid));
                            app.recompute();
                            app.render();
                            return;
                        }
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
                        if app.prefs.click_through {
                            let alt_down = GetAsyncKeyState(VK_MENU.0 as i32) < 0;
                            if alt_down != app.alt_temp_interactive {
                                app.alt_temp_interactive = alt_down;
                                app.apply_click_through_style();
                                app.render();
                            }
                        }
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
                        if point_in_rect(dx, dy, h.radiant_picks[i]) {
                            app.draft.set_slot(SlotTarget::RadiantPick(i), None);
                            app.recompute();
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, h.dire_picks[i]) {
                            app.draft.set_slot(SlotTarget::DirePick(i), None);
                            app.recompute();
                            app.render();
                            return;
                        }
                    }
                    for i in 0..7 {
                        if point_in_rect(dx, dy, h.radiant_bans[i]) {
                            app.draft.set_slot(SlotTarget::RadiantBan(i), None);
                            app.recompute();
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, h.dire_bans[i]) {
                            app.draft.set_slot(SlotTarget::DireBan(i), None);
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
                    if app.mode_router.current == AppMode::RpgGuide {
                        if vk == VK_ESCAPE.0 && app.rpg_popover != RpgPopover::None {
                            app.rpg_popover = RpgPopover::None;
                            app.render();
                        }
                        return;
                    }
                    if !app.search_active {
                        return;
                    }
                    if vk == VK_ESCAPE.0 {
                        app.close_popover();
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
                    if app.search_active {
                        if let Some(c) = ch {
                            if !c.is_control() {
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
                    if !app.search_active {
                        return;
                    }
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
    click_through: bool,
) -> Result<(HWND, DCompTarget), String> {
    let class_w = to_wide_null(MAIN_CLASS_NAME);
    let title_w = to_wide_null("Fulcrum");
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

        let mut ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
        if pinned {
            ex |= WS_EX_TOPMOST;
        }
        if click_through {
            ex |= WS_EX_TRANSPARENT;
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

        // Prevent Fulcrum's own sidebar from being captured by GDI BitBlt when scanning Dota 2
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);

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
    if let Some(pos) = args.iter().position(|a| a == "--self-test-vision") {
        return run_headless_vision_self_test(&args[pos + 1..]);
    }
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
    wait_for_old_process_if_requested(&args);
    cleanup_update_artifacts();
    let Some(guard) = SingleInstanceGuard::acquire() else {
        return Ok(());
    };

    let gfx = GraphicsEngine::new()?;
    let db = Arc::new(load_hero_db());
    let rpg_catalog = Arc::new(load_rpg_catalog());
    let mut prefs = load_prefs();
    if prefs.rpg_unlocked_heroes.is_empty() {
        for h in &rpg_catalog.catalog.heroes {
            if h.default_unlocked {
                prefs.rpg_unlocked_heroes.insert(h.hero_id);
            }
        }
    }
    let steam = discover_and_setup_steam();

    let screen_w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1280);
    let init_x = prefs.window_x.unwrap_or(screen_w - 480);
    let init_y = prefs.window_y.unwrap_or(90);
    let init_mode = prefs.app_mode;
    let init_rpg_collapsed = init_mode == AppMode::RpgGuide && prefs.collapsed;
    let (w_dip, h_dip) = if prefs.collapsed {
        (COLLAPSED_W, COLLAPSED_H)
    } else if init_mode == AppMode::RpgGuide {
        (RPG_SIDEBAR_W, RPG_SIDEBAR_H)
    } else {
        (EXPANDED_W, EXPANDED_H)
    };
    let (hwnd, target) = create_main_window(
        &gfx,
        init_x,
        init_y,
        w_dip,
        h_dip,
        prefs.pinned_topmost,
        prefs.click_through,
    )?;
    let tray = Some(TrayIcon::new(hwnd));

    if let Ok(spec) = HotkeySpec::parse(&prefs.hotkey) {
        unsafe {
            let _ = RegisterHotKey(hwnd, HOTKEY_ID, HOT_KEY_MODIFIERS(spec.modifier_flags()), spec.vk);
        }
    }
    if let Ok(spec) = HotkeySpec::parse(&prefs.rpg_rescan_hotkey) {
        unsafe {
            let _ = RegisterHotKey(
                hwnd,
                HOTKEY_RESCAN_ID,
                HOT_KEY_MODIFIERS(spec.modifier_flags()),
                spec.vk,
            );
        }
    }
    let ct_spec = HotkeySpec::parse(&prefs.click_through_hotkey)
        .or_else(|_| HotkeySpec::parse("Alt+T"));
    if let Ok(spec) = ct_spec {
        unsafe {
            let _ = RegisterHotKey(
                hwnd,
                HOTKEY_CLICK_THROUGH_ID,
                HOT_KEY_MODIFIERS(spec.modifier_flags()),
                spec.vk,
            );
        }
    }
    if prefs.click_through {
        unsafe {
            let _ = SetTimer(hwnd, TIMER_ALT_POLL_ID, TIMER_ALT_POLL_MS, None);
        }
    }

    let (gsi_tx, gsi_rx) = mpsc::channel();
    spawn_gsi_server(hwnd.0 as isize, db.clone(), gsi_tx);

    let hero_templates = Arc::new(build_hero_templates_from_atlas(
        crate::platform::EMBEDDED_PORTRAIT_ATLAS,
    ));

    let hero_selection_flag = Arc::new(AtomicBool::new(false));
    let (vis_tx, vision_rx) = mpsc::channel();
    spawn_vision_scanner(
        hwnd.0 as isize,
        hero_templates.clone(),
        hero_selection_flag.clone(),
        vis_tx,
    );

    let (meta_tx, meta_rx) = mpsc::channel();
    let (rpg_cat_tx, rpg_cat_rx) = mpsc::channel();
    let (rpg_vis_tx, rpg_vision_rx) = mpsc::channel();
    let (update_tx, update_rx) = mpsc::channel();
    let rpg_mode_flag = Arc::new(AtomicBool::new(init_mode == AppMode::RpgGuide));
    let rpg_rescan_signal = Arc::new(RpgRescanSignal::new());

    // Silent background update check 1.5s after launch (zero popup, silent on failure)
    spawn_update_check(hwnd.0 as isize, update_tx.clone(), 1_500, true);

    if let Ok(matcher) = RpgIconMatcher::from_atlas_and_catalog(
        crate::platform::EMBEDDED_RPG_ICONS_ATLAS,
        &rpg_catalog,
    ) {
        spawn_rpg_vision_scanner(
            hwnd.0 as isize,
            rpg_catalog.clone(),
            Arc::new(matcher),
            hero_templates,
            rpg_mode_flag.clone(),
            rpg_rescan_signal.clone(),
            rpg_vis_tx,
        );
    }

    let rpg_overlay = OverlayWindow::new(&gfx).ok();

    let draft = DraftState::default();
    let report = recommend(&db, &draft, &prefs.comfort_heroes, 5);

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
        hero_selection_flag,
        meta_rx,
        meta_tx,
        gsi_connected: false,
        gsi_phase: GamePhase::Idle,
        gsi_opt_copied: false,
        alt_temp_interactive: false,
        dota_found: false,
        vision_active: false,
        status_toast: None,
        mode_router: ModeRouter {
            current: init_mode,
            ..ModeRouter::default()
        },
        rpg_catalog,
        rpg_tracker: BuildTracker::new(),
        rpg_phase_router: RpgPhaseRouter::new(),
        rpg_popover: RpgPopover::None,
        rpg_drawer_section: ToolDrawerSection::ManualSouvenir,
        rpg_collapsed: init_rpg_collapsed,
        rpg_manual_collapse: init_rpg_collapsed,
        rpg_hits: RpgUiHitMap::default(),
        rpg_only_unlocked: true,
        rpg_chosen_allies: Vec::new(),
        rpg_live_scene: RpgScreenScene::Combat,
        rpg_shop_result: None,
        rpg_trio_summary: Vec::new(),
        rpg_cat_rx,
        rpg_cat_tx,
        rpg_vision_rx,
        rpg_mode_flag,
        rpg_rescan_signal,
        rpg_overlay,
        single_instance: Some(guard),
        update_state: UpdateState::Idle,
        update_rx,
        update_tx,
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
        let _ = UnregisterHotKey(hwnd, HOTKEY_RESCAN_ID);
        let _ = UnregisterHotKey(hwnd, HOTKEY_CLICK_THROUGH_ID);
    }

    APP.with(|cell| {
        *cell.borrow_mut() = None;
    });
    Ok(())
}

/// Real-hardware verification & 3-state Direct2D + WIC PNG offscreen capture mode:
/// (A) `cm_spectator_ban.png`: Spectator / Captain's Mode Mid-Draft Auto-Sync (fed via real GSI JSON)
/// (B) `ap_player_vision.png`: Ranked All Pick Player Auto-Vision Mode (picks + AP bans excluded)
/// (C) `collapsed_pill.png`: Mini Collapsed Win-Rate Pill (`天辉 XX%` + Top 2 Hero Mini Portraits)
fn run_demo_capture(out_dir: &PathBuf) -> Result<(), String> {
    let _ = std::fs::create_dir_all(out_dir);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let steam = discover_and_setup_steam();
    let db = load_hero_db();
    let gfx = GraphicsEngine::new_offscreen()?;

    let report_json = serde_json::json!({
        "heroes_loaded": db.matrix.heroes.len(),
        "portrait_atlas_heroes": gfx.atlas_hero_count(),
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

    let dpi = 144.0f32; // Crisp 150% HiDPI render

    // (A) Spectator / Captain's Mode Mid-Draft Auto-Sync via real Valve GSI JSON payload
    // 15 completed actions (5 Radiant bans + 4 Dire bans + 3 Radiant picks + 3 Dire picks) -> Step 16 Dire Ban!
    let cm_gsi_json = br#"{
        "map": { "game_state": "DOTA_GAMERULES_STATE_HERO_SELECTION" },
        "draft": {
            "activeteam": 3,
            "pick": false,
            "activeteam_time_remaining": 24,
            "team2": {
                "pick0_id": 11,
                "pick1_id": 97,
                "pick2_id": 5,
                "ban0_id": 2,
                "ban1_id": 14,
                "ban2_id": 22,
                "ban3_id": 44,
                "ban4_id": 74
            },
            "team3": {
                "pick0_id": 1,
                "pick1_id": 17,
                "pick2_id": 30,
                "ban0_id": 29,
                "ban1_id": 35,
                "ban2_id": 54,
                "ban3_id": 86
            }
        }
    }"#;
    let cm_snap = parse_gsi_payload(cm_gsi_json, &db)?;
    let mut cm_draft = DraftState::default();
    apply_gsi_snapshot(&mut cm_draft, &cm_snap);
    let cm_report = recommend(&db, &cm_draft, &std::collections::HashSet::new(), 5);

    {
        let st = UiRenderState {
            db: &db,
            draft: &cm_draft,
            report: &cm_report,
            collapsed: false,
            pinned_topmost: true,
            click_through: false,
            alt_temp_interactive: false,
            opacity_preset: OpacityPreset::Standard,
            active_slot: None,
            search_active: false,
            search_query: "",
            ime_comp: "",
            search_hits: &[],
            selected_hit_idx: 0,
            gsi_connected: true,
            gsi_phase: GamePhase::HeroSelection,
            has_gsi_launch_opt: true,
            gsi_opt_copied: false,
            dota_found: steam.dota_path.is_some(),
            vision_active: false,
            status_toast: None,
            update_state: &UpdateState::Idle,
            hover_pos: None,
        };
        gfx.render_offscreen_png(&out_dir.join("cm_spectator_ban.png"), EXPANDED_W, EXPANDED_H, dpi, |dc| {
            let _ = render_ui(dc, &gfx, &st);
        })?;
    }

    // (B) Ranked All Pick Player Auto-Vision Mode
    let mut ap_draft = DraftState {
        mode: DraftMode::AllPick,
        sync_source: SyncSource::VisionAuto,
        my_side: Some(Side::Radiant),
        ..Default::default()
    };
    ap_draft.set_slot(SlotTarget::RadiantPick(0), Some(11)); // SF
    ap_draft.set_slot(SlotTarget::RadiantPick(1), Some(35)); // Sniper
    ap_draft.set_slot(SlotTarget::RadiantPick(2), Some(5));  // CM
    ap_draft.set_slot(SlotTarget::DirePick(0), Some(1));     // AM
    ap_draft.set_slot(SlotTarget::DirePick(1), Some(17));    // Storm
    ap_draft.set_slot(SlotTarget::DirePick(2), Some(30));    // WD
    // Auto-detected AP pre-game bans
    for bid in [2u16, 14, 74, 44, 13, 129] {
        ap_draft.add_ap_ban(bid);
    }

    let mut comfort = std::collections::HashSet::new();
    comfort.insert(29); // Tidehunter
    comfort.insert(97); // Magnus
    comfort.insert(28); // Slardar
    let ap_report = recommend(&db, &ap_draft, &comfort, 5);

    {
        let st = UiRenderState {
            db: &db,
            draft: &ap_draft,
            report: &ap_report,
            collapsed: false,
            pinned_topmost: true,
            click_through: false,
            alt_temp_interactive: false,
            opacity_preset: OpacityPreset::Standard,
            active_slot: None,
            search_active: false,
            search_query: "",
            ime_comp: "",
            search_hits: &[],
            selected_hit_idx: 0,
            gsi_connected: true,
            gsi_phase: GamePhase::HeroSelection,
            has_gsi_launch_opt: true,
            gsi_opt_copied: false,
            dota_found: true,
            vision_active: true,
            status_toast: None,
            update_state: &UpdateState::Idle,
            hover_pos: None,
        };
        gfx.render_offscreen_png(&out_dir.join("ap_player_vision.png"), EXPANDED_W, EXPANDED_H, dpi, |dc| {
            let _ = render_ui(dc, &gfx, &st);
        })?;
    }

    // (C) Mini Collapsed Win-Rate Pill (`天辉 XX%` + Top 2 Hero Mini Portraits)
    {
        let st = UiRenderState {
            db: &db,
            draft: &cm_draft,
            report: &cm_report,
            collapsed: true,
            pinned_topmost: true,
            click_through: false,
            alt_temp_interactive: false,
            opacity_preset: OpacityPreset::Standard,
            active_slot: None,
            search_active: false,
            search_query: "",
            ime_comp: "",
            search_hits: &[],
            selected_hit_idx: 0,
            gsi_connected: true,
            gsi_phase: GamePhase::HeroSelection,
            has_gsi_launch_opt: true,
            gsi_opt_copied: false,
            dota_found: true,
            vision_active: false,
            status_toast: None,
            update_state: &UpdateState::Idle,
            hover_pos: None,
        };
        gfx.render_offscreen_png(&out_dir.join("collapsed_pill.png"), COLLAPSED_W, COLLAPSED_H, dpi, |dc| {
            let _ = render_ui(dc, &gfx, &st);
        })?;
    }

    // (D) Mode 2 v2.0 4-State Phase-Driven Verification Renders (HeroPick, TrioDecision, ShopDecision, CombatCompact)
    let rpg_catalog = load_rpg_catalog();
    let unlocked: std::collections::HashSet<u16> = rpg_catalog
        .catalog
        .heroes
        .iter()
        .filter(|h| h.default_unlocked)
        .map(|h| h.hero_id)
        .collect();

    // D1: HeroPick
    let empty_tracker = BuildTracker::new();
    {
        let st = RpgUiRenderState {
            catalog: &rpg_catalog,
            tracker: &empty_tracker,
            phase: RpgPhaseView::HeroPick,
            collapsed: false,
            popover: RpgPopover::None,
            drawer_section: ToolDrawerSection::ManualSouvenir,
            pinned_topmost: true,
            click_through: false,
            alt_temp_interactive: false,
            opacity_preset: OpacityPreset::Standard,
            gsi_connected: true,
            has_gsi_launch_opt: true,
            gsi_opt_copied: false,
            vision_ready: true,
            difficulty_tier: 5,
            unlocked_heroes: &unlocked,
            only_unlocked: true,
            chosen_allies: &[5],
            shop_result: None,
            trio_summary: &[],
            status_toast: None,
            update_state: &UpdateState::Idle,
            hover_pos: None,
        };
        gfx.render_offscreen_png(
            &out_dir.join("rpg_v2_hero_pick.png"),
            RPG_SIDEBAR_W,
            RPG_SIDEBAR_H,
            dpi,
            |dc| {
                let _ = render_rpg_ui(dc, &gfx, &st);
            },
        )?;
    }

    // D2..D4: Hoodwink (123) Round 2, 1,206 gold, Boots of Speed owned
    let mut rpg_tracker = BuildTracker::new();
    rpg_tracker.set_hero(123, &rpg_catalog);
    rpg_tracker.manual_select_archetype("hoodwink_acorn", &rpg_catalog);
    rpg_tracker.set_round(2);
    rpg_tracker.gold = 1206;
    rpg_tracker.owned_items.push("item_boots".into());

    let demo_board_layout = shop_board_layout(1280, 720);
    let demo_shop_res = {
        use crate::core::rpg::shop_solver::{
            AffixPolarity, AffixRarity, ComponentCardKind, ShopAugmentObs, ShopBoardObservation,
            ShopColumnObs, ShopComponentObs, ShopExtraLifeObs, ShopFlashDealObs, ShopRerollObs,
        };
        let obs = ShopBoardObservation {
            columns: vec![ShopColumnObs {
                col_idx: 0,
                header_rect: demo_board_layout.columns[0].header_rect,
                pin_rect: demo_board_layout.columns[0].pin_rect,
                is_pinned: false,
                item_id: Some("item_dragon_lance".into()),
                icon_confidence: 0.96,
                total_price: Some(2110),
                price_confidence: 0.96,
                components: vec![
                    ShopComponentObs {
                        col_idx: 0,
                        row_idx: 0,
                        kind: ComponentCardKind::Affixed,
                        card_rect: demo_board_layout.columns[0].stack_rect,
                        item_id: Some("item_blade_of_alacrity".into()),
                        icon_confidence: 0.96,
                        price: Some(1000),
                        base_price: Some(1000),
                        price_confidence: 0.96,
                        is_owned: false,
                        has_discount: false,
                        affix_polarity: AffixPolarity::NegativeCurse,
                        affix_text: Some("力量: -3".into()),
                    },
                    ShopComponentObs {
                        col_idx: 0,
                        row_idx: 1,
                        kind: ComponentCardKind::Affixed,
                        card_rect: demo_board_layout.columns[0].stack_rect,
                        item_id: Some("item_belt_of_strength".into()),
                        icon_confidence: 0.96,
                        price: Some(560),
                        base_price: Some(450),
                        price_confidence: 0.96,
                        is_owned: false,
                        has_discount: true,
                        affix_polarity: AffixPolarity::Positive(AffixRarity::Common),
                        affix_text: Some("密林奔走 加成持续时间: +1.5".into()),
                    },
                ],
            }],
            augment: Some(ShopAugmentObs {
                card_rect: demo_board_layout.augment.card_rect,
                pin_rect: demo_board_layout.augment.pin_rect,
                is_pinned: false,
                positive_text: Some("野地奇袭 作用范围: +65".into()),
                rarity: Some(AffixRarity::Common),
                curse_text: Some("攻击速度: -5".into()),
                price: Some(500),
                price_confidence: 0.96,
            }),
            flash_deals: vec![ShopFlashDealObs {
                deal_idx: 1,
                card_rect: demo_board_layout.flash_deals[1].card_rect,
                item_id: Some("item_aghanims_shard".into()),
                icon_confidence: 0.96,
                price: Some(1120),
                original_price: Some(1400),
                price_confidence: 0.96,
                has_discount: true,
            }],
            extra_life: Some(ShopExtraLifeObs {
                card_rect: demo_board_layout.extra_life.card_rect,
                price: Some(800),
                price_confidence: 0.96,
                current_lives: Some(2),
                max_lives: Some(3),
            }),
            reroll: Some(ShopRerollObs {
                button_rect: demo_board_layout.reroll_rect,
                free_rerolls: 1,
                paid_cost: None,
            }),
            visual_gold: Some(1206),
        };
        solve_shop_v2(&rpg_catalog, &rpg_tracker, &obs, 1206, 150)
    };

    // D2: ShopDecision
    {
        let st = RpgUiRenderState {
            catalog: &rpg_catalog,
            tracker: &rpg_tracker,
            phase: RpgPhaseView::ShopDecision,
            collapsed: false,
            popover: RpgPopover::None,
            drawer_section: ToolDrawerSection::ManualSouvenir,
            pinned_topmost: true,
            click_through: false,
            alt_temp_interactive: false,
            opacity_preset: OpacityPreset::Standard,
            gsi_connected: true,
            has_gsi_launch_opt: true,
            gsi_opt_copied: false,
            vision_ready: true,
            difficulty_tier: 5,
            unlocked_heroes: &unlocked,
            only_unlocked: true,
            chosen_allies: &[],
            shop_result: Some(&demo_shop_res),
            trio_summary: &[],
            status_toast: None,
            update_state: &UpdateState::Idle,
            hover_pos: None,
        };
        gfx.render_offscreen_png(
            &out_dir.join("rpg_v2_shop_decision.png"),
            RPG_SIDEBAR_W,
            RPG_SIDEBAR_H,
            dpi,
            |dc| {
                let _ = render_rpg_ui(dc, &gfx, &st);
            },
        )?;
    }

    // D3: TrioDecision
    let demo_trio = vec![
        RpgTrioSummaryRow {
            slot_idx: 0,
            zh_name: "强效散射橡果".into(),
            icon_id: rpg_catalog.catalog.souvenirs.first().map(|s| s.icon_id),
            badge_text: "推荐".into(),
            reason: "契合当前方案".into(),
            curse_note: Some("代价 · 减全属性".into()),
            rank: crate::core::rpg::shop_solver::TrioRank::Primary,
        },
        RpgTrioSummaryRow {
            slot_idx: 1,
            zh_name: "疾风迅步".into(),
            icon_id: rpg_catalog.catalog.souvenirs.get(1).map(|s| s.icon_id),
            badge_text: "可选".into(),
            reason: "稳定补充战力".into(),
            curse_note: Some("代价 · 减最大生命".into()),
            rank: crate::core::rpg::shop_solver::TrioRank::Secondary,
        },
        RpgTrioSummaryRow {
            slot_idx: 2,
            zh_name: "未识清纪念品".into(),
            icon_id: None,
            badge_text: "?".into(),
            reason: "未识清".into(),
            curse_note: None,
            rank: crate::core::rpg::shop_solver::TrioRank::Uncertain,
        },
    ];
    {
        let st = RpgUiRenderState {
            catalog: &rpg_catalog,
            tracker: &rpg_tracker,
            phase: RpgPhaseView::TrioDecision,
            collapsed: false,
            popover: RpgPopover::None,
            drawer_section: ToolDrawerSection::ManualSouvenir,
            pinned_topmost: true,
            click_through: false,
            alt_temp_interactive: false,
            opacity_preset: OpacityPreset::Standard,
            gsi_connected: true,
            has_gsi_launch_opt: true,
            gsi_opt_copied: false,
            vision_ready: true,
            difficulty_tier: 5,
            unlocked_heroes: &unlocked,
            only_unlocked: true,
            chosen_allies: &[],
            shop_result: None,
            trio_summary: &demo_trio,
            status_toast: None,
            update_state: &UpdateState::Idle,
            hover_pos: None,
        };
        gfx.render_offscreen_png(
            &out_dir.join("rpg_v2_trio.png"),
            RPG_SIDEBAR_W,
            RPG_SIDEBAR_H,
            dpi,
            |dc| {
                let _ = render_rpg_ui(dc, &gfx, &st);
            },
        )?;
    }

    // D4: CombatCompact Collapsed Capsule
    {
        let st = RpgUiRenderState {
            catalog: &rpg_catalog,
            tracker: &rpg_tracker,
            phase: RpgPhaseView::CombatCompact,
            collapsed: true,
            popover: RpgPopover::None,
            drawer_section: ToolDrawerSection::ManualSouvenir,
            pinned_topmost: true,
            click_through: false,
            alt_temp_interactive: false,
            opacity_preset: OpacityPreset::Standard,
            gsi_connected: true,
            has_gsi_launch_opt: true,
            gsi_opt_copied: false,
            vision_ready: true,
            difficulty_tier: 5,
            unlocked_heroes: &unlocked,
            only_unlocked: true,
            chosen_allies: &[],
            shop_result: None,
            trio_summary: &[],
            status_toast: None,
            update_state: &UpdateState::Idle,
            hover_pos: None,
        };
        gfx.render_offscreen_png(
            &out_dir.join("rpg_v2_combat_capsule.png"),
            COLLAPSED_W,
            COLLAPSED_H,
            dpi,
            |dc| {
                let _ = render_rpg_ui(dc, &gfx, &st);
            },
        )?;
    }

    // (E) Mode 2 In-Place Click-Through Overlay Badges Demo Capture (1280x720 synthetic dark shop canvas)
    {
        gfx.render_offscreen_png(
            &out_dir.join("rpg_v2_overlay_badges.png"),
            1280.0,
            720.0,
            96.0,
            |dc| {
                unsafe {
                    dc.Clear(Some(&rgba(11, 13, 16, 1.0)));
                }
                render_overlay_badges(dc, &gfx, &demo_shop_res.badges, None, 1.0, 1.0);
            },
        )?;
    }

    Ok(())
}

/// Pure headless WIC PNG -> RGB24 decoder (zero window creation, zero GUI).
fn decode_png_file_wic_rgb24(path: &std::path::Path) -> Result<(u32, u32, Vec<u8>), String> {
    use windows::Win32::Foundation::GENERIC_READ;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat24bppRGB, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("WIC factory: {e}"))?;
        let wide = to_wide_null(&path.to_string_lossy());
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .map_err(|e| format!("WIC decode {}: {e}", path.display()))?;
        let frame = decoder.GetFrame(0).map_err(|e| format!("WIC GetFrame: {e}"))?;
        let mut w = 0u32;
        let mut h = 0u32;
        frame
            .GetSize(&mut w, &mut h)
            .map_err(|e| format!("WIC GetSize: {e}"))?;

        let conv = factory
            .CreateFormatConverter()
            .map_err(|e| format!("WIC CreateFormatConverter: {e}"))?;
        conv.Initialize(
            &frame,
            &GUID_WICPixelFormat24bppRGB,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .map_err(|e| format!("WIC Convert: {e}"))?;

        let stride = w * 3;
        let mut rgb = vec![0u8; (stride as usize) * (h as usize)];
        conv.CopyPixels(std::ptr::null(), stride, &mut rgb)
            .map_err(|e| format!("WIC CopyPixels: {e}"))?;
        Ok((w, h, rgb))
    }
}

/// Pure headless Windows production vision pipeline self-test (`--self-test-vision <png...> [--out <json>]`).
/// Creates zero windows and exercises the exact production `OfflineOcr`, `scan_shop_board_v2`,
/// `scan_trio_popup_v2`, `scan_rpg_party_heroes`, and `detect_rpg_scene`.
fn run_headless_vision_self_test(args: &[String]) -> Result<(), String> {
    use crate::core::rpg::vision_layout::detect_rpg_scene;
    use std::time::Instant;

    let mut png_paths: Vec<PathBuf> = Vec::new();
    let mut out_path: Option<PathBuf> = None;
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == "--out" {
            if let Some(p) = args.get(i + 1) {
                out_path = Some(PathBuf::from(p));
                i += 2;
                continue;
            }
        }
        png_paths.push(PathBuf::from(&args[i]));
        i += 1;
    }

    let catalog = load_rpg_catalog();
    let matcher = RpgIconMatcher::from_atlas_and_catalog(
        crate::platform::EMBEDDED_RPG_ICONS_ATLAS,
        &catalog,
    )?;
    let hero_templates = build_hero_templates_from_atlas(crate::platform::EMBEDDED_PORTRAIT_ATLAS);
    let ocr = OfflineOcr::new();

    let mut reports = Vec::new();
    for path in &png_paths {
        let t0 = Instant::now();
        let (w, h, rgb) = decode_png_file_wic_rgb24(path)?;
        let scene = detect_rpg_scene(&rgb, w, h, &matcher);
        let party = scan_rpg_party_heroes(&rgb, w, h, &hero_templates, 0.50);

        let mut shop_json = serde_json::Value::Null;
        let mut trio_json = serde_json::Value::Null;

        match scene {
            RpgScreenScene::Shop(_) => {
                let board = scan_shop_board_v2(&rgb, w, h, &catalog, &matcher, &ocr);
                let cols_json: Vec<serde_json::Value> = board
                    .columns
                    .iter()
                    .map(|c| {
                        let comps: Vec<serde_json::Value> = c
                            .components
                            .iter()
                            .map(|comp| {
                                serde_json::json!({
                                    "row": comp.row_idx,
                                    "kind": format!("{:?}", comp.kind),
                                    "item_id": comp.item_id,
                                    "zh_name": comp.item_id.as_deref().and_then(|id| catalog.item(id)).map(|it| it.zh_name.as_str()),
                                    "price": comp.price,
                                    "base_price": comp.base_price,
                                    "is_owned": comp.is_owned,
                                    "has_discount": comp.has_discount,
                                    "affix_text": comp.affix_text,
                                })
                            })
                            .collect();
                        serde_json::json!({
                            "col": c.col_idx,
                            "item_id": c.item_id,
                            "zh_name": c.item_id.as_deref().and_then(|id| catalog.item(id)).map(|it| it.zh_name.as_str()),
                            "total_price": c.total_price,
                            "components": comps,
                        })
                    })
                    .collect();
                let deals_json: Vec<serde_json::Value> = board
                    .flash_deals
                    .iter()
                    .map(|d| {
                        serde_json::json!({
                            "deal": d.deal_idx,
                            "item_id": d.item_id,
                            "zh_name": d.item_id.as_deref().and_then(|id| catalog.item(id)).map(|it| it.zh_name.as_str()),
                            "price": d.price,
                            "original_price": d.original_price,
                            "has_discount": d.has_discount,
                        })
                    })
                    .collect();
                let aug_json = board.augment.as_ref().map(|a| {
                    serde_json::json!({
                        "positive_text": a.positive_text,
                        "curse_text": a.curse_text,
                        "price": a.price,
                        "rarity": a.rarity.map(|r| format!("{r:?}")),
                    })
                });
                let life_json = board.extra_life.as_ref().map(|l| l.price);
                let reroll_json = board.reroll.as_ref().map(|r| {
                    serde_json::json!({
                        "free_rerolls": r.free_rerolls,
                        "paid_cost": r.paid_cost,
                    })
                });
                shop_json = serde_json::json!({
                    "columns": cols_json,
                    "augment": aug_json,
                    "flash_deals": deals_json,
                    "extra_life_price": life_json,
                    "visual_gold": board.visual_gold,
                    "reroll": reroll_json,
                });
            }
            RpgScreenScene::TrioPopup => {
                let cards = scan_trio_popup_v2(&rgb, w, h, &catalog, &matcher, &ocr);
                trio_json = serde_json::Value::Array(
                    cards
                        .iter()
                        .map(|c| {
                            let zh_name = c.id.as_deref().and_then(|id| {
                                catalog
                                    .souvenir(id)
                                    .map(|s| s.zh_name.as_str())
                                    .or_else(|| catalog.affix(id).map(|a| a.zh_name.as_str()))
                            });
                            serde_json::json!({
                                "slot": c.slot_idx,
                                "kind": format!("{:?}", c.kind),
                                "id": c.id,
                                "zh_name": zh_name,
                                "confidence": c.confidence,
                                "curse_text": c.curse_text,
                            })
                        })
                        .collect(),
                );
            }
            RpgScreenScene::Combat => {}
        }

        reports.push(serde_json::json!({
            "file": path.file_name().and_then(|s| s.to_str()).unwrap_or(""),
            "width": w,
            "height": h,
            "elapsed_ms": t0.elapsed().as_millis(),
            "ocr_available": ocr.is_available(),
            "hero_templates": hero_templates.len(),
            "scene": format!("{scene:?}"),
            "party_heroes": party,
            "shop": shop_json,
            "trio": trio_json,
        }));
    }

    let output = serde_json::to_string_pretty(&reports).map_err(|e| e.to_string())?;
    if let Some(p) = out_path {
        std::fs::write(&p, &output).map_err(|e| format!("write {}: {e}", p.display()))?;
    }
    println!("{output}");
    Ok(())
}
