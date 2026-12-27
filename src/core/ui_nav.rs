//! Cross-platform top-bar navigation geometry, button-first hit testing,
//! unified GSI launch-option banner visibility rules, and desktop shell / tray state machine.

use crate::core::model::{AppMode, OpacityPreset};
use crate::core::updater::{UpdateState, CURRENT_VERSION};

/// Expanded and collapsed logical DIP dimensions for the Fulcrum BP HUD.
pub const DRAFT_WINDOW_W: f32 = 460.0;
pub const COLLAPSED_WINDOW_W: f32 = 324.0;
pub const COLLAPSED_WINDOW_H: f32 = 40.0;
pub const TOP_BAR_H: f32 = 36.0;

/// Official Valve Dota 2 launch option required for local Game State Integration.
pub const GSI_LAUNCH_OPTION: &str = "-gamestateintegration";

/// Cross-platform axis-aligned rectangle in DIP coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NavRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl NavRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }

    pub fn is_empty(self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    pub fn width(self) -> f32 {
        (self.right - self.left).max(0.0)
    }

    pub fn height(self) -> f32 {
        (self.bottom - self.top).max(0.0)
    }

    pub fn center(self) -> (f32, f32) {
        ((self.left + self.right) * 0.5, (self.top + self.bottom) * 0.5)
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        !self.is_empty() && x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }

    /// Strict interior overlap check (touching edges do not count as overlap).
    pub fn overlaps(self, other: Self) -> bool {
        if self.is_empty() || other.is_empty() {
            return false;
        }
        self.left < other.right
            && self.right > other.left
            && self.top < other.bottom
            && self.bottom > other.top
    }
}

/// Interactive actions exposed by the top header bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopBarAction {
    SwitchAppMode,
    TriggerUpdate,
    ToggleDraftMode,
    ToggleClickThrough,
    TogglePin,
    ClearSession,
    ToggleCollapse,
    CloseWindow,
    DragWindow,
}

/// Complete, non-overlapping geometry of the top header bar (expanded or collapsed).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TopBarLayout {
    pub collapsed: bool,
    pub width: f32,
    pub height: f32,
    pub sync_rect: Option<NavRect>,
    pub btn_app_mode: Option<NavRect>,
    pub btn_update: Option<NavRect>,
    pub btn_draft_mode: Option<NavRect>,
    pub btn_click_through: Option<NavRect>,
    pub btn_pin: Option<NavRect>,
    pub btn_clear: Option<NavRect>,
    pub btn_collapse: NavRect,
    pub btn_close: Option<NavRect>,
    /// Non-overlapping draggable segments guaranteed disjoint from every interactive button.
    pub drag_segments: Vec<NavRect>,
}

