use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, ScreenToClient, ValidateRect, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::Ime::{
    ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow, CFS_POINT,
    COMPOSITIONFORM, GCS_COMPSTR, GCS_RESULTSTR,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, UnregisterHotKey,
    HOT_KEY_MODIFIERS, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
    GetMessageW, GetSystemMetrics, GetWindowLongW, GetWindowRect, KillTimer, LoadCursorW,
    LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowLongW, SetWindowPos, ShowWindow, TranslateMessage,
    CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, HTCLIENT, HTTRANSPARENT, HWND_NOTOPMOST, HWND_TOP,
    HWND_TOPMOST, ICON_BIG, ICON_SMALL, IDC_ARROW, IDC_HAND, IDI_APPLICATION, MA_NOACTIVATE, MSG,
    SM_CXSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, WM_APP, WM_CANCELMODE,
    WM_CAPTURECHANGED, WM_CHAR, WM_DESTROY, WM_DPICHANGED, WM_HOTKEY, WM_IME_COMPOSITION,
    WM_IME_ENDCOMPOSITION, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE, WM_NCHITTEST, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SETICON, WM_TIMER, WM_WINDOWPOSCHANGED, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::core::engine::{recommend, recommend_i18n, DraftReport};
use crate::core::gsi::{apply_gsi_snapshot, parse_gsi_payload, GamePhase, GsiSnapshot};
use crate::core::hotkey::HotkeySpec;
use crate::core::i18n::Language;
use crate::core::midway::data::MidwayDb;
use crate::core::midway::models_sync::ModelSyncStatus;
use crate::core::midway::mom_engine::MidwayCaptureCtx;
use crate::core::midway::ocr_nn::resolve_models_dir;
use crate::core::midway::{search_midway_heroes, MidwaySession};
use crate::core::model::{
    AppMode, DraftAction, DraftMode, DraftState, HeroDb, MetaMatrix, OpacityPreset, Side,
    SlotTarget, SyncSource, UserPrefs,
};
use crate::core::search::{search_heroes, SearchHit};
use crate::core::ui_nav::{
    AboutModalAction, AboutModalLayout, ButtonPressMachine, ClickThroughPressMachine,
    CollapsedStripLayout,
    CombatCollapseController, CtFloatingButton, CursorKind, HitTarget, ScrollbarDragState,
    SettingsPopoverAction, SettingsPopoverLayout, TopBarAction, TopBarLayout, WindowShellState,
    GSI_LAUNCH_OPTION,
};
use crate::core::updater::{UpdateState, REPO_URL};
use crate::core::vision::build_hero_templates_from_atlas;
use crate::platform::capture::{
    spawn_midway_vision_scanner, spawn_vision_scanner, MidwayVisionUpdate, VisionUpdate,
    WM_APP_MIDWAY_VISION, WM_APP_VISION_UPDATE,
};
use crate::platform::d2d::{point_in_rect, ClickThroughBtnRenderer, DCompTarget, GraphicsEngine};
use crate::platform::gsi_server::{spawn_gsi_server, WM_APP_GSI_UPDATE};
use crate::platform::midway_overlay::MidwayOverlayWindow;
use crate::platform::midway_ui::{render_midway_ui, MidwayRenderState, MidwayUiHitMap};
use crate::platform::single_instance::{
    wait_for_old_process_if_requested, SingleInstanceGuard, MAIN_CLASS_NAME, WM_APP_ACTIVATE,
};
use crate::platform::steam::{discover_and_setup_steam, SteamDiscovery};
use crate::platform::ui::{
    render_ui, UiHitMap, UiRenderState, COLLAPSED_H, COLLAPSED_W, EXPANDED_H, EXPANDED_W,
};
use crate::platform::updater::{
    apply_staged_update_and_relaunch, cleanup_update_artifacts, spawn_update_check,
    spawn_update_download, UpdateEvent, WM_APP_UPDATE_EVENT,
};
use crate::platform::winhttp::refresh_hero_stats_incremental;
use crate::platform::{
    copy_text_to_clipboard, load_hero_db, load_midway_db, load_prefs, open_url_in_browser,
    save_local_matrix, save_prefs, to_wide_null,
};

const HOTKEY_ID: i32 = 1;
const TIMER_COPY_FEEDBACK_ID: usize = 102;
const TIMER_COPY_FEEDBACK_MS: u32 = 2_000;
const WM_APP_META_REFRESHED: u32 = WM_APP + 112;
const WM_APP_REAPPLY_DPI: u32 = WM_APP + 113;
const WM_MOUSELEAVE: u32 = 0x02A3;
const CT_BTN_CLASS_NAME: &str = "FulcrumClickThroughBtnClass";

thread_local! {
    static PENDING_DPI_REAPPLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct AppState {
    gfx: GraphicsEngine,
    hwnd: HWND,
    target: DCompTarget,
    ct_btn_hwnd: HWND,
    ct_btn_renderer: ClickThroughBtnRenderer,
    ct_btn_size: (u32, u32),
    ct_btn_dpi: f32,
    ct_btn_hovered_btn: Option<CtFloatingButton>,
    ct_btn_tracking_leave: bool,
    main_tracking_leave: bool,
    ct_press: ClickThroughPressMachine,
    btn_press: ButtonPressMachine,
    settings_open: bool,
    about_open: bool,
    combat_collapse: CombatCollapseController,
    scrollbar_drag: ScrollbarDragState,
    model_sync_status: ModelSyncStatus,
    db: Arc<HeroDb>,
    prefs: UserPrefs,
    shell: WindowShellState,
    draft: DraftState,
    report: DraftReport,
    hits: UiHitMap,
    active_slot: Option<SlotTarget>,
    search_query: String,
    ime_comp: String,
    search_hits: Vec<SearchHit>,
    selected_hit_idx: usize,
    hover_pos: Option<(f32, f32)>,
    drag_offset: (i32, i32),
    steam: SteamDiscovery,
    gsi_rx: Receiver<GsiSnapshot>,
    vision_rx: Receiver<VisionUpdate>,
    hero_selection_flag: Arc<AtomicBool>,
    bp_capture_suppressed: Arc<AtomicBool>,
    meta_rx: Receiver<Result<MetaMatrix, String>>,
    meta_tx: mpsc::Sender<Result<MetaMatrix, String>>,
    gsi_connected: bool,
    gsi_phase: GamePhase,
    gsi_opt_copied: bool,
    dota_found: bool,
    vision_active: bool,
    status_toast: Option<String>,
    single_instance: Option<SingleInstanceGuard>,
    update_state: UpdateState,
    update_rx: Receiver<UpdateEvent>,
    update_tx: mpsc::Sender<UpdateEvent>,
    // Mode 2 (Midway of Madness) dual-window runtime state
    app_mode: AppMode,
    current_match_id: Option<String>,
    manual_mode_pinned: bool,
    started_at: Instant,
    midway_db: Arc<MidwayDb>,
    midway_session: MidwaySession,
    midway_hits: MidwayUiHitMap,
    midway_scroll_y: f32,
    midway_hero_picker_open: bool,
    midway_hero_query: String,
    midway_overlay: Option<MidwayOverlayWindow>,
    midway_active_flag: Arc<AtomicBool>,
    midway_shared_ctx: Arc<Mutex<MidwayCaptureCtx>>,
    midway_vision_rx: Receiver<MidwayVisionUpdate>,
    dota_client_rect: Option<(i32, i32, u32, u32)>,
    dota_foreground: bool,
}

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

impl AppState {
    fn sync_prefs_from_shell(&mut self) {
        self.prefs.collapsed = self.shell.collapsed;
        self.prefs.click_through = self.shell.click_through;
        self.prefs.pinned_topmost = self.shell.pinned_topmost;
        self.prefs.opacity_preset = self.shell.opacity_preset;
        self.prefs.combat_auto_collapse = self.combat_collapse.auto_collapse_enabled;
        self.prefs.midway_stars = self.midway_session.stars_by_bucket.clone();
        self.prefs.midway_early_fill = self.midway_session.early_fill_enabled;
    }

    fn set_app_mode(&mut self, mode: AppMode, manual: bool) {
        if manual {
            self.manual_mode_pinned = true;
        }
        if self.app_mode == mode {
            return;
        }
        self.app_mode = mode;
        self.close_popover();
        self.midway_active_flag
            .store(mode == AppMode::Midway, Ordering::Relaxed);
        if self.shell.collapsed {
            self.apply_window_size();
            self.sync_click_through_windows();
        }
        self.sync_midway_overlay();
        self.render();
    }

    fn lang(&self) -> crate::core::i18n::Language {
        self.prefs.resolved_language()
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

    fn now_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    fn recompute(&mut self) {
        self.report = recommend_i18n(
            &self.db,
            &self.draft,
            &self.prefs.comfort_heroes,
            5,
            self.lang(),
        );
        if self.shell.search_active {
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

    fn current_collapsed_strip(&self) -> CollapsedStripLayout {
        if self.app_mode == AppMode::Midway {
            let guide = self.midway_session.active_guide_zh(&self.midway_db);
            if !guide.trim().is_empty() {
                return CollapsedStripLayout::midway_with_guide(guide);
            }
        }
        CollapsedStripLayout::standard()
    }

    fn current_dip_size(&self) -> (f32, f32) {
        if self.shell.collapsed {
            let strip = self.current_collapsed_strip();
            (strip.width, strip.height)
        } else {
            (EXPANDED_W, EXPANDED_H)
        }
    }

    fn apply_window_size(&mut self) {
        self.apply_window_size_anchored(self.shell.collapsed);
    }

    /// Resize the main window; when transitioning between expanded (`460×600`) and collapsed (`184×32`),
    /// keep the top-right corner anchored in place and clamped to the active monitor work area.
    fn apply_window_size_anchored(&mut self, prev_collapsed: bool) {
        let dpi = self.dpi();
        let scale = dpi / 96.0;
        let (dw, dh) = self.current_dip_size();
        let w = (dw * scale).round() as i32;
        let h = (dh * scale).round() as i32;
        unsafe {
            let z = if self.shell.pinned_topmost {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            };
            if prev_collapsed != self.shell.collapsed {
                let mut wr = RECT::default();
                if GetWindowRect(self.hwnd, &mut wr).is_ok() {
                    let mut nx = wr.right - w;
                    let mut ny = wr.top;
                    let mon = MonitorFromPoint(
                        POINT {
                            x: wr.right - 1,
                            y: wr.top + 1,
                        },
                        MONITOR_DEFAULTTONEAREST,
                    );
                    let mut mi = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(mon, &mut mi).as_bool() {
                        let work = mi.rcWork;
                        nx = nx.clamp(work.left, (work.right - w).max(work.left));
                        ny = ny.clamp(work.top, (work.bottom - h).max(work.top));
                    }
                    let _ = SetWindowPos(
                        self.hwnd,
                        z,
                        nx,
                        ny,
                        w,
                        h,
                        SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    );
                    self.prefs.window_x = Some(nx);
                    self.prefs.window_y = Some(ny);
                } else {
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
            } else {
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
        }
        let _ = self.target.resize(w as u32, h as u32, dpi);
    }

    fn render(&mut self) {
        self.target.begin_frame();
        match self.app_mode {
            AppMode::DraftBp => {
                let st = UiRenderState {
                    db: &self.db,
                    draft: &self.draft,
                    report: &self.report,
                    lang: self.lang(),
                    lang_pref: self.prefs.language,
                    collapsed: self.shell.collapsed,
                    pinned_topmost: self.shell.pinned_topmost,
                    click_through: self.shell.click_through,
                    settings_open: self.settings_open,
                    about_open: self.about_open,
                    combat_auto_collapse: self.combat_collapse.auto_collapse_enabled,
                    opacity_preset: self.shell.opacity_preset,
                    active_slot: self.active_slot,
                    search_active: self.shell.search_active,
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
                crate::platform::ui_chrome::set_pointer_pressed(
                    self.btn_press.visual_pressed().is_some(),
                );
                self.hits = render_ui(&self.target.dc, &self.gfx, &st);
                crate::platform::ui_chrome::set_pointer_pressed(false);
            }
            AppMode::Midway => {
                let st = MidwayRenderState {
                    hero_db: &self.db,
                    db: &self.midway_db,
                    session: &self.midway_session,
                    lang: self.lang(),
                    lang_pref: self.prefs.language,
                    collapsed: self.shell.collapsed,
                    pinned_topmost: self.shell.pinned_topmost,
                    click_through: self.shell.click_through,
                    settings_open: self.settings_open,
                    about_open: self.about_open,
                    combat_auto_collapse: self.combat_collapse.auto_collapse_enabled,
                    model_sync_status: self.model_sync_status,
                    opacity_preset: self.shell.opacity_preset,
                    gsi_connected: self.gsi_connected,
                    hero_picker_open: self.midway_hero_picker_open,
                    hero_picker_query: &self.midway_hero_query,
                    ime_comp: &self.ime_comp,
                    scroll_y: self.midway_scroll_y,
                    scrollbar_drag: self.scrollbar_drag,
                    update_state: &self.update_state,
                    hover_pos: self.hover_pos,
                };
                crate::platform::ui_chrome::set_pointer_pressed(
                    self.btn_press.visual_pressed().is_some(),
                );
                self.midway_hits = render_midway_ui(&self.target.dc, &self.gfx, &st);
                crate::platform::ui_chrome::set_pointer_pressed(false);
                self.midway_scroll_y = self.midway_scroll_y.clamp(0.0, self.midway_hits.max_scroll);
            }
        }
        self.target.end_frame(&self.gfx);
    }

    fn render_ct_btn(&self) {
        let scale = self.dpi() / 96.0;
        let pressed = self.ct_press.ct_floating_pressed.is_some()
            && self.ct_btn_hovered_btn == self.ct_press.ct_floating_pressed;
        crate::platform::ui_chrome::set_pointer_pressed(pressed);
        self.ct_btn_renderer.render(
            &self.gfx,
            scale,
            self.lang(),
            self.shell.collapsed,
            self.ct_btn_hovered_btn,
        );
        crate::platform::ui_chrome::set_pointer_pressed(false);
    }

    /// Unified hit-target resolver for cursor (`IDC_HAND` vs `IDC_ARROW`) across Mode 1 & Mode 2.
    /// Enforces `ux.click_through_blocks_expand`: while click-through is ON, `main_hwnd` is 100%
    /// pass-through and returns `None` everywhere (only `ct_btn_hwnd` hosts `FloatingClickThrough`).
    fn hit_target_at(&self, dx: f32, dy: f32) -> Option<HitTarget> {
        if self.shell.effective_click_through() {
            return None;
        }
        if self.about_open {
            let about = AboutModalLayout::centered();
            return about.hit_test(dx, dy).map(|a| a.hit_target());
        }
        if self.settings_open {
            let pop = SettingsPopoverLayout::anchored();
            if let Some(act) = pop.hit_test(dx, dy) {
                return Some(act.hit_target());
            }
            if pop.bounds.contains(dx, dy) {
                return None;
            }
        }

        match self.app_mode {
            AppMode::Midway => {
                if self.shell.collapsed {
                    return self
                        .current_collapsed_strip()
                        .hit_test(dx, dy)
                        .and_then(|a| a.hit_target());
                }
                if let Some(act) = self.midway_hits.top_bar.hit_test(dx, dy) {
                    return act.hit_target();
                }
                if self.settings_open {
                    return None;
                }
                if point_in_rect(dx, dy, self.midway_hits.hero_selector_rect) {
                    return Some(HitTarget::MidwayHeroSelector);
                }
                if self.midway_hero_picker_open {
                    for (r, _) in &self.midway_hits.hero_picker_cells {
                        if point_in_rect(dx, dy, *r) {
                            return Some(HitTarget::MidwayHeroPickerCell);
                        }
                    }
                    return None;
                }
                if point_in_rect(dx, dy, self.midway_hits.btn_back_to_picks) {
                    return Some(HitTarget::MidwayBackToPicks);
                }
                for (r, id) in &self.midway_hits.archetype_btns {
                    if point_in_rect(dx, dy, *r) {
                        let is_agh = self
                            .midway_session
                            .visible_archetypes
                            .iter()
                            .any(|c| c.id == *id && c.is_aghanim);
                        return Some(if is_agh {
                            HitTarget::MidwayAghanimCapsule
                        } else {
                            HitTarget::MidwayArchetypeSegment
                        });
                    }
                }
                if let Some(r) = self.midway_hits.switch_hint_dismiss_rect {
                    if point_in_rect(dx, dy, r) {
                        return Some(HitTarget::MidwaySwitchHintDismiss);
                    }
                }
                if let Some(r) = self.midway_hits.switch_hint_accept_rect {
                    if point_in_rect(dx, dy, r) {
                        return Some(HitTarget::MidwaySwitchHintAccept);
                    }
                }
                if self.midway_hits.scrollbar.visible
                    && self.midway_hits.scrollbar.track_hit_rect.contains(dx, dy)
                {
                    return Some(HitTarget::MidwayScrollbar);
                }
                for (r, _) in &self.midway_hits.hero_pick_cards {
                    if point_in_rect(dx, dy, *r) {
                        return Some(HitTarget::MidwayHeroPickCard);
                    }
                }
                for (r, _) in &self.midway_hits.kit_star_btns {
                    if point_in_rect(dx, dy, *r) {
                        return Some(HitTarget::MidwayKitWholeStar);
                    }
                }
                for (r, _) in &self.midway_hits.kit_expand_btns {
                    if point_in_rect(dx, dy, *r) {
                        return Some(HitTarget::MidwayKitCardExpand);
                    }
                }
                for (r, _) in &self.midway_hits.direct_star_btns {
                    if point_in_rect(dx, dy, *r) {
                        return Some(HitTarget::MidwayKitItemSlot);
                    }
                }
                for (r, _) in &self.midway_hits.direct_variant_btns {
                    if point_in_rect(dx, dy, *r) {
                        return Some(HitTarget::MidwayRecipeVariantButton);
                    }
                }
                if point_in_rect(dx, dy, self.midway_hits.btn_toggle_other) {
                    return Some(HitTarget::MidwayOtherFoldBar);
                }
                for (r, _) in &self.midway_hits.other_cat_btns {
                    if point_in_rect(dx, dy, *r) {
                        return Some(HitTarget::MidwayOtherCategorySegment);
                    }
                }
                for ih in &self.midway_hits.item_hits {
                    if point_in_rect(dx, dy, ih.star_rect) {
                        return Some(HitTarget::MidwayItemStar);
                    }
                    if let Some(vr) = ih.variant_rect {
                        if point_in_rect(dx, dy, vr) {
                            return Some(HitTarget::MidwayRecipeVariantButton);
                        }
                    }
                    if point_in_rect(dx, dy, ih.card_rect) {
                        return Some(HitTarget::MidwayItemCard);
                    }
                }
                None
            }
            AppMode::DraftBp => {
                if self.shell.collapsed {
                    return CollapsedStripLayout::standard()
                        .hit_test(dx, dy)
                        .and_then(|a| a.hit_target());
                }
                if let Some(act) = self.hits.top_bar.hit_test(dx, dy) {
                    return act.hit_target();
                }
                if self.settings_open {
                    return None;
                }
                if self.shell.search_active {
                    for &(r, _) in &self.hits.search_hits {
                        if point_in_rect(dx, dy, r) {
                            return Some(HitTarget::DraftSearchHitRow);
                        }
                    }
                    return None;
                }
                if point_in_rect(dx, dy, self.hits.btn_clear) {
                    return Some(HitTarget::DraftResetButton);
                }
                if point_in_rect(dx, dy, self.hits.btn_draft_mode) {
                    return Some(HitTarget::DraftModeSegment);
                }
                if self
                    .hits
                    .radiant_picks
                    .iter()
                    .chain(self.hits.dire_picks.iter())
                    .any(|&r| point_in_rect(dx, dy, r))
                {
                    return Some(HitTarget::DraftPickSlot);
                }
                if self
                    .hits
                    .radiant_bans
                    .iter()
                    .chain(self.hits.dire_bans.iter())
                    .any(|&r| point_in_rect(dx, dy, r))
                {
                    return Some(HitTarget::DraftBanSlot);
                }
                if point_in_rect(dx, dy, self.hits.btn_switch_side) {
                    return Some(HitTarget::DraftSwitchSideButton);
                }
                if self.hits.role_tabs.iter().any(|&r| point_in_rect(dx, dy, r)) {
                    return Some(HitTarget::DraftRoleTab);
                }
                if point_in_rect(dx, dy, self.hits.btn_comfort_filter) {
                    return Some(HitTarget::DraftComfortFilter);
                }
                for &(rr, star_r, _) in &self.hits.rec_rows {
                    if point_in_rect(dx, dy, star_r) {
                        return Some(HitTarget::DraftRecStar);
                    }
                    if point_in_rect(dx, dy, rr) {
                        return Some(HitTarget::DraftRecRow);
                    }
                }
                if point_in_rect(dx, dy, self.hits.btn_copy_gsi_opt) {
                    return Some(HitTarget::DraftCopyGsiButton);
                }
                if point_in_rect(dx, dy, self.hits.btn_refresh) {
                    return Some(HitTarget::DraftRefreshButton);
                }
                None
            }
        }
    }

    fn sync_click_through_windows(&mut self) {
        // Both expanded AND collapsed modes expose ONLY the single `[穿透]` toggle button via `ct_btn_hwnd`;
        // every other pixel (including `[展开]` / `[收起]`, title bar, and body) is 100% click-through.
        let active_ct = self.shell.visible && self.shell.effective_click_through();
        unsafe {
            let cur = GetWindowLongW(self.hwnd, GWL_EXSTYLE);
            let ct_flags = (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as i32;
            let next = if active_ct {
                cur | ct_flags
            } else {
                cur & !ct_flags
            };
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

            if active_ct {
                let mut wr = RECT::default();
                if GetWindowRect(self.hwnd, &mut wr).is_ok() {
                    let dpi = self.dpi();
                    let scale = dpi / 96.0;
                    let target_rect = if self.shell.collapsed {
                        Some(self.current_collapsed_strip().ct_floating_bounds())
                    } else {
                        TopBarLayout::expanded_for_lang(self.app_mode, false, self.lang())
                            .btn_click_through
                    };
                    if let Some(btn) = target_rect {
                        let bx = wr.left + (btn.left * scale).round() as i32;
                        let by = wr.top + (btn.top * scale).round() as i32;
                        let bw = ((btn.right - btn.left) * scale).round().max(1.0) as i32;
                        let bh = ((btn.bottom - btn.top) * scale).round().max(1.0) as i32;
                        if (bw as u32, bh as u32) != self.ct_btn_size
                            || (dpi - self.ct_btn_dpi).abs() > 0.5
                        {
                            let _ = self.ct_btn_renderer.resize(bw as u32, bh as u32, dpi);
                            self.ct_btn_size = (bw as u32, bh as u32);
                            self.ct_btn_dpi = dpi;
                        }
                        let z = if self.shell.pinned_topmost {
                            HWND_TOPMOST
                        } else {
                            HWND_NOTOPMOST
                        };
                        let _ = SetWindowPos(
                            self.ct_btn_hwnd,
                            z,
                            bx,
                            by,
                            bw,
                            bh,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        self.render_ct_btn();
                    }
                }
            } else {
                self.ct_btn_hovered_btn = None;
                self.ct_btn_tracking_leave = false;
                self.ct_press.on_ct_btn_cancel();
                let _ = ShowWindow(self.ct_btn_hwnd, SW_HIDE);
            }
        }
    }

    fn release_drag_if_active(&mut self) {
        if self.shell.dragging {
            self.shell.dragging = false;
            unsafe {
                let _ = ReleaseCapture();
            }
        }
    }

    fn toggle_click_through(&mut self) {
        self.release_drag_if_active();
        let prev_collapsed = self.shell.collapsed;
        self.shell.toggle_click_through();
        if !self.shell.search_active {
            self.close_popover();
        }
        if prev_collapsed != self.shell.collapsed {
            self.apply_window_size();
        }
        self.sync_prefs_from_shell();
        self.sync_click_through_windows();
        save_prefs(&self.prefs);
        self.render();
    }

    fn set_opacity_preset(&mut self, preset: OpacityPreset) {
        self.shell.opacity_preset = preset;
        self.sync_prefs_from_shell();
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

    fn toggle_draft_mode(&mut self) {
        if self.app_mode == AppMode::DraftBp {
            self.draft.mode = match self.draft.mode {
                DraftMode::AllPick => DraftMode::CaptainsMode,
                DraftMode::CaptainsMode => DraftMode::AllPick,
            };
            self.recompute();
            self.render();
        }
    }

    /// Handle a top-bar button or drag action. Returns `true` iff the caller must invoke
    /// `SetCapture(hwnd)` strictly OUTSIDE `RefCell::borrow_mut()`.
    fn handle_top_bar_action(&mut self, action: TopBarAction) -> bool {
        match action {
            TopBarAction::SwitchAppMode => {
                let next = match self.app_mode {
                    AppMode::DraftBp => AppMode::Midway,
                    AppMode::Midway => AppMode::DraftBp,
                };
                self.set_app_mode(next, true);
                false
            }
            TopBarAction::TriggerUpdate => {
                // Clicking top-bar `↑ vX.Y.Z` opens the About & Update modal with release notes
                // so the user explicitly triggers `[立即更新]` / `[Update Now]` (never silent auto-download).
                self.close_popover();
                self.settings_open = false;
                self.about_open = true;
                self.render();
                false
            }
            TopBarAction::ToggleClickThrough => {
                // Arm on WM_LBUTTONDOWN + SetCapture; toggle ONLY on WM_LBUTTONUP inside rect
                // so `ct_btn_hwnd` never appears under an already-pressed LMB and bounces back.
                self.ct_press.on_main_lbutton_down()
            }
            TopBarAction::TogglePin => {
                self.shell.pinned_topmost = !self.shell.pinned_topmost;
                self.sync_prefs_from_shell();
                self.apply_window_size();
                self.sync_click_through_windows();
                save_prefs(&self.prefs);
                self.render();
                false
            }
            TopBarAction::ToggleSettings => {
                self.close_popover();
                self.about_open = false;
                self.settings_open = !self.settings_open;
                self.render();
                false
            }
            TopBarAction::ClearSession => {
                if self.app_mode == AppMode::DraftBp {
                    self.draft.clear();
                    self.close_popover();
                    self.recompute();
                } else {
                    // Only reset current-match manual overrides; NEVER wipe persisted Star lists!
                    let now = self.now_ms();
                    self.midway_session.reset_match_overrides(&self.midway_db, now);
                    self.close_popover();
                    self.midway_scroll_y = 0.0;
                    self.sync_midway_overlay();
                }
                self.render();
                false
            }
            TopBarAction::ToggleCollapse => {
                self.toggle_collapse();
                false
            }
            TopBarAction::CloseWindow => {
                // Spec §6.3: Zero system tray icon -> `×` cleanly quits the application.
                unsafe {
                    PostQuitMessage(0);
                }
                false
            }
            TopBarAction::DragWindow => {
                let mut pt = POINT::default();
                let mut wr = RECT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                    let _ = GetWindowRect(self.hwnd, &mut wr);
                }
                self.shell.dragging = true;
                self.drag_offset = (pt.x - wr.left, pt.y - wr.top);
                true
            }
        }
    }

    /// Intercept clicks while the minimalist open-source About & Update modal is open.
    fn handle_about_modal_click(&mut self, dx: f32, dy: f32) -> bool {
        if !self.about_open {
            return false;
        }
        let modal = AboutModalLayout::centered();
        if let Some(act) = modal.hit_test(dx, dy) {
            match act {
                AboutModalAction::Close => {
                    self.about_open = false;
                    self.render();
                }
                AboutModalAction::OpenRepo => {
                    open_url_in_browser(REPO_URL);
                }
                AboutModalAction::CheckOrApplyUpdate => {
                    self.trigger_update_action();
                }
            }
            return true;
        }
        if !modal.bounds.contains(dx, dy) {
            self.about_open = false;
            self.render();
        }
        true
    }

    /// Intercept clicks while the shared `[⚙]` Settings Popover is open (works identically in Mode 1 & Mode 2).
    fn handle_settings_popover_click(&mut self, dx: f32, dy: f32) -> bool {
        if !self.settings_open {
            return false;
        }
        let pop = SettingsPopoverLayout::anchored();
        if let Some(act) = pop.hit_test(dx, dy) {
            match act {
                SettingsPopoverAction::SetOpacity(preset) => {
                    self.set_opacity_preset(preset);
                }
                SettingsPopoverAction::SetLanguagePref(pref) => {
                    if self.prefs.language != pref {
                        self.prefs.language = pref;
                        save_prefs(&self.prefs);
                        self.recompute();
                        self.sync_midway_overlay();
                        self.sync_click_through_windows();
                        self.render();
                    }
                }
                SettingsPopoverAction::ToggleCombatAutoCollapse => {
                    let prev_collapsed = self.shell.collapsed;
                    let next_enabled = !self.combat_collapse.auto_collapse_enabled;
                    let changed = self.combat_collapse.set_auto_collapse_enabled(next_enabled);
                    self.sync_prefs_from_shell();
                    save_prefs(&self.prefs);
                    if changed {
                        self.shell.collapsed = self.combat_collapse.is_collapsed();
                        self.settings_open = false;
                        self.about_open = false;
                        self.apply_window_size_anchored(prev_collapsed);
                        self.sync_click_through_windows();
                    }
                    self.render();
                }
                SettingsPopoverAction::ResetCurrentPanel => {
                    self.settings_open = false;
                    let _ = self.handle_top_bar_action(TopBarAction::ClearSession);
                }
                SettingsPopoverAction::RefreshMetaData => {
                    self.settings_open = false;
                    self.trigger_meta_refresh();
                }
                SettingsPopoverAction::CheckOrApplyUpdate => {
                    self.settings_open = false;
                    if matches!(self.update_state, UpdateState::Available(_)) {
                        self.about_open = true;
                        self.render();
                    } else {
                        self.trigger_update_action();
                    }
                }
                SettingsPopoverAction::OpenAbout => {
                    self.settings_open = false;
                    self.about_open = true;
                    self.render();
                }
            }
            return true;
        }
        // Clicking inside popover non-button area consumes the click; clicking outside (or `[⚙]`) closes it.
        if !pop.bounds.contains(dx, dy) {
            self.settings_open = false;
            self.render();
        }
        true
    }

    /// Apply combat-only auto-collapse transitions from Mode 1 (`is_game_in_progress`) or Mode 2 (`in_combat`).
    fn apply_combat_state(&mut self, now_in_combat: bool) {
        if self.combat_collapse.on_combat_state(now_in_combat) {
            let prev_collapsed = self.shell.collapsed;
            self.shell.collapsed = self.combat_collapse.is_collapsed();
            if self.shell.collapsed {
                self.close_popover();
                self.settings_open = false;
                self.about_open = false;
            }
            self.apply_window_size_anchored(prev_collapsed);
            self.sync_click_through_windows();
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
        if self.shell.collapsed {
            self.shell.collapsed = false;
            self.sync_prefs_from_shell();
            self.apply_window_size();
        }
        self.active_slot = Some(slot);
        self.shell.search_active = true;
        self.search_query.clear();
        self.ime_comp.clear();
        self.selected_hit_idx = 0;
        self.recompute();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(self.hwnd);
        }
        self.shell.visible = true;
        self.render();
    }

    fn open_midway_hero_picker(&mut self) {
        if self.shell.collapsed {
            self.shell.collapsed = false;
            self.sync_prefs_from_shell();
            self.apply_window_size();
        }
        self.midway_hero_picker_open = true;
        self.midway_hero_query.clear();
        self.ime_comp.clear();
        self.shell.search_active = true;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetFocus(self.hwnd);
        }
        self.shell.visible = true;
        self.render();
    }

    fn sync_midway_capture_ctx(&self) {
        if let Ok(mut g) = self.midway_shared_ctx.lock() {
            self.midway_session.sync_capture_ctx(&self.midway_db, &mut g);
        }
    }

    fn select_midway_hero(&mut self, npc: &str) {
        self.midway_session.select_hero(&self.midway_db, npc);
        self.sync_midway_capture_ctx();
        self.close_popover();
        self.midway_scroll_y = 0.0;
        self.sync_midway_overlay();
        self.render();
    }

    fn close_popover(&mut self) {
        self.shell.search_active = false;
        self.active_slot = None;
        self.search_query.clear();
        self.midway_hero_picker_open = false;
        self.midway_hero_query.clear();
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
        self.release_drag_if_active();
        let prev_collapsed = self.shell.collapsed;
        if prev_collapsed {
            self.combat_collapse.on_manual_expand();
        } else {
            self.combat_collapse.on_manual_collapse();
        }
        self.shell.collapsed = self.combat_collapse.is_collapsed();
        self.shell.search_active = false;
        self.shell.dragging = false;
        self.close_popover();
        self.settings_open = false;
        self.about_open = false;
        self.sync_prefs_from_shell();
        self.apply_window_size_anchored(prev_collapsed);
        self.sync_click_through_windows();
        save_prefs(&self.prefs);
        self.render();
    }

    fn trigger_meta_refresh(&mut self) {
        self.status_toast = Some(self.lang().pick("刷新中...", "Refreshing...").into());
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

            // Reset manual mode override and current-match overrides whenever a new match begins
            if snap.match_id.is_some() && snap.match_id != self.current_match_id {
                self.current_match_id = snap.match_id.clone();
                self.manual_mode_pinned = false;
                let now = self.now_ms();
                self.midway_session.reset_match_overrides(&self.midway_db, now);
            }

            // Automatic Mode 1 / Mode 2 switching driven by Valve GSI `map.customgamename`
            if !self.manual_mode_pinned {
                if snap.is_dark_carnival() {
                    self.set_app_mode(AppMode::Midway, false);
                } else if snap.phase != GamePhase::Idle && snap.custom_game_name.is_none() {
                    self.set_app_mode(AppMode::DraftBp, false);
                }
            }

            let in_hero_sel =
                matches!(snap.phase, GamePhase::HeroSelection | GamePhase::StrategyTime);
            self.hero_selection_flag.store(
                self.app_mode == AppMode::DraftBp && in_hero_sel && !snap.is_spectator,
                Ordering::Relaxed,
            );
            // Suppress Mode 1 WGC capture once GSI confirms we are not in player HeroSelection/StrategyTime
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
                && !matches!(prev_phase, GamePhase::HeroSelection | GamePhase::StrategyTime);
            self.shell.on_gsi_hero_selection(newly_entered);
            if newly_entered {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                }
                self.sync_click_through_windows();
            }
            if self.app_mode == AppMode::DraftBp {
                self.apply_combat_state(snap.is_game_in_progress());
            } else if !snap.is_game_in_progress() {
                self.apply_combat_state(self.midway_session.in_combat);
            }
            self.recompute();
            self.render();
        }
    }

    fn handle_midway_vision(&mut self) {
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
                    self.apply_combat_state(self.midway_session.in_combat);
                }
                dirty = true;
            }
            if let Some(mates) = upd.teammates {
                self.midway_session.apply_teammates(&self.midway_db, mates, now);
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
                    self.apply_window_size();
                    self.sync_click_through_windows();
                }
            }
            self.sync_midway_overlay();
        }
        if dirty && self.app_mode == AppMode::Midway {
            self.render();
        }
    }

    /// Handle Mode 2 click. Returns `true` iff caller must invoke `SetCapture(hwnd)` outside `borrow_mut()`.
    fn handle_midway_click(&mut self, dx: f32, dy: f32) -> bool {
        if self.handle_about_modal_click(dx, dy) {
            return false;
        }
        if self.handle_settings_popover_click(dx, dy) {
            return false;
        }
        let h = self.midway_hits.clone();
        if let Some(act) = h.top_bar.hit_test(dx, dy) {
            return self.handle_top_bar_action(act);
        }
        if self.shell.collapsed {
            return false;
        }

        // Floating 31-Hero Visual Picker Popover takes priority when open
        if self.midway_hero_picker_open {
            if point_in_rect(dx, dy, h.hero_selector_rect) {
                self.close_popover();
                self.render();
                return false;
            }
            for (cr, npc) in &h.hero_picker_cells {
                if point_in_rect(dx, dy, *cr) {
                    self.select_midway_hero(npc);
                    return false;
                }
            }
            if point_in_rect(dx, dy, h.hero_picker_rect) {
                return false;
            }
            self.close_popover();
            self.render();
            return false;
        }

        // Interactive draggable scrollbar (thumb drag or track jump-and-drag)
        if let Some(new_scroll) =
            self.scrollbar_drag
                .on_lbutton_down(&h.scrollbar, dx, dy, self.midway_scroll_y)
        {
            self.midway_scroll_y = new_scroll;
            self.render();
            return true;
        }

        let now = self.now_ms();
        if point_in_rect(dx, dy, h.btn_back_to_picks) {
            self.midway_session.manual_hero_preview = false;
            self.midway_scroll_y = 0.0;
            self.render();
            return false;
        }
        if point_in_rect(dx, dy, h.hero_selector_rect) {
            self.open_midway_hero_picker();
            return false;
        }
        for (cr, npc) in &h.hero_pick_cards {
            if point_in_rect(dx, dy, *cr) {
                self.midway_session.manual_hero_preview = true;
                self.select_midway_hero(npc);
                return false;
            }
        }

        for (r, arch_id) in &h.archetype_btns {
            if point_in_rect(dx, dy, *r) {
                self.midway_session.select_archetype_id(&self.midway_db, arch_id);
                self.midway_scroll_y = 0.0;
                self.sync_midway_overlay();
                self.render();
                return false;
            }
        }
        if let Some(dr) = h.switch_hint_dismiss_rect {
            if point_in_rect(dx, dy, dr) {
                self.midway_session.dismiss_switch_hint();
                self.render();
                return false;
            }
        }
        if let Some(ar) = h.switch_hint_accept_rect {
            if point_in_rect(dx, dy, ar) {
                self.midway_session.accept_switch_hint(&self.midway_db);
                self.midway_scroll_y = 0.0;
                self.sync_midway_overlay();
                self.render();
                return false;
            }
        }
        if point_in_rect(dx, dy, h.btn_toggle_other) {
            self.midway_session.show_other = !self.midway_session.show_other;
            self.render();
            return false;
        }
        for &(r, cat) in &h.other_cat_btns {
            if point_in_rect(dx, dy, r) {
                self.midway_session.select_other_category(cat);
                self.render();
                return false;
            }
        }

        for (r, kit_items) in &h.kit_star_btns {
            if point_in_rect(dx, dy, *r) {
                self.midway_session.toggle_kit_star(&self.midway_db, kit_items);
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                self.render();
                return false;
            }
        }
        for (r, item_id) in &h.direct_star_btns {
            if point_in_rect(dx, dy, *r) {
                self.midway_session.toggle_star(&self.midway_db, item_id);
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                self.render();
                return false;
            }
        }
        for (r, item_id) in &h.direct_variant_btns {
            if point_in_rect(dx, dy, *r) {
                self.midway_session
                    .cycle_recipe_variant(&self.midway_db, item_id);
                self.sync_midway_overlay();
                self.render();
                return false;
            }
        }
        for &(r, kit_idx) in &h.kit_expand_btns {
            if point_in_rect(dx, dy, r) {
                self.midway_session.toggle_expand_kit(kit_idx);
                self.render();
                return false;
            }
        }

        for item in &h.item_hits {
            if point_in_rect(dx, dy, item.star_rect) {
                self.midway_session.toggle_star(&self.midway_db, &item.item_id);
                self.sync_prefs_from_shell();
                save_prefs(&self.prefs);
                self.sync_midway_overlay();
                self.render();
                return false;
            }
            if let Some(vr) = item.variant_rect {
                if point_in_rect(dx, dy, vr) {
                    self.midway_session
                        .cycle_recipe_variant(&self.midway_db, &item.item_id);
                    self.sync_midway_overlay();
                    self.render();
                    return false;
                }
            }
            if point_in_rect(dx, dy, item.card_rect) {
                self.midway_session.toggle_expand_item(&item.item_id);
                self.midway_session.recompute(&self.midway_db, now);
                self.render();
                return false;
            }
        }
        false
    }

    /// Execute the click action at `(dx, dy)` strictly on `WM_LBUTTONUP` after `ButtonPressMachine`
    /// confirms press & release occurred on the exact same `HitTarget`.
    fn dispatch_main_click(&mut self, dx: f32, dy: f32) {
        if self.app_mode == AppMode::Midway {
            let _ = self.handle_midway_click(dx, dy);
            return;
        }
        if self.handle_about_modal_click(dx, dy) {
            return;
        }
        if self.handle_settings_popover_click(dx, dy) {
            return;
        }
        let h = self.hits.clone();
        if let Some(act) = h.top_bar.hit_test(dx, dy) {
            if !matches!(act, TopBarAction::DragWindow | TopBarAction::ToggleClickThrough) {
                let _ = self.handle_top_bar_action(act);
            }
            return;
        }
        if self.shell.collapsed {
            return;
        }
        if self.shell.search_active {
            for &(r, hid) in &h.search_hits {
                if point_in_rect(dx, dy, r) {
                    self.commit_hero(hid);
                    return;
                }
            }
            if !point_in_rect(dx, dy, h.popover_rect) {
                self.close_popover();
                self.render();
            }
            return;
        }
        if point_in_rect(dx, dy, h.btn_clear) {
            let _ = self.handle_top_bar_action(TopBarAction::ClearSession);
            return;
        }
        if point_in_rect(dx, dy, h.btn_draft_mode) {
            self.toggle_draft_mode();
            return;
        }
        if point_in_rect(dx, dy, h.btn_copy_gsi_opt) {
            self.copy_gsi_launch_option();
            return;
        }
        if point_in_rect(dx, dy, h.btn_switch_side) {
            let next = self.draft.perspective_side().opposite();
            self.draft.spectator_perspective = Some(next);
            self.recompute();
            self.render();
            return;
        }
        for i in 0..5 {
            if point_in_rect(dx, dy, h.radiant_picks[i]) {
                self.open_slot_popover(SlotTarget::RadiantPick(i));
                return;
            }
            if point_in_rect(dx, dy, h.dire_picks[i]) {
                self.open_slot_popover(SlotTarget::DirePick(i));
                return;
            }
        }
        for i in 0..7 {
            if point_in_rect(dx, dy, h.radiant_bans[i]) {
                self.open_slot_popover(SlotTarget::RadiantBan(i));
                return;
            }
            if point_in_rect(dx, dy, h.dire_bans[i]) {
                self.open_slot_popover(SlotTarget::DireBan(i));
                return;
            }
        }
        for i in 0..6 {
            if point_in_rect(dx, dy, h.role_tabs[i]) {
                self.draft.role_filter = if i == 0 { None } else { Some(i - 1) };
                self.recompute();
                self.render();
                return;
            }
        }
        if point_in_rect(dx, dy, h.btn_comfort_filter) {
            self.draft.comfort_only = !self.draft.comfort_only;
            self.recompute();
            self.render();
            return;
        }
        if point_in_rect(dx, dy, h.btn_refresh) {
            self.trigger_meta_refresh();
            return;
        }
        for &(rr, star_r, hid) in &h.rec_rows {
            if self.report.action_mode == DraftAction::Pick && point_in_rect(dx, dy, star_r) {
                if !self.prefs.comfort_heroes.remove(&hid) {
                    self.prefs.comfort_heroes.insert(hid);
                }
                save_prefs(&self.prefs);
                self.recompute();
                self.render();
                return;
            }
            if point_in_rect(dx, dy, rr) {
                let target = self.next_open_slot_for_action();
                self.draft.set_slot(target, Some(hid));
                self.recompute();
                self.render();
                return;
            }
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

    fn handle_meta_refreshed(&mut self) {
        while let Ok(res) = self.meta_rx.try_recv() {
            match res {
                Ok(mut new_matrix) => {
                    if let Ok(embedded) =
                        serde_json::from_slice::<crate::core::model::MetaMatrix>(
                            crate::platform::EMBEDDED_META_JSON,
                        )
                    {
                        new_matrix.merge_missing_heroes_from(&embedded);
                    }
                    let _ = save_local_matrix(&new_matrix);
                    self.db = Arc::new(HeroDb::from_matrix(new_matrix));
                    self.status_toast = Some(self.lang().pick("已更新", "Updated").into());
                    self.recompute();
                }
                Err(_) => {
                    self.status_toast = Some(self.lang().pick("离线包", "Offline").into());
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
            self.status_toast = Some(self.lang().pick("下载更新中", "Downloading update").into());
            self.render();
            spawn_update_download(hwnd_raw, tx, manifest);
        } else {
            self.update_state = UpdateState::Checking;
            self.status_toast = Some(self.lang().pick("检查更新中", "Checking updates").into());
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
                            self.status_toast = Some(
                                self.lang()
                                    .pick("发现新版本", "Update available")
                                    .into(),
                            );
                        }
                    }
                    Ok(None) => {
                        if silent {
                            self.update_state = UpdateState::Idle;
                        } else {
                            self.update_state = UpdateState::UpToDate;
                            self.status_toast = Some(
                                self.lang()
                                    .pick("已是最新版本", "Up to date")
                                    .into(),
                            );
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
                    self.status_toast = Some(
                        self.lang()
                            .pick("正在更新重启", "Installing & restarting")
                            .into(),
                    );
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
        let caret = if self.app_mode == AppMode::Midway {
            self.midway_hits.caret_pos
        } else {
            self.hits.caret_pos
        };
        let px = (caret.0 * scale).round() as i32;
        let py = (caret.1 * scale).round() as i32;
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
            let _ = KillTimer(hwnd, TIMER_COPY_FEEDBACK_ID);
            let ct_hwnd = APP.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|app| app.ct_btn_hwnd))
            });
            if let Some(h) = ct_hwnd {
                if !h.0.is_null() {
                    let _ = DestroyWindow(h);
                }
            }
            PostQuitMessage(0);
            return LRESULT(0);
        }
        WM_MOUSEACTIVATE => {
            let mut allow_activate = false;
            APP.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(app) = guard.as_ref() {
                        allow_activate = app.shell.should_activate_on_mouse();
                    }
                }
            });
            if !allow_activate {
                return LRESULT(MA_NOACTIVATE as isize);
            }
        }
        WM_NCHITTEST => {
            let mut pass_through = false;
            APP.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(app) = guard.as_ref() {
                        pass_through = app.shell.effective_click_through();
                    }
                }
            });
            if pass_through {
                return LRESULT(HTTRANSPARENT as isize);
            }
        }
        WM_TIMER => {
            let tid = wparam.0;
            if tid == TIMER_COPY_FEEDBACK_ID {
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
                        app.release_drag_if_active();
                        let prev_collapsed = app.shell.collapsed;
                        app.shell.on_toggle_hotkey();
                        if !app.shell.visible {
                            app.close_popover();
                            app.settings_open = false;
                            app.about_open = false;
                            let _ = ShowWindow(app.hwnd, SW_HIDE);
                            app.sync_click_through_windows();
                        } else {
                            if prev_collapsed != app.shell.collapsed {
                                app.combat_collapse.on_manual_expand();
                                app.sync_prefs_from_shell();
                                app.apply_window_size_anchored(prev_collapsed);
                                save_prefs(&app.prefs);
                            }
                            let _ = ShowWindow(app.hwnd, SW_SHOWNOACTIVATE);
                            app.sync_click_through_windows();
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
                    app.release_drag_if_active();
                    let prev_collapsed = app.shell.collapsed;
                    app.shell.on_activate_instance();
                    app.combat_collapse.on_manual_expand();
                    app.sync_prefs_from_shell();
                    app.apply_window_size_anchored(prev_collapsed);

                    // Clamp restored window strictly inside active monitor work area and bring to HWND_TOP
                    let mut wr = RECT::default();
                    if GetWindowRect(app.hwnd, &mut wr).is_ok() {
                        let w = (wr.right - wr.left).max(1);
                        let h = (wr.bottom - wr.top).max(1);
                        let mon = MonitorFromPoint(
                            POINT {
                                x: wr.left + w / 2,
                                y: wr.top + h / 2,
                            },
                            MONITOR_DEFAULTTONEAREST,
                        );
                        let mut mi = MONITORINFO {
                            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                            ..Default::default()
                        };
                        let mut nx = wr.left;
                        let mut ny = wr.top;
                        if GetMonitorInfoW(mon, &mut mi).as_bool() {
                            let work = mi.rcWork;
                            nx = nx.clamp(work.left, (work.right - w).max(work.left));
                            ny = ny.clamp(work.top, (work.bottom - h).max(work.top));
                        }
                        let z = if app.shell.pinned_topmost {
                            HWND_TOPMOST
                        } else {
                            HWND_TOP
                        };
                        let _ = SetWindowPos(
                            app.hwnd,
                            z,
                            nx,
                            ny,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        app.prefs.window_x = Some(nx);
                        app.prefs.window_y = Some(ny);
                    }
                    save_prefs(&app.prefs);
                    let _ = ShowWindow(app.hwnd, SW_SHOWNOACTIVATE);
                    app.sync_click_through_windows();
                    app.render();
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
        WM_APP_MIDWAY_VISION => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.handle_midway_vision();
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
        WM_APP_UPDATE_EVENT => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    app.handle_update_events();
                }
            });
            return LRESULT(0);
        }
        WM_MOVE | WM_WINDOWPOSCHANGED => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if app.shell.visible && app.shell.click_through {
                            app.sync_click_through_windows();
                        }
                    }
                }
            });
        }
        WM_DPICHANGED => {
            let applied = APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.apply_window_size();
                        app.sync_click_through_windows();
                        app.render();
                    }
                    true
                } else {
                    false
                }
            });
            if !applied {
                // Synchronous re-entry (e.g. SetWindowPos during cross-monitor drag):
                // coalesce and defer DPI recalculation until the outer borrow releases.
                let should_post = PENDING_DPI_REAPPLY.with(|flag| !flag.replace(true));
                if should_post {
                    let _ = PostMessageW(hwnd, WM_APP_REAPPLY_DPI, WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(0);
        }
        WM_APP_REAPPLY_DPI => {
            PENDING_DPI_REAPPLY.with(|flag| flag.set(false));
            let applied = APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.apply_window_size();
                        app.sync_click_through_windows();
                        app.render();
                    }
                    true
                } else {
                    false
                }
            });
            if !applied {
                let should_post = PENDING_DPI_REAPPLY.with(|flag| !flag.replace(true));
                if should_post {
                    let _ = PostMessageW(hwnd, WM_APP_REAPPLY_DPI, WPARAM(0), LPARAM(0));
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let (dx, dy) = to_dip(hwnd, lparam);
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if !app.main_tracking_leave {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        if TrackMouseEvent(&mut tme).is_ok() {
                            app.main_tracking_leave = true;
                        }
                    }
                    if app.shell.dragging {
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
                    if app.app_mode == AppMode::Midway && !app.shell.collapsed {
                        let geom = app.midway_hits.scrollbar;
                        if let Some(new_scroll) = app.scrollbar_drag.on_mouse_move(&geom, dx, dy) {
                            app.midway_scroll_y = new_scroll;
                            app.hover_pos = Some((dx, dy));
                            app.render();
                            return;
                        }
                    }
                    if app.btn_press.is_armed() {
                        let cur = app.hit_target_at(dx, dy);
                        let changed = app.btn_press.on_mouse_move(cur);
                        app.hover_pos = if app.btn_press.inside {
                            Some((dx, dy))
                        } else {
                            None
                        };
                        if changed {
                            app.render();
                        }
                        return;
                    }
                    app.hover_pos = Some((dx, dy));
                    app.render();
                }
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.main_tracking_leave = false;
                        let had_hover = app.hover_pos.take().is_some() || app.scrollbar_drag.hovered;
                        app.scrollbar_drag.hovered = false;
                        if had_hover {
                            app.render();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_SETCURSOR => {
            let hit_code = (lparam.0 & 0xFFFF) as u32;
            if hit_code == HTCLIENT {
                let mut use_hand = false;
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() && ScreenToClient(hwnd, &mut pt).as_bool() {
                    let dpi = GetDpiForWindow(hwnd) as f32;
                    let scale = if dpi > 0.0 { dpi / 96.0 } else { 1.0 };
                    let dx = (pt.x as f32) / scale;
                    let dy = (pt.y as f32) / scale;
                    APP.with(|cell| {
                        if let Ok(guard) = cell.try_borrow() {
                            if let Some(app) = guard.as_ref() {
                                use_hand = app
                                    .hit_target_at(dx, dy)
                                    .is_some_and(|t| t.cursor_kind() == CursorKind::Hand);
                            }
                        }
                    });
                }
                let cursor_id = if use_hand { IDC_HAND } else { IDC_ARROW };
                if let Ok(cur) = LoadCursorW(None, cursor_id) {
                    SetCursor(cur);
                }
                return LRESULT(1);
            }
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.settings_open || app.about_open {
                        return;
                    }
                    if app.app_mode == AppMode::Midway
                        && !app.shell.collapsed
                        && !app.midway_hero_picker_open
                    {
                        let step = -(delta as f32 / 120.0) * 44.0;
                        app.midway_scroll_y =
                            (app.midway_scroll_y + step).clamp(0.0, app.midway_hits.max_scroll);
                        app.render();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let (dx, dy) = to_dip(hwnd, lparam);
            let mut need_capture = false;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if let Some(target) = app.hit_target_at(dx, dy) {
                        if target == HitTarget::MidwayScrollbar {
                            let geom = app.midway_hits.scrollbar;
                            if let Some(new_scroll) = app.scrollbar_drag.on_lbutton_down(
                                &geom,
                                dx,
                                dy,
                                app.midway_scroll_y,
                            ) {
                                app.midway_scroll_y = new_scroll;
                                app.render();
                                need_capture = true;
                            }
                            return;
                        }
                        if matches!(
                            target,
                            HitTarget::TopBarClickThrough | HitTarget::CollapsedClickThrough
                        ) {
                            app.ct_press.on_main_lbutton_down();
                        }
                        need_capture = app.btn_press.on_lbutton_down(target);
                        app.hover_pos = Some((dx, dy));
                        app.render();
                        return;
                    }

                    // Clicking outside an open modal/popover closes it immediately.
                    if app.about_open {
                        let modal = AboutModalLayout::centered();
                        if !modal.bounds.contains(dx, dy) {
                            app.about_open = false;
                            app.render();
                        }
                        return;
                    }
                    if app.settings_open {
                        let pop = SettingsPopoverLayout::anchored();
                        if !pop.bounds.contains(dx, dy) {
                            app.settings_open = false;
                            app.render();
                        }
                        return;
                    }
                    if app.app_mode == AppMode::Midway && app.midway_hero_picker_open {
                        if !point_in_rect(dx, dy, app.midway_hits.hero_picker_rect) {
                            app.close_popover();
                            app.render();
                        }
                        return;
                    }
                    if app.app_mode == AppMode::DraftBp && app.shell.search_active {
                        if !point_in_rect(dx, dy, app.hits.popover_rect) {
                            app.close_popover();
                            app.render();
                        }
                        return;
                    }

                    // Top-bar blank area starts immediate window drag.
                    let top_bar_act = match app.app_mode {
                        AppMode::DraftBp => app.hits.top_bar.hit_test(dx, dy),
                        AppMode::Midway => app.midway_hits.top_bar.hit_test(dx, dy),
                    };
                    if top_bar_act == Some(TopBarAction::DragWindow) {
                        need_capture = app.handle_top_bar_action(TopBarAction::DragWindow);
                    }
                }
            });
            // SetCapture MUST be invoked outside RefCell::borrow_mut() to prevent re-entrant borrow panics.
            if need_capture {
                let _ = SetCapture(hwnd);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let (dx, dy) = to_dip(hwnd, lparam);
            let mut release_capture = false;
            let mut should_toggle_ct = false;
            let mut should_save_prefs = false;
            let mut fired_click = false;
            APP.with(|cell| {
                if let Some(app) = cell.borrow_mut().as_mut() {
                    if app.scrollbar_drag.dragging {
                        app.scrollbar_drag.on_lbutton_up_or_cancel();
                        release_capture = true;
                        app.render();
                    } else if app.btn_press.is_armed() || app.ct_press.main_ct_btn_pressed {
                        release_capture = true;
                        let rel_target = app.hit_target_at(dx, dy);
                        let fired = app.btn_press.on_lbutton_up(rel_target);
                        if app.ct_press.main_ct_btn_pressed {
                            let inside_ct = matches!(
                                fired,
                                Some(
                                    HitTarget::TopBarClickThrough
                                        | HitTarget::CollapsedClickThrough
                                )
                            );
                            should_toggle_ct = app.ct_press.on_main_lbutton_up(inside_ct);
                            if !should_toggle_ct {
                                app.hover_pos = Some((dx, dy));
                                app.render();
                            }
                        } else if fired.is_some() {
                            fired_click = true;
                            app.hover_pos = Some((dx, dy));
                        } else {
                            // Dragged outside armed target before releasing -> quietly cancel.
                            app.hover_pos = Some((dx, dy));
                            app.render();
                        }
                    } else if app.shell.dragging {
                        app.shell.dragging = false;
                        release_capture = true;
                        should_save_prefs = true;
                    }
                }
            });
            // ReleaseCapture fires WM_CAPTURECHANGED synchronously: call AFTER dropping borrow_mut()!
            if release_capture {
                let _ = ReleaseCapture();
            }
            if should_toggle_ct {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        app.toggle_click_through();
                    }
                });
            } else if fired_click {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow_mut().as_mut() {
                        app.dispatch_main_click(dx, dy);
                    }
                });
            } else if should_save_prefs {
                APP.with(|cell| {
                    if let Some(app) = cell.borrow().as_ref() {
                        save_prefs(&app.prefs);
                    }
                });
            }
            return LRESULT(0);
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        let had_press = app.btn_press.is_armed() || app.ct_press.main_ct_btn_pressed;
                        app.btn_press.on_cancel();
                        app.ct_press.on_main_cancel();
                        app.scrollbar_drag.on_lbutton_up_or_cancel();
                        app.shell.dragging = false;
                        if had_press {
                            app.render();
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
                    if vk == VK_ESCAPE.0 && app.about_open {
                        app.about_open = false;
                        app.render();
                        return;
                    }
                    if vk == VK_ESCAPE.0 && app.settings_open {
                        app.settings_open = false;
                        app.render();
                        return;
                    }
                    if !app.shell.search_active {
                        return;
                    }
                    if app.app_mode == AppMode::Midway && app.midway_hero_picker_open {
                        if vk == VK_ESCAPE.0 {
                            app.close_popover();
                            app.render();
                        } else if vk == VK_RETURN.0 {
                            if let Some(h) = search_midway_heroes(&app.midway_db, &app.midway_hero_query)
                                .first()
                                .copied()
                            {
                                let npc = h.npc.clone();
                                app.select_midway_hero(&npc);
                            }
                        } else if vk == VK_BACK.0 {
                            app.midway_hero_query.pop();
                            app.render();
                        }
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
                    if app.shell.search_active {
                        if let Some(c) = ch {
                            if !c.is_control() {
                                if app.app_mode == AppMode::Midway && app.midway_hero_picker_open {
                                    app.midway_hero_query.push(c);
                                    app.render();
                                } else {
                                    app.search_query.push(c);
                                    app.recompute();
                                    app.render();
                                }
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
                    if !app.shell.search_active {
                        return;
                    }
                    app.update_ime_pos();
                    if let Some(res) = read_ime_str(hwnd, lparam, true) {
                        app.ime_comp.clear();
                        if !res.is_empty() {
                            if app.app_mode == AppMode::Midway && app.midway_hero_picker_open {
                                app.midway_hero_query.push_str(&res);
                            } else {
                                app.search_query.push_str(&res);
                                app.recompute();
                            }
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

unsafe extern "system" fn ct_btn_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let hit_btn_for_point = |app: &AppState, lx: f32, ly: f32| -> Option<CtFloatingButton> {
        if app.shell.collapsed {
            app.current_collapsed_strip().hit_test_floating_local(lx, ly)
        } else {
            Some(CtFloatingButton::ClickThrough)
        }
    };

    match msg {
        WM_MOUSEACTIVATE => {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        WM_MOUSEMOVE => {
            let (lx, ly) = to_dip(hwnd, lparam);
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if !app.ct_btn_tracking_leave {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            if TrackMouseEvent(&mut tme).is_ok() {
                                app.ct_btn_tracking_leave = true;
                            }
                        }
                        let hov = hit_btn_for_point(app, lx, ly);
                        if app.ct_btn_hovered_btn != hov {
                            app.ct_btn_hovered_btn = hov;
                            app.render_ct_btn();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.ct_btn_tracking_leave = false;
                        if app.ct_btn_hovered_btn.is_some() {
                            app.ct_btn_hovered_btn = None;
                            app.render_ct_btn();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        WM_SETCURSOR => {
            let hit_code = (lparam.0 & 0xFFFF) as u32;
            if hit_code == HTCLIENT {
                let mut use_hand = false;
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() && ScreenToClient(hwnd, &mut pt).as_bool() {
                    let dpi = GetDpiForWindow(hwnd) as f32;
                    let scale = if dpi > 0.0 { dpi / 96.0 } else { 1.0 };
                    let lx = (pt.x as f32) / scale;
                    let ly = (pt.y as f32) / scale;
                    APP.with(|cell| {
                        if let Ok(guard) = cell.try_borrow() {
                            if let Some(app) = guard.as_ref() {
                                use_hand = hit_btn_for_point(app, lx, ly).is_some_and(|btn| {
                                    let t = btn.hit_target();
                                    t.allowed_when_click_through()
                                        && t.cursor_kind() == CursorKind::Hand
                                });
                            }
                        }
                    });
                }
                let cursor_id = if use_hand { IDC_HAND } else { IDC_ARROW };
                if let Ok(cur) = LoadCursorW(None, cursor_id) {
                    SetCursor(cur);
                }
                return LRESULT(1);
            }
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
            if inside {
                let (lx, ly) = to_dip(hwnd, lparam);
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            if let Some(btn) = hit_btn_for_point(app, lx, ly) {
                                need_capture = app.ct_press.on_ct_floating_down(btn);
                            }
                        }
                    }
                });
            }
            // SetCapture strictly outside RefCell::borrow_mut()!
            if need_capture {
                let _ = SetCapture(hwnd);
            }
            return LRESULT(0);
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
            let (lx, ly) = to_dip(hwnd, lparam);
            let mut release_capture = false;
            let mut triggered_btn: Option<CtFloatingButton> = None;
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        if app.ct_press.ct_btn_pressed {
                            release_capture = true;
                        }
                        let release_hit = if inside {
                            hit_btn_for_point(app, lx, ly)
                        } else {
                            None
                        };
                        if let Some(btn) = app.ct_press.on_ct_floating_up(release_hit) {
                            app.ct_btn_hovered_btn = None;
                            app.ct_btn_tracking_leave = false;
                            triggered_btn = Some(btn);
                        }
                    }
                }
            });
            // ReleaseCapture fires WM_CAPTURECHANGED synchronously: call AFTER dropping borrow_mut()!
            if release_capture {
                let _ = ReleaseCapture();
            }
            if let Some(btn) = triggered_btn {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() {
                            match btn {
                                CtFloatingButton::ClickThrough => app.toggle_click_through(),
                            }
                        }
                    }
                });
            }
            return LRESULT(0);
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.ct_press.on_ct_btn_cancel();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_PAINT => {
            let _ = ValidateRect(hwnd, None);
            APP.with(|cell| {
                if let Ok(guard) = cell.try_borrow() {
                    if let Some(app) = guard.as_ref() {
                        if app.shell.visible && app.shell.click_through {
                            app.render_ct_btn();
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn query_dpi_at_point(x: i32, y: i32) -> f32 {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if !hmon.0.is_null() {
            let mut dpi_x: u32 = 0;
            let mut dpi_y: u32 = 0;
            if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
                && dpi_x >= 96
            {
                return dpi_x as f32;
            }
        }
        GetDpiForSystem().max(96) as f32
    }
}

fn primary_work_area() -> RECT {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST);
        if !hmon.0.is_null() {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                return mi.rcWork;
            }
        }
        let screen_w = GetSystemMetrics(SM_CXSCREEN).max(1280);
        RECT {
            left: 0,
            top: 0,
            right: screen_w,
            bottom: 900,
        }
    }
}

fn create_main_window(
    gfx: &GraphicsEngine,
    x: i32,
    y: i32,
    phys_w: i32,
    phys_h: i32,
    dpi: f32,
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

        // Pure WS_EX_NOREDIRECTIONBITMAP in interactive mode (NO WS_EX_LAYERED / WS_EX_TRANSPARENT).
        // Add WS_EX_LAYERED | WS_EX_TRANSPARENT strictly when click_through is ON.
        let mut ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if pinned {
            ex |= WS_EX_TOPMOST;
        }
        if click_through {
            ex |= WS_EX_LAYERED | WS_EX_TRANSPARENT;
        }
        let hwnd = CreateWindowExW(
            ex,
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_POPUP,
            x,
            y,
            phys_w,
            phys_h,
            None,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

        if !hicon.0.is_null() {
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                WPARAM(ICON_BIG as usize),
                LPARAM(hicon.0 as isize),
            );
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                WPARAM(ICON_SMALL as usize),
                LPARAM(hicon.0 as isize),
            );
        }

        let actual_dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let use_dpi = if actual_dpi >= 96.0 { actual_dpi } else { dpi };
        let _ = SetWindowPos(
            hwnd,
            if pinned { HWND_TOPMOST } else { HWND_NOTOPMOST },
            x,
            y,
            phys_w,
            phys_h,
            SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let target = DCompTarget::new(gfx, hwnd, phys_w as u32, phys_h as u32, use_dpi)?;
        Ok((hwnd, target))
    }
}

fn create_click_through_btn_window(
    gfx: &GraphicsEngine,
    main_hwnd: HWND,
    pinned: bool,
    dpi: f32,
) -> Result<(HWND, ClickThroughBtnRenderer, (u32, u32)), String> {
    let class_w = to_wide_null(CT_BTN_CLASS_NAME);
    let title_w = to_wide_null("FulcrumClickThroughBtn");
    unsafe {
        let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let hcursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(ct_btn_wndproc),
            hInstance: hinst.into(),
            hCursor: hcursor,
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let scale = (dpi / 96.0).max(0.5);
        let btn = TopBarLayout::expanded(AppMode::DraftBp, false)
            .btn_click_through
            .expect("btn_click_through");
        let bw = ((btn.right - btn.left) * scale).round().max(1.0) as i32;
        let bh = ((btn.bottom - btn.top) * scale).round().max(1.0) as i32;

        // Pure WS_EX_NOREDIRECTIONBITMAP — NEVER WS_EX_LAYERED or WS_EX_TRANSPARENT.
        let mut ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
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
            bw,
            bh,
            main_hwnd,
            None,
            hinst,
            None,
        )
        .map_err(|e| format!("CreateWindowExW (ct_btn) failed: {e}"))?;

        let renderer = ClickThroughBtnRenderer::new(gfx, ct_hwnd, bw as u32, bh as u32, dpi)?;
        Ok((ct_hwnd, renderer, (bw as u32, bh as u32)))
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
    wait_for_old_process_if_requested(&args);
    cleanup_update_artifacts();
    let Some(guard) = SingleInstanceGuard::acquire() else {
        return Ok(());
    };

    let gfx = GraphicsEngine::new()?;
    let db = Arc::new(load_hero_db());
    let prefs = load_prefs();
    let steam = discover_and_setup_steam();

    let shell = WindowShellState {
        visible: true,
        collapsed: prefs.collapsed,
        click_through: prefs.click_through && !prefs.collapsed,
        dragging: false,
        search_active: false,
        pinned_topmost: prefs.pinned_topmost,
        opacity_preset: prefs.opacity_preset,
    };

    let (w_dip, h_dip) = if shell.collapsed {
        (COLLAPSED_W, COLLAPSED_H)
    } else {
        (EXPANDED_W, EXPANDED_H)
    };
    let work = primary_work_area();
    let probe_x = prefs.window_x.unwrap_or(work.right.saturating_sub(16));
    let probe_y = prefs.window_y.unwrap_or(work.top + 90);
    let init_dpi = query_dpi_at_point(probe_x, probe_y);
    let init_scale = init_dpi / 96.0;
    let phys_w = (w_dip * init_scale).round() as i32;
    let phys_h = (h_dip * init_scale).round() as i32;
    // Anchor 12px inside the primary monitor's work-area right edge by default
    let init_x = prefs
        .window_x
        .unwrap_or((work.right - phys_w - 12).max(work.left));
    let init_y = prefs.window_y.unwrap_or(work.top + 90);

    let (hwnd, target) = create_main_window(
        &gfx,
        init_x,
        init_y,
        phys_w,
        phys_h,
        init_dpi,
        shell.pinned_topmost,
        shell.click_through,
    )?;
    let actual_dpi = unsafe { GetDpiForWindow(hwnd).max(96) as f32 };
    let (ct_btn_hwnd, ct_btn_renderer, ct_btn_size) =
        create_click_through_btn_window(&gfx, hwnd, shell.pinned_topmost, actual_dpi)?;

    if let Ok(spec) = HotkeySpec::parse(&prefs.hotkey) {
        unsafe {
            let _ = RegisterHotKey(
                hwnd,
                HOTKEY_ID,
                HOT_KEY_MODIFIERS(spec.modifier_flags()),
                spec.vk,
            );
        }
    }

    let (gsi_tx, gsi_rx) = mpsc::channel();
    spawn_gsi_server(hwnd.0 as isize, db.clone(), gsi_tx);

    let hero_templates = Arc::new(build_hero_templates_from_atlas(
        crate::platform::EMBEDDED_PORTRAIT_ATLAS,
    ));

    let hero_selection_flag = Arc::new(AtomicBool::new(false));
    let bp_capture_suppressed = Arc::new(AtomicBool::new(false));
    let midway_active_flag = Arc::new(AtomicBool::new(false));
    let (vis_tx, vision_rx) = mpsc::channel();
    spawn_vision_scanner(
        hwnd.0 as isize,
        hero_templates.clone(),
        hero_selection_flag.clone(),
        midway_active_flag.clone(),
        bp_capture_suppressed.clone(),
        vis_tx,
    );

    // Mode 2 (Midway of Madness) database, transparent overlay, and PP-OCRv6 + mom-core scanner
    let midway_db = Arc::new(load_midway_db());
    let midway_session = MidwaySession::new(
        &midway_db,
        prefs.midway_stars.clone(),
        prefs.midway_early_fill,
    );
    let mut initial_capture_ctx = MidwayCaptureCtx::default();
    midway_session.sync_capture_ctx(&midway_db, &mut initial_capture_ctx);
    let midway_shared_ctx = Arc::new(Mutex::new(initial_capture_ctx));
    let (mw_vis_tx, midway_vision_rx) = mpsc::channel();
    spawn_midway_vision_scanner(
        hwnd.0 as isize,
        midway_db.clone(),
        midway_active_flag.clone(),
        midway_shared_ctx.clone(),
        mw_vis_tx,
    );
    let midway_overlay = MidwayOverlayWindow::create(&gfx).ok();

    let (meta_tx, meta_rx) = mpsc::channel();
    let (update_tx, update_rx) = mpsc::channel();

    // Silent background update check 1.5s after launch (zero popup, silent on failure)
    spawn_update_check(hwnd.0 as isize, update_tx.clone(), 1_500, true);

    let draft = DraftState::default();
    let report = recommend_i18n(&db, &draft, &prefs.comfort_heroes, 5, prefs.resolved_language());
    let initial_model_status = if resolve_models_dir().is_some() {
        ModelSyncStatus::Ready
    } else {
        ModelSyncStatus::Missing
    };
    let combat_collapse = CombatCollapseController {
        auto_collapse_enabled: prefs.combat_auto_collapse,
        user_manual_collapsed: shell.collapsed,
        ..CombatCollapseController::default()
    };

    let mut state = AppState {
        gfx,
        hwnd,
        target,
        ct_btn_hwnd,
        ct_btn_renderer,
        ct_btn_size,
        ct_btn_dpi: actual_dpi,
        ct_btn_hovered_btn: None,
        ct_btn_tracking_leave: false,
        main_tracking_leave: false,
        ct_press: ClickThroughPressMachine::default(),
        btn_press: ButtonPressMachine::default(),
        settings_open: false,
        about_open: false,
        combat_collapse,
        scrollbar_drag: ScrollbarDragState::default(),
        model_sync_status: initial_model_status,
        db,
        prefs,
        shell,
        draft,
        report,
        hits: UiHitMap::default(),
        active_slot: None,
        search_query: String::new(),
        ime_comp: String::new(),
        search_hits: Vec::new(),
        selected_hit_idx: 0,
        hover_pos: None,
        drag_offset: (0, 0),
        steam,
        gsi_rx,
        vision_rx,
        hero_selection_flag,
        bp_capture_suppressed,
        meta_rx,
        meta_tx,
        gsi_connected: false,
        gsi_phase: GamePhase::Idle,
        gsi_opt_copied: false,
        dota_found: false,
        vision_active: false,
        status_toast: None,
        single_instance: Some(guard),
        update_state: UpdateState::Idle,
        update_rx,
        update_tx,
        app_mode: AppMode::DraftBp,
        current_match_id: None,
        manual_mode_pinned: false,
        started_at: Instant::now(),
        midway_db,
        midway_session,
        midway_hits: MidwayUiHitMap::default(),
        midway_scroll_y: 0.0,
        midway_hero_picker_open: false,
        midway_hero_query: String::new(),
        midway_overlay,
        midway_active_flag,
        midway_shared_ctx,
        midway_vision_rx,
        dota_client_rect: None,
        dota_foreground: false,
    };
    state.render();
    state.sync_click_through_windows();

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
            lang: Language::ZhCn,
            lang_pref: crate::core::i18n::LanguagePref::Fixed(Language::ZhCn),
            collapsed: false,
            pinned_topmost: true,
            click_through: false,
            settings_open: false,
            about_open: false,
            combat_auto_collapse: true,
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
        gfx.render_offscreen_png(
            &out_dir.join("cm_spectator_ban.png"),
            EXPANDED_W,
            EXPANDED_H,
            dpi,
            |dc| {
                let _ = render_ui(dc, &gfx, &st);
            },
        )?;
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
    ap_draft.set_slot(SlotTarget::RadiantPick(2), Some(5)); // CM
    ap_draft.set_slot(SlotTarget::DirePick(0), Some(1)); // AM
    ap_draft.set_slot(SlotTarget::DirePick(1), Some(17)); // Storm
    ap_draft.set_slot(SlotTarget::DirePick(2), Some(30)); // WD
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
            lang: Language::ZhCn,
            lang_pref: crate::core::i18n::LanguagePref::Fixed(Language::ZhCn),
            collapsed: false,
            pinned_topmost: true,
            click_through: false,
            settings_open: false,
            about_open: false,
            combat_auto_collapse: true,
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
        gfx.render_offscreen_png(
            &out_dir.join("ap_player_vision.png"),
            EXPANDED_W,
            EXPANDED_H,
            dpi,
            |dc| {
                let _ = render_ui(dc, &gfx, &st);
            },
        )?;
    }

    // (C) Mini Collapsed Win-Rate Pill (`天辉 XX%` + Top 2 Hero Mini Portraits)
    {
        let st = UiRenderState {
            db: &db,
            draft: &cm_draft,
            report: &cm_report,
            lang: Language::ZhCn,
            lang_pref: crate::core::i18n::LanguagePref::Fixed(Language::ZhCn),
            collapsed: true,
            pinned_topmost: true,
            click_through: false,
            settings_open: false,
            about_open: false,
            combat_auto_collapse: true,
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
        gfx.render_offscreen_png(
            &out_dir.join("collapsed_pill.png"),
            COLLAPSED_W,
            COLLAPSED_H,
            dpi,
            |dc| {
                let _ = render_ui(dc, &gfx, &st);
            },
        )?;
    }

    Ok(())
}
