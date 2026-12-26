//! Deterministic 3-state build route lock & hysteresis anti-jitter state machine (Spec §2.3 & §3.2).

use std::collections::HashSet;

use crate::core::gsi::{GsiAbilitySlot, RpgGsiState};
use crate::core::rpg::catalog::RpgCatalogDb;

pub const SOUVENIR_SHOPKEEPERS_FAVOR: &str = "item_dark_carnival_relic_shopkeepers_favor";

pub const PIVOT_HYSTERESIS_DELTA: f32 = 0.06;
pub const PIVOT_MAX_SUNK_RATIO: f32 = 0.40;
pub const PIVOT_CONFIRM_TICKS: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockTrigger {
    CoreSouvenir,
    KeyItem,
    ManualSelect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArchetypeScore {
    pub archetype_id: String,
    pub expected_wr: f32,
    pub sunk_gold: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum BuildLockState {
    Candidate {
        ranked: Vec<ArchetypeScore>,
    },
    Locked {
        archetype_id: String,
        locked_by: LockTrigger,
        lock_round: u8,
        manual_pin: bool,
    },
    PivotSuggested {
        current_id: String,
        target_id: String,
        delta_score: f32,
        confirm_ticks: u8,
        locked_by: LockTrigger,
        lock_round: u8,
    },
}

#[derive(Debug, Clone)]
pub struct BuildTracker {
    pub hero_id: Option<u16>,
    pub round: u8,
    pub difficulty_tier: u8,
    pub gold: u32,
    pub hero_level: u8,
    pub lives: Option<u8>,
    pub max_lives: u8,
    pub has_eldritch_curse: bool,
    pub paid_rerolls_this_round: u8,
    pub seen_items: HashSet<String>,
    pub owned_items: Vec<String>,
    pub owned_souvenirs: Vec<String>,
    pub owned_affixes: Vec<String>,
    pub abilities: Vec<GsiAbilitySlot>,
    pub lock_state: BuildLockState,
    pub pending_pivot: Option<(String, u8)>,
}

impl Default for BuildTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl BuildTracker {
    pub fn new() -> Self {
        Self {
            hero_id: None,
            round: 1,
            difficulty_tier: 5,
            gold: 0,
            hero_level: 1,
            lives: None,
            max_lives: 3,
            has_eldritch_curse: false,
            paid_rerolls_this_round: 0,
            seen_items: HashSet::new(),
            owned_items: Vec::new(),
            owned_souvenirs: Vec::new(),
            owned_affixes: Vec::new(),
            abilities: Vec::new(),
            lock_state: BuildLockState::Candidate { ranked: Vec::new() },
            pending_pivot: None,
        }
    }

    pub fn has_shopkeepers_favor(&self) -> bool {
        self.owned_souvenirs
            .iter()
            .any(|s| s == SOUVENIR_SHOPKEEPERS_FAVOR)
    }

    pub fn ascension_level(&self) -> u8 {
        self.difficulty_tier.saturating_sub(1)
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// The archetype currently anchoring ALL shop & trio recommendations.
    /// Invariant: in `PivotSuggested`, this strictly remains `current_id` until `accept_pivot()`.
    pub fn active_archetype_id(&self) -> Option<&str> {
        match &self.lock_state {
            BuildLockState::Locked { archetype_id, .. } => Some(archetype_id.as_str()),
            BuildLockState::PivotSuggested { current_id, .. } => Some(current_id.as_str()),
            BuildLockState::Candidate { ranked } => {
                ranked.first().map(|s| s.archetype_id.as_str())
            }
        }
    }

    pub fn is_manual_pinned(&self) -> bool {
        matches!(
            self.lock_state,
            BuildLockState::Locked {
                manual_pin: true,
                ..
            }
        )
    }

    pub fn set_hero(&mut self, hero_id: u16, db: &RpgCatalogDb) {
        if self.hero_id != Some(hero_id) {
            self.hero_id = Some(hero_id);
            self.owned_items.clear();
            self.owned_souvenirs.clear();
            self.owned_affixes.clear();
            self.abilities.clear();
            self.pending_pivot = None;
            self.lock_state = BuildLockState::Candidate {
                ranked: self.rank_archetypes(db),
            };
        }
        self.evaluate(db);
    }

    /// Sync live GSI state (hero, gold, level, items, abilities) into the tracker.
    pub fn sync_from_gsi(&mut self, gsi: &RpgGsiState, db: &RpgCatalogDb) {
        if let Some(hid) = gsi.hero_id {
            if self.hero_id != Some(hid) {
                self.set_hero(hid, db);
            }
        }
        self.gold = gsi.gold;
        if gsi.hero_level > 0 {
            self.hero_level = gsi.hero_level;
        }
        // Approximate round from clock_time if available (each round ~90s, clamped 1..=14)
        if gsi.clock_time > 0 {
            let est = ((gsi.clock_time / 90) + 1).clamp(1, 14) as u8;
            if est > self.round {
                self.round = est;
                self.paid_rerolls_this_round = 0;
            }
        }

        let mut items = Vec::with_capacity(gsi.items.len());
        for slot in &gsi.items {
            if db.souvenir(&slot.item_name).is_some() {
                if !self.owned_souvenirs.contains(&slot.item_name) {
                    self.owned_souvenirs.push(slot.item_name.clone());
                }
            } else if db.affix(&slot.item_name).is_some() {
                if !self.owned_affixes.contains(&slot.item_name) {
                    self.owned_affixes.push(slot.item_name.clone());
                }
            } else {
                items.push(slot.item_name.clone());
            }
        }
        self.owned_items = items;
        self.abilities = gsi.abilities.clone();
        self.evaluate(db);
    }

    pub fn set_round(&mut self, round: u8) {
        let clamped = round.max(1);
        if clamped != self.round {
            self.paid_rerolls_this_round = 0;
        }
        self.round = clamped;
    }

    pub fn manual_add_souvenir(&mut self, souvenir_id: &str, db: &RpgCatalogDb) {
        if !self.owned_souvenirs.iter().any(|s| s == souvenir_id) {
            self.owned_souvenirs.push(souvenir_id.to_string());
        }
        self.evaluate(db);
    }

    pub fn manual_remove_souvenir(&mut self, souvenir_id: &str, db: &RpgCatalogDb) {
        self.owned_souvenirs.retain(|s| s != souvenir_id);
        self.evaluate(db);
    }

    pub fn manual_add_affix(&mut self, affix_id: &str, db: &RpgCatalogDb) {
        if !self.owned_affixes.iter().any(|a| a == affix_id) {
            self.owned_affixes.push(affix_id.to_string());
        }
        self.evaluate(db);
    }

    pub fn manual_remove_affix(&mut self, affix_id: &str, db: &RpgCatalogDb) {
        self.owned_affixes.retain(|a| a != affix_id);
        self.evaluate(db);
    }

    pub fn manual_add_item(&mut self, item_id: &str, db: &RpgCatalogDb) {
        self.owned_items.push(item_id.to_string());
        self.evaluate(db);
    }

    /// Explicitly select & lock an archetype (sets `manual_pin = true`).
    pub fn manual_select_archetype(&mut self, archetype_id: &str, db: &RpgCatalogDb) {
        if db.archetype(archetype_id).is_none() {
            return;
        }
        self.pending_pivot = None;
        self.lock_state = BuildLockState::Locked {
            archetype_id: archetype_id.to_string(),
            locked_by: LockTrigger::ManualSelect,
            lock_round: self.round,
            manual_pin: true,
        };
    }

    /// Toggle `manual_pin` on the current locked/candidate archetype.
    pub fn toggle_pin(&mut self, db: &RpgCatalogDb) {
        match &mut self.lock_state {
            BuildLockState::Locked { manual_pin, .. } => {
                *manual_pin = !*manual_pin;
                if *manual_pin {
                    self.pending_pivot = None;
                }
            }
            BuildLockState::PivotSuggested {
                current_id,
                locked_by,
                lock_round,
                ..
            } => {
                let cid = current_id.clone();
                let lb = *locked_by;
                let lr = *lock_round;
                self.pending_pivot = None;
                self.lock_state = BuildLockState::Locked {
                    archetype_id: cid,
                    locked_by: lb,
                    lock_round: lr,
                    manual_pin: true,
                };
            }
            BuildLockState::Candidate { ranked } => {
                if let Some(first) = ranked.first() {
                    let aid = first.archetype_id.clone();
                    self.manual_select_archetype(&aid, db);
                }
            }
        }
    }

    /// Cycle to the next archetype for the current hero (manual route switch).
    pub fn cycle_archetype(&mut self, db: &RpgCatalogDb) {
        let Some(hid) = self.hero_id else {
            return;
        };
        let archs = db.archetypes_for_hero(hid);
        if archs.len() < 2 {
            return;
        }
        let cur = self.active_archetype_id().unwrap_or("");
        let idx = archs.iter().position(|a| a.id == cur).unwrap_or(0);
        let next = &archs[(idx + 1) % archs.len()];
        self.manual_select_archetype(&next.id, db);
    }

    /// Accept a `PivotSuggested` transition, switching `Locked` to `target_id`.
    pub fn accept_pivot(&mut self) -> bool {
        if let BuildLockState::PivotSuggested { target_id, .. } = &self.lock_state {
            let tid = target_id.clone();
            self.pending_pivot = None;
            self.lock_state = BuildLockState::Locked {
                archetype_id: tid,
                locked_by: LockTrigger::ManualSelect,
                lock_round: self.round,
                manual_pin: false,
            };
            true
        } else {
            false
        }
    }

    /// Dismiss a `PivotSuggested` banner and stay on `current_id` (sets `manual_pin = true`).
    pub fn dismiss_pivot(&mut self) -> bool {
        if let BuildLockState::PivotSuggested {
            current_id,
            locked_by,
            lock_round,
            ..
        } = &self.lock_state
        {
            let cid = current_id.clone();
            let lb = *locked_by;
            let lr = *lock_round;
            self.pending_pivot = None;
            self.lock_state = BuildLockState::Locked {
                archetype_id: cid,
                locked_by: lb,
                lock_round: lr,
                manual_pin: true,
            };
            true
        } else {
            false
        }
    }

    /// Score all archetypes for the active hero given current souvenirs, affixes, and items.
    pub fn rank_archetypes(&self, db: &RpgCatalogDb) -> Vec<ArchetypeScore> {
        let Some(hid) = self.hero_id else {
            return Vec::new();
        };
        let archs = db.archetypes_for_hero(hid);
        let mut out: Vec<ArchetypeScore> = archs
            .into_iter()
            .map(|arch| {
                let mut wr = arch.d5_winrate;
                for sid in &self.owned_souvenirs {
                    if let Some(s) = db.souvenir(sid) {
                        if let Some(&(_, w)) =
                            s.archetype_weights.iter().find(|(aid, _)| aid == &arch.id)
                        {
                            wr += w * 0.045;
                        }
                    }
                    if arch.core_souvenirs.contains(sid) {
                        wr += 0.04;
                    }
                }
                for aid in &self.owned_affixes {
                    if let Some(a) = db.affix(aid) {
                        if let Some(&(_, w)) =
                            a.archetype_weights.iter().find(|(id, _)| id == &arch.id)
                        {
                            wr += w * 0.025;
                        }
                    }
                }
                let sunk_gold = db.owned_route_gold(&arch.id, &self.owned_items);
                let core_gold = db.archetype_core_gold(&arch.id);
                let progress_ratio = (sunk_gold as f32 / core_gold as f32).clamp(0.0, 1.0);
                wr += progress_ratio * 0.03;

                ArchetypeScore {
                    archetype_id: arch.id.clone(),
                    expected_wr: wr.clamp(0.05, 0.99),
                    sunk_gold,
                }
            })
            .collect();

        out.sort_by(|a, b| {
            b.expected_wr
                .partial_cmp(&a.expected_wr)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.archetype_id.cmp(&b.archetype_id))
        });
        out
    }

    /// Core state machine transition step.
    pub fn evaluate(&mut self, db: &RpgCatalogDb) {
        let ranked = self.rank_archetypes(db);
        if ranked.is_empty() {
            self.pending_pivot = None;
            self.lock_state = BuildLockState::Candidate { ranked };
            return;
        }

        match self.lock_state.clone() {
            BuildLockState::Candidate { .. } => {
                // Check CoreSouvenir lock trigger first
                for score in &ranked {
                    if let Some(arch) = db.archetype(&score.archetype_id) {
                        let hit_core_souvenir = self.owned_souvenirs.iter().any(|sid| {
                            arch.core_souvenirs.contains(sid)
                                || db
                                    .souvenir(sid)
                                    .map(|s| {
                                        s.is_route_anchor
                                            && s.archetype_weights
                                                .iter()
                                                .any(|(aid, w)| aid == &arch.id && *w >= 0.8)
                                    })
                                    .unwrap_or(false)
                        });
                        if hit_core_souvenir {
                            self.pending_pivot = None;
                            self.lock_state = BuildLockState::Locked {
                                archetype_id: arch.id.clone(),
                                locked_by: LockTrigger::CoreSouvenir,
                                lock_round: self.round,
                                manual_pin: false,
                            };
                            return;
                        }
                    }
                }
                // Check KeyItem lock trigger
                for score in &ranked {
                    if let Some(arch) = db.archetype(&score.archetype_id) {
                        let hit_key_item = self
                            .owned_items
                            .iter()
                            .any(|it| arch.key_items.contains(it));
                        if hit_key_item {
                            self.pending_pivot = None;
                            self.lock_state = BuildLockState::Locked {
                                archetype_id: arch.id.clone(),
                                locked_by: LockTrigger::KeyItem,
                                lock_round: self.round,
                                manual_pin: false,
                            };
                            return;
                        }
                    }
                }
                self.lock_state = BuildLockState::Candidate { ranked };
            }
            BuildLockState::Locked {
                archetype_id,
                locked_by,
                lock_round,
                manual_pin,
            } => {
                if manual_pin {
                    self.pending_pivot = None;
                    return;
                }
                let core_gold = db.archetype_core_gold(&archetype_id);
                let sunk_gold = db.owned_route_gold(&archetype_id, &self.owned_items);
                let sunk_ratio = sunk_gold as f32 / core_gold as f32;
                if sunk_ratio > PIVOT_MAX_SUNK_RATIO {
                    self.pending_pivot = None;
                    return;
                }

                let cur_wr = ranked
                    .iter()
                    .find(|s| s.archetype_id == archetype_id)
                    .map(|s| s.expected_wr)
                    .unwrap_or(0.5);
                let best_alt = ranked.iter().find(|s| s.archetype_id != archetype_id);

                if let Some(alt) = best_alt {
                    let delta = alt.expected_wr - cur_wr;
                    if delta >= PIVOT_HYSTERESIS_DELTA {
                        let ticks = match &self.pending_pivot {
                            Some((prev_id, cnt)) if prev_id == &alt.archetype_id => {
                                cnt.saturating_add(1)
                            }
                            _ => 1,
                        };
                        self.pending_pivot = Some((alt.archetype_id.clone(), ticks));
                        if ticks >= PIVOT_CONFIRM_TICKS {
                            self.lock_state = BuildLockState::PivotSuggested {
                                current_id: archetype_id,
                                target_id: alt.archetype_id.clone(),
                                delta_score: delta,
                                confirm_ticks: ticks,
                                locked_by,
                                lock_round,
                            };
                        }
                    } else {
                        self.pending_pivot = None;
                    }
                } else {
                    self.pending_pivot = None;
                }
            }
            BuildLockState::PivotSuggested {
                current_id,
                target_id,
                locked_by,
                lock_round,
                confirm_ticks,
                ..
            } => {
                let core_gold = db.archetype_core_gold(&current_id);
                let sunk_gold = db.owned_route_gold(&current_id, &self.owned_items);
                let sunk_ratio = sunk_gold as f32 / core_gold as f32;

                let cur_wr = ranked
                    .iter()
                    .find(|s| s.archetype_id == current_id)
                    .map(|s| s.expected_wr)
                    .unwrap_or(0.5);
                let alt = ranked.iter().find(|s| s.archetype_id == target_id);
                let delta = alt.map(|a| a.expected_wr - cur_wr).unwrap_or(0.0);

                if sunk_ratio > PIVOT_MAX_SUNK_RATIO || delta < PIVOT_HYSTERESIS_DELTA {
                    self.pending_pivot = None;
                    self.lock_state = BuildLockState::Locked {
                        archetype_id: current_id,
                        locked_by,
                        lock_round,
                        manual_pin: false,
                    };
                } else {
                    self.lock_state = BuildLockState::PivotSuggested {
                        current_id,
                        target_id,
                        delta_score: delta,
                        confirm_ticks: confirm_ticks.saturating_add(1),
                        locked_by,
                        lock_round,
                    };
                }
            }
        }
    }

    /// Determine which skill slot (0..=3 for Q/W/E/R) should be leveled up next.
    pub fn next_skill_slot(&self, db: &RpgCatalogDb) -> Option<u8> {
        let aid = self.active_archetype_id()?;
        let arch = db.archetype(aid)?;
        if arch.skill_order.is_empty() {
            return None;
        }
        let spent_levels: usize = self
            .abilities
            .iter()
            .filter(|a| a.slot_idx <= 3)
            .map(|a| a.level as usize)
            .sum();
        let idx = if spent_levels > 0 {
            spent_levels
        } else {
            self.hero_level.saturating_sub(1) as usize
        };
        arch.skill_order
            .get(idx)
            .copied()
            .or_else(|| arch.skill_order.last().copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::rpg::catalog::{
        AffixDef, ArchetypePlan, RpgCatalog, RpgHeroEntry, RpgItemDef, SouvenirDef,
        RPG_CATALOG_SCHEMA_VERSION,
    };
    use proptest::prelude::*;

    fn test_catalog_db() -> RpgCatalogDb {
        RpgCatalogDb::from_catalog(RpgCatalog {
            schema_version: RPG_CATALOG_SCHEMA_VERSION,
            game_patch: "7.42a".into(),
            updated_at: "2026-12-25".into(),
            attribution: "MIT".into(),
            reroll_base_cost: 150,
            heroes: vec![RpgHeroEntry {
                hero_id: 22,
                npc_name: "npc_dota_hero_zuus".into(),
                zh_name: "宙斯".into(),
                default_unlocked: true,
                d5_winrate: 0.56,
                d5_games: 1000,
                aura_tags: vec!["法术增伤".into()],
                role_dims: [0.2, 0.9, 0.7, 0.3],
                short_reason: "清兵爆发".into(),
                archetype_ids: vec!["zeus_chain".into(), "zeus_storm".into()],
                ability_icon_ids: [0; 4],
            }],
            items: vec![
                RpgItemDef {
                    item_id: "item_a".into(),
                    icon_id: 1,
                    zh_name: "魔力法杖".into(),
                    cost: 1000,
                    is_antique: false,
                    components: vec![],
                    short_tag: "核心增伤".into(),
                },
                RpgItemDef {
                    item_id: "item_b".into(),
                    icon_id: 2,
                    zh_name: "能量之球".into(),
                    cost: 1000,
                    is_antique: false,
                    components: vec![],
                    short_tag: "回蓝续航".into(),
                },
                RpgItemDef {
                    item_id: "item_c".into(),
                    icon_id: 3,
                    zh_name: "神秘法杖".into(),
                    cost: 1000,
                    is_antique: false,
                    components: vec![],
                    short_tag: "高阶增伤".into(),
                },
                RpgItemDef {
                    item_id: "item_core_chain".into(),
                    icon_id: 4,
                    zh_name: "星穹权杖".into(),
                    cost: 2000,
                    is_antique: true,
                    components: vec!["item_a".into(), "item_b".into()],
                    short_tag: "核心爆发".into(),
                },
                RpgItemDef {
                    item_id: "item_core_storm".into(),
                    icon_id: 5,
                    zh_name: "雷暴之戒".into(),
                    cost: 2000,
                    is_antique: true,
                    components: vec!["item_b".into(), "item_c".into()],
                    short_tag: "连环爆发".into(),
                },
            ],
            souvenirs: vec![
                SouvenirDef {
                    souvenir_id: "souv_chain".into(),
                    icon_id: 10,
                    zh_name: "雷霆棱镜".into(),
                    hero_id: Some(22),
                    is_route_anchor: true,
                    d5_winrate: 0.60,
                    archetype_weights: vec![("zeus_chain".into(), 1.0)],
                    short_tag: "核心增伤".into(),
                },
                SouvenirDef {
                    souvenir_id: "souv_storm_1".into(),
                    icon_id: 11,
                    zh_name: "风暴之心".into(),
                    hero_id: Some(22),
                    is_route_anchor: true,
                    d5_winrate: 0.64,
                    archetype_weights: vec![("zeus_storm".into(), 2.0)],
                    short_tag: "连环增伤".into(),
                },
                SouvenirDef {
                    souvenir_id: "souv_storm_2".into(),
                    icon_id: 12,
                    zh_name: "疾雷徽记".into(),
                    hero_id: Some(22),
                    is_route_anchor: false,
                    d5_winrate: 0.62,
                    archetype_weights: vec![("zeus_storm".into(), 2.0)],
                    short_tag: "高频施法".into(),
                },
            ],
            affixes: vec![AffixDef {
                affix_id: "affix_storm".into(),
                icon_id: 20,
                zh_name: "强雷印记".into(),
                tier: 3,
                archetype_weights: vec![("zeus_storm".into(), 2.0)],
                short_tag: "技能增伤".into(),
            }],
            archetypes: vec![
                ArchetypePlan {
                    id: "zeus_chain".into(),
                    hero_id: 22,
                    zh_name: "法术连发".into(),
                    short_desc: "高爆发清场".into(),
                    d5_winrate: 0.56,
                    core_souvenirs: vec!["souv_chain".into()],
                    key_items: vec!["item_a".into()],
                    build_slots: vec![],
                    consumables: vec![],
                    target_items: vec!["item_core_chain".into()],
                    skill_order: vec![0, 1, 0, 2, 0, 3, 0, 1],
                    skill_summary: "优先 Q · 次选 W · 终极技能优先".into(),
                    ability_zh_names: Default::default(),
                    ability_icon_ids: [0; 4],
                    profile: Default::default(),
                },
                ArchetypePlan {
                    id: "zeus_storm".into(),
                    hero_id: 22,
                    zh_name: "雷暴召唤".into(),
                    short_desc: "连环电击".into(),
                    d5_winrate: 0.55,
                    core_souvenirs: vec!["souv_storm_1".into()],
                    key_items: vec!["item_c".into()],
                    build_slots: vec![],
                    consumables: vec![],
                    target_items: vec!["item_core_storm".into()],
                    skill_order: vec![1, 0, 1, 2, 1, 3, 1, 0],
                    skill_summary: "优先 W · 次选 Q · 终极技能优先".into(),
                    ability_zh_names: Default::default(),
                    ability_icon_ids: [0; 4],
                    profile: Default::default(),
                },
            ],
        })
    }

    #[test]
    fn hysteresis_requires_two_ticks_and_low_sunk_cost_and_keeps_active_id() {
        let db = test_catalog_db();
        let mut t = BuildTracker::new();
        t.set_hero(22, &db);
        assert!(matches!(t.lock_state, BuildLockState::Candidate { .. }));

        // Core souvenir locks onto zeus_chain
        t.manual_add_souvenir("souv_chain", &db);
        assert!(matches!(
            t.lock_state,
            BuildLockState::Locked {
                ref archetype_id,
                locked_by: LockTrigger::CoreSouvenir,
                ..
            } if archetype_id == "zeus_chain"
        ));

        // Add strong storm souvenirs (0 sunk gold -> sunk_ratio = 0.0 <= 0.40)
        // Tick 1: should NOT pivot suggest yet!
        t.manual_add_souvenir("souv_storm_1", &db);
        t.manual_add_souvenir("souv_storm_2", &db);
        // After 1st strong tick (souv_storm_1 might already push delta >= 0.06), let's test cleanly:
        let mut t2 = BuildTracker::new();
        t2.set_hero(22, &db);
        t2.manual_add_souvenir("souv_chain", &db);
        // Mutate directly then evaluate once -> single tick must remain Locked
        t2.owned_souvenirs.push("souv_storm_1".into());
        t2.owned_souvenirs.push("souv_storm_2".into());
        t2.evaluate(&db);
        assert!(matches!(t2.lock_state, BuildLockState::Locked { .. }));
        assert_eq!(t2.active_archetype_id(), Some("zeus_chain"));

        // Second consecutive tick -> enters PivotSuggested, active_archetype_id STILL zeus_chain
        t2.evaluate(&db);
        assert!(matches!(t2.lock_state, BuildLockState::PivotSuggested { .. }));
        assert_eq!(t2.active_archetype_id(), Some("zeus_chain"));

        // Accepting pivot transitions Locked to zeus_storm
        assert!(t2.accept_pivot());
        assert_eq!(t2.active_archetype_id(), Some("zeus_storm"));
    }

    #[derive(Debug, Clone)]
    enum TrackerEvent {
        AddItem(usize),
        RemoveItem,
        AddSouvenir(usize),
        AddAffix,
        EvalTick,
        TogglePin,
        DismissPivot,
    }

    fn event_strategy() -> impl Strategy<Value = TrackerEvent> {
        prop_oneof![
            (0usize..5).prop_map(TrackerEvent::AddItem),
            Just(TrackerEvent::RemoveItem),
            (0usize..3).prop_map(TrackerEvent::AddSouvenir),
            Just(TrackerEvent::AddAffix),
            Just(TrackerEvent::EvalTick),
            Just(TrackerEvent::TogglePin),
            Just(TrackerEvent::DismissPivot),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1024))]

        #[test]
        fn prop_locked_never_pivots_on_single_tick_or_high_sunk_cost_and_preserves_active_id(
            events in prop::collection::vec(event_strategy(), 1..30)
        ) {
            let db = test_catalog_db();
            let item_pool = ["item_a", "item_b", "item_c", "item_core_chain", "item_core_storm"];
            let souv_pool = ["souv_chain", "souv_storm_1", "souv_storm_2"];

            let mut tracker = BuildTracker::new();
            tracker.set_hero(22, &db);
            // Lock via CoreSouvenir to start from Locked state
            tracker.manual_add_souvenir("souv_chain", &db);

            let locked_id = tracker.active_archetype_id().unwrap().to_string();

            for ev in events {
                let was_locked_no_pending = matches!(tracker.lock_state, BuildLockState::Locked { .. })
                    && tracker.pending_pivot.is_none();

                match ev {
                    TrackerEvent::AddItem(i) => tracker.manual_add_item(item_pool[i], &db),
                    TrackerEvent::RemoveItem => {
                        tracker.owned_items.pop();
                        tracker.evaluate(&db);
                    }
                    TrackerEvent::AddSouvenir(i) => tracker.manual_add_souvenir(souv_pool[i], &db),
                    TrackerEvent::AddAffix => tracker.manual_add_affix("affix_storm", &db),
                    TrackerEvent::EvalTick => tracker.evaluate(&db),
                    TrackerEvent::TogglePin => tracker.toggle_pin(&db),
                    TrackerEvent::DismissPivot => {
                        tracker.dismiss_pivot();
                    }
                }

                // Invariant 1: Without calling accept_pivot(), active_archetype_id() NEVER changes!
                prop_assert_eq!(tracker.active_archetype_id(), Some(locked_id.as_str()));

                // Invariant 2: A single transition from Locked with no pending ticks NEVER jumps directly to PivotSuggested
                let is_pivot = matches!(tracker.lock_state, BuildLockState::PivotSuggested { .. });
                if was_locked_no_pending {
                    prop_assert!(!is_pivot);
                }

                // Invariant 3: Whenever sunk cost ratio > 40%, state can NEVER be PivotSuggested
                let sunk = db.owned_route_gold(&locked_id, &tracker.owned_items);
                let core = db.archetype_core_gold(&locked_id);
                if (sunk as f32 / core as f32) > PIVOT_MAX_SUNK_RATIO {
                    prop_assert!(!is_pivot);
                }
            }
        }
    }
}
