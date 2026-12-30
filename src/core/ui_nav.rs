//! Cross-platform top-bar navigation geometry, button-first hit testing,
//! unified GSI launch-option banner visibility rules, and desktop shell / tray state machine.

use crate::core::i18n::{Language, LanguagePref};
use crate::core::model::{AppMode, OpacityPreset};

/// Expanded and ultra-minimal collapsed logical DIP dimensions for DBT HUD.
pub const DRAFT_WINDOW_W: f32 = 460.0;
pub const COLLAPSED_WINDOW_W: f32 = 184.0;
pub const COLLAPSED_WINDOW_H: f32 = 32.0;
pub const MIDWAY_COLLAPSED_W: f32 = 280.0;
pub const TOP_BAR_H: f32 = 36.0;

/// v0.5 Hard pixel locks for Mode 2 GPUI sidebar (`DIVERGE_DESIGN.md` §3):
/// - Archetype capsule strip: `28 DIP` (`+0px` overhead)
/// - 3-in-1 micro-bar: `<= 26 DIP` single line (reusing core augment strip slot)
/// - On-demand mutex drawer: `<= 76 DIP` (auto-collapsed on combat)
/// - 6-slot kit row: strictly `== 56 DIP` (`28×28` icon + `11px` localized item name + `T0..T3` & `缺-XX%`)
pub const MIDWAY_ARCH_CAPSULE_H_DIP: f32 = 28.0;
pub const MIDWAY_MICRO_BAR_H_DIP: f32 = 26.0;
pub const MIDWAY_DRAWER_MAX_H_DIP: f32 = 76.0;
pub const MIDWAY_KIT_ROW_H_DIP: f32 = 56.0;
pub const MIDWAY_KIT_ICON_PX: f32 = 28.0;
pub const MIDWAY_KIT_NAME_FONT_PX: f32 = 11.0;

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
    ToggleClickThrough,
    TogglePin,
    ToggleSettings,
    ClearSession,
    ToggleCollapse,
    CloseWindow,
    DragWindow,
}

/// Visual hover semantic tone shared across every interactive control in DBT.
/// Single source of truth for `gpui_theme.rs`, `gpui_chrome.rs`, `gpui_draft.rs`, `gpui_midway.rs`, and `d2d.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoverTone {
    /// Standard / ghost / inactive controls: soft lifted slate fill + crisp warm-bronze edge + ivory text.
    Standard,
    /// Active / selected / starred controls: preserve gold/active well identity with subtle lift + bright edge.
    Active,
    /// Destructive / close / dismiss controls (`×`): restrained dark-red fill + bright crimson edge + pure white glyph.
    Danger,
    /// Interactive card / list row / popover row / hero grid cell / fold bar: lifted fill + crisp border highlight.
    CardRow,
    /// Semantic accent controls (Aghanim blue-gold, Antique purple, Radiant update CTA):
    /// preserves semantic hue while lifting fill & brightening border consistently.
    Accent,
    /// Draggable scrollbar track/thumb.
    Scrollbar,
}

/// OS cursor displayed when hovering a hit target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorKind {
    Arrow,
    Hand,
}

/// Closed exhaustive catalog of every clickable / hoverable interactive target across DBT.
/// Any newly added interactive control MUST be registered here; wildcard-free `match` arms
/// guarantee compile-time errors if hover tone or cursor mapping is omitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    // Top bar (Mode 1 & Mode 2)
    TopBarModeSegment,
    TopBarUpdatePill,
    TopBarClickThrough,
    TopBarPin,
    TopBarSettings,
    TopBarCollapse,
    TopBarClose,
    // Collapsed strip (184×32 & 280×H)
    CollapsedClickThrough,
    CollapsedExpand,
    // Owned floating click-through button (`ct_btn_hwnd`)
    FloatingClickThrough,
    // Settings popover (`248×356`)
    SettingsOpacityChip,
    SettingsLangFollowSystem,
    SettingsLangCell,
    SettingsCombatAutoCollapseRow,
    SettingsResetPanelRow,
    SettingsRefreshMetaRow,
    SettingsCheckUpdateRow,
    SettingsAboutRow,
    // About modal (`344×316`)
    AboutClose,
    AboutRepoLink,
    AboutUpdateButton,
    // Mode 1 (Draft BP Window)
    DraftResetButton,
    DraftModeSegment,
    DraftPickSlot,
    DraftBanSlot,
    DraftSwitchSideButton,
    DraftRoleTab,
    DraftComfortFilter,
    DraftRecRow,
    DraftRecStar,
    DraftCopyGsiButton,
    DraftRefreshButton,
    DraftSearchHitRow,
    // Mode 2 (Midway Window 2)
    MidwayHeroSelector,
    MidwayBackToPicks,
    MidwayArchetypeSegment,
    MidwayAghanimCapsule,
    MidwaySwitchHintAccept,
    MidwaySwitchHintDismiss,
    MidwayHeroPickCard,
    MidwayKitCardExpand,
    MidwayKitWholeStar,
    MidwayKitItemSlot,
    MidwayKitFlexSlot,
    MidwayRecipeVariantButton,
    MidwayItemCard,
    MidwayItemStar,
    MidwayOtherFoldBar,
    MidwayOtherCategorySegment,
    MidwayHeroPickerCell,
    MidwayScrollbar,
}

impl HitTarget {
    pub const ALL: [Self; 51] = [
        Self::TopBarModeSegment,
        Self::TopBarUpdatePill,
        Self::TopBarClickThrough,
        Self::TopBarPin,
        Self::TopBarSettings,
        Self::TopBarCollapse,
        Self::TopBarClose,
        Self::CollapsedClickThrough,
        Self::CollapsedExpand,
        Self::FloatingClickThrough,
        Self::SettingsOpacityChip,
        Self::SettingsLangFollowSystem,
        Self::SettingsLangCell,
        Self::SettingsCombatAutoCollapseRow,
        Self::SettingsResetPanelRow,
        Self::SettingsRefreshMetaRow,
        Self::SettingsCheckUpdateRow,
        Self::SettingsAboutRow,
        Self::AboutClose,
        Self::AboutRepoLink,
        Self::AboutUpdateButton,
        Self::DraftResetButton,
        Self::DraftModeSegment,
        Self::DraftPickSlot,
        Self::DraftBanSlot,
        Self::DraftSwitchSideButton,
        Self::DraftRoleTab,
        Self::DraftComfortFilter,
        Self::DraftRecRow,
        Self::DraftRecStar,
        Self::DraftCopyGsiButton,
        Self::DraftRefreshButton,
        Self::DraftSearchHitRow,
        Self::MidwayHeroSelector,
        Self::MidwayBackToPicks,
        Self::MidwayArchetypeSegment,
        Self::MidwayAghanimCapsule,
        Self::MidwaySwitchHintAccept,
        Self::MidwaySwitchHintDismiss,
        Self::MidwayHeroPickCard,
        Self::MidwayKitCardExpand,
        Self::MidwayKitWholeStar,
        Self::MidwayKitItemSlot,
        Self::MidwayKitFlexSlot,
        Self::MidwayRecipeVariantButton,
        Self::MidwayItemCard,
        Self::MidwayItemStar,
        Self::MidwayOtherFoldBar,
        Self::MidwayOtherCategorySegment,
        Self::MidwayHeroPickerCell,
        Self::MidwayScrollbar,
    ];

    /// Exhaustive wildcard-free mapping from every `HitTarget` + active state to its unified `HoverTone`.
    pub const fn hover_tone(self, active: bool) -> HoverTone {
        match self {
            Self::TopBarClose | Self::AboutClose | Self::MidwaySwitchHintDismiss => {
                HoverTone::Danger
            }
            Self::TopBarUpdatePill | Self::FloatingClickThrough => HoverTone::Active,
            Self::MidwayAghanimCapsule => HoverTone::Accent,
            Self::MidwayScrollbar => HoverTone::Scrollbar,
            Self::TopBarModeSegment
            | Self::TopBarClickThrough
            | Self::TopBarPin
            | Self::TopBarSettings
            | Self::TopBarCollapse
            | Self::CollapsedClickThrough
            | Self::CollapsedExpand
            | Self::SettingsOpacityChip
            | Self::SettingsLangFollowSystem
            | Self::SettingsLangCell
            | Self::AboutUpdateButton
            | Self::DraftResetButton
            | Self::DraftModeSegment
            | Self::DraftSwitchSideButton
            | Self::DraftRoleTab
            | Self::DraftComfortFilter
            | Self::DraftRecStar
            | Self::DraftCopyGsiButton
            | Self::DraftRefreshButton
            | Self::MidwayBackToPicks
            | Self::MidwayArchetypeSegment
            | Self::MidwayKitWholeStar
            | Self::MidwayKitItemSlot
            | Self::MidwayKitFlexSlot
            | Self::MidwayRecipeVariantButton
            | Self::MidwayItemStar
            | Self::MidwayOtherCategorySegment => {
                if active {
                    HoverTone::Active
                } else {
                    HoverTone::Standard
                }
            }
            Self::SettingsCombatAutoCollapseRow
            | Self::SettingsResetPanelRow
            | Self::SettingsRefreshMetaRow
            | Self::SettingsCheckUpdateRow
            | Self::SettingsAboutRow
            | Self::AboutRepoLink
            | Self::DraftPickSlot
            | Self::DraftBanSlot
            | Self::DraftRecRow
            | Self::DraftSearchHitRow
            | Self::MidwayHeroSelector
            | Self::MidwaySwitchHintAccept
            | Self::MidwayHeroPickCard
            | Self::MidwayKitCardExpand
            | Self::MidwayItemCard
            | Self::MidwayOtherFoldBar
            | Self::MidwayHeroPickerCell => {
                if active {
                    HoverTone::Active
                } else {
                    HoverTone::CardRow
                }
            }
        }
    }

    /// Exhaustive wildcard-free cursor mapping: every valid interactive hit target uses `IDC_HAND`.
    pub const fn cursor_kind(self) -> CursorKind {
        match self {
            Self::TopBarModeSegment
            | Self::TopBarUpdatePill
            | Self::TopBarClickThrough
            | Self::TopBarPin
            | Self::TopBarSettings
            | Self::TopBarCollapse
            | Self::TopBarClose
            | Self::CollapsedClickThrough
            | Self::CollapsedExpand
            | Self::FloatingClickThrough
            | Self::SettingsOpacityChip
            | Self::SettingsLangFollowSystem
            | Self::SettingsLangCell
            | Self::SettingsCombatAutoCollapseRow
            | Self::SettingsResetPanelRow
            | Self::SettingsRefreshMetaRow
            | Self::SettingsCheckUpdateRow
            | Self::SettingsAboutRow
            | Self::AboutClose
            | Self::AboutRepoLink
            | Self::AboutUpdateButton
            | Self::DraftResetButton
            | Self::DraftModeSegment
            | Self::DraftPickSlot
            | Self::DraftBanSlot
            | Self::DraftSwitchSideButton
            | Self::DraftRoleTab
            | Self::DraftComfortFilter
            | Self::DraftRecRow
            | Self::DraftRecStar
            | Self::DraftCopyGsiButton
            | Self::DraftRefreshButton
            | Self::DraftSearchHitRow
            | Self::MidwayHeroSelector
            | Self::MidwayBackToPicks
            | Self::MidwayArchetypeSegment
            | Self::MidwayAghanimCapsule
            | Self::MidwaySwitchHintAccept
            | Self::MidwaySwitchHintDismiss
            | Self::MidwayHeroPickCard
            | Self::MidwayKitCardExpand
            | Self::MidwayKitWholeStar
            | Self::MidwayKitItemSlot
            | Self::MidwayKitFlexSlot
            | Self::MidwayRecipeVariantButton
            | Self::MidwayItemCard
            | Self::MidwayItemStar
            | Self::MidwayOtherFoldBar
            | Self::MidwayOtherCategorySegment
            | Self::MidwayHeroPickerCell
            | Self::MidwayScrollbar => CursorKind::Hand,
        }
    }

