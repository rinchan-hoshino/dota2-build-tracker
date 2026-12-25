//! Fulcrum Mode 2: Dota 2 Dark Carnival Act II (Midway of Madness) pure cross-platform logic engine.

pub mod catalog;
pub mod copy_lint;
pub mod hero_pick;
pub mod shop_solver;
pub mod tracker;
pub mod vision_layout;

use crate::core::gsi::GamePhase;
use crate::core::model::AppMode;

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
}
