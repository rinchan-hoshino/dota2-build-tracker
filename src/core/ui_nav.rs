//! Cross-platform top-bar navigation geometry, button-first hit testing,
//! and unified GSI launch-option banner visibility rules.

use crate::core::model::AppMode;

/// Shared expanded/collapsed logical DIP dimensions used by both Mode 1 and Mode 2.
pub const DRAFT_WINDOW_W: f32 = 460.0;
pub const RPG_WINDOW_W: f32 = 360.0;
pub const COLLAPSED_WINDOW_W: f32 = 324.0;
pub const COLLAPSED_WINDOW_H: f32 = 40.0;
pub const TOP_BAR_H: f32 = 34.0;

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

/// Interactive actions exposed by the unified top bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopBarAction {
    SwitchAppMode(AppMode),
    TriggerUpdate,
    ToggleToolDrawer,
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
    pub mode: AppMode,
    pub collapsed: bool,
    pub width: f32,
    pub height: f32,
    pub btn_app_bp: Option<NavRect>,
    pub btn_app_rpg: Option<NavRect>,
    pub sync_rect: Option<NavRect>,
    pub btn_update: Option<NavRect>,
    pub btn_tool_drawer: Option<NavRect>,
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
    /// Compute the unified expanded top-bar layout for Mode 1 (`DraftBp`) or Mode 2 (`RpgGuide`).
    pub fn expanded(mode: AppMode, has_update_badge: bool) -> Self {
        match mode {
            AppMode::DraftBp => Self::expanded_draft(has_update_badge),
            AppMode::RpgGuide => Self::expanded_rpg(has_update_badge),
        }
    }

    /// Compute the collapsed mini-capsule top-bar layout (shared by both modes).
    pub fn collapsed(mode: AppMode) -> Self {
        let btn_collapse = NavRect::new(COLLAPSED_WINDOW_W - 28.0, 7.0, 22.0, 26.0);
        let drag = NavRect::new(0.0, 0.0, btn_collapse.left - 2.0, COLLAPSED_WINDOW_H);
        Self {
            mode,
            collapsed: true,
            width: COLLAPSED_WINDOW_W,
            height: COLLAPSED_WINDOW_H,
            btn_app_bp: None,
            btn_app_rpg: None,
            sync_rect: None,
            btn_update: None,
            btn_tool_drawer: None,
            btn_draft_mode: None,
            btn_click_through: None,
            btn_pin: None,
            btn_clear: None,
            btn_collapse,
            btn_close: None,
            drag_segments: vec![drag],
        }
    }

    fn expanded_draft(has_update_badge: bool) -> Self {
        let pad = 10.0f32;
        let btn_y = 7.0f32;
        let btn_h = 21.0f32;

        // Mode switcher: [排位 BP | 迷乱奇境] formal pills
        let btn_app_bp = NavRect::new(92.0, 7.5, 44.0, 20.0); // 92..136
        let btn_app_rpg = NavRect::new(btn_app_bp.right + 1.0, 7.5, 48.0, 20.0); // 137..185

        // Right controls: [AP/CM] [穿透] [置顶] [重置] [▴] [×] (strictly right-aligned with 2px gaps)
        let btn_close = NavRect::new(DRAFT_WINDOW_W - pad - 20.0, btn_y, 20.0, btn_h); // 430..450
        let btn_collapse = NavRect::new(btn_close.left - 22.0, btn_y, 20.0, btn_h); // 408..428
        let btn_clear = NavRect::new(btn_collapse.left - 30.0, btn_y, 28.0, btn_h); // 378..406
        let btn_pin = NavRect::new(btn_clear.left - 30.0, btn_y, 28.0, btn_h); // 348..376
        let btn_click_through = NavRect::new(btn_pin.left - 30.0, btn_y, 28.0, btn_h); // 318..346
        let btn_draft_mode = NavRect::new(btn_click_through.left - 28.0, btn_y, 26.0, btn_h); // 290..316

        let gap_left = btn_app_rpg.right + 4.0; // 189
        let gap_right = btn_draft_mode.left - 4.0; // 286 (97px available)
        let (sync_rect, btn_update) = if has_update_badge {
            let sr = NavRect::new(gap_left, 7.5, 44.0, 20.0); // 189..233
            let upd_left = sr.right + 4.0; // 237
            let upd_w = (gap_right - upd_left).max(0.0).min(49.0);
            (Some(sr), Some(NavRect::new(upd_left, btn_y, upd_w, btn_h)))
        } else {
            (
                Some(NavRect::new(gap_left, 7.5, (gap_right - gap_left).max(0.0), 20.0)),
                None,
            )
        };

        let mut drag_segments = vec![NavRect::new(0.0, 0.0, btn_app_bp.left - 2.0, TOP_BAR_H)];
        let mid_left = match btn_update {
            Some(u) => u.right + 2.0,
            None => btn_app_rpg.right + 2.0,
        };
        let mid_right = btn_draft_mode.left - 2.0;
        if mid_right > mid_left + 4.0 {
            drag_segments.push(NavRect::new(mid_left, 0.0, mid_right - mid_left, TOP_BAR_H));
        }

        Self {
            mode: AppMode::DraftBp,
            collapsed: false,
            width: DRAFT_WINDOW_W,
            height: TOP_BAR_H,
            btn_app_bp: Some(btn_app_bp),
            btn_app_rpg: Some(btn_app_rpg),
            sync_rect,
            btn_update,
            btn_tool_drawer: None,
            btn_draft_mode: Some(btn_draft_mode),
            btn_click_through: Some(btn_click_through),
            btn_pin: Some(btn_pin),
            btn_clear: Some(btn_clear),
            btn_collapse,
            btn_close: Some(btn_close),
            drag_segments,
        }
    }

    fn expanded_rpg(has_update_badge: bool) -> Self {
        let btn_y = 6.5f32;
        let btn_h = 21.0f32;

        // Mode switcher: [排位 BP | 迷乱奇境] formal pills
        let btn_app_bp = NavRect::new(68.0, 7.0, 42.0, 20.0); // 68..110
        let btn_app_rpg = NavRect::new(btn_app_bp.right + 1.0, 7.0, 46.0, 20.0); // 111..157

        // Right controls: [⚙] [穿透] [置顶] [重置] [▴] [×]
        let btn_close = NavRect::new(RPG_WINDOW_W - 24.0, btn_y, 18.0, btn_h); // 336..354
        let btn_collapse = NavRect::new(btn_close.left - 20.0, btn_y, 18.0, btn_h); // 316..334
        let btn_clear = NavRect::new(btn_collapse.left - 28.0, btn_y, 26.0, btn_h); // 288..314
        let btn_pin = NavRect::new(btn_clear.left - 28.0, btn_y, 26.0, btn_h); // 260..286
        let btn_click_through = NavRect::new(btn_pin.left - 28.0, btn_y, 26.0, btn_h); // 232..258
        let btn_tool_drawer = NavRect::new(btn_click_through.left - 22.0, btn_y, 20.0, btn_h); // 210..230

        let gap_left = btn_app_rpg.right + 3.0; // 160
        let gap_right = btn_tool_drawer.left - 3.0; // 207 (47px available)
        let (sync_rect, btn_update) = if has_update_badge {
            (
                None,
                Some(NavRect::new(
                    gap_left,
                    7.0,
                    (gap_right - gap_left).max(0.0),
                    20.0,
                )),
            )
        } else {
            (
                Some(NavRect::new(
                    gap_left,
                    0.0,
                    (gap_right - gap_left).max(0.0),
                    TOP_BAR_H,
                )),
                None,
            )
        };

        let mut drag_segments = vec![NavRect::new(0.0, 0.0, btn_app_bp.left - 2.0, TOP_BAR_H)];
        if btn_update.is_none() && gap_right > gap_left + 4.0 {
            drag_segments.push(NavRect::new(
                btn_app_rpg.right + 2.0,
                0.0,
                btn_tool_drawer.left - 2.0 - (btn_app_rpg.right + 2.0),
                TOP_BAR_H,
            ));
        }

        Self {
            mode: AppMode::RpgGuide,
            collapsed: false,
            width: RPG_WINDOW_W,
            height: TOP_BAR_H,
            btn_app_bp: Some(btn_app_bp),
            btn_app_rpg: Some(btn_app_rpg),
            sync_rect,
            btn_update,
            btn_tool_drawer: Some(btn_tool_drawer),
            btn_draft_mode: None,
            btn_click_through: Some(btn_click_through),
            btn_pin: Some(btn_pin),
            btn_clear: Some(btn_clear),
            btn_collapse,
            btn_close: Some(btn_close),
            drag_segments,
        }
    }

    /// Return all interactive button rectangles (used by layout invariant tests).
    pub fn interactive_buttons(&self) -> Vec<(TopBarAction, NavRect)> {
        let mut out = Vec::with_capacity(10);
        if let Some(r) = self.btn_app_bp {
            out.push((TopBarAction::SwitchAppMode(AppMode::DraftBp), r));
        }
        if let Some(r) = self.btn_app_rpg {
            out.push((TopBarAction::SwitchAppMode(AppMode::RpgGuide), r));
        }
        if let Some(r) = self.btn_update {
            out.push((TopBarAction::TriggerUpdate, r));
        }
        if let Some(r) = self.btn_tool_drawer {
            out.push((TopBarAction::ToggleToolDrawer, r));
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

/// Unified visibility rule for the `-gamestateintegration` launch-option prompt banner
/// across both Mode 1 (`DraftBp`) and Mode 2 (`RpgGuide`).
pub fn should_show_gsi_launch_banner(gsi_connected: bool, has_gsi_launch_opt: bool) -> bool {
    !gsi_connected && !has_gsi_launch_opt
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_layout_invariants(layout: &TopBarLayout) {
        let buttons = layout.interactive_buttons();
        assert!(!buttons.is_empty());

        // 1. Every button is non-empty and within [0..width, 0..height]
        for (act, r) in &buttons {
            assert!(!r.is_empty(), "empty button rect for {act:?}");
            assert!(
                r.left >= 0.0 && r.right <= layout.width && r.top >= 0.0 && r.bottom <= layout.height,
                "button {act:?} out of bounds: {r:?} in {}x{}",
                layout.width,
                layout.height
            );
        }

        // 2. Pairwise zero overlap between all interactive buttons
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

        // 3. Zero overlap between every interactive button and every drag segment
        for (act, br) in &buttons {
            for dr in &layout.drag_segments {
                assert!(
                    !br.overlaps(*dr),
                    "button {act:?} ({br:?}) overlaps drag segment {dr:?}"
                );
            }
        }

        // 4. Every button center hits its exact action, never DragWindow
        for (act, br) in &buttons {
            let (cx, cy) = br.center();
            assert_eq!(
                layout.hit_test(cx, cy),
                Some(*act),
                "button center for {act:?} did not resolve to itself"
            );
        }

        // 5. Every drag segment center hits DragWindow
        for dr in &layout.drag_segments {
            let (cx, cy) = dr.center();
            assert_eq!(layout.hit_test(cx, cy), Some(TopBarAction::DragWindow));
        }
    }

    #[test]
    fn top_bar_zero_overlap_invariants_across_all_modes_and_states() {
        for mode in [AppMode::DraftBp, AppMode::RpgGuide] {
            for has_update in [false, true] {
                let layout = TopBarLayout::expanded(mode, has_update);
                assert_layout_invariants(&layout);
            }
            let collapsed = TopBarLayout::collapsed(mode);
            assert_layout_invariants(&collapsed);
        }
    }

    #[test]
    fn bidirectional_mode_switch_bp_to_rpg_and_back_to_bp() {
        let mut current = AppMode::DraftBp;

        // Step 1: In BP mode, click RPG button -> switches to RpgGuide
        let bp_bar = TopBarLayout::expanded(current, true);
        let (rx, ry) = bp_bar.btn_app_rpg.expect("rpg btn in bp").center();
        assert_eq!(
            bp_bar.hit_test(rx, ry),
            Some(TopBarAction::SwitchAppMode(AppMode::RpgGuide))
        );
        current = AppMode::RpgGuide;

        // Step 2: In RpgGuide mode, click BP button -> MUST switch back to DraftBp (never DragWindow)
        let rpg_bar = TopBarLayout::expanded(current, true);
        let (bx, by) = rpg_bar.btn_app_bp.expect("bp btn in rpg").center();
        assert_eq!(
            rpg_bar.hit_test(bx, by),
            Some(TopBarAction::SwitchAppMode(AppMode::DraftBp))
        );
        current = AppMode::DraftBp;
        assert_eq!(current, AppMode::DraftBp);

        // Also verify update badge in RpgGuide mode resolves to TriggerUpdate, not DragWindow
        let (ux, uy) = rpg_bar.btn_update.expect("update btn in rpg").center();
        assert_eq!(rpg_bar.hit_test(ux, uy), Some(TopBarAction::TriggerUpdate));
    }

    #[test]
    fn gsi_launch_banner_visibility_rule() {
        assert!(should_show_gsi_launch_banner(false, false));
        assert!(!should_show_gsi_launch_banner(true, false));
        assert!(!should_show_gsi_launch_banner(false, true));
        assert!(!should_show_gsi_launch_banner(true, true));
    }
}