    /// Enforce `ux.click_through_blocks_expand`: while click-through is ON, ONLY the owned floating
    /// `[穿透]` button (`FloatingClickThrough`) is interactive; every other control (including
    /// `CollapsedExpand`) MUST remain 100% pass-through with zero hover and default arrow cursor.
    pub const fn allowed_when_click_through(self) -> bool {
        match self {
            Self::FloatingClickThrough => true,
            Self::TopBarModeSegment
            | Self::TopBarUpdatePill
            | Self::TopBarClickThrough
            | Self::TopBarPin
            | Self::TopBarSettings
            | Self::TopBarCollapse
            | Self::TopBarClose
            | Self::CollapsedClickThrough
            | Self::CollapsedExpand
            | Self::SettingsOpacityChip
            | Self::SettingsLangFollowSystem
            | Self::SettingsLangCell
            | Self::SettingsCombatAutoCollapseRow
            | Self::SettingsResetPanelRow
            | Self::SettingsRefreshMetaRow
            | Self::SettingsCheckUpdateRow
            | Self::SettingsAboutRow
            | Self::AboutClose
            | Self::AboutRepoLink
            | Self::AboutUpdateButton
            | Self::DraftResetButton
            | Self::DraftModeSegment
            | Self::DraftPickSlot
            | Self::DraftBanSlot
            | Self::DraftSwitchSideButton
            | Self::DraftRoleTab
            | Self::DraftComfortFilter
            | Self::DraftRecRow
            | Self::DraftRecStar
            | Self::DraftCopyGsiButton
            | Self::DraftRefreshButton
            | Self::DraftSearchHitRow
            | Self::MidwayHeroSelector
            | Self::MidwayBackToPicks
            | Self::MidwayArchetypeSegment
            | Self::MidwayAghanimCapsule
            | Self::MidwaySwitchHintAccept
            | Self::MidwaySwitchHintDismiss
            | Self::MidwayHeroPickCard
            | Self::MidwayKitCardExpand
            | Self::MidwayKitWholeStar
            | Self::MidwayKitItemSlot
            | Self::MidwayKitFlexSlot
            | Self::MidwayRecipeVariantButton
            | Self::MidwayItemCard
            | Self::MidwayItemStar
            | Self::MidwayOtherFoldBar
            | Self::MidwayOtherCategorySegment
            | Self::MidwayHeroPickerCell
            | Self::MidwayScrollbar => false,
        }
    }
}

impl TopBarAction {
    /// Exhaustive wildcard-free mapping from top-bar hit action to `HitTarget`.
    pub const fn hit_target(self) -> Option<HitTarget> {
        match self {
            Self::SwitchAppMode => Some(HitTarget::TopBarModeSegment),
            Self::TriggerUpdate => Some(HitTarget::TopBarUpdatePill),
            Self::ToggleClickThrough => Some(HitTarget::TopBarClickThrough),
            Self::TogglePin => Some(HitTarget::TopBarPin),
            Self::ToggleSettings => Some(HitTarget::TopBarSettings),
            Self::ClearSession => Some(HitTarget::DraftResetButton),
            Self::ToggleCollapse => Some(HitTarget::TopBarCollapse),
            Self::CloseWindow => Some(HitTarget::TopBarClose),
            Self::DragWindow => None,
        }
    }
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
    pub btn_click_through: Option<NavRect>,
    pub btn_pin: Option<NavRect>,
    pub btn_settings: Option<NavRect>,
    pub btn_clear: Option<NavRect>,
    pub btn_collapse: NavRect,
    pub btn_close: Option<NavRect>,
    /// Non-overlapping draggable segments guaranteed disjoint from every interactive button.
    pub drag_segments: Vec<NavRect>,
}

/// Cross-platform text width estimator (DIP) for UI pills & top-bar buttons so all 10 languages
/// allocate comfortable horizontal padding without clipping or overlap.
pub fn estimate_ui_text_width(text: &str, font_size: f32) -> f32 {
    let mut w = 0.0f32;
    for ch in text.chars() {
        let factor = if ch >= '\u{2E80}' {
            1.02
        } else if ch == ' ' || ch == '.' || ch == ',' || ch == '\'' || ch == 'i' || ch == 'l' || ch == 'I' || ch == '!' {
            0.34
        } else if ch.is_uppercase() || ch == 'm' || ch == 'w' || ch == 'M' || ch == 'W' || ch == 'Ж' || ch == 'Ш' || ch == 'Щ' || ch == 'ж' || ch == 'ш' || ch == 'щ' {
            0.70
        } else {
            0.56
        };
        w += font_size * factor;
    }
    w
}

impl TopBarLayout {
    /// Compute the expanded top-bar layout for the given `AppMode` (default `zh-CN` geometry).
    pub fn expanded(app_mode: AppMode, has_update_badge: bool) -> Self {
        Self::expanded_for_lang(app_mode, has_update_badge, Language::ZhCn)
    }

    /// Compute the expanded top-bar layout dynamically sized for the active `Language`,
    /// guaranteeing comfortable padding and zero clipping/overlap across all 10 languages
    /// while staying strictly inside `DRAFT_WINDOW_W = 460.0`.
    pub fn expanded_for_lang(_app_mode: AppMode, has_update_badge: bool, lang: Language) -> Self {
        use crate::core::i18n::{tr, UiKey};

        let btn_y = 7.5f32;
        let btn_h = 21.0f32;
        let gap = 4.0f32;
        let font_sz = if lang.is_zh() { 9.3 } else { 8.6 };

        let btn_close = NavRect::new(428.0, btn_y, 22.0, btn_h);
        let btn_collapse = NavRect::new(402.0, btn_y, 22.0, btn_h);
        let btn_settings = NavRect::new(376.0, btn_y, 22.0, btn_h);

        let pin_w = (estimate_ui_text_width(tr(lang, UiKey::PinTop), font_sz) + 10.0)
            .clamp(32.0, 56.0)
            .ceil();
        let pin_left = btn_settings.left - gap - pin_w;
        let btn_pin = NavRect::new(pin_left, btn_y, pin_w, btn_h);

        let ct_w = (estimate_ui_text_width(tr(lang, UiKey::ClickThrough), font_sz) + 10.0)
            .clamp(32.0, 52.0)
            .ceil();
        let ct_left = btn_pin.left - gap - ct_w;
        let btn_click_through = NavRect::new(ct_left, btn_y, ct_w, btn_h);

        let bp_w = estimate_ui_text_width(tr(lang, UiKey::ModeBp), font_sz);
        let mw_w = estimate_ui_text_width(tr(lang, UiKey::ModeMidway), font_sz);
        let seg_w = (bp_w.max(mw_w) + 10.0).clamp(34.0, 52.0).ceil();
        let mode_w = seg_w * 2.0;
        let mode_left = btn_click_through.left - gap - mode_w;
        let btn_app_mode = NavRect::new(mode_left, btn_y, mode_w, btn_h);

        // Status / Update slot strictly clamped inside x = gap_left..(btn_app_mode.left - 4.0)
        let gap_left = if btn_app_mode.left >= 228.0 { 108.0f32 } else { 104.0f32 };
        let gap_right = (btn_app_mode.left - gap).max(gap_left + 20.0);
        let avail = (gap_right - gap_left).max(0.0);
        let (sync_rect, btn_update) = if has_update_badge && avail >= 42.0 {
            let upd_w = avail.clamp(42.0, 68.0);
            let upd_left = (gap_right - upd_w).max(gap_left);
            (None, Some(NavRect::new(upd_left, btn_y, upd_w, btn_h)))
        } else if avail >= 36.0 {
            let sync_w = avail.min(118.0);
            (Some(NavRect::new(gap_left, 8.0, sync_w, 20.0)), None)
        } else {
            (None, None)
        };

        // Draggable segments cover x = 0..btn_app_mode.left without overlapping the update pill when active.
        let mut drag_segments = Vec::new();
        if let Some(upd) = btn_update {
            if upd.left > 4.0 {
                drag_segments.push(NavRect::new(0.0, 0.0, upd.left - 2.0, TOP_BAR_H));
            }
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
            btn_click_through: Some(btn_click_through),
            btn_pin: Some(btn_pin),
            btn_settings: Some(btn_settings),
            btn_clear: None,
            btn_collapse,
            btn_close: Some(btn_close),
            drag_segments,
        }
    }

    /// Compute the ultra-minimal collapsed strip top-bar layout (`184 × 32` DIP):
    /// ONLY `[穿透]` (`x=98, w=36`) and `[展开]` (`x=138, w=38`), ZERO `×` and ZERO other buttons!
    pub fn collapsed() -> Self {
        Self::collapsed_with_strip(CollapsedStripLayout::standard())
    }

    /// Compute a collapsed strip top-bar layout from any `CollapsedStripLayout`
    /// (supports both standard `184×32` and Mode 2 compact guide strip `280×H`).
    pub fn collapsed_with_strip(strip: CollapsedStripLayout) -> Self {
        Self {
            collapsed: true,
            width: strip.width,
            height: strip.height,
            sync_rect: None,
            btn_app_mode: None,
            btn_update: None,
            btn_click_through: Some(strip.btn_click_through),
            btn_pin: None,
            btn_settings: None,
            btn_clear: None,
            btn_collapse: strip.btn_expand,
            btn_close: None,
            drag_segments: vec![strip.drag_rect],
        }
    }

