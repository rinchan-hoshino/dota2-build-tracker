//! Fulcrum Mode 2: Dota 2 Dark Carnival Act II (Midway of Madness) pure cross-platform logic engine.

pub mod catalog;
pub mod copy_lint;
pub mod hero_pick;
pub mod shop_solver;
pub mod tracker;
pub mod vision_layout;

use crate::core::gsi::GamePhase;
use crate::core::model::AppMode;
use crate::core::rpg::vision_layout::RpgScreenScene;

/// Official Chinese difficulty names for Dark Carnival Act II / 迷乱奇境 (tiers 1..=6+).
pub fn rpg_difficulty_label(tier: u8) -> &'static str {
    match tier {
        1 => "小丑",
        2 => "王牌小丑",
        3 => "宫廷小丑",
        4 => "花衣小丑",
        5 => "木偶王",
        t if t >= 6 => "疯魔",
        _ => "小丑",
    }
}

/// Phase-driven Mode 2 primary view (zero permanent tabs; Spec §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RpgPhaseView {
    #[default]
    HeroPick,
    TrioDecision,
    ShopDecision,
    CombatCompact,
}

/// Progressive-disclosure secondary popovers in Mode 2 (Spec §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RpgPopover {
    #[default]
    None,
    RouteSwitch,
    SlotRecipe(u8),
    ToolDrawer,
    AllyPick(u8),
}

/// Deterministic single-frame phase view resolver (Spec §2.1).
pub fn resolve_rpg_phase_view(
    hero_id: Option<u16>,
    live_scene: RpgScreenScene,
) -> RpgPhaseView {
    if hero_id.is_none() {
        return RpgPhaseView::HeroPick;
    }
    match live_scene {
        RpgScreenScene::TrioPopup => RpgPhaseView::TrioDecision,
        RpgScreenScene::Shop(_) => RpgPhaseView::ShopDecision,
        RpgScreenScene::Combat => RpgPhaseView::CombatCompact,
    }
}

/// Pure stateful phase router with 0-delay entry into Shop/Trio and 2-frame exit debounce
/// back to `CombatCompact` to prevent hover-tooltip flicker (Spec §2.1 & G-V2-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RpgPhaseRouter {
    pub current: RpgPhaseView,
    pub combat_exit_streak: u8,
}

impl RpgPhaseRouter {
    pub const EXIT_DEBOUNCE_FRAMES: u8 = 2;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.current = RpgPhaseView::HeroPick;
        self.combat_exit_streak = 0;
    }

    pub fn update(
        &mut self,
        hero_id: Option<u16>,
        live_scene: RpgScreenScene,
    ) -> RpgPhaseView {
        let raw = resolve_rpg_phase_view(hero_id, live_scene);
        match raw {
            RpgPhaseView::HeroPick => {
                self.current = RpgPhaseView::HeroPick;
                self.combat_exit_streak = 0;
            }
            RpgPhaseView::ShopDecision | RpgPhaseView::TrioDecision => {
                // 0-delay immediate transition into Shop or Trio
                self.current = raw;
                self.combat_exit_streak = 0;
            }
            RpgPhaseView::CombatCompact => {
                if matches!(
                    self.current,
                    RpgPhaseView::ShopDecision | RpgPhaseView::TrioDecision
                ) {
                    self.combat_exit_streak = self.combat_exit_streak.saturating_add(1);
                    if self.combat_exit_streak >= Self::EXIT_DEBOUNCE_FRAMES {
                        self.current = RpgPhaseView::CombatCompact;
                        self.combat_exit_streak = 0;
                    }
                } else {
                    self.current = RpgPhaseView::CombatCompact;
                    self.combat_exit_streak = 0;
                }
            }
        }
        self.current
    }
}

/// Detect whether Valve GSI `map.customgamename` corresponds to Dark Carnival / Midway of Madness.
pub fn detect_rpg_mode(custom_game_name: Option<&str>) -> bool {
    let Some(name) = custom_game_name else {
        return false;
    };
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    lower.contains("dark_carnival") || lower.contains("midway") || lower.contains("carnival")
}

/// Automatic mode routing between Mode 1 (`DraftBp`) and Mode 2 (`RpgGuide`),
/// respecting manual override locks until a different `customgamename` arrives.
#[derive(Debug, Clone, Default)]
pub struct ModeRouter {
    pub current: AppMode,
    pub manual_override: bool,
    pub last_custom_game: Option<String>,
}

impl ModeRouter {
    pub fn set_manual(&mut self, mode: AppMode) {
        self.current = mode;
        self.manual_override = true;
    }

    pub fn reset_manual_lock(&mut self) {
        self.manual_override = false;
    }