impl TopBarLayout {
    /// Compute the expanded top-bar layout for the given `AppMode`.
    /// `btn_click_through` and all right-side controls occupy identical coordinates in both modes.
    pub fn expanded(app_mode: AppMode, has_update_badge: bool) -> Self {
        let btn_y = 7.5f32;
        let btn_h = 21.0f32;

        // Right controls: [穿透] [置顶] [重置] [▴] [×] — identical in Mode 1 and Mode 2
        let btn_close = NavRect::new(426.0, btn_y, 24.0, btn_h);
        let btn_collapse = NavRect::new(398.0, btn_y, 24.0, btn_h);
        let btn_clear = NavRect::new(362.0, btn_y, 32.0, btn_h);
        let btn_pin = NavRect::new(326.0, btn_y, 32.0, btn_h);
        let btn_click_through = NavRect::new(290.0, btn_y, 32.0, btn_h);

        let (btn_app_mode, btn_draft_mode) = match app_mode {
            AppMode::DraftBp => (
                NavRect::new(186.0, btn_y, 68.0, btn_h),
                Some(NavRect::new(258.0, btn_y, 28.0, btn_h)),
            ),
            AppMode::Midway => (
                NavRect::new(218.0, btn_y, 68.0, btn_h),
                None,
            ),
        };

        // Left area: 18x18 brand icon (x=12..30) + FULCRUM wordmark (x=36..102),
        // then optional sync status pill or update badge before `btn_app_mode`.
        let gap_left = 108.0f32;
        let gap_right = btn_app_mode.left - 4.0;
        let (sync_rect, btn_update) = if has_update_badge {
            let upd_w = (gap_right - gap_left).clamp(44.0, 62.0);
            let upd_left = (gap_right - upd_w).max(gap_left);
            (None, Some(NavRect::new(upd_left, btn_y, upd_w, btn_h)))
        } else {
            let sync_w = (gap_right - gap_left).max(0.0);
            let sr = if sync_w >= 48.0 {
                Some(NavRect::new(gap_left, 8.0, sync_w.min(96.0), 20.0))
            } else {
                None
            };
            (sr, None)
        };

        // Draggable segments cover the brand area and open middle span without overlapping any button.
        let mut drag_segments = Vec::new();
        if let Some(upd) = btn_update {
            drag_segments.push(NavRect::new(0.0, 0.0, upd.left - 2.0, TOP_BAR_H));
            let mid_left = upd.right + 2.0;
            let mid_right = btn_app_mode.left - 2.0;
            if mid_right > mid_left + 4.0 {
                drag_segments.push(NavRect::new(mid_left, 0.0, mid_right - mid_left, TOP_BAR_H));
            }
        } else {
            drag_segments.push(NavRect::new(0.0, 0.0, btn_app_mode.left, TOP_BAR_H));
        }

        Self {
            collapsed: false,
            width: DRAFT_WINDOW_W,
            height: TOP_BAR_H,
            sync_rect,
            btn_app_mode: Some(btn_app_mode),
            btn_update,
            btn_draft_mode,
            btn_click_through: Some(btn_click_through),
            btn_pin: Some(btn_pin),
            btn_clear: Some(btn_clear),
            btn_collapse,
            btn_close: Some(btn_close),
            drag_segments,
        }
    }

    /// Compute the collapsed mini-capsule top-bar layout (`324 × 40` DIP).
    pub fn collapsed() -> Self {
        let btn_close = NavRect::new(294.0, 9.5, 22.0, 21.0);
        let btn_collapse = NavRect::new(268.0, 9.5, 22.0, 21.0);
        let drag = NavRect::new(0.0, 0.0, btn_collapse.left - 2.0, COLLAPSED_WINDOW_H);
        Self {
            collapsed: true,
            width: COLLAPSED_WINDOW_W,
            height: COLLAPSED_WINDOW_H,
            sync_rect: None,
            btn_app_mode: None,
            btn_update: None,
            btn_draft_mode: None,
            btn_click_through: None,
            btn_pin: None,
            btn_clear: None,
            btn_collapse,
            btn_close: Some(btn_close),
            drag_segments: vec![drag],
        }
    }

    /// Return all interactive button rectangles (used by layout invariant tests).
    pub fn interactive_buttons(&self) -> Vec<(TopBarAction, NavRect)> {
        let mut out = Vec::with_capacity(9);
        if let Some(r) = self.btn_update {
            out.push((TopBarAction::TriggerUpdate, r));
        }
        if let Some(r) = self.btn_app_mode {
            out.push((TopBarAction::SwitchAppMode, r));
        }
        if let Some(r) = self.btn_draft_mode {
            out.push((TopBarAction::ToggleDraftMode, r));
        }
        if let Some(r) = self.btn_click_through {
            out.push((TopBarAction::ToggleClickThrough, r));
        }
        if let Some(r) = self.btn_pin {
            out.push((TopBarAction::TogglePin, r));
        }
        if let Some(r) = self.btn_clear {
            out.push((TopBarAction::ClearSession, r));
        }
        out.push((TopBarAction::ToggleCollapse, self.btn_collapse));
        if let Some(r) = self.btn_close {
            out.push((TopBarAction::CloseWindow, r));
        }
        out
    }

