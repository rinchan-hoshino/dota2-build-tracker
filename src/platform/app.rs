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
    RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey, HOT_KEY_MODIFIERS,
    VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowRect, LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW,
    SendMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, TranslateMessage, CS_HREDRAW,
    CS_VREDRAW, HWND_NOTOPMOST, HWND_TOPMOST, ICON_BIG, ICON_SMALL, IDC_ARROW, IDI_APPLICATION,
    MSG, SM_CXSCREEN, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WM_APP, WM_CHAR, WM_COMMAND, WM_DESTROY, WM_DPICHANGED,
    WM_HOTKEY, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WM_SETICON, WNDCLASSW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::core::engine::{recommend, DraftReport};
use crate::core::gsi::{apply_gsi_snapshot, parse_gsi_payload, GamePhase, GsiSnapshot};
use crate::core::hotkey::HotkeySpec;
use crate::core::model::{
    AppMode, DraftAction, DraftMode, DraftState, HeroDb, MetaMatrix, Side, SlotTarget, SyncSource,
    UserPrefs,
};
use crate::core::rpg::catalog::{RpgCatalog, RpgCatalogDb};
use crate::core::rpg::shop_solver::{
    solve_shop, solve_trio, OverlayBadge, OverlayBadgeStyle, ShopAction, ShopDecision,
};
use crate::core::rpg::tracker::BuildTracker;
use crate::core::rpg::vision_layout::{shop_grid_layout, RpgScreenScene, ShopLayoutMode};
use crate::core::rpg::ModeRouter;
use crate::core::search::{search_heroes, SearchHit};
use crate::core::vision::RpgIconMatcher;
use crate::platform::capture::{
    spawn_rpg_vision_scanner, spawn_vision_scanner, RpgRescanSignal, RpgVisionUpdate, VisionUpdate,
    WM_APP_RPG_VISION_UPDATE, WM_APP_VISION_UPDATE,
};
use crate::platform::d2d::{point_in_rect, rgba, DCompTarget, GraphicsEngine};
use crate::platform::gsi_server::{spawn_gsi_server, WM_APP_GSI_UPDATE};
use crate::platform::overlay::{render_overlay_badges, OverlayWindow};
use crate::platform::single_instance::{SingleInstanceGuard, MAIN_CLASS_NAME, WM_APP_ACTIVATE};
use crate::platform::steam::{discover_and_setup_steam, SteamDiscovery};
use crate::platform::tray::{
    TrayIcon, CMD_TRAY_CLEAR_DRAFT, CMD_TRAY_QUIT, CMD_TRAY_REFRESH_META,
    CMD_TRAY_TOGGLE_COLLAPSE, CMD_TRAY_TOGGLE_SHOW, WM_APP_TRAY,
};
use crate::platform::ui::{
    render_ui, UiHitMap, UiRenderState, COLLAPSED_H, COLLAPSED_W, EXPANDED_H, EXPANDED_W,
};
use crate::platform::ui_rpg::{
    render_rpg_ui, ManualCategory, RpgHudForm, RpgPanelTab, RpgTrioSummaryRow, RpgUiHitMap,
    RpgUiRenderState, SHOP_STRIP_H, SHOP_STRIP_W,
};
use crate::platform::winhttp::{
    refresh_hero_stats_incremental, refresh_rpg_catalog_incremental, DEFAULT_RPG_CATALOG_URL,
};
use crate::platform::{
    load_hero_db, load_prefs, load_rpg_catalog, save_local_matrix, save_local_rpg_catalog,
    save_prefs, to_wide_null,
};