    /// Update mode from incoming GSI snapshot metadata. Returns `true` if `current` changed.
    pub fn on_gsi(&mut self, custom_game_name: Option<&str>, phase: GamePhase) -> bool {
        let normalized = custom_game_name
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        // Unlock manual override when a new custom game session is detected
        if normalized != self.last_custom_game {
            self.last_custom_game = normalized.clone();
            self.manual_override = false;
        }

        if self.manual_override {
            return false;
        }

        let prev = self.current;
        if detect_rpg_mode(normalized.as_deref()) {
            self.current = AppMode::RpgGuide;
        } else if normalized.is_none()
            && matches!(phase, GamePhase::HeroSelection | GamePhase::StrategyTime)
        {
            self.current = AppMode::DraftBp;
        }
        self.current != prev
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_difficulty_labels_cover_tiers_one_to_six_plus() {
        assert_eq!(rpg_difficulty_label(1), "小丑");
        assert_eq!(rpg_difficulty_label(2), "王牌小丑");
        assert_eq!(rpg_difficulty_label(3), "宫廷小丑");
        assert_eq!(rpg_difficulty_label(4), "花衣小丑");
        assert_eq!(rpg_difficulty_label(5), "木偶王");
        assert_eq!(rpg_difficulty_label(6), "疯魔");
        assert_eq!(rpg_difficulty_label(7), "疯魔");
    }

    #[test]
    fn detects_dark_carnival_and_midway_names() {
        assert!(detect_rpg_mode(Some("dark_carnival")));
        assert!(detect_rpg_mode(Some("Dark_Carnival_Act2")));
        assert!(detect_rpg_mode(Some("midway_of_madness")));
        assert!(detect_rpg_mode(Some("CARNIVAL_EVENT")));
        assert!(!detect_rpg_mode(None));
        assert!(!detect_rpg_mode(Some("")));
        assert!(!detect_rpg_mode(Some("overthrow")));
    }

    #[test]
    fn mode_router_auto_switches_and_respects_manual_override() {
        let mut r = ModeRouter::default();
        assert_eq!(r.current, AppMode::DraftBp);

        assert!(r.on_gsi(Some("dark_carnival"), GamePhase::InGame));
        assert_eq!(r.current, AppMode::RpgGuide);

        // User manually switches back to BP during same session
        r.set_manual(AppMode::DraftBp);
        assert!(!r.on_gsi(Some("dark_carnival"), GamePhase::InGame));
        assert_eq!(r.current, AppMode::DraftBp);

        // New normal ranked match unlocks manual override
        assert!(!r.on_gsi(None, GamePhase::HeroSelection));
        assert_eq!(r.current, AppMode::DraftBp);
        assert!(!r.manual_override);

        // Next dark_carnival game auto-switches again
        assert!(r.on_gsi(Some("midway_of_madness"), GamePhase::InGame));
        assert_eq!(r.current, AppMode::RpgGuide);
    }

    /// G-V2-1: Phase-driven auto-routing across all 4 states + 2-frame exit debounce.
    #[test]
    fn g_v2_1_phase_view_routing_and_two_frame_exit_debounce() {
        use crate::core::rpg::vision_layout::ShopLayoutMode;

        // Stateless single-frame resolution across all 4 phases
        assert_eq!(
            resolve_rpg_phase_view(None, RpgScreenScene::Combat),
            RpgPhaseView::HeroPick
        );
        assert_eq!(
            resolve_rpg_phase_view(None, RpgScreenScene::Shop(ShopLayoutMode::Cols4)),
            RpgPhaseView::HeroPick
        );
        assert_eq!(
            resolve_rpg_phase_view(Some(123), RpgScreenScene::TrioPopup),
            RpgPhaseView::TrioDecision
        );
        assert_eq!(
            resolve_rpg_phase_view(Some(123), RpgScreenScene::Shop(ShopLayoutMode::Cols4)),
            RpgPhaseView::ShopDecision
        );
        assert_eq!(
            resolve_rpg_phase_view(Some(123), RpgScreenScene::Combat),
            RpgPhaseView::CombatCompact
        );

        // Stateful 2-frame exit debounce
        let mut router = RpgPhaseRouter::new();
        assert_eq!(router.current, RpgPhaseView::HeroPick);

        // Hero acquired during combat -> immediate CombatCompact
        assert_eq!(
            router.update(Some(123), RpgScreenScene::Combat),
            RpgPhaseView::CombatCompact
        );

        // Open shop -> 0-delay immediate switch to ShopDecision
        assert_eq!(
            router.update(Some(123), RpgScreenScene::Shop(ShopLayoutMode::Cols4)),
            RpgPhaseView::ShopDecision
        );

        // Single occluded Combat frame -> MUST stay in ShopDecision (debounce frame 1/2)
        assert_eq!(
            router.update(Some(123), RpgScreenScene::Combat),
            RpgPhaseView::ShopDecision
        );
        // Shop reappears -> streak resets
        assert_eq!(
            router.update(Some(123), RpgScreenScene::Shop(ShopLayoutMode::Cols4)),
            RpgPhaseView::ShopDecision
        );
        // 1st Combat frame -> still ShopDecision
        assert_eq!(
            router.update(Some(123), RpgScreenScene::Combat),
            RpgPhaseView::ShopDecision
        );
        // 2nd consecutive Combat frame -> transitions to CombatCompact
        assert_eq!(
            router.update(Some(123), RpgScreenScene::Combat),
            RpgPhaseView::CombatCompact
        );

        // Trio popup -> immediate switch, 2-frame exit debounce
        assert_eq!(
            router.update(Some(123), RpgScreenScene::TrioPopup),
            RpgPhaseView::TrioDecision
        );
        assert_eq!(
            router.update(Some(123), RpgScreenScene::Combat),
            RpgPhaseView::TrioDecision
        );
        assert_eq!(
            router.update(Some(123), RpgScreenScene::Combat),
            RpgPhaseView::CombatCompact
        );

        // Reset / hero lost -> immediate HeroPick
        assert_eq!(
            router.update(Some(123), RpgScreenScene::Shop(ShopLayoutMode::Cols4)),
            RpgPhaseView::ShopDecision
        );
        assert_eq!(
            router.update(None, RpgScreenScene::Shop(ShopLayoutMode::Cols4)),
            RpgPhaseView::HeroPick
        );
    }
}