    /// Button-first hit testing: interactive buttons ALWAYS take precedence over drag segments.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<TopBarAction> {
        for (action, r) in self.interactive_buttons() {
            if r.contains(x, y) {
                return Some(action);
            }
        }
        for &seg in &self.drag_segments {
            if seg.contains(x, y) {
                return Some(TopBarAction::DragWindow);
            }
        }
        None
    }
}

/// Unified visibility rule for the `-gamestateintegration` launch-option prompt banner.
pub fn should_show_gsi_launch_banner(gsi_connected: bool, has_gsi_launch_opt: bool) -> bool {
    !gsi_connected && !has_gsi_launch_opt
}

/// System tray popup menu command IDs returned synchronously via `TPM_RETURNCMD | TPM_NONOTIFY`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum TrayCommand {
    ToggleShow = 5001,
    ToggleCollapse = 5002,
    RefreshMeta = 5003,
    ClearDraft = 5004,
    Quit = 5005,
    CheckUpdate = 5006,
    ToggleClickThrough = 5007,
    OpacityStandard = 5008,
    OpacityLight = 5009,
    OpacityTranslucent = 5010,
    SwitchToDraftBp = 5011,
    SwitchToMidway = 5012,
}

impl TrayCommand {
    pub const fn id(self) -> usize {
        self as usize
    }

    pub fn from_id(id: usize) -> Option<Self> {
        match id {
            5001 => Some(Self::ToggleShow),
            5002 => Some(Self::ToggleCollapse),
            5003 => Some(Self::RefreshMeta),
            5004 => Some(Self::ClearDraft),
            5005 => Some(Self::Quit),
            5006 => Some(Self::CheckUpdate),
            5007 => Some(Self::ToggleClickThrough),
            5008 => Some(Self::OpacityStandard),
            5009 => Some(Self::OpacityLight),
            5010 => Some(Self::OpacityTranslucent),
            5011 => Some(Self::SwitchToDraftBp),
            5012 => Some(Self::SwitchToMidway),
            _ => None,
        }
    }
}

/// Owned, lock-free snapshot copied out of `AppState` BEFORE opening the modal Win32 tray menu.
/// Ensures `RefCell<Option<AppState>>` is never borrowed across `TrackPopupMenu`'s nested message loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuSnapshot {
    pub visible: bool,
    pub collapsed: bool,
    pub click_through: bool,
    pub opacity_preset: OpacityPreset,
    pub app_mode: AppMode,
    pub update_label: String,
}

impl TrayMenuSnapshot {
    pub fn build(
        visible: bool,
        collapsed: bool,
        click_through: bool,
        opacity_preset: OpacityPreset,
        app_mode: AppMode,
        update_state: &UpdateState,
    ) -> Self {
        let update_label = match update_state {
            UpdateState::Available(m) => {
                format!("立即更新至 v{} (当前 v{CURRENT_VERSION})", m.version)
            }
            UpdateState::Downloading { .. } => format!(
                "正在下载更新 {}% (当前 v{CURRENT_VERSION})",
                update_state.progress_percent().unwrap_or(0)
            ),
            UpdateState::Checking => format!("正在检查更新 (当前 v{CURRENT_VERSION})"),
            _ => format!("检查更新 (当前 v{CURRENT_VERSION})"),
        };
        Self {
            visible,
            collapsed,
            click_through,
            opacity_preset,
            app_mode,
            update_label,
        }
    }
}

/// Pure cross-platform desktop window shell state machine.
/// Keeps single-button click-through, anti-lockout invariants, manual-only collapse, and focus rules deterministic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowShellState {
    pub visible: bool,
    pub collapsed: bool,
    pub click_through: bool,
    pub dragging: bool,
    pub search_active: bool,
    pub pinned_topmost: bool,
    pub opacity_preset: OpacityPreset,
}