const HOTKEY_ID: i32 = 1;
const HOTKEY_RESCAN_ID: i32 = 2;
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
    dota_found: bool,
    vision_active: bool,
    status_toast: Option<String>,
    // Mode 2 (Dark Carnival Act II / RPG Guide) state
    mode_router: ModeRouter,
    rpg_catalog: Arc<RpgCatalogDb>,
    rpg_tracker: BuildTracker,
    rpg_hits: RpgUiHitMap,
    rpg_form: RpgHudForm,
    rpg_tab: RpgPanelTab,
    rpg_manual_cat: ManualCategory,
    rpg_only_unlocked: bool,
    rpg_chosen_allies: Vec<u16>,
    rpg_live_scene: RpgScreenScene,
    rpg_shop_decisions: Vec<ShopDecision>,
    rpg_shop_reroll: bool,
    rpg_trio_summary: Vec<RpgTrioSummaryRow>,
    rpg_cat_rx: Receiver<Result<RpgCatalog, String>>,
    rpg_cat_tx: mpsc::Sender<Result<RpgCatalog, String>>,
    rpg_vision_rx: Receiver<RpgVisionUpdate>,
    rpg_mode_flag: Arc<AtomicBool>,
    rpg_rescan_signal: Arc<RpgRescanSignal>,
    rpg_overlay: Option<OverlayWindow>,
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
            return match self.rpg_form {
                RpgHudForm::CollapsedCapsule => (COLLAPSED_W, COLLAPSED_H),
                RpgHudForm::ShopStrip => (SHOP_STRIP_W, SHOP_STRIP_H),
                RpgHudForm::Expanded => (EXPANDED_W, EXPANDED_H),
            };
        }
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
        self.target.begin_frame();
        if self.mode_router.current == AppMode::RpgGuide {
            let st = RpgUiRenderState {
                catalog: &self.rpg_catalog,
                tracker: &self.rpg_tracker,
                form: self.rpg_form,
                active_tab: self.rpg_tab,
                manual_cat: self.rpg_manual_cat,
                pinned_topmost: self.prefs.pinned_topmost,
                gsi_connected: self.gsi_connected,
                vision_ready: self.dota_found,
                difficulty_tier: self.prefs.rpg_difficulty_tier,
                unlocked_heroes: &self.prefs.rpg_unlocked_heroes,
                only_unlocked: self.rpg_only_unlocked,
                chosen_allies: &self.rpg_chosen_allies,
                live_scene: self.rpg_live_scene,
                shop_decisions: &self.rpg_shop_decisions,
                recommend_reroll: self.rpg_shop_reroll,
                trio_summary: &self.rpg_trio_summary,
                status_toast: self.status_toast.as_deref(),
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
            self.hits = render_ui(&self.target.dc, &self.gfx, &st);
        }
        self.target.end_frame(&self.gfx);
    }

    fn switch_app_mode(&mut self, mode: AppMode, manual: bool) {
        if manual {
            self.mode_router.set_manual(mode);
        } else {
            self.mode_router.current = mode;
        }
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
            self.rpg_form = match self.rpg_form {
                RpgHudForm::Expanded => RpgHudForm::CollapsedCapsule,
                RpgHudForm::CollapsedCapsule | RpgHudForm::ShopStrip => RpgHudForm::Expanded,
            };
            self.prefs.collapsed = self.rpg_form == RpgHudForm::CollapsedCapsule;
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

            // Auto expand during hero selection / strategy; auto collapse when game starts (Mode 1)
            if self.mode_router.current == AppMode::DraftBp {
                if in_hero_sel && !matches!(prev_phase, GamePhase::HeroSelection | GamePhase::StrategyTime) {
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
                self.rpg_shop_decisions.clear();
                self.rpg_shop_reroll = false;
                self.rpg_trio_summary.clear();
                continue;
            }

            self.dota_found = true;
            self.rpg_live_scene = upd.scene;

            match upd.scene {
                RpgScreenScene::Combat => {
                    if let Some(ref mut ov) = self.rpg_overlay {
                        ov.clear_and_hide(&self.gfx);
                    }
                    self.rpg_shop_decisions.clear();
                    self.rpg_shop_reroll = false;
                    self.rpg_trio_summary.clear();
                }
                RpgScreenScene::Shop(_) => {
                    self.rpg_trio_summary.clear();
                    let res = solve_shop(
                        &self.rpg_catalog,
                        &self.rpg_tracker,
                        &upd.shop_cards,
                        self.rpg_tracker.gold,
                        self.rpg_catalog.catalog.reroll_base_cost,
                    );
                    self.rpg_shop_decisions = res.decisions;
                    self.rpg_shop_reroll = res.recommend_reroll;
                    let reroll_hint = if res.recommend_reroll {
                        upd.reroll_rect
                    } else {
                        None
                    };
                    if let Some(ref mut ov) = self.rpg_overlay {
                        ov.update(
                            &self.gfx,
                            upd.client_origin.0,
                            upd.client_origin.1,
                            upd.client_size.0,
                            upd.client_size.1,
                            &res.badges,
                            reroll_hint,
                        );
                    }
                }
                RpgScreenScene::TrioPopup => {
                    self.rpg_shop_decisions.clear();
                    self.rpg_shop_reroll = false;
                    let decisions = solve_trio(&self.rpg_catalog, &self.rpg_tracker, &upd.trio_cards);
                    self.rpg_trio_summary = decisions
                        .iter()
                        .map(|d| {
                            let zh_name = upd
                                .trio_cards
                                .iter()
                                .find(|c| c.slot_idx == d.slot_idx)
                                .and_then(|c| c.id.as_deref())
                                .and_then(|id| {
                                    self.rpg_catalog
                                        .souvenir(id)
                                        .map(|s| s.zh_name.clone())
                                        .or_else(|| {
                                            self.rpg_catalog.affix(id).map(|a| a.zh_name.clone())
                                        })
                                })
                                .unwrap_or_else(|| "未识清".into());
                            RpgTrioSummaryRow {
                                slot_idx: d.slot_idx,
                                zh_name,
                                badge_text: d.badge_text.clone(),
                                reason: d.reason.clone(),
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
                            app.status_toast = Some("已重扫".into());
                            app.render();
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
                    if app.mode_router.current == AppMode::RpgGuide {
                        let rh = app.rpg_hits.clone();
                        if point_in_rect(dx, dy, rh.drag_bar) {
                            let mut pt = POINT::default();
                            let mut wr = RECT::default();
                            let _ = GetCursorPos(&mut pt);
                            let _ = GetWindowRect(app.hwnd, &mut wr);
                            app.dragging = true;
                            app.drag_offset = (pt.x - wr.left, pt.y - wr.top);
                            let _ = SetCapture(app.hwnd);
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_app_bp) {
                            app.switch_app_mode(AppMode::DraftBp, true);
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_collapse) {
                            app.toggle_collapse();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_close) {
                            app.toggle_visible();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_pin) {
                            app.prefs.pinned_topmost = !app.prefs.pinned_topmost;
                            app.apply_window_size();
                            save_prefs(&app.prefs);
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_clear) {
                            app.rpg_tracker.reset();
                            app.rpg_chosen_allies.clear();
                            app.rpg_shop_decisions.clear();
                            app.mode_router.reset_manual_lock();
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_toggle_pin_route) {
                            app.rpg_tracker.toggle_pin(&app.rpg_catalog);
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_cycle_route) {
                            app.rpg_tracker.cycle_archetype(&app.rpg_catalog);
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
                        if point_in_rect(dx, dy, rh.tabs[0]) {
                            app.rpg_tab = RpgPanelTab::BuildRoute;
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.tabs[1]) {
                            app.rpg_tab = RpgPanelTab::ManualEntry;
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.tabs[2]) {
                            app.rpg_tab = RpgPanelTab::HeroPick;
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_manual_cat_souv) {
                            app.rpg_manual_cat = ManualCategory::Souvenir;
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_manual_cat_affix) {
                            app.rpg_manual_cat = ManualCategory::Affix;
                            app.render();
                            return;
                        }
                        for (r, id, cat) in &rh.manual_items {
                            if point_in_rect(dx, dy, *r) {
                                match cat {
                                    ManualCategory::Souvenir => {
                                        if app.rpg_tracker.owned_souvenirs.contains(id) {
                                            app.rpg_tracker.manual_remove_souvenir(id, &app.rpg_catalog);
                                        } else {
                                            app.rpg_tracker.manual_add_souvenir(id, &app.rpg_catalog);
                                        }
                                    }
                                    ManualCategory::Affix => {
                                        if app.rpg_tracker.owned_affixes.contains(id) {
                                            app.rpg_tracker.manual_remove_affix(id, &app.rpg_catalog);
                                        } else {
                                            app.rpg_tracker.manual_add_affix(id, &app.rpg_catalog);
                                        }
                                    }
                                }
                                app.render();
                                return;
                            }
                        }
                        if point_in_rect(dx, dy, rh.btn_only_unlocked) {
                            app.rpg_only_unlocked = !app.rpg_only_unlocked;
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_difficulty_toggle) {
                            app.prefs.rpg_difficulty_tier = if app.prefs.rpg_difficulty_tier >= 5 { 4 } else { 5 };
                            save_prefs(&app.prefs);
                            app.render();
                            return;
                        }
                        for &(r, hid) in &rh.unlocked_hero_cells {
                            if point_in_rect(dx, dy, r) {
                                if !app.prefs.rpg_unlocked_heroes.remove(&hid) {
                                    app.prefs.rpg_unlocked_heroes.insert(hid);
                                }
                                save_prefs(&app.prefs);
                                app.render();
                                return;
                            }
                        }
                        for &(r, hid) in &rh.pick_rec_rows {
                            if point_in_rect(dx, dy, r) {
                                app.rpg_tracker.set_hero(hid, &app.rpg_catalog);
                                app.rpg_tab = RpgPanelTab::BuildRoute;
                                app.render();
                                return;
                            }
                        }
                        if point_in_rect(dx, dy, rh.btn_rescan) {
                            app.rpg_tracker.evaluate(&app.rpg_catalog);
                            app.rpg_rescan_signal.trigger();
                            app.status_toast = Some("已重扫".into());
                            app.render();
                            return;
                        }
                        if point_in_rect(dx, dy, rh.btn_refresh_rpg) {
                            app.trigger_rpg_catalog_refresh();
                            return;
                        }
                        return;
                    }

                    let h = app.hits.clone();
                    if point_in_rect(dx, dy, h.btn_app_rpg) {
                        app.switch_app_mode(AppMode::RpgGuide, true);
                        return;
                    }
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

                    if point_in_rect(dx, dy, h.btn_close) {
                        app.toggle_visible();
                        return;
                    }
                    if point_in_rect(dx, dy, h.btn_mode) {
                        app.draft.mode = match app.draft.mode {
                            DraftMode::AllPick => DraftMode::CaptainsMode,
                            DraftMode::CaptainsMode => DraftMode::AllPick,
                        };
                        app.recompute();
                        app.render();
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
                        app.close_popover();
                        app.recompute();
                        app.render();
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
    let (w_dip, h_dip) = if prefs.collapsed {
        (COLLAPSED_W, COLLAPSED_H)
    } else {
        (EXPANDED_W, EXPANDED_H)
    };
    let (hwnd, target) = create_main_window(&gfx, init_x, init_y, w_dip, h_dip, prefs.pinned_topmost)?;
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

    let (gsi_tx, gsi_rx) = mpsc::channel();
    spawn_gsi_server(hwnd.0 as isize, db.clone(), gsi_tx);

    let hero_selection_flag = Arc::new(AtomicBool::new(false));
    let (vis_tx, vision_rx) = mpsc::channel();
    spawn_vision_scanner(
        hwnd.0 as isize,
        Arc::new(Vec::new()),
        hero_selection_flag.clone(),
        vis_tx,
    );

    let (meta_tx, meta_rx) = mpsc::channel();
    let (rpg_cat_tx, rpg_cat_rx) = mpsc::channel();
    let (rpg_vis_tx, rpg_vision_rx) = mpsc::channel();
    let rpg_mode_flag = Arc::new(AtomicBool::new(false));
    let rpg_rescan_signal = Arc::new(RpgRescanSignal::new());

    if let Ok(matcher) = RpgIconMatcher::from_atlas_and_catalog(
        crate::platform::EMBEDDED_RPG_ICONS_ATLAS,
        &rpg_catalog,
    ) {
        spawn_rpg_vision_scanner(
            hwnd.0 as isize,
            rpg_catalog.clone(),
            Arc::new(matcher),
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
        dota_found: false,
        vision_active: false,
        status_toast: None,
        mode_router: ModeRouter::default(),
        rpg_catalog,
        rpg_tracker: BuildTracker::new(),
        rpg_hits: RpgUiHitMap::default(),
        rpg_form: RpgHudForm::Expanded,
        rpg_tab: RpgPanelTab::BuildRoute,
        rpg_manual_cat: ManualCategory::Souvenir,
        rpg_only_unlocked: true,
        rpg_chosen_allies: Vec::new(),
        rpg_live_scene: RpgScreenScene::Combat,
        rpg_shop_decisions: Vec::new(),
        rpg_shop_reroll: false,
        rpg_trio_summary: Vec::new(),
        rpg_cat_rx,
        rpg_cat_tx,
        rpg_vision_rx,
        rpg_mode_flag,
        rpg_rescan_signal,
        rpg_overlay,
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
            active_slot: None,
            search_active: false,
            search_query: "",
            ime_comp: "",
            search_hits: &[],
            selected_hit_idx: 0,
            gsi_connected: true,
            gsi_phase: GamePhase::HeroSelection,
            has_gsi_launch_opt: true,
            dota_found: steam.dota_path.is_some(),
            vision_active: false,
            status_toast: None,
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
            active_slot: None,
            search_active: false,
            search_query: "",
            ime_comp: "",
            search_hits: &[],
            selected_hit_idx: 0,
            gsi_connected: true,
            gsi_phase: GamePhase::HeroSelection,
            has_gsi_launch_opt: true,
            dota_found: true,
            vision_active: true,
            status_toast: None,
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
            active_slot: None,
            search_active: false,
            search_query: "",
            ime_comp: "",
            search_hits: &[],
            selected_hit_idx: 0,
            gsi_connected: true,
            gsi_phase: GamePhase::HeroSelection,
            has_gsi_launch_opt: true,
            dota_found: true,
            vision_active: false,
            status_toast: None,
            hover_pos: None,
        };
        gfx.render_offscreen_png(&out_dir.join("collapsed_pill.png"), COLLAPSED_W, COLLAPSED_H, dpi, |dc| {
            let _ = render_ui(dc, &gfx, &st);
        })?;
    }

    // (D) Mode 2 RPG Verification Renders (Expanded, Shop Strip, Collapsed Capsule)
    let rpg_catalog = load_rpg_catalog();
    let mut rpg_tracker = BuildTracker::new();
    let demo_hero_id = rpg_catalog
        .catalog
        .heroes
        .first()
        .map(|h| h.hero_id)
        .unwrap_or(104);
    rpg_tracker.set_hero(demo_hero_id, &rpg_catalog);
    rpg_tracker.set_round(7);
    rpg_tracker.gold = 1280;
    rpg_tracker.toggle_pin(&rpg_catalog);

    let demo_decisions = vec![
        ShopDecision {
            slot_idx: 0,
            action: ShopAction::FinishNow,
            badge_text: "合!".into(),
            reason: "即合古董".into(),
            target_item_id: None,
        },
        ShopDecision {
            slot_idx: 1,
            action: ShopAction::BuyOrder(1),
            badge_text: "买 1".into(),
            reason: "核心增伤".into(),
            target_item_id: None,
        },
    ];
    let unlocked: std::collections::HashSet<u16> = rpg_catalog
        .catalog
        .heroes
        .iter()
        .filter(|h| h.default_unlocked)
        .map(|h| h.hero_id)
        .collect();

    {
        let st = RpgUiRenderState {
            catalog: &rpg_catalog,
            tracker: &rpg_tracker,
            form: RpgHudForm::Expanded,
            active_tab: RpgPanelTab::BuildRoute,
            manual_cat: ManualCategory::Souvenir,
            pinned_topmost: true,
            gsi_connected: true,
            vision_ready: true,
            difficulty_tier: 5,
            unlocked_heroes: &unlocked,
            only_unlocked: true,
            chosen_allies: &[],
            live_scene: RpgScreenScene::Shop(ShopLayoutMode::Cols4),
            shop_decisions: &demo_decisions,
            recommend_reroll: false,
            trio_summary: &[],
            status_toast: None,
            hover_pos: None,
        };
        gfx.render_offscreen_png(&out_dir.join("rpg_expanded.png"), EXPANDED_W, EXPANDED_H, dpi, |dc| {
            let _ = render_rpg_ui(dc, &gfx, &st);
        })?;
    }
    {
        let st = RpgUiRenderState {
            catalog: &rpg_catalog,
            tracker: &rpg_tracker,
            form: RpgHudForm::ShopStrip,
            active_tab: RpgPanelTab::BuildRoute,
            manual_cat: ManualCategory::Souvenir,
            pinned_topmost: true,
            gsi_connected: true,
            vision_ready: true,
            difficulty_tier: 5,
            unlocked_heroes: &unlocked,
            only_unlocked: true,
            chosen_allies: &[],
            live_scene: RpgScreenScene::Shop(ShopLayoutMode::Cols4),
            shop_decisions: &demo_decisions,
            recommend_reroll: false,
            trio_summary: &[],
            status_toast: None,
            hover_pos: None,
        };
        gfx.render_offscreen_png(&out_dir.join("rpg_shop_strip.png"), SHOP_STRIP_W, SHOP_STRIP_H, dpi, |dc| {
            let _ = render_rpg_ui(dc, &gfx, &st);
        })?;
    }
    {
        let st = RpgUiRenderState {
            catalog: &rpg_catalog,
            tracker: &rpg_tracker,
            form: RpgHudForm::CollapsedCapsule,
            active_tab: RpgPanelTab::BuildRoute,
            manual_cat: ManualCategory::Souvenir,
            pinned_topmost: true,
            gsi_connected: true,
            vision_ready: true,
            difficulty_tier: 5,
            unlocked_heroes: &unlocked,
            only_unlocked: true,
            chosen_allies: &[],
            live_scene: RpgScreenScene::Shop(ShopLayoutMode::Cols4),
            shop_decisions: &demo_decisions,
            recommend_reroll: false,
            trio_summary: &[],
            status_toast: None,
            hover_pos: None,
        };
        gfx.render_offscreen_png(&out_dir.join("rpg_collapsed.png"), COLLAPSED_W, COLLAPSED_H, dpi, |dc| {
            let _ = render_rpg_ui(dc, &gfx, &st);
        })?;
    }
    // (E) Mode 2 In-Place Click-Through Overlay Badges Demo Capture (1280x720 synthetic dark shop canvas)
    {
        let layout = shop_grid_layout(1280, 720, ShopLayoutMode::Cols4);
        let demo_badges = vec![
            OverlayBadge {
                rect: layout.slots[0].card_rect,
                highlight_card: true,
                style: OverlayBadgeStyle::EmeraldFinish,
                action_label: "合!".into(),
                short_reason: "即合古董".into(),
            },
            OverlayBadge {
                rect: layout.slots[1].card_rect,
                highlight_card: false,
                style: OverlayBadgeStyle::BronzePrimary,
                action_label: "买 1".into(),
                short_reason: "核心增伤".into(),
            },
            OverlayBadge {
                rect: layout.slots[2].card_rect,
                highlight_card: false,
                style: OverlayBadgeStyle::BronzePrimary,
                action_label: "买 2".into(),
                short_reason: "古董配件".into(),
            },
            OverlayBadge {
                rect: layout.slots[3].card_rect,
                highlight_card: false,
                style: OverlayBadgeStyle::BronzeLock,
                action_label: "锁 -350g".into(),
                short_reason: "先锁差钱".into(),
            },
            OverlayBadge {
                rect: layout.slots[6].card_rect,
                highlight_card: false,
                style: OverlayBadgeStyle::IronUncertain,
                action_label: "?".into(),
                short_reason: "未识清".into(),
            },
        ];
        gfx.render_offscreen_png(&out_dir.join("rpg_overlay_badges.png"), 1280.0, 720.0, 96.0, |dc| {
            unsafe {
                dc.Clear(Some(&rgba(11, 13, 16, 1.0)));
            }
            render_overlay_badges(dc, &gfx, &demo_badges, Some(layout.reroll_rect), 1.0, 1.0);
        })?;
    }

    Ok(())
}