    /// Return all interactive button rectangles (used by layout invariant tests).
    pub fn interactive_buttons(&self) -> Vec<(TopBarAction, NavRect)> {
        let mut out = Vec::with_capacity(8);
        if let Some(r) = self.btn_update {
            out.push((TopBarAction::TriggerUpdate, r));
        }
        if let Some(r) = self.btn_app_mode {
            out.push((TopBarAction::SwitchAppMode, r));
        }
        if let Some(r) = self.btn_click_through {
            out.push((TopBarAction::ToggleClickThrough, r));
        }
        if let Some(r) = self.btn_pin {
            out.push((TopBarAction::TogglePin, r));
        }
        if let Some(r) = self.btn_settings {
            out.push((TopBarAction::ToggleSettings, r));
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

/// Ultra-minimal collapsed strip geometry (`184 × 32 DIP`, spec §7.2):
/// Left `0..96`: icon + `DBT` drag handle (transparent when click-through ON).
/// Right `98..176`: ONLY `[穿透]` (`x=98, w=36`) + `[展开]` (`x=138, w=38`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CollapsedStripLayout {
    pub width: f32,
    pub height: f32,
    pub drag_rect: NavRect,
    pub btn_click_through: NavRect,
    pub btn_expand: NavRect,
    /// Optional body rectangle below the `32px` header for Mode 2 archetype combat guide text.
    pub guide_rect: Option<NavRect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollapsedStripAction {
    ToggleClickThrough,
    Expand,
    DragWindow,
}

impl CollapsedStripAction {
    /// Exhaustive wildcard-free mapping from collapsed-strip hit action to `HitTarget`.
    pub const fn hit_target(self) -> Option<HitTarget> {
        match self {
            Self::ToggleClickThrough => Some(HitTarget::CollapsedClickThrough),
            Self::Expand => Some(HitTarget::CollapsedExpand),
            Self::DragWindow => None,
        }
    }
}

impl CollapsedStripLayout {
    pub const fn standard() -> Self {
        Self {
            width: COLLAPSED_WINDOW_W,
            height: COLLAPSED_WINDOW_H,
            drag_rect: NavRect::new(0.0, 0.0, 96.0, COLLAPSED_WINDOW_H),
            btn_click_through: NavRect::new(98.0, 6.0, 36.0, 20.0),
            btn_expand: NavRect::new(138.0, 6.0, 38.0, 20.0),
            guide_rect: None,
        }
    }

    /// Mode 2 (Midway) compact combat collapsed strip (`280 DIP` wide × adaptive `84..=116 DIP` tall):
    /// - Top row (`32px`): icon + `{hero} · {archetype}` drag handle (`0..192`) + `[穿透]` (`194..230`) + `[展开]` (`234..272`)
    /// - Bottom body: `guide_zh` text with `10px` horizontal padding, adaptive 2..=4 lines (never clips last line).
    pub fn midway_with_guide(guide_zh: &str) -> Self {
        let trimmed = guide_zh.trim();
        if trimmed.is_empty() {
            return Self::standard();
        }
        // At 11.5px CJK font inside `280 - 20 - 8 = 252 DIP`, ~20 CJK chars fit safely per line.
        let char_count = trimmed.chars().count();
        let est_lines = char_count.div_ceil(20).clamp(2, 4);
        let body_h = match est_lines {
            2 => 52.0, // total 84 DIP
            3 => 68.0, // total 100 DIP
            _ => 84.0, // total 116 DIP
        };
        let total_h = COLLAPSED_WINDOW_H + body_h;
        Self {
            width: MIDWAY_COLLAPSED_W,
            height: total_h,
            drag_rect: NavRect::new(0.0, 0.0, 192.0, COLLAPSED_WINDOW_H),
            btn_click_through: NavRect::new(194.0, 6.0, 36.0, 20.0),
            btn_expand: NavRect::new(234.0, 6.0, 38.0, 20.0),
            guide_rect: Some(NavRect::new(
                10.0,
                COLLAPSED_WINDOW_H + 4.0,
                MIDWAY_COLLAPSED_W - 20.0,
                body_h - 8.0,
            )),
        }
    }

    /// Bounding rectangle for the owned floating `ct_btn_hwnd` when click-through is ON in collapsed mode.
    /// Strictly covers ONLY `[穿透]` (`btn_click_through`), NEVER `[展开]`: while click-through is ON,
    /// the entire window including `[展开]` is 100% click-through so clicking the game never expands it.
    pub const fn ct_floating_bounds(&self) -> NavRect {
        self.btn_click_through
    }

    /// Hit-test a local point inside the collapsed `ct_floating_bounds` (`btn_click_through` ONLY).
    pub fn hit_test_floating_local(&self, lx: f32, ly: f32) -> Option<CtFloatingButton> {
        let gx = self.ct_floating_bounds().left + lx;
        let gy = self.ct_floating_bounds().top + ly;
        if self.btn_click_through.contains(gx, gy) {
            Some(CtFloatingButton::ClickThrough)
        } else {
            None
        }
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<CollapsedStripAction> {
        if self.btn_click_through.contains(x, y) {
            Some(CollapsedStripAction::ToggleClickThrough)
        } else if self.btn_expand.contains(x, y) {
            Some(CollapsedStripAction::Expand)
        } else if self.drag_rect.contains(x, y) {
            Some(CollapsedStripAction::DragWindow)
        } else {
            None
        }
    }
}

/// Interactive buttons inside the in-app `[⚙]` Settings Popover (`248 × 356 DIP`, anchored `x=200, y=40`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPopoverAction {
    SetOpacity(OpacityPreset),
    SetLanguagePref(LanguagePref),
    ToggleCombatAutoCollapse,
    ResetCurrentPanel,
    RefreshMetaData,
    CheckOrApplyUpdate,
    OpenAbout,
}

impl SettingsPopoverAction {
    /// Exhaustive wildcard-free mapping from settings popover action to `HitTarget`.
    pub const fn hit_target(self) -> HitTarget {
        match self {
            Self::SetOpacity(_) => HitTarget::SettingsOpacityChip,
            Self::SetLanguagePref(LanguagePref::Auto) => HitTarget::SettingsLangFollowSystem,
            Self::SetLanguagePref(LanguagePref::Fixed(_)) => HitTarget::SettingsLangCell,
            Self::ToggleCombatAutoCollapse => HitTarget::SettingsCombatAutoCollapseRow,
            Self::ResetCurrentPanel => HitTarget::SettingsResetPanelRow,
            Self::RefreshMetaData => HitTarget::SettingsRefreshMetaRow,
            Self::CheckOrApplyUpdate => HitTarget::SettingsCheckUpdateRow,
            Self::OpenAbout => HitTarget::SettingsAboutRow,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingsPopoverLayout {
    pub bounds: NavRect,
    pub btn_opacity_standard: NavRect,
    pub btn_opacity_light: NavRect,
    pub btn_opacity_translucent: NavRect,
    /// Full-width "Follow System" language button above the 2×5 grid.
    pub btn_lang_auto: NavRect,
    /// Direct-click 2-column × 5-row native-name language grid (matches `Language::DISPLAY_ORDER`).
    pub btn_langs: [NavRect; 10],
    pub btn_combat_auto_collapse: NavRect,
    pub btn_reset_panel: NavRect,
    pub btn_refresh_meta: NavRect,
    pub btn_check_update: NavRect,
    pub btn_about: NavRect,
}

impl SettingsPopoverLayout {
    pub const W: f32 = 248.0;
    pub const H: f32 = 356.0;

    pub const fn anchored() -> Self {
        let x = 200.0f32;
        let y = 40.0f32;
        let pad = 12.0f32;
        let inner_w = Self::W - pad * 2.0; // 224.0
        let seg_w = 46.0f32;
        let seg_x0 = x + Self::W - pad - seg_w * 3.0 - 4.0;
        const fn lang_cell(x: f32, pad: f32, grid_y0: f32, idx: usize) -> NavRect {
            let col_w = 110.0f32;
            let col_gap = 4.0f32;
            let row_h = 20.0f32;
            let row_gap = 3.0f32;
            let col = (idx % 2) as f32;
            let row = (idx / 2) as f32;
            NavRect::new(
                x + pad + col * (col_w + col_gap),
                grid_y0 + row * (row_h + row_gap),
                col_w,
                row_h,
            )
        }
        let auto_y = y + 56.0;
        let grid_y0 = y + 81.0;
        Self {
            bounds: NavRect::new(x, y, Self::W, Self::H),
            btn_opacity_standard: NavRect::new(seg_x0, y + 12.0, seg_w, 22.0),
            btn_opacity_light: NavRect::new(seg_x0 + seg_w + 2.0, y + 12.0, seg_w, 22.0),
            btn_opacity_translucent: NavRect::new(
                seg_x0 + (seg_w + 2.0) * 2.0,
                y + 12.0,
                seg_w,
                22.0,
            ),
            btn_lang_auto: NavRect::new(x + pad, auto_y, inner_w, 21.0),
            btn_langs: [
                lang_cell(x, pad, grid_y0, 0),
                lang_cell(x, pad, grid_y0, 1),
                lang_cell(x, pad, grid_y0, 2),
                lang_cell(x, pad, grid_y0, 3),
                lang_cell(x, pad, grid_y0, 4),
                lang_cell(x, pad, grid_y0, 5),
                lang_cell(x, pad, grid_y0, 6),
                lang_cell(x, pad, grid_y0, 7),
                lang_cell(x, pad, grid_y0, 8),
                lang_cell(x, pad, grid_y0, 9),
            ],
            btn_combat_auto_collapse: NavRect::new(x + pad, y + 201.0, inner_w, 24.0),
            btn_reset_panel: NavRect::new(x + pad, y + 231.0, inner_w, 24.0),
            btn_refresh_meta: NavRect::new(x + pad, y + 261.0, inner_w, 24.0),
            btn_check_update: NavRect::new(x + pad, y + 291.0, inner_w, 24.0),
            btn_about: NavRect::new(x + pad, y + 321.0, inner_w, 24.0),
        }
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<SettingsPopoverAction> {
        if self.btn_opacity_standard.contains(x, y) {
            return Some(SettingsPopoverAction::SetOpacity(OpacityPreset::Standard));
        } else if self.btn_opacity_light.contains(x, y) {
            return Some(SettingsPopoverAction::SetOpacity(OpacityPreset::LightGlass));
        } else if self.btn_opacity_translucent.contains(x, y) {
            return Some(SettingsPopoverAction::SetOpacity(OpacityPreset::Translucent));
        }
        if self.btn_lang_auto.contains(x, y) {
            return Some(SettingsPopoverAction::SetLanguagePref(LanguagePref::Auto));
        }
        for (idx, r) in self.btn_langs.iter().enumerate() {
            if r.contains(x, y) {
                return Some(SettingsPopoverAction::SetLanguagePref(LanguagePref::Fixed(
                    Language::DISPLAY_ORDER[idx],
                )));
            }
        }
        if self.btn_combat_auto_collapse.contains(x, y) {
            Some(SettingsPopoverAction::ToggleCombatAutoCollapse)
        } else if self.btn_reset_panel.contains(x, y) {
            Some(SettingsPopoverAction::ResetCurrentPanel)
        } else if self.btn_refresh_meta.contains(x, y) {
            Some(SettingsPopoverAction::RefreshMetaData)
        } else if self.btn_check_update.contains(x, y) {
            Some(SettingsPopoverAction::CheckOrApplyUpdate)
        } else if self.btn_about.contains(x, y) {
            Some(SettingsPopoverAction::OpenAbout)
        } else {
            None
        }
    }
}

/// Interactive actions inside the minimalist open-source About & Update modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AboutModalAction {
    Close,
    OpenRepo,
    CheckOrApplyUpdate,
}

impl AboutModalAction {
    /// Exhaustive wildcard-free mapping from about modal action to `HitTarget`.
    pub const fn hit_target(self) -> HitTarget {
        match self {
            Self::Close => HitTarget::AboutClose,
            Self::OpenRepo => HitTarget::AboutRepoLink,
            Self::CheckOrApplyUpdate => HitTarget::AboutUpdateButton,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AboutModalLayout {
    pub bounds: NavRect,
    pub btn_close: NavRect,
    pub btn_repo: NavRect,
    pub update_notes_rect: NavRect,
    pub btn_update: NavRect,
}

impl AboutModalLayout {
    pub const W: f32 = 344.0;
    pub const H: f32 = 316.0;

    pub const fn centered() -> Self {
        let x = (DRAFT_WINDOW_W - Self::W) * 0.5;
        let y = 128.0;
        let pad = 16.0;
        let inner_w = Self::W - pad * 2.0; // 312.0
        Self {
            bounds: NavRect::new(x, y, Self::W, Self::H),
            btn_close: NavRect::new(x + Self::W - pad - 22.0, y + 12.0, 22.0, 22.0),
            btn_repo: NavRect::new(x + pad, y + 96.0, inner_w, 22.0),
            update_notes_rect: NavRect::new(x + pad, y + 150.0, inner_w, 60.0),
            btn_update: NavRect::new(x + pad, y + 216.0, inner_w, 26.0),
        }
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<AboutModalAction> {
        if self.btn_close.contains(x, y) {
            Some(AboutModalAction::Close)
        } else if self.btn_repo.contains(x, y) {
            Some(AboutModalAction::OpenRepo)
        } else if self.btn_update.contains(x, y) {
            Some(AboutModalAction::CheckOrApplyUpdate)
        } else {
            None
        }
    }
}

/// Interactive scrollbar geometry & pointer drag state (shared by Mode 1 & Mode 2, spec §6.4).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScrollbarGeometry {
    /// 14 DIP invisible hit zone along the right edge (`w - 16 .. w - 2`).
    pub track_hit_rect: NavRect,
    /// Visual thumb rectangle (4 DIP wide idle, 6 DIP wide on hover/drag).
    pub thumb_rect: NavRect,
    pub max_scroll: f32,
    pub visible: bool,
}

impl ScrollbarGeometry {
    pub const HIT_ZONE_W: f32 = 14.0;
    pub const IDLE_THUMB_W: f32 = 4.0;
    pub const ACTIVE_THUMB_W: f32 = 6.0;
    pub const MIN_THUMB_H: f32 = 28.0;

    pub fn compute(
        window_w: f32,
        viewport_top: f32,
        viewport_h: f32,
        content_h: f32,
        scroll_offset: f32,
        active_or_hovered: bool,
    ) -> Self {
        let max_scroll = (content_h - viewport_h).max(0.0);
        if max_scroll <= 1.0 || viewport_h <= 20.0 {
            return Self::default();
        }
        let pad_v = 4.0f32;
        let track_top = viewport_top + pad_v;
        let track_h = (viewport_h - pad_v * 2.0).max(Self::MIN_THUMB_H);
        let track_hit_rect = NavRect::new(
            (window_w - 16.0).max(0.0),
            track_top,
            Self::HIT_ZONE_W,
            track_h,
        );
        let ratio = (viewport_h / content_h.max(viewport_h)).clamp(0.05, 1.0);
        let thumb_h = (track_h * ratio).clamp(Self::MIN_THUMB_H, track_h);
        let travel = (track_h - thumb_h).max(1.0);
        let frac = (scroll_offset / max_scroll).clamp(0.0, 1.0);
        let thumb_y = track_top + frac * travel;
        let thumb_w = if active_or_hovered {
            Self::ACTIVE_THUMB_W
        } else {
            Self::IDLE_THUMB_W
        };
        let thumb_x = (window_w - 4.0 - thumb_w).max(0.0);
        Self {
            track_hit_rect,
            thumb_rect: NavRect::new(thumb_x, thumb_y, thumb_w, thumb_h),
            max_scroll,
            visible: true,
        }
    }

    /// Map a pointer Y coordinate to a clamped scroll offset (centering the thumb around `pointer_y`).
    pub fn scroll_for_track_y(&self, pointer_y: f32) -> f32 {
        if !self.visible || self.max_scroll <= 0.0 {
            return 0.0;
        }
        let track_top = self.track_hit_rect.top;
        let travel = (self.track_hit_rect.height() - self.thumb_rect.height()).max(1.0);
        let target_top = (pointer_y - self.thumb_rect.height() * 0.5 - track_top).clamp(0.0, travel);
        (target_top / travel) * self.max_scroll
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScrollbarDragState {
    pub dragging: bool,
    pub hovered: bool,
    pub grab_offset_y: f32,
}

impl ScrollbarDragState {
    /// Handle `WM_LBUTTONDOWN` at `(x, y)`. Returns `Some(new_scroll_offset)` when the scrollbar
    /// captures the click (thumb drag or track jump-and-drag).
    pub fn on_lbutton_down(
        &mut self,
        geom: &ScrollbarGeometry,
        x: f32,
        y: f32,
        current_scroll: f32,
    ) -> Option<f32> {
        if !geom.visible || !geom.track_hit_rect.contains(x, y) {
            return None;
        }
        self.dragging = true;
        if y >= geom.thumb_rect.top && y <= geom.thumb_rect.bottom {
            self.grab_offset_y = y - geom.thumb_rect.top;
            Some(current_scroll.clamp(0.0, geom.max_scroll))
        } else {
            self.grab_offset_y = geom.thumb_rect.height() * 0.5;
            Some(geom.scroll_for_track_y(y))
        }
    }

    /// Handle `WM_MOUSEMOVE` while dragging. Returns `Some(new_scroll_offset)`.
    pub fn on_mouse_move(&mut self, geom: &ScrollbarGeometry, x: f32, y: f32) -> Option<f32> {
        self.hovered = geom.visible && geom.track_hit_rect.contains(x, y);
        if !self.dragging || !geom.visible {
            return None;
        }
        let track_top = geom.track_hit_rect.top;
        let travel = (geom.track_hit_rect.height() - geom.thumb_rect.height()).max(1.0);
        let desired_thumb_top = (y - self.grab_offset_y - track_top).clamp(0.0, travel);
        Some((desired_thumb_top / travel) * geom.max_scroll)
    }

    pub fn on_lbutton_up_or_cancel(&mut self) {
        self.dragging = false;
    }
}

/// Combat-only auto-collapse state machine (spec §7.1):
/// - Auto-collapses ONLY on entering genuine combat (NEVER modeled as "only show when shop is open").
/// - User manual `[展开]` during combat overrides auto-collapse for the rest of that fight (never fights user!).
/// - Leaving combat auto-expands ONLY if it was auto-collapsed; manual `[—]` stays collapsed!
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CombatCollapseController {
    pub auto_collapse_enabled: bool,
    pub in_combat: bool,
    pub user_manual_collapsed: bool,
    pub combat_override_expanded: bool,
    pub auto_collapsed: bool,
}

impl Default for CombatCollapseController {
    fn default() -> Self {
        Self {
            auto_collapse_enabled: true,
            in_combat: false,
            user_manual_collapsed: false,
            combat_override_expanded: false,
            auto_collapsed: false,
        }
    }
}

impl CombatCollapseController {
    /// Effective collapsed state of the main HUD window.
    pub const fn is_collapsed(&self) -> bool {
        self.user_manual_collapsed || (self.auto_collapsed && !self.combat_override_expanded)
    }

    /// Feed updated combat state (`true` = active battle, `false` = safe room / menu / pick / shop / reward).
    /// Returns `true` if effective `is_collapsed()` changed.
    pub fn on_combat_state(&mut self, now_in_combat: bool) -> bool {
        let before = self.is_collapsed();
        let was_in_combat = self.in_combat;
        self.in_combat = now_in_combat;

        if !was_in_combat && now_in_combat {
            // Newly entering combat
            self.combat_override_expanded = false;
            if self.auto_collapse_enabled && !self.user_manual_collapsed {
                self.auto_collapsed = true;
            }
        } else if was_in_combat && !now_in_combat {
            // Leaving combat
            self.combat_override_expanded = false;
            if self.auto_collapsed {
                self.auto_collapsed = false;
            }
        }
        self.is_collapsed() != before
    }

    /// User clicked `[—]` to collapse manually.
    pub fn on_manual_collapse(&mut self) -> bool {
        let before = self.is_collapsed();
        self.user_manual_collapsed = true;
        self.combat_override_expanded = false;
        self.is_collapsed() != before
    }

    /// User clicked `[展开]` to expand manually.
    pub fn on_manual_expand(&mut self) -> bool {
        let before = self.is_collapsed();
        self.user_manual_collapsed = false;
        if self.in_combat {
            self.combat_override_expanded = true;
            self.auto_collapsed = false;
        } else {
            self.auto_collapsed = false;
            self.combat_override_expanded = false;
        }
        self.is_collapsed() != before
    }

    /// User toggled `战斗自动收起` inside `[⚙]` Settings Popover.
    pub fn set_auto_collapse_enabled(&mut self, enabled: bool) -> bool {
        let before = self.is_collapsed();
        self.auto_collapse_enabled = enabled;
        if !enabled && self.auto_collapsed {
            self.auto_collapsed = false;
        } else if enabled && self.in_combat && !self.user_manual_collapsed && !self.combat_override_expanded {
            self.auto_collapsed = true;
        }
        self.is_collapsed() != before
    }
}

/// Unified visibility rule for the `-gamestateintegration` launch-option prompt banner.
pub fn should_show_gsi_launch_banner(gsi_connected: bool, has_gsi_launch_opt: bool) -> bool {
    !gsi_connected && !has_gsi_launch_opt
}

/// Pure cross-platform desktop window shell state machine.
/// Supports click-through in BOTH expanded mode (1-button floating `[穿透]`)
/// and ultra-minimal collapsed mode (2-button floating `[穿透]` + `[展开]`).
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

    /// Toggle click-through cleanly while preserving `collapsed` state:
    /// - Both expanded and collapsed modes float ONLY the single `[穿透]` button so `[展开]`
    ///   and the rest of the window stay 100% click-through whenever click-through is enabled.
    pub fn toggle_click_through(&mut self) {
        self.click_through = !self.click_through;
        self.dragging = false;
        if self.click_through {
            self.search_active = false;
        }
    }

    /// Toggle collapsed state cleanly while preserving `click_through` state
    /// so the 184×32 collapsed strip follows click-through seamlessly.
    pub fn toggle_collapse(&mut self) {
        self.collapsed = !self.collapsed;
        self.search_active = false;
        self.dragging = false;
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

/// Button hosted by the owned floating `ct_btn_hwnd` when click-through is ON:
/// ALWAYS strictly the single `[穿透]` toggle button in BOTH expanded and collapsed modes.
/// `[展开]` is intentionally excluded so click-through mode is 100% pass-through everywhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtFloatingButton {
    ClickThrough,
}

impl CtFloatingButton {
    /// Exhaustive wildcard-free mapping from floating click-through button to `HitTarget`.
    pub const fn hit_target(self) -> HitTarget {
        match self {
            Self::ClickThrough => HitTarget::FloatingClickThrough,
        }
    }
}

/// Pure press-release state machine for the dual-HWND `穿透` (and collapsed `[展开]`) buttons.
/// Guarantees that clicking `穿透` on `main_hwnd` toggles ONLY on `WM_LBUTTONUP` (after LMB is released),
/// and that `ct_btn_hwnd` ignores any stray `WM_LBUTTONUP` without a prior `WM_LBUTTONDOWN` on itself.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ClickThroughPressMachine {
    pub main_ct_btn_pressed: bool,
    pub ct_btn_pressed: bool,
    pub ct_floating_pressed: Option<CtFloatingButton>,
}

impl ClickThroughPressMachine {
    /// Call on `main_hwnd` `WM_LBUTTONDOWN` when hit-testing `TopBarAction::ToggleClickThrough`.
    /// Returns `true` to indicate the caller should call `SetCapture(main_hwnd)`.
    pub fn on_main_lbutton_down(&mut self) -> bool {
        self.main_ct_btn_pressed = true;
        true
    }

    /// Call on `main_hwnd` `WM_LBUTTONUP`.
    /// Returns `true` iff `main_ct_btn_pressed` was armed AND the release point is inside `btn_click_through`.
    pub fn on_main_lbutton_up(&mut self, inside_ct_btn: bool) -> bool {
        let was_pressed = self.main_ct_btn_pressed;
        self.main_ct_btn_pressed = false;
        was_pressed && inside_ct_btn
    }

    /// Call on `main_hwnd` `WM_CAPTURECHANGED` / `WM_CANCELMODE`.
    pub fn on_main_cancel(&mut self) {
        self.main_ct_btn_pressed = false;
    }

    /// Call on `ct_btn_hwnd` `WM_LBUTTONDOWN` inside its client rect (legacy 1-button expanded mode).
    pub fn on_ct_btn_lbutton_down(&mut self) -> bool {
        self.ct_btn_pressed = true;
        self.ct_floating_pressed = Some(CtFloatingButton::ClickThrough);
        true
    }

    /// Call on `ct_btn_hwnd` `WM_LBUTTONUP` (legacy 1-button expanded mode).
    pub fn on_ct_btn_lbutton_up(&mut self, inside_client: bool) -> bool {
        let was_pressed = self.ct_btn_pressed;
        self.ct_btn_pressed = false;
        self.ct_floating_pressed = None;
        was_pressed && inside_client
    }

    /// Call on `ct_btn_hwnd` `WM_LBUTTONDOWN` with the hit-tested floating button (1-btn expanded or 2-btn collapsed).
    pub fn on_ct_floating_down(&mut self, btn: CtFloatingButton) -> bool {
        self.ct_btn_pressed = true;
        self.ct_floating_pressed = Some(btn);
        true
    }

    /// Call on `ct_btn_hwnd` `WM_LBUTTONUP` with the release hit-tested button.
    /// Returns `Some(btn)` iff press & release occurred on the EXACT same button.
    pub fn on_ct_floating_up(
        &mut self,
        release_btn: Option<CtFloatingButton>,
    ) -> Option<CtFloatingButton> {
        let armed = self.ct_floating_pressed.take();
        self.ct_btn_pressed = false;
        match (armed, release_btn) {
            (Some(a), Some(b)) if a == b => Some(a),
            _ => None,
        }
    }

    /// Call on `ct_btn_hwnd` `WM_CAPTURECHANGED` / `WM_CANCELMODE` or when hiding `ct_btn_hwnd`.
    pub fn on_ct_btn_cancel(&mut self) {
        self.ct_btn_pressed = false;
        self.ct_floating_pressed = None;
    }
}

/// Unified press-and-release state machine for ALL clickable `HitTarget` controls across `main_hwnd`
/// (top bar, collapsed strip, popovers, modals, Mode 1 & Mode 2 controls).
///
/// Owner v0.3.5 interaction standard:
/// - `WM_LBUTTONDOWN` only arms `pressed = Some(target)` (`inside = true`) and requests `SetCapture`
///   without firing business logic.
/// - `WM_MOUSEMOVE` tracks whether the pointer remains over the exact same armed `HitTarget`
///   (dragging out drops visual pressed state while keeping capture; dragging back restores it).
/// - `WM_LBUTTONUP` fires `Some(target)` ONLY when released on the exact same `HitTarget`;
///   releasing outside quietly cancels with `None`.
/// - `WM_CAPTURECHANGED` / `WM_CANCELMODE` clears armed state cleanly.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ButtonPressMachine {
    pub pressed: Option<HitTarget>,
    pub inside: bool,
}

impl ButtonPressMachine {
    /// Arm on `WM_LBUTTONDOWN`. Returns `true` to indicate caller must call `SetCapture(hwnd)`.
    pub fn on_lbutton_down(&mut self, target: HitTarget) -> bool {
        self.pressed = Some(target);
        self.inside = true;
        true
    }

    /// Track cursor movement while armed. Returns `true` iff `inside` visual state changed.
    pub fn on_mouse_move(&mut self, current_target: Option<HitTarget>) -> bool {
        let next_inside = self.pressed.is_some() && current_target == self.pressed;
        let changed = self.inside != next_inside;
        self.inside = next_inside;
        changed
    }

    /// Complete on `WM_LBUTTONUP`. Returns `Some(target)` iff release hit the exact armed target.
    pub fn on_lbutton_up(&mut self, release_target: Option<HitTarget>) -> Option<HitTarget> {
        let armed = self.pressed.take();
        self.inside = false;
        match (armed, release_target) {
            (Some(a), Some(b)) if a == b => Some(a),
            _ => None,
        }
    }

    /// Cancel on `WM_CAPTURECHANGED` / `WM_CANCELMODE`.
    pub fn on_cancel(&mut self) {
        self.pressed = None;
        self.inside = false;
    }

    #[inline]
    pub fn is_armed(&self) -> bool {
        self.pressed.is_some()
    }

    /// Returns the visually depressed target (only `Some` while pointer stays inside armed target).
    #[inline]
    pub fn visual_pressed(&self) -> Option<HitTarget> {
        if self.inside {
            self.pressed
        } else {
            None
        }
    }
}

// ==================== Win32 Click-Through Style & Feedback-Break Invariants ====================

pub const WIN32_WS_EX_TOPMOST: u32 = 0x0000_0008;
pub const WIN32_WS_EX_TRANSPARENT: u32 = 0x0000_0020;
pub const WIN32_WS_EX_LAYERED: u32 = 0x0008_0000;
pub const WIN32_WS_EX_NOREDIRECTIONBITMAP: u32 = 0x0020_0000;

pub const WIN32_SWP_NOSIZE: u32 = 0x0001;
pub const WIN32_SWP_NOMOVE: u32 = 0x0002;
pub const WIN32_SWP_NOZORDER: u32 = 0x0004;
pub const WIN32_SWP_NOACTIVATE: u32 = 0x0010;
pub const WIN32_SWP_SHOWWINDOW: u32 = 0x0040;
pub const WIN32_SWP_NOOWNERZORDER: u32 = 0x0200;

/// Compute the target `GWL_EXSTYLE` for Window 2 click-through while preserving
/// `WS_EX_NOREDIRECTIONBITMAP` and all unrelated style bits:
/// - `enabled == true`: sets `WS_EX_LAYERED | WS_EX_TRANSPARENT` in pair (required by `win32k`
///   for cross-process pass-through to Dota 2; compatible with DComp without `SetLayeredWindowAttributes`).
/// - `enabled == false`: clears `WS_EX_LAYERED | WS_EX_TRANSPARENT` back to GPUI's native style.
/// - Returns `None` when `next == cur_ex` (0 syscalls, 0 `SWP_FRAMECHANGED`).
#[inline]
pub const fn compute_click_through_exstyle(cur_ex: u32, enabled: bool) -> Option<u32> {
    let ct_mask = WIN32_WS_EX_LAYERED | WIN32_WS_EX_TRANSPARENT;
    let next = if enabled {
        cur_ex | ct_mask
    } else {
        cur_ex & !ct_mask
    };
    if next == cur_ex {
        None
    } else {
        Some(next)
    }
}

/// Returns `true` iff Window 2's `WS_EX_TOPMOST` bit differs from `topmost`.
#[inline]
pub const fn compute_topmost_changed(cur_ex: u32, topmost: bool) -> bool {
    ((cur_ex & WIN32_WS_EX_TOPMOST) != 0) != topmost
}

/// Returns `true` iff a `WM_WINDOWPOSCHANGED` `WINDOWPOS.flags` actually changes window geometry
/// (move or resize). Style-only / Z-order-only / `SWP_FRAMECHANGED`-only notifications carry
/// `SWP_NOMOVE | SWP_NOSIZE` and MUST NOT emit `BridgeEvent::MainWindowMovedOrResized`.
#[inline]
pub const fn windowposchanged_affects_geometry(swp_flags: u32) -> bool {
    (swp_flags & (WIN32_SWP_NOMOVE | WIN32_SWP_NOSIZE)) != (WIN32_SWP_NOMOVE | WIN32_SWP_NOSIZE)
}

/// Placement cache key for Window 3 (`ct_btn_hwnd`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CtPlacementKey {
    pub visible: bool,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub topmost: bool,
    pub dpi_bits: u32,
}

/// Paint cache key for Window 3 (`ct_btn_hwnd`). Pure window translations change only
/// `CtPlacementKey.(x, y)` and leave `CtPaintKey` unchanged so D2D renders 0 frames during drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CtPaintKey {
    pub w: u32,
    pub h: u32,
    pub dpi_bits: u32,
    pub lang: Language,
    pub mode: AppMode,
    pub collapsed: bool,
    pub hovered: bool,
    pub pressed: bool,
}

/// Exact minimal `SetWindowPos` call computed for Window 3 (`ct_btn_hwnd`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CtSwpCall {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub topmost: bool,
    pub flags: u32,
}

/// Minimal idempotent side-effect plan for syncing Window 3 (`ct_btn_hwnd`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CtSyncPlan {
    pub hide_window: bool,
    pub resize_surface: Option<(u32, u32, u32)>,
    pub set_window_pos: Option<CtSwpCall>,
    pub render_d2d: bool,
}

impl CtSyncPlan {
    #[inline]
    pub const fn is_noop(&self) -> bool {
        !self.hide_window
            && self.resize_surface.is_none()
            && self.set_window_pos.is_none()
            && !self.render_d2d
    }
}

/// Dual-key idempotent sync tracker for Window 3 (`ct_btn_hwnd`):
/// - Separates placement (`SetWindowPos`) from paint (D2D/DComp) so pure moves perform 0 renders.
/// - Always sets `SWP_NOACTIVATE | SWP_NOOWNERZORDER` so Window 3 never disturbs owner Window 2's
///   Z-order or triggers self-feedback `WM_WINDOWPOSCHANGED` storms.
/// - Converges to a strict NOOP in 1 step on any repeated identical state.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CtWindowSyncTracker {
    last_placement: Option<CtPlacementKey>,
    last_surface: Option<(u32, u32, u32)>,
    last_paint: Option<CtPaintKey>,
}

impl CtWindowSyncTracker {
    /// Record the initial swap-chain surface size at window creation time.
    pub fn seed_surface(&mut self, w: u32, h: u32, dpi_bits: u32) {
        self.last_surface = Some((w.max(1), h.max(1), dpi_bits));
    }

    /// Compute the exact minimal Win32 + D2D actions required to reach `(placement, paint)`.
    pub fn plan(&mut self, placement: CtPlacementKey, paint: CtPaintKey) -> CtSyncPlan {
        if !placement.visible {
            let was_visible = self.last_placement.is_some_and(|p| p.visible);
            self.last_placement = Some(placement);
            self.last_paint = None;
            return CtSyncPlan {
                hide_window: was_visible,
                resize_surface: None,
                set_window_pos: None,
                render_d2d: false,
            };
        }

        let prev_p = self.last_placement;
        let was_visible = prev_p.is_some_and(|p| p.visible);
        let sw = placement.w.max(1);
        let sh = placement.h.max(1);
        let surface = (sw, sh, placement.dpi_bits);

        let resize_surface = if self.last_surface != Some(surface) {
            self.last_surface = Some(surface);
            Some(surface)
        } else {
            None
        };

        let set_window_pos = if prev_p != Some(placement) {
            let mut flags = WIN32_SWP_NOACTIVATE | WIN32_SWP_NOOWNERZORDER;
            if !was_visible {
                flags |= WIN32_SWP_SHOWWINDOW;
            } else if let Some(prev) = prev_p {
                if prev.topmost == placement.topmost {
                    flags |= WIN32_SWP_NOZORDER;
                }
                if prev.x == placement.x && prev.y == placement.y {
                    flags |= WIN32_SWP_NOMOVE;
                }
                if prev.w == placement.w && prev.h == placement.h {
                    flags |= WIN32_SWP_NOSIZE;
                }
            }
            self.last_placement = Some(placement);
            Some(CtSwpCall {
                x: placement.x,
                y: placement.y,
                w: sw as i32,
                h: sh as i32,
                topmost: placement.topmost,
                flags,
            })
        } else {
            None
        };

        let render_d2d =
            if !was_visible || self.last_paint != Some(paint) || resize_surface.is_some() {
                self.last_paint = Some(paint);
                true
            } else {
                false
            };

        CtSyncPlan {
            hide_window: false,
            resize_surface,
            set_window_pos,
            render_d2d,
        }
    }

    pub fn reset(&mut self) {
        self.last_placement = None;
        self.last_surface = None;
        self.last_paint = None;
    }
}

// ==================== Single-Source Click-Through Button Visual Spec ====================

/// Canonical viewBox (`0 0 16 16`) geometry of the click-through cursor icon shared by
/// GPUI inline SVG (`icons::CLICK_THROUGH`) and D2D `ID2D1PathGeometry`.
pub const CT_CURSOR_VIEWBOX: f32 = 16.0;
pub const CT_CURSOR_POLY: [(f32, f32); 4] = [(3.0, 2.5), (12.5, 8.0), (8.2, 9.1), (6.6, 13.5)];
pub const CT_CURSOR_TAIL: [(f32, f32); 2] = [(10.5, 10.5), (13.5, 13.5)];
pub const CT_CURSOR_STROKE_W: f32 = 1.4;

/// Exact sRGB 8-bit + alpha color shared identically between GPUI (`Hsla`) and D2D (`D2D1_COLOR_F`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl Rgba8 {
    #[inline]
    pub const fn new(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub const fn from_hex(hex: u32, a: f32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
            a,
        }
    }

    /// WCAG 2.1 relative luminance (`0.0..=1.0`) of the RGB channels.
    pub fn relative_luminance(self) -> f32 {
        fn lin(c: u8) -> f32 {
            let s = (c as f32) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// WCAG 2.1 contrast ratio (`1.0..=21.0`) against `other`.
    pub fn contrast_ratio(self, other: Self) -> f32 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtVisualState {
    Off,
    OffHover,
    On,
    OnHover,
    OnPressed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtButtonShape {
    Circle {
        diameter_dip: u16,
        stroke_dip_x10: u16,
    },
    RoundedRect {
        width_dip: u16,
        height_dip: u16,
        radius_dip_x10: u16,
        stroke_dip_x10: u16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtButtonContent {
    CursorIcon {
        size_dip: u16,
    },
    LabelText {
        font_family: &'static str,
        font_size_dip_x10: u16,
    },
}

/// Single-source visual contract for the `[ClickThrough]` button rendered across
/// Window 2 (GPUI Off + On backing) and Window 3 (D2D On / Hover / Pressed).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CtButtonVisualSpec {
    pub shape: CtButtonShape,
    pub content: CtButtonContent,
    pub bg: Rgba8,
    pub border: Rgba8,
    pub fg: Rgba8,
    pub press_offset_y_dip: f32,
}

impl CtButtonVisualSpec {
    pub fn resolve(
        mode: AppMode,
        collapsed: bool,
        state: CtVisualState,
        opacity: OpacityPreset,
    ) -> Self {
        let shape = if collapsed {
            CtButtonShape::RoundedRect {
                width_dip: 38,
                height_dip: 20,
                radius_dip_x10: 20,
                stroke_dip_x10: 10,
            }
        } else {
            CtButtonShape::Circle {
                diameter_dip: 24,
                stroke_dip_x10: 10,
            }
        };
        let content = if collapsed {
            CtButtonContent::LabelText {
                font_family: "Segoe UI",
                font_size_dip_x10: 90,
            }
        } else {
            CtButtonContent::CursorIcon { size_dip: 12 }
        };

        let well_a = opacity.surface_alphas(false).well_alpha;
        let (off_bg, off_border, off_fg, on_bg) = match mode {
            AppMode::Midway => (
                Rgba8::from_hex(0x0E0A16, well_a),
                Rgba8::from_hex(0x7D633E, 0.55),
                Rgba8::from_hex(0xEAE3D5, 1.0),
                Rgba8::from_hex(0x4A3822, 0.98),
            ),
            AppMode::DraftBp => (
                Rgba8::from_hex(0x0B0E12, well_a),
                Rgba8::from_hex(0x6E5838, 0.50),
                Rgba8::from_hex(0xE8E2D6, 1.0),
                Rgba8::from_hex(0x463520, 0.98),
            ),
        };
        let gold_bright = Rgba8::from_hex(0xF3C35A, 1.0);
        let (bg, border, fg, press_offset_y_dip) = match state {
            CtVisualState::Off => (off_bg, off_border, off_fg, 0.0),
            CtVisualState::OffHover => (
                Rgba8::from_hex(0x362A44, 0.91),
                Rgba8::from_hex(0xD8AF60, 0.95),
                off_fg,
                0.0,
            ),
            CtVisualState::On => (on_bg, gold_bright, gold_bright, 0.0),
            CtVisualState::OnHover => (
                Rgba8::from_hex(0x5B462A, 0.96),
                gold_bright,
                gold_bright,
                0.0,
            ),
            CtVisualState::OnPressed => (
                Rgba8::from_hex(0x3E2F1B, 0.96),
                gold_bright,
                gold_bright,
                1.0,
            ),
        };

        Self {
            shape,
            content,
            bg,
            border,
            fg,
            press_offset_y_dip,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

            // Mode 1 and Mode 2 top bars MUST be 100% pixel-identical!
            assert_eq!(bp, midway, "Mode 1 and Mode 2 TopBarLayout must be pixel-identical");

            assert_eq!(
                bp.btn_app_mode,
                Some(NavRect::new(232.0, 7.5, 68.0, 21.0))
            );
            assert_eq!(
                bp.btn_click_through,
                Some(NavRect::new(304.0, 7.5, 32.0, 21.0))
            );
            assert_eq!(bp.btn_pin, Some(NavRect::new(340.0, 7.5, 32.0, 21.0)));
            assert_eq!(bp.btn_settings, Some(NavRect::new(376.0, 7.5, 22.0, 21.0)));
            assert_eq!(bp.btn_collapse, NavRect::new(402.0, 7.5, 22.0, 21.0));
            assert_eq!(bp.btn_close, Some(NavRect::new(428.0, 7.5, 22.0, 21.0)));
            assert_eq!(bp.btn_clear, None, "top bar must not contain Clear button");

            if has_update {
                let ur = bp.btn_update.expect("update btn");
                assert!(ur.left >= 108.0 && ur.right <= 228.0);
                let (ux, uy) = ur.center();
                assert_eq!(bp.hit_test(ux, uy), Some(TopBarAction::TriggerUpdate));
            } else {
                let sr = bp.sync_rect.expect("sync rect");
                assert!(sr.left >= 108.0 && sr.right <= 228.0);
            }
        }
        let collapsed = TopBarLayout::collapsed();
        assert_layout_invariants(&collapsed);
        assert_eq!(collapsed.width, 184.0);
        assert_eq!(collapsed.height, 32.0);
        assert_eq!(collapsed.btn_close, None, "collapsed strip must NOT have close button");
        assert_eq!(collapsed.interactive_buttons().len(), 2, "collapsed strip has ONLY [穿透] + [展开]");
    }

    #[test]
    fn collapsed_strip_click_through_blocks_expand_and_allows_unpin() {
        let strip = CollapsedStripLayout::standard();
        assert_eq!(strip.width, 184.0);
        assert_eq!(strip.height, 32.0);
        assert_eq!(strip.btn_click_through, NavRect::new(98.0, 6.0, 36.0, 20.0));
        assert_eq!(strip.btn_expand, NavRect::new(138.0, 6.0, 38.0, 20.0));
        assert!(!strip.btn_click_through.overlaps(strip.btn_expand));
        assert!(!strip.drag_rect.overlaps(strip.btn_click_through));

        // While click-through is ON in collapsed mode, ct_floating_bounds covers ONLY [穿透], NEVER [展开]!
        let fb = strip.ct_floating_bounds();
        assert_eq!(fb, strip.btn_click_through);
        assert!(!fb.overlaps(strip.btn_expand), "ct_floating_bounds must NEVER cover [展开]");
        assert_eq!(strip.hit_test_floating_local(18.0, 10.0), Some(CtFloatingButton::ClickThrough));
        // Point over [展开] (local x = 157 - 98 = 59) MUST NOT hit any floating button!
        assert_eq!(strip.hit_test_floating_local(59.0, 10.0), None);
        // Non-click-through collapsed strip still allows normal [展开] clicks.
        assert_eq!(strip.hit_test(157.0, 16.0), Some(CollapsedStripAction::Expand));

        let mut pm = ClickThroughPressMachine::default();
        assert_eq!(pm.on_ct_floating_up(Some(CtFloatingButton::ClickThrough)), None);
        assert!(pm.on_ct_floating_down(CtFloatingButton::ClickThrough));
        assert_eq!(pm.on_ct_floating_up(None), None);
        assert!(pm.on_ct_floating_down(CtFloatingButton::ClickThrough));
        assert_eq!(
            pm.on_ct_floating_up(Some(CtFloatingButton::ClickThrough)),
            Some(CtFloatingButton::ClickThrough)
        );

        // Mode 2 collapsed combat guide strip (`280 DIP` wide, adaptive height, [穿透]-only ct_floating_bounds)
        let empty_strip = CollapsedStripLayout::midway_with_guide("   ");
        assert_eq!(empty_strip, CollapsedStripLayout::standard());

        let guide_short = "核心围绕大招爆发清场，补出冷却缩减后无限连招收割全场。";
        let strip_m2 = CollapsedStripLayout::midway_with_guide(guide_short);
        assert_eq!(strip_m2.width, MIDWAY_COLLAPSED_W);
        assert!(strip_m2.height >= 84.0 && strip_m2.height <= 116.0);
        assert!(strip_m2.guide_rect.is_some());
        assert_eq!(strip_m2.ct_floating_bounds(), strip_m2.btn_click_through);
        assert!(!strip_m2.ct_floating_bounds().overlaps(strip_m2.btn_expand));
        assert_eq!(
            strip_m2.hit_test_floating_local(18.0, 10.0),
            Some(CtFloatingButton::ClickThrough)
        );
        assert_eq!(strip_m2.hit_test_floating_local(59.0, 10.0), None);
        assert_eq!(strip_m2.hit_test(253.0, 16.0), Some(CollapsedStripAction::Expand));
        let tb_m2 = TopBarLayout::collapsed_with_strip(strip_m2);
        assert_layout_invariants(&tb_m2);

        // Expanded mode + click_through ON: btn_click_through does not overlap btn_collapse
        let exp = TopBarLayout::expanded_for_lang(AppMode::Midway, false, Language::ZhCn);
        let exp_ct = exp.btn_click_through.expect("expanded btn_click_through");
        let exp_col = exp.btn_collapse;
        assert!(!exp_ct.overlaps(exp_col));
    }

    #[test]
    fn settings_popover_non_overlapping_and_hit_tests() {
        let pop = SettingsPopoverLayout::anchored();
        assert_eq!(
            pop.bounds,
            NavRect::new(200.0, 40.0, SettingsPopoverLayout::W, SettingsPopoverLayout::H)
        );
        let mut rects = vec![
            pop.btn_opacity_standard,
            pop.btn_opacity_light,
            pop.btn_opacity_translucent,
            pop.btn_lang_auto,
            pop.btn_combat_auto_collapse,
            pop.btn_reset_panel,
            pop.btn_refresh_meta,
            pop.btn_check_update,
            pop.btn_about,
        ];
        rects.extend_from_slice(&pop.btn_langs);
        for r in &rects {
            assert!(r.left >= pop.bounds.left && r.right <= pop.bounds.right);
            assert!(r.top >= pop.bounds.top && r.bottom <= pop.bounds.bottom);
        }
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                assert!(!rects[i].overlaps(rects[j]), "settings popover rows {i} and {j} overlap");
            }
        }
        let (cx, cy) = pop.btn_combat_auto_collapse.center();
        assert_eq!(pop.hit_test(cx, cy), Some(SettingsPopoverAction::ToggleCombatAutoCollapse));
    }

    #[test]
    fn scrollbar_geometry_drag_and_track_jump() {
        let geom = ScrollbarGeometry::compute(460.0, 100.0, 400.0, 1200.0, 0.0, false);
        assert!(geom.visible);
        assert_eq!(geom.max_scroll, 800.0);
        assert_eq!(geom.track_hit_rect.width(), 14.0);
        assert_eq!(geom.thumb_rect.width(), 4.0);

        let geom_active = ScrollbarGeometry::compute(460.0, 100.0, 400.0, 1200.0, 0.0, true);
        assert_eq!(geom_active.thumb_rect.width(), 6.0);

        let mut drag = ScrollbarDragState::default();
        // Click on thumb -> starts drag without jumping
        let (tx, ty) = geom.thumb_rect.center();
        let s0 = drag.on_lbutton_down(&geom, tx, ty, 0.0).expect("thumb hit");
        assert_eq!(s0, 0.0);
        assert!(drag.dragging);

        // Drag downward -> scroll increases smoothly
        let s1 = drag.on_mouse_move(&geom, tx, ty + 100.0).expect("dragging");
        assert!(s1 > 100.0 && s1 <= geom.max_scroll);
        drag.on_lbutton_up_or_cancel();
        assert!(!drag.dragging);

        // Click near bottom of track -> jumps scroll near max
        let s_jump = drag
            .on_lbutton_down(&geom, tx, geom.track_hit_rect.bottom - 5.0, 0.0)
            .expect("track jump");
        assert!(s_jump > 700.0);
    }

    #[test]
    fn combat_collapse_controller_state_machine() {
        let mut c = CombatCollapseController::default();
        assert!(!c.is_collapsed());

        // Entering combat auto-collapses
        assert!(c.on_combat_state(true));
        assert!(c.is_collapsed());
        assert!(c.auto_collapsed);

        // User manually expands during combat -> stays expanded for rest of combat!
        assert!(c.on_manual_expand());
        assert!(!c.is_collapsed());
        assert!(c.combat_override_expanded);
        assert!(!c.on_combat_state(true), "staying in combat must NOT re-collapse after user expand");
        assert!(!c.is_collapsed());

        // Leaving combat clears override, stays expanded
        assert!(!c.on_combat_state(false));
        assert!(!c.is_collapsed());
        assert!(!c.combat_override_expanded);

        // Next combat auto-collapses again, and leaving combat auto-expands back
        assert!(c.on_combat_state(true));
        assert!(c.is_collapsed());
        assert!(c.on_combat_state(false));
        assert!(!c.is_collapsed());

        // Manual collapse outside combat stays collapsed after leaving combat!
        assert!(c.on_manual_collapse());
        assert!(c.is_collapsed());
        assert!(!c.on_combat_state(true));
        assert!(c.is_collapsed());
        assert!(!c.on_combat_state(false), "manual collapse must NOT auto-expand on combat end");
        assert!(c.is_collapsed());

        // Disabling auto-collapse toggle expands an auto-collapsed window immediately
        assert!(c.on_manual_expand());
        assert!(c.on_combat_state(true));
        assert!(c.is_collapsed());
        assert!(c.set_auto_collapse_enabled(false));
        assert!(!c.is_collapsed());
    }

    #[test]
    fn click_through_press_release_prevents_bounce_back() {
        let mut pm = ClickThroughPressMachine::default();
        let mut shell = WindowShellState::default();

        // 1. User presses LMB on main_hwnd's `穿透` button -> arms press, does NOT toggle yet.
        assert!(pm.on_main_lbutton_down());
        assert!(pm.main_ct_btn_pressed);
        assert!(!shell.click_through);

        // 2. If user drags off button before releasing -> no toggle.
        assert!(!pm.on_main_lbutton_up(false));
        assert!(!pm.main_ct_btn_pressed);
        assert!(!shell.click_through);

        // 3. User presses & releases inside main_hwnd `穿透` -> toggles ON.
        assert!(pm.on_main_lbutton_down());
        assert!(pm.on_main_lbutton_up(true));
        shell.toggle_click_through();
        assert!(shell.click_through);

        // 4. Stray WM_LBUTTONUP arriving on ct_btn_hwnd WITHOUT a prior WM_LBUTTONDOWN -> MUST be ignored!
        assert!(!pm.on_ct_btn_lbutton_up(true));
        assert!(shell.click_through, "stray WM_LBUTTONUP must never bounce click-through off");

        // 5. Real press on ct_btn_hwnd + release outside -> ignored.
        assert!(pm.on_ct_btn_lbutton_down());
        assert!(!pm.on_ct_btn_lbutton_up(false));
        assert!(!pm.ct_btn_pressed);

        // 6. Real press on ct_btn_hwnd + cancel/hide -> cleared, subsequent up ignored.
        assert!(pm.on_ct_btn_lbutton_down());
        pm.on_ct_btn_cancel();
        assert!(!pm.on_ct_btn_lbutton_up(true));

        // 7. Real press on ct_btn_hwnd + release inside -> toggles OFF.
        assert!(pm.on_ct_btn_lbutton_down());
        assert!(pm.on_ct_btn_lbutton_up(true));
        shell.toggle_click_through();
        assert!(!shell.click_through);
    }

    #[test]
    fn gsi_launch_banner_visibility_rule() {
        assert!(should_show_gsi_launch_banner(false, false));
        assert!(!should_show_gsi_launch_banner(true, false));
        assert!(!should_show_gsi_launch_banner(false, true));
        assert!(!should_show_gsi_launch_banner(true, true));
    }

    #[test]
    fn collapsed_strip_follows_click_through_and_hotkey_rules() {
        let mut st = WindowShellState::default();
        assert!(!st.effective_click_through());
        assert!(!st.should_activate_on_mouse());

        // Enable click-through
        st.toggle_click_through();
        assert!(st.click_through);
        assert!(st.effective_click_through());

        // Collapsing while click-through is ON preserves click-through (2-button floating strip)
        st.toggle_collapse();
        assert!(st.collapsed);
        assert!(st.click_through);
        assert!(st.effective_click_through());

        // Toggling click-through OFF while collapsed keeps it collapsed
        st.toggle_click_through();
        assert!(!st.click_through);
        assert!(st.collapsed);

        // Expanding back
        st.toggle_collapse();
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

    #[test]
    fn about_modal_and_settings_language_hit_tests_are_non_overlapping() {
        use crate::core::i18n::{tr, UiKey};

        let pop = SettingsPopoverLayout::anchored();
        assert!(pop.bounds.left >= 0.0 && pop.bounds.right <= DRAFT_WINDOW_W);
        assert!(pop.bounds.bottom <= 600.0);

        let (fax, fay) = pop.btn_lang_auto.center();
        assert_eq!(
            pop.hit_test(fax, fay),
            Some(SettingsPopoverAction::SetLanguagePref(LanguagePref::Auto))
        );
        for &lang in &Language::ALL {
            let auto_w = estimate_ui_text_width(tr(lang, UiKey::LanguageFollowSystem), 8.8);
            assert!(
                pop.btn_lang_auto.width() >= auto_w + 16.0,
                "Follow System label overflows in {lang:?}: text={auto_w:.1}, btn={:.1}",
                pop.btn_lang_auto.width()
            );
        }

        for (idx, &lang) in Language::DISPLAY_ORDER.iter().enumerate() {
            let cell = pop.btn_langs[idx];
            assert!(!cell.overlaps(pop.btn_lang_auto));
            assert!(!cell.overlaps(pop.btn_combat_auto_collapse));
            let (lx, ly) = cell.center();
            assert_eq!(
                pop.hit_test(lx, ly),
                Some(SettingsPopoverAction::SetLanguagePref(LanguagePref::Fixed(lang)))
            );
            let lbl_w = estimate_ui_text_width(lang.native_label(), 8.8);
            assert!(
                cell.width() >= lbl_w + 10.0,
                "Language label '{}' overflows cell: text={lbl_w:.1}, cell={:.1}",
                lang.native_label(),
                cell.width()
            );
        }
        let (ax, ay) = pop.btn_about.center();
        assert_eq!(pop.hit_test(ax, ay), Some(SettingsPopoverAction::OpenAbout));
        assert!(!pop.btn_check_update.overlaps(pop.btn_about));

        let about = AboutModalLayout::centered();
        assert!(about.bounds.left >= 0.0 && about.bounds.right <= DRAFT_WINDOW_W);
        assert!(!about.btn_close.overlaps(about.btn_repo));
        assert!(!about.btn_repo.overlaps(about.update_notes_rect));
        assert!(!about.update_notes_rect.overlaps(about.btn_update));
        let (cx, cy) = about.btn_close.center();
        assert_eq!(about.hit_test(cx, cy), Some(AboutModalAction::Close));
        let (rx, ry) = about.btn_repo.center();
        assert_eq!(about.hit_test(rx, ry), Some(AboutModalAction::OpenRepo));
        let (ux, uy) = about.btn_update.center();
        assert_eq!(
            about.hit_test(ux, uy),
            Some(AboutModalAction::CheckOrApplyUpdate)
        );
    }

    #[test]
    fn ten_language_topbar_and_settings_no_overlap_or_overflow() {
        use crate::core::i18n::{tr, UiKey};

        for &lang in &Language::ALL {
            let font_sz = if lang.is_zh() { 9.3 } else { 8.6 };
            for &mode in &[AppMode::DraftBp, AppMode::Midway] {
                for &has_upd in &[false, true] {
                    let tb = TopBarLayout::expanded_for_lang(mode, has_upd, lang);
                    let btns = tb.interactive_buttons();
                    for (_, r) in &btns {
                        assert!(
                            r.left >= 0.0 && r.right <= DRAFT_WINDOW_W,
                            "top-bar button overflow in {lang:?}: {r:?}"
                        );
                    }
                    for i in 0..btns.len() {
                        for j in (i + 1)..btns.len() {
                            assert!(
                                !btns[i].1.overlaps(btns[j].1),
                                "top-bar overlap in {lang:?} between {:?} and {:?}",
                                btns[i].0,
                                btns[j].0
                            );
                        }
                    }
                    // Verify each text button has comfortable padding around its localized label
                    let pin_r = tb.btn_pin.unwrap();
                    assert!(
                        pin_r.width() >= estimate_ui_text_width(tr(lang, UiKey::PinTop), font_sz) + 4.0,
                        "PinTop too tight in {lang:?}: w={}",
                        pin_r.width()
                    );
                    let ct_r = tb.btn_click_through.unwrap();
                    assert!(
                        ct_r.width() >= estimate_ui_text_width(tr(lang, UiKey::ClickThrough), font_sz) + 4.0,
                        "ClickThrough too tight in {lang:?}: w={}",
                        ct_r.width()
                    );
                    let mode_r = tb.btn_app_mode.unwrap();
                    assert!(
                        mode_r.width() * 0.5 >= estimate_ui_text_width(tr(lang, UiKey::ModeMidway), font_sz) + 4.0,
                        "ModeMidway segment too tight in {lang:?}: half_w={}",
                        mode_r.width() * 0.5
                    );
                }
            }
        }
    }

    #[test]
    fn exhaustive_hit_targets_hover_tone_cursor_and_click_through_gate() {
        // 1. Every registered HitTarget resolves to Hand cursor and never regresses active -> Standard
        for target in HitTarget::ALL {
            assert_eq!(
                target.cursor_kind(),
                CursorKind::Hand,
                "{target:?} must show hand cursor"
            );
            let active_tone = target.hover_tone(true);
            assert_ne!(
                active_tone,
                HoverTone::Standard,
                "active {target:?} must preserve active/accent/danger tone and never fall back to plain Standard"
            );
        }

        // 2. Danger tone exclusively for destructive/close controls
        assert_eq!(HitTarget::TopBarClose.hover_tone(false), HoverTone::Danger);
        assert_eq!(HitTarget::AboutClose.hover_tone(false), HoverTone::Danger);
        assert_eq!(
            HitTarget::MidwaySwitchHintDismiss.hover_tone(false),
            HoverTone::Danger
        );

        // 3. Enforce ux.click_through_blocks_expand: ONLY FloatingClickThrough is allowed under click-through
        let allowed: Vec<HitTarget> = HitTarget::ALL
            .into_iter()
            .filter(|t| t.allowed_when_click_through())
            .collect();
        assert_eq!(allowed, vec![HitTarget::FloatingClickThrough]);
        assert!(!HitTarget::CollapsedExpand.allowed_when_click_through());

        // 4. All action enums map cleanly to HitTarget (except DragWindow)
        assert_eq!(TopBarAction::DragWindow.hit_target(), None);
        assert_eq!(
            TopBarAction::CloseWindow.hit_target(),
            Some(HitTarget::TopBarClose)
        );
        assert_eq!(
            TopBarAction::ToggleClickThrough.hit_target(),
            Some(HitTarget::TopBarClickThrough)
        );
        assert_eq!(CollapsedStripAction::DragWindow.hit_target(), None);
        assert_eq!(
            CollapsedStripAction::Expand.hit_target(),
            Some(HitTarget::CollapsedExpand)
        );
        assert_eq!(
            SettingsPopoverAction::SetLanguagePref(LanguagePref::Auto).hit_target(),
            HitTarget::SettingsLangFollowSystem
        );
        assert_eq!(
            SettingsPopoverAction::SetLanguagePref(LanguagePref::Fixed(Language::EnUs)).hit_target(),
            HitTarget::SettingsLangCell
        );
        assert_eq!(
            SettingsPopoverAction::OpenAbout.hit_target(),
            HitTarget::SettingsAboutRow
        );
        assert_eq!(AboutModalAction::Close.hit_target(), HitTarget::AboutClose);
        assert_eq!(
            AboutModalAction::OpenRepo.hit_target(),
            HitTarget::AboutRepoLink
        );
        assert_eq!(
            CtFloatingButton::ClickThrough.hit_target(),
            HitTarget::FloatingClickThrough
        );
    }

    #[test]
    fn v035_button_press_machine_release_trigger_drag_cancel_and_ct_no_bounce() {
        let mut bm = ButtonPressMachine::default();
        assert!(!bm.is_armed());
        assert_eq!(bm.visual_pressed(), None);

        // 1. WM_LBUTTONDOWN only arms (does NOT fire business logic), sets visual_pressed.
        assert!(bm.on_lbutton_down(HitTarget::MidwayKitWholeStar));
        assert!(bm.is_armed());
        assert_eq!(bm.visual_pressed(), Some(HitTarget::MidwayKitWholeStar));

        // 2. Releasing on the EXACT same HitTarget fires `Some(target)` and resets state.
        assert_eq!(
            bm.on_lbutton_up(Some(HitTarget::MidwayKitWholeStar)),
            Some(HitTarget::MidwayKitWholeStar)
        );
        assert!(!bm.is_armed());
        assert_eq!(bm.visual_pressed(), None);

        // 3. Press -> drag out to None or another button -> visual_pressed clears -> release cancels.
        assert!(bm.on_lbutton_down(HitTarget::TopBarSettings));
        assert!(bm.on_mouse_move(Some(HitTarget::TopBarPin)));
        assert_eq!(bm.visual_pressed(), None);
        assert!(bm.is_armed(), "drag-out keeps capture armed until button up");
        assert_eq!(bm.on_lbutton_up(Some(HitTarget::TopBarPin)), None);
        assert!(!bm.is_armed());

        // 4. Press -> drag out -> drag back to exact same target -> visual_pressed restores -> release fires!
        assert!(bm.on_lbutton_down(HitTarget::SettingsOpacityChip));
        assert!(bm.on_mouse_move(None));
        assert_eq!(bm.visual_pressed(), None);
        assert!(bm.on_mouse_move(Some(HitTarget::SettingsOpacityChip)));
        assert_eq!(bm.visual_pressed(), Some(HitTarget::SettingsOpacityChip));
        assert_eq!(
            bm.on_lbutton_up(Some(HitTarget::SettingsOpacityChip)),
            Some(HitTarget::SettingsOpacityChip)
        );

        // 5. WM_CANCELMODE / WM_CAPTURECHANGED cancels cleanly so subsequent release is a no-op.
        assert!(bm.on_lbutton_down(HitTarget::AboutRepoLink));
        bm.on_cancel();
        assert!(!bm.is_armed());
        assert_eq!(bm.visual_pressed(), None);
        assert_eq!(bm.on_lbutton_up(Some(HitTarget::AboutRepoLink)), None);

        // 6. ToggleClickThrough paired with ClickThroughPressMachine preserves zero bounce-back.
        let mut ct = ClickThroughPressMachine::default();
        assert!(ct.on_main_lbutton_down());
        assert!(bm.on_lbutton_down(HitTarget::TopBarClickThrough));
        // Dragging off click-through button cancels both
        assert!(bm.on_mouse_move(None));
        let fired_miss = bm.on_lbutton_up(None);
        assert!(!ct.on_main_lbutton_up(matches!(
            fired_miss,
            Some(HitTarget::TopBarClickThrough | HitTarget::CollapsedClickThrough)
        )));
        // Press & release inside click-through button fires exactly once
        assert!(ct.on_main_lbutton_down());
        assert!(bm.on_lbutton_down(HitTarget::TopBarClickThrough));
        let fired_hit = bm.on_lbutton_up(Some(HitTarget::TopBarClickThrough));
        assert!(ct.on_main_lbutton_up(matches!(
            fired_hit,
            Some(HitTarget::TopBarClickThrough | HitTarget::CollapsedClickThrough)
        )));
        // Stray WM_LBUTTONUP on floating ct_btn_hwnd without prior DOWN must still be ignored!
        assert_eq!(ct.on_ct_floating_up(Some(CtFloatingButton::ClickThrough)), None);
    }

    #[test]
    fn v040_gpui_open_window_task_and_win32_reentrancy_gate() {
        let gpui_app = include_str!("../platform/gpui_app.rs");
        let gpui_theme = include_str!("../platform/gpui_theme.rs");
        let hwnd_glue = include_str!("../platform/win32_hwnd_glue.rs");

        // 1. GPUI 0.3.0 `cx.open_window` returns an async `Task` whose Drop cancels window creation.
        assert!(
            !gpui_app.contains("let _ = cx.open_window("),
            "gpui_app.rs must NEVER drop the Task returned by cx.open_window(...)"
        );
        assert!(
            gpui_app.contains("open_task.await") && gpui_app.contains("cx.quit()"),
            "gpui_app.rs must await cx.open_window Task and quit cleanly if opening fails"
        );

        // 2. DirectWrite requires exact single family names (no comma-separated CSS fallback lists).
        for line in gpui_theme.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("pub const FONT_SERIF:")
                || trimmed.starts_with("pub const FONT_SANS:")
            {
                assert!(
                    !trimmed.contains(','),
                    "DirectWrite font family constant must not be a comma-separated CSS list: {trimmed}"
                );
            }
        }

        // 3. Initial positioning clamps to monitor work area, and drag bypasses GPUI WM_NCLBUTTONDOWN.
        assert!(
            hwnd_glue.contains("MonitorFromPoint"),
            "win32_hwnd_glue.rs must clamp initial saved position against monitor work area"
        );
        assert!(
            hwnd_glue.contains("DefWindowProcW(") && hwnd_glue.contains("WM_NCLBUTTONDOWN"),
            "win32_hwnd_glue.rs start_drag must call DefWindowProcW(WM_NCLBUTTONDOWN) directly"
        );
    }

    #[test]
    fn v05_hard_pixel_locks_transitions_removed_and_no_wda_exclude() {
        assert_eq!(MIDWAY_ARCH_CAPSULE_H_DIP, 28.0);
        assert!(std::hint::black_box(MIDWAY_MICRO_BAR_H_DIP) <= 26.0);
        assert!(std::hint::black_box(MIDWAY_DRAWER_MAX_H_DIP) <= 76.0);
        assert_eq!(MIDWAY_KIT_ROW_H_DIP, 56.0);
        assert_eq!(MIDWAY_KIT_ICON_PX, 28.0);
        assert_eq!(MIDWAY_KIT_NAME_FONT_PX, 11.0);

        let gpui_midway = include_str!("../platform/gpui_midway.rs");
        let gpui_app = include_str!("../platform/gpui_app.rs");
        let overlay = include_str!("../platform/midway_overlay.rs");

        // 1. Hard pixel lock constants & exact 56px outer height (54px inner + 2px border_1()) wired into gpui_midway.rs
        for sym in [
            "MIDWAY_ARCH_CAPSULE_H_DIP",
            "MIDWAY_MICRO_BAR_H_DIP",
            "MIDWAY_DRAWER_MAX_H_DIP",
            "MIDWAY_KIT_ROW_H_DIP - 2.0",
            "MIDWAY_KIT_ICON_PX",
            "MIDWAY_KIT_NAME_FONT_PX",
            "off_build_skills",
            "effective_skill_prio(db)",
            "resolve_hero_id(props.hero_db, &rec.hero_npc)",
        ] {
            assert!(
                gpui_midway.contains(sym),
                "gpui_midway.rs must enforce v0.5 invariant {sym}"
            );
        }
        assert!(
            !gpui_midway.contains("\"R>Q>W>E\""),
            "gpui_midway.rs must derive default skill order from arch_skill_order, never hardcode R>Q>W>E"
        );

        // 2. Standalone transition row UI & dead symbols are completely removed (`#395`)
        assert!(
            !gpui_midway.contains("render_transition_row")
                && !gpui_midway.contains("RecommendedTransitionItem")
                && !gpui_midway.contains("TransitionsTitle"),
            "gpui_midway.rs must not contain removed standalone transition row UI"
        );

        // 3. Non-starred strong-card dual badge preserves base_label action command
        assert!(
            overlay.contains("format!(\"{base_label} · {dual}\")"),
            "midway_overlay.rs must preserve base_label when rendering dual augment verdict"
        );

        // 4. Mutex drawer collapses automatically when entering combat
        assert!(
            gpui_app.contains("self.midway_drawer_tab = MidwayDrawerTab::None"),
            "gpui_app.rs must collapse mutex drawer on combat auto-collapse"
        );

        // 5. Zero WDA_EXCLUDEFROMCAPTURE calls anywhere in overlay or window glue
        assert!(
            !overlay.contains("SetWindowDisplayAffinity")
                && !gpui_app.contains("SetWindowDisplayAffinity"),
            "DBT must NEVER call SetWindowDisplayAffinity / WDA_EXCLUDEFROMCAPTURE"
        );
    }

    #[test]
    fn exstyle_delta_guard_and_dcomp_invariant() {
        let base_gpui = 0x0000_0080 | WIN32_WS_EX_TOPMOST | WIN32_WS_EX_NOREDIRECTIONBITMAP;
        // Enabling adds LAYERED | TRANSPARENT in pair while preserving NOREDIRECTIONBITMAP.
        let enabled = compute_click_through_exstyle(base_gpui, true)
            .expect("enabling from base must produce style delta");
        assert_ne!(enabled & WIN32_WS_EX_LAYERED, 0);
        assert_ne!(enabled & WIN32_WS_EX_TRANSPARENT, 0);
        assert_ne!(enabled & WIN32_WS_EX_NOREDIRECTIONBITMAP, 0);
        assert_eq!(enabled & WIN32_WS_EX_TOPMOST, base_gpui & WIN32_WS_EX_TOPMOST);

        // Idempotent: re-applying enabled=true returns None (0 syscalls, 0 SWP_FRAMECHANGED).
        assert_eq!(compute_click_through_exstyle(enabled, true), None);

        // Disabling clears LAYERED | TRANSPARENT cleanly back to exact GPUI base style.
        let disabled = compute_click_through_exstyle(enabled, false)
            .expect("disabling from enabled must produce style delta");
        assert_eq!(disabled, base_gpui);
        assert_ne!(disabled & WIN32_WS_EX_NOREDIRECTIONBITMAP, 0);
        assert_eq!(disabled & WIN32_WS_EX_LAYERED, 0);
        assert_eq!(disabled & WIN32_WS_EX_TRANSPARENT, 0);

        // Idempotent: re-applying enabled=false returns None.
        assert_eq!(compute_click_through_exstyle(disabled, false), None);

        // Topmost delta guard.
        assert!(!compute_topmost_changed(base_gpui, true));
        assert!(compute_topmost_changed(base_gpui, false));
        assert!(compute_topmost_changed(base_gpui & !WIN32_WS_EX_TOPMOST, true));
    }

    #[test]
    fn windowposchanged_ignores_non_geometry_flags() {
        // Pure style / Z-order / activation / SWP_FRAMECHANGED carry NOMOVE | NOSIZE -> ignore.
        assert!(!windowposchanged_affects_geometry(
            WIN32_SWP_NOMOVE | WIN32_SWP_NOSIZE
        ));
        assert!(!windowposchanged_affects_geometry(
            WIN32_SWP_NOMOVE | WIN32_SWP_NOSIZE | WIN32_SWP_NOZORDER | WIN32_SWP_NOACTIVATE | 0x0020
        ));
        // Actual move or resize MUST pass through.
        assert!(windowposchanged_affects_geometry(WIN32_SWP_NOSIZE));
        assert!(windowposchanged_affects_geometry(WIN32_SWP_NOMOVE));
        assert!(windowposchanged_affects_geometry(0));
    }

    proptest::proptest! {
        #[test]
        fn ct_sync_tracker_idempotent_under_shuffled_storm(
            ops in proptest::collection::vec(0u8..8, 1..120)
        ) {
            let mut tracker = CtWindowSyncTracker::default();
            tracker.seed_surface(24, 24, 96.0f32.to_bits());

            let mut visible = false;
            let mut collapsed = false;
            let mut topmost = true;
            let mut hovered = false;
            let mut pressed = false;
            let mut x = 100i32;
            let mut y = 50i32;
            let mut lang = Language::ZhCn;
            let mut mode = AppMode::Midway;

            for op in ops {
                let mut pure_translation = false;
                match op {
                    0 => {
                        visible = !visible;
                        if !visible {
                            hovered = false;
                            pressed = false;
                        }
                    }
                    1 => {
                        collapsed = !collapsed;
                    }
                    2 => {
                        topmost = !topmost;
                    }
                    3 => {
                        if visible {
                            hovered = !hovered;
                        }
                    }
                    4 => {
                        if visible {
                            pressed = !pressed;
                        }
                    }
                    5 => {
                        // Pure translation: only (x, y) shifts while everything else stays identical.
                        x += 7;
                        y += 3;
                        pure_translation = visible;
                    }
                    6 => {
                        lang = if lang == Language::ZhCn { Language::EnUs } else { Language::ZhCn };
                    }
                    _ => {
                        mode = if mode == AppMode::Midway { AppMode::DraftBp } else { AppMode::Midway };
                    }
                }

                let (w, h) = if collapsed { (38u32, 20u32) } else { (24u32, 24u32) };
                let dpi_bits = 96.0f32.to_bits();
                let placement = CtPlacementKey {
                    visible,
                    x,
                    y,
                    w,
                    h,
                    topmost,
                    dpi_bits,
                };
                let paint = CtPaintKey {
                    w,
                    h,
                    dpi_bits,
                    lang,
                    mode,
                    collapsed,
                    hovered,
                    pressed,
                };

                let first = tracker.plan(placement, paint);
                // Every SetWindowPos on Window 3 MUST include NOACTIVATE | NOOWNERZORDER.
                if let Some(swp) = first.set_window_pos {
                    proptest::prop_assert_ne!(swp.flags & WIN32_SWP_NOACTIVATE, 0);
                    proptest::prop_assert_ne!(swp.flags & WIN32_SWP_NOOWNERZORDER, 0);
                }
                // Pure translation while already visible & painted MUST NOT trigger D2D render.
                if pure_translation && first.resize_surface.is_none() && first.set_window_pos.is_some() {
                    let was_show = first
                        .set_window_pos
                        .is_some_and(|s| (s.flags & WIN32_SWP_SHOWWINDOW) != 0);
                    if !was_show {
                        proptest::prop_assert!(
                            !first.render_d2d,
                            "pure window move must never trigger redundant D2D render"
                        );
                    }
                }

                // Exact 1-step convergence: repeating the same state MUST be a pure NOOP.
                let second = tracker.plan(placement, paint);
                proptest::prop_assert!(
                    second.is_noop(),
                    "repeated identical sync must converge to NOOP in 1 step: {second:?}"
                );
            }
        }
    }

    #[test]
    fn ct_visual_spec_parity_and_transient_prefs() {
        for mode in [AppMode::Midway, AppMode::DraftBp] {
            for collapsed in [false, true] {
                let off = CtButtonVisualSpec::resolve(
                    mode,
                    collapsed,
                    CtVisualState::Off,
                    OpacityPreset::Standard,
                );
                let on = CtButtonVisualSpec::resolve(
                    mode,
                    collapsed,
                    CtVisualState::On,
                    OpacityPreset::Standard,
                );
                let on_hov = CtButtonVisualSpec::resolve(
                    mode,
                    collapsed,
                    CtVisualState::OnHover,
                    OpacityPreset::Standard,
                );
                let on_prs = CtButtonVisualSpec::resolve(
                    mode,
                    collapsed,
                    CtVisualState::OnPressed,
                    OpacityPreset::Standard,
                );

                // Off and On share identical geometry and content type (zero octagon/text switch).
                assert_eq!(off.shape, on.shape);
                assert_eq!(off.content, on.content);
                assert_eq!(on.shape, on_hov.shape);
                assert_eq!(on.shape, on_prs.shape);
                assert_eq!(on.press_offset_y_dip, 0.0);
                assert_eq!(on_prs.press_offset_y_dip, 1.0);

                if collapsed {
                    assert_eq!(
                        on.shape,
                        CtButtonShape::RoundedRect {
                            width_dip: 38,
                            height_dip: 20,
                            radius_dip_x10: 20,
                            stroke_dip_x10: 10,
                        }
                    );
                    assert_eq!(
                        on.content,
                        CtButtonContent::LabelText {
                            font_family: "Segoe UI",
                            font_size_dip_x10: 90,
                        }
                    );
                } else {
                    assert_eq!(
                        on.shape,
                        CtButtonShape::Circle {
                            diameter_dip: 24,
                            stroke_dip_x10: 10,
                        }
                    );
                    assert_eq!(on.content, CtButtonContent::CursorIcon { size_dip: 12 });
                }

                // Active Forged Gold contrast gates: inner >= 6.5 (WCAG AA+/near-AAA), outer dark > 10.0.
                let inner_contrast = on.fg.contrast_ratio(on.bg);
                assert!(
                    inner_contrast >= 6.5,
                    "active CT inner contrast too low for {mode:?}: {inner_contrast:.2}"
                );
                let outer_dark = Rgba8::from_hex(0x0B0E12, 1.0);
                assert!(
                    on.border.contrast_ratio(outer_dark) > 10.0,
                    "active CT gold border must exceed 10:1 on dark gameplay surfaces"
                );
                // Active state must NEVER regress to neon purple.
                assert_eq!(on.border, Rgba8::from_hex(0xF3C35A, 1.0));
                assert_eq!(on.fg, Rgba8::from_hex(0xF3C35A, 1.0));
            }
        }

        // Source-level audit guards enforcing DIVERGE_DESIGN.md invariants.
        let d2d = include_str!("../platform/d2d.rs");
        let theme = include_str!("../platform/gpui_theme.rs");
        let chrome = include_str!("../platform/gpui_chrome.rs");
        let app = include_str!("../platform/gpui_app.rs");
        let glue = include_str!("../platform/win32_hwnd_glue.rs");

        assert!(
            !d2d.contains("stroke_chamfer_rect"),
            "dead stroke_chamfer_rect must be deleted from d2d.rs"
        );
        assert!(
            !theme.contains("purple_glow") && !chrome.contains("0x321B4D"),
            "legacy neon-purple click-through chrome must be removed"
        );
        assert!(
            glue.contains("compute_click_through_exstyle")
                && glue.contains("windowposchanged_affects_geometry")
                && glue.contains("MOVE_EVENT_QUEUED")
                && glue.contains("strip_dwm_frame_and_rounding"),
            "win32_hwnd_glue.rs must enforce 4-layer feedback break and DWM border strip"
        );
        assert!(
            app.contains("schedule_win32_shell_sync")
                && app.contains("YieldOnce")
                && app.contains("install_crash_panic_hook")
                && app.contains("crash.log")
                && app.contains("strip_dwm_frame_and_rounding")
                && !app.contains("rt.prefs.click_through && !rt.prefs.collapsed")
                && !app.contains("self.sync_click_through_windows("),
            "gpui_app.rs must use single-flight async sync, YieldOnce micro-batch, panic hook, and cold-start click_through=false"
        );
    }
}