impl Default for WindowShellState {
    fn default() -> Self {
        Self {
            visible: true,
            collapsed: false,
            click_through: false,
            dragging: false,
            search_active: false,
            pinned_topmost: true,
            opacity_preset: OpacityPreset::Standard,
        }
    }
}

impl WindowShellState {
    /// True when mouse events should pass straight through the main HUD to Dota 2.
    pub fn effective_click_through(&self) -> bool {
        self.click_through
    }

    /// Never steal foreground focus from Dota 2 on normal clicks; only allow activation when typing in search.
    pub fn should_activate_on_mouse(&self) -> bool {
        self.search_active
    }

    /// Toggle click-through cleanly.
    /// Anti-lockout invariant: turning click-through ON while collapsed automatically expands
    /// so the dedicated `穿透` toggle button is always reachable on screen.
    pub fn toggle_click_through(&mut self) {
        self.click_through = !self.click_through;
        self.dragging = false;
        if self.click_through {
            self.search_active = false;
            self.collapsed = false;
        }
    }

    /// Manual-only collapse toggle (never triggered automatically by GSI or timers).
    /// Anti-lockout invariant: collapsing while click-through is ON automatically disables
    /// click-through so the collapsed capsule remains clickable.
    pub fn toggle_collapse(&mut self) {
        self.collapsed = !self.collapsed;
        self.search_active = false;
        self.dragging = false;
        if self.collapsed {
            self.click_through = false;
        }
    }

    /// Toggle window visibility cleanly.
    pub fn toggle_visible(&mut self) {
        self.visible = !self.visible;
        if !self.visible {
            self.search_active = false;
            self.dragging = false;
        }
    }

    /// Global `Alt+B` hotkey: show (and expand if collapsed), or hide if already visible & expanded.
    pub fn on_toggle_hotkey(&mut self) {
        if !self.visible {
            self.visible = true;
            self.collapsed = false;
        } else if self.collapsed {
            self.collapsed = false;
        } else {
            self.visible = false;
            self.search_active = false;
            self.dragging = false;
        }
    }

    /// Secondary launch activation (`WM_APP_ACTIVATE`): always bring back visible & expanded.
    pub fn on_activate_instance(&mut self) {
        self.visible = true;
        self.collapsed = false;
        self.dragging = false;
    }

    /// GSI phase transition: auto-show when newly entering Hero Selection / Strategy; NEVER auto-collapse.
    pub fn on_gsi_hero_selection(&mut self, newly_entered: bool) {
        if newly_entered {
            self.visible = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn assert_layout_invariants(layout: &TopBarLayout) {
        let buttons = layout.interactive_buttons();
        assert!(!buttons.is_empty());

        for (act, r) in &buttons {
            assert!(!r.is_empty(), "empty button rect for {act:?}");
            assert!(
                r.left >= 0.0
                    && r.right <= layout.width
                    && r.top >= 0.0
                    && r.bottom <= layout.height,
                "button {act:?} out of bounds: {r:?} in {}x{}",
                layout.width,
                layout.height
            );
        }

        for i in 0..buttons.len() {
            for j in (i + 1)..buttons.len() {
                assert!(
                    !buttons[i].1.overlaps(buttons[j].1),
                    "buttons {:?} ({:?}) and {:?} ({:?}) overlap",
                    buttons[i].0,
                    buttons[i].1,
                    buttons[j].0,
                    buttons[j].1
                );
            }
        }

        for (act, br) in &buttons {
            for dr in &layout.drag_segments {
                assert!(
                    !br.overlaps(*dr),
                    "button {act:?} ({br:?}) overlaps drag segment {dr:?}"
                );
            }
        }

        for (act, br) in &buttons {
            let (cx, cy) = br.center();
            assert_eq!(
                layout.hit_test(cx, cy),
                Some(*act),
                "button center for {act:?} did not resolve to itself"
            );
        }

        for dr in &layout.drag_segments {
            let (cx, cy) = dr.center();
            assert_eq!(layout.hit_test(cx, cy), Some(TopBarAction::DragWindow));
        }
    }

    #[test]
    fn top_bar_zero_overlap_invariants_across_all_states() {
        for has_update in [false, true] {
            let bp = TopBarLayout::expanded(AppMode::DraftBp, has_update);
            let midway = TopBarLayout::expanded(AppMode::Midway, has_update);
            assert_layout_invariants(&bp);
            assert_layout_invariants(&midway);

            // Mode 1 has AP/CM button; Mode 2 has NO draft/round button.
            assert!(bp.btn_draft_mode.is_some());
            assert!(midway.btn_draft_mode.is_none());

            // `btn_click_through` MUST occupy identical coordinates in both modes.
            assert_eq!(bp.btn_click_through, midway.btn_click_through);
            assert_eq!(
                bp.btn_click_through,
                Some(NavRect::new(290.0, 7.5, 32.0, 21.0))
            );

            if has_update {
                for layout in [&bp, &midway] {
                    let (ux, uy) = layout.btn_update.expect("update btn").center();
                    assert_eq!(layout.hit_test(ux, uy), Some(TopBarAction::TriggerUpdate));
                }
            }
        }
        let collapsed = TopBarLayout::collapsed();
        assert_layout_invariants(&collapsed);
        assert!(collapsed.btn_close.is_some());
    }

    #[test]
    fn gsi_launch_banner_visibility_rule() {
        assert!(should_show_gsi_launch_banner(false, false));
        assert!(!should_show_gsi_launch_banner(true, false));
        assert!(!should_show_gsi_launch_banner(false, true));
        assert!(!should_show_gsi_launch_banner(true, true));
    }

    #[test]
    fn tray_snapshot_drops_refcell_borrow_before_modal_loop_allowing_reentrant_timer_and_gsi() {
        let cell = RefCell::new(WindowShellState {
            click_through: true,
            ..WindowShellState::default()
        });

        // 1. Acquire brief read-only borrow ONLY to build the owned snapshot, then drop it immediately.
        let snapshot = {
            let st = cell.borrow();
            TrayMenuSnapshot::build(
                st.visible,
                st.collapsed,
                st.click_through,
                st.opacity_preset,
                AppMode::DraftBp,
                &UpdateState::Idle,
            )
        };
        assert!(snapshot.click_through);
        assert!(snapshot.visible);
        assert!(!snapshot.collapsed);

        // 2. Simulate modal TrackPopupMenu(..., TPM_RETURNCMD | TPM_NONOTIFY):
        //    While the popup menu is open, background WM_APP_GSI_UPDATE fires re-entrantly
        //    and calls borrow_mut(). This MUST NOT panic!
        let selected_cmd_id: usize = {
            {
                let mut st = cell.borrow_mut();
                st.on_gsi_hero_selection(true);
                assert!(st.effective_click_through());
            }
            TrayCommand::ToggleClickThrough.id()
        };

        // 3. Menu closes and returns command synchronously; execute after modal loop finishes.
        let cmd = TrayCommand::from_id(selected_cmd_id).expect("valid tray command");
        assert_eq!(cmd, TrayCommand::ToggleClickThrough);
        {
            let mut st = cell.borrow_mut();
            st.toggle_click_through();
            assert!(!st.click_through);
            assert!(!st.effective_click_through());
        }
    }

    #[test]
    fn click_through_never_locks_out_controls_and_never_auto_collapses() {
        let mut st = WindowShellState::default();
        assert!(!st.effective_click_through());
        assert!(!st.should_activate_on_mouse());

        // Enable click-through
        st.toggle_click_through();
        assert!(st.click_through);
        assert!(st.effective_click_through());

        // Anti-lockout: collapsing while click-through is ON automatically disables click-through
        st.toggle_collapse();
        assert!(st.collapsed);
        assert!(!st.click_through);
        assert!(!st.effective_click_through());

        // Anti-lockout: enabling click-through while collapsed automatically expands
        st.toggle_click_through();
        assert!(st.click_through);
        assert!(!st.collapsed);

        // GSI transitions never auto-collapse the window into a strip
        st.on_gsi_hero_selection(true);
        assert!(!st.collapsed);
        st.on_gsi_hero_selection(false);
        assert!(!st.collapsed);

        // Hotkey Alt+B while visible & expanded hides; pressing again shows expanded
        st.on_toggle_hotkey();
        assert!(!st.visible);
        assert!(!st.collapsed);
        st.on_toggle_hotkey();
        assert!(st.visible);
        assert!(!st.collapsed);

        // Manual collapse + Alt+B expands instead of staying stuck as a strip
        st.toggle_collapse();
        assert!(st.collapsed);
        assert!(!st.click_through);
        st.on_toggle_hotkey();
        assert!(st.visible);
        assert!(!st.collapsed);

        // Toggling click-through off clears dragging
        st.toggle_click_through();
        assert!(st.click_through);
        st.dragging = true;
        st.toggle_click_through();
        assert!(!st.click_through);
        assert!(!st.dragging);

        // Only opening search allows mouse activation
        st.search_active = true;
        assert!(st.should_activate_on_mouse());
    }

    #[test]
    fn tray_command_roundtrip_covers_all_menu_ids() {
        let all = [
            TrayCommand::ToggleShow,
            TrayCommand::ToggleCollapse,
            TrayCommand::RefreshMeta,
            TrayCommand::ClearDraft,
            TrayCommand::Quit,
            TrayCommand::CheckUpdate,
            TrayCommand::ToggleClickThrough,
            TrayCommand::OpacityStandard,
            TrayCommand::OpacityLight,
            TrayCommand::OpacityTranslucent,
            TrayCommand::SwitchToDraftBp,
            TrayCommand::SwitchToMidway,
        ];
        for cmd in all {
            assert_eq!(TrayCommand::from_id(cmd.id()), Some(cmd));
        }
        assert_eq!(TrayCommand::from_id(0), None);
        assert_eq!(TrayCommand::from_id(9999), None);
    }

    #[test]
    fn reentrant_dpi_and_hittest_never_panic_and_coalesce_deferred_reapply() {
        use std::cell::{Cell, RefCell};

        let app_cell = RefCell::new(WindowShellState::default());
        let pending_dpi = Cell::new(false);
        let mut posted_reapply_count = 0usize;
        let mut applied_dpi_count = 0usize;

        // Simulate outer borrow_mut (e.g. WM_MOUSEMOVE -> SetWindowPos across monitors)
        {
            let mut guard = app_cell.borrow_mut();
            guard.dragging = true;

            // 1. Reentrant WM_NCHITTEST / WM_MOUSEACTIVATE using try_borrow() must not panic
            let pass_through = app_cell
                .try_borrow()
                .ok()
                .map(|s| s.effective_click_through())
                .unwrap_or(false);
            let allow_activate = app_cell
                .try_borrow()
                .ok()
                .map(|s| s.should_activate_on_mouse())
                .unwrap_or(false);
            assert!(!pass_through);
            assert!(!allow_activate);

            // 2. Two synchronous WM_DPICHANGED arrivals while borrowed: defer & coalesce to 1 post
            for _ in 0..2 {
                if app_cell.try_borrow_mut().is_ok() {
                    applied_dpi_count += 1;
                } else if !pending_dpi.replace(true) {
                    posted_reapply_count += 1;
                }
            }
            assert_eq!(applied_dpi_count, 0);
            assert_eq!(posted_reapply_count, 1);
            assert!(pending_dpi.get());
        }

        // 3. Outer borrow released -> deferred WM_APP_REAPPLY_DPI runs and applies DPI cleanly
        pending_dpi.set(false);
        assert!(app_cell.try_borrow_mut().is_ok());
        applied_dpi_count += 1;
        assert_eq!(applied_dpi_count, 1);
        assert!(!pending_dpi.get());
    }
}
