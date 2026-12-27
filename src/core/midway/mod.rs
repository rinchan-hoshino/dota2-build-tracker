pub mod archetype;
pub mod augment;
pub mod data;
pub mod models_sync;
pub mod mom;
pub mod mom_engine;
pub mod mom_icons;
pub mod mom_place;
pub mod ocr_nn;
pub mod pregame;
pub mod recipe;
pub mod recommend;
pub mod shop;
pub mod vision;

use crate::core::gsi::{GamePhase, GsiSnapshot};
use crate::core::midway::archetype::{
    recommend_archetype, star_bucket_key, ArchetypeRecommendation,
};
use crate::core::midway::augment::AugmentCtx;
use crate::core::midway::data::{Archetype, MidwayDb, MidwayHero};
use crate::core::midway::mom_engine::{
    build_mom_overlay_scene_full, embedded_mom_data_zh, recommend_skill_up_gsi, CombatDebounce,
    MidwayCaptureCtx, MomFrameAnalysis, RewardOverlayState, SkillUpHint,
};
use crate::core::midway::recommend::{
    build_recommendation_board_for_archetype, recommend_hero_picks_with_ids, HeroPickRec,
    OtherCategory, RecommendationBoard,
};
use crate::core::midway::shop::{
    NormRect, OverlayScene, RawShopFrame, ShopStabilizer, StabilityState,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// One visible build-archetype capsule in the top bar (hero-native or owned high-WR neutral).
#[derive(Debug, Clone, PartialEq)]
pub struct ArchetypeCapsule {
    pub id: String,
    pub name_zh: String,
    pub win_rate: f32,
    pub role_archetype: Archetype,
    pub is_neutral: bool,
    pub guide_zh: String,
}

/// Non-intrusive mid-run suggestion banner (`可转 <流派短名> <XX.X%>` + `×`).
/// NEVER mutates `selected_archetype_id` automatically after R0 / manual lock.
#[derive(Debug, Clone, PartialEq)]
pub struct SwitchHint {
    pub archetype_id: String,
    pub name_zh: String,
    pub win_rate: f32,
    pub trigger_souvenir: String,
}

/// Unified runtime session for Mode 2 (Midway of Madness).
/// Drives both the unified side panel (Fulcrum main window) and the full-screen transparent overlay.
#[derive(Debug, Clone)]
pub struct MidwaySession {
    pub hero_npc: String,
    pub round: i32,
    pub round_manually_pinned: bool,
    pub difficulty: i32,
    /// True only once a live Valve GSI match snapshot (gold/inventory/InGame) has been received.
    /// When false (idle), UI hides fabricated gold and shows true item cost `{cost}g`.
    pub live_match_active: bool,
    pub gold: i32,
    pub bag: Vec<String>,
    /// Exact 9-slot GSI inventory/backpack mapping (`slot0..slot8`) matching the 3×3 socket-picker modal 1:1.
    pub item_slots: [Option<String>; 9],
    pub has_shard: bool,
    pub has_scepter: bool,
    pub teammates: Vec<String>,
    pub souvenirs: Vec<String>,
    /// Unique team aura keys owned by teammates (confirmed by vision or toggled manually).
    pub teammate_auras: HashSet<String>,
    /// Aura keys explicitly unchecked by the player so the scanner never re-adds them during this match.
    pub manually_excluded_auras: HashSet<String>,
    /// Session-tracked used socket counts per item_id (since Valve GSI does not report socketed augments).
    pub estimated_used_sockets: Vec<(String, i32)>,
    /// Per-(hero, archetype) independent Star lists (Decision 1A).
    pub stars_by_bucket: BTreeMap<String, Vec<String>>,
    /// Active selected archetype (auto-selected from opening recommendation unless manually switched).
    pub selected_archetype: Archetype,
    pub archetype_manually_pinned: bool,
    pub archetype_rec: ArchetypeRecommendation,
    /// Active data-mined build archetype ID (hero-native or `"neutral:<short>"`).
    pub selected_archetype_id: String,
    /// True once R0 opening DoorPrize souvenir has triggered its one-time automatic switch.
    pub opening_auto_switched: bool,
    /// True once the user manually clicked an archetype capsule or accepted a switch hint.
    pub manual_archetype_locked: bool,
    /// Mid-run switch suggestion (`可转 <流派短名> <XX.X%>` + `×`), never auto-switches.
    pub switch_hint: Option<SwitchHint>,
    /// Archetype IDs whose switch hint was dismissed via `×` during this match.
    pub dismissed_switch_hints: HashSet<String>,
    /// Visible top-bar archetype capsules (hero archetypes + ONLY owned neutral archetypes).
    pub visible_archetypes: Vec<ArchetypeCapsule>,
    /// Observed remaining team lives (forwarded into `mom::build::Ctx.lives`).
    pub lives: Option<i32>,
    /// Multi-recipe variant override per item_id.
    pub forced_variants: HashMap<String, usize>,
    /// Expanded craft-tree item IDs in the side panel.
    pub expanded_items: HashSet<String>,
    /// Show collapsible `其他` section.
    pub show_other: bool,
    /// Active 5-category filter tab inside `其他`.
    pub other_category: OtherCategory,
    /// Legacy early transition filler toggle (disabled in v0.2.5 UI).
    pub early_fill_enabled: bool,
    pub phase: GamePhase,
    pub hero_pick_recs: Vec<HeroPickRec>,
    /// True when the user clicked a hero card or picker during HeroSelection to preview builds.
    pub manual_hero_preview: bool,
    /// True strictly when `MomVisionEngine` + `CombatDebounce` confirm active combat
    /// (false in safe room / shop / reward / intro / hero selection).
    pub in_combat: bool,
    /// Anti-jitter combat-state debouncer (2-frame enter, instant explicit-safe exit, 3-frame / 2.5s ambiguous hold).
    pub combat_debounce: CombatDebounce,
    /// Latest pure-GSI skill-up hint (`[Q] 学习 · 技能名`).
    pub skill_hint: Option<SkillUpHint>,
    /// Lightweight 2-frame anti-flicker hold for live bottom-HUD gold `+` buttons
    /// (immediately cleared on shop_open / reward / non-InGame / ability_points == 0).
    last_hud_plus_buttons: Vec<NormRect>,
    hud_plus_miss_streak: u8,
    /// Latest Crumpy / Door Prize / 17-visitor reward overlay state.
    pub reward: Option<RewardOverlayState>,
    /// Unread shop duration tracking (ms) for non-blocking 1500ms occlusion pill.
    pub unread_since_ms: Option<u64>,
    /// Latest MomVisionEngine frame analysis (enables instant overlay rebuild on star/archetype toggle).
    pub last_mom_analysis: Option<MomFrameAnalysis>,
    pub stabilizer: ShopStabilizer,
    /// Cached recommendation board & overlay scene.
    pub board: RecommendationBoard,
    pub overlay: OverlayScene,
}

impl MidwaySession {
    pub fn new(
        db: &MidwayDb,
        stars_by_bucket: BTreeMap<String, Vec<String>>,
        early_fill_enabled: bool,
    ) -> Self {
        let default_hero = db
            .raw
            .heroes
            .first()
            .map(|h| h.npc.clone())
            .unwrap_or_else(|| "npc_dota_hero_sniper".to_string());
        let rec = recommend_archetype(db, &default_hero, &[], &[]);
        let arch = rec.recommended;
        let default_arch_id = db
            .default_build_archetype(&default_hero)
            .map(|a| a.id.clone())
            .unwrap_or_default();
        let mut s = Self {
            hero_npc: default_hero.clone(),
            round: 1,
            round_manually_pinned: false,
            difficulty: 6,
            live_match_active: false,
            gold: 600,
            bag: Vec::new(),
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            teammates: Vec::new(),
            souvenirs: Vec::new(),
            teammate_auras: HashSet::new(),
            manually_excluded_auras: HashSet::new(),
            estimated_used_sockets: Vec::new(),
            stars_by_bucket,
            selected_archetype: arch,
            archetype_manually_pinned: false,
            archetype_rec: rec,
            selected_archetype_id: default_arch_id.clone(),
            opening_auto_switched: false,
            manual_archetype_locked: false,
            switch_hint: None,
            dismissed_switch_hints: HashSet::new(),
            visible_archetypes: Vec::new(),
            lives: None,
            forced_variants: HashMap::new(),
            expanded_items: HashSet::new(),
            show_other: false,
            other_category: OtherCategory::from_archetype(arch),
            early_fill_enabled,
            phase: GamePhase::Idle,
            hero_pick_recs: Vec::new(),
            manual_hero_preview: false,
            in_combat: false,
            combat_debounce: CombatDebounce::default(),
            skill_hint: None,
            last_hud_plus_buttons: Vec::new(),
            hud_plus_miss_streak: 0,
            reward: None,
            unread_since_ms: None,
            last_mom_analysis: None,
            stabilizer: ShopStabilizer::default(),
            board: RecommendationBoard {
                hero_npc: default_hero,
                archetype: arch,
                archetype_id: default_arch_id,
                core: Vec::new(),
                utility: Vec::new(),
                other: Vec::new(),
                early_fillers: Vec::new(),
            },
            overlay: OverlayScene::default(),
        };
        s.recompute(db, 0);
        s
    }

    pub fn current_stars(&self) -> HashSet<String> {
        let key = star_bucket_key(&self.hero_npc, self.selected_archetype);
        self.stars_by_bucket
            .get(&key)
            .map(|v| v.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn toggle_star(&mut self, db: &MidwayDb, item_id: &str) {
        let key = star_bucket_key(&self.hero_npc, self.selected_archetype);
        let entry = self.stars_by_bucket.entry(key).or_default();
        if let Some(pos) = entry.iter().position(|x| x == item_id) {
            entry.remove(pos);
        } else {
            entry.push(item_id.to_string());
        }
        self.recompute(db, 0);
    }

    pub fn select_archetype(&mut self, db: &MidwayDb, arch: Archetype) {
        if let Some(cap) = self
            .visible_archetypes
            .iter()
            .find(|c| c.role_archetype == arch)
            .cloned()
        {
            self.selected_archetype_id = cap.id;
            self.selected_archetype = cap.role_archetype;
            self.archetype_manually_pinned = true;
            self.manual_archetype_locked = true;
            self.switch_hint = None;
            self.recompute(db, 0);
        } else if self.archetype_rec.available.contains(&arch) {
            self.selected_archetype = arch;
            self.archetype_manually_pinned = true;
            self.manual_archetype_locked = true;
            self.switch_hint = None;
            self.recompute(db, 0);
        }
    }

    pub fn select_archetype_id(&mut self, db: &MidwayDb, arch_id: &str) {
        if let Some(cap) = self
            .visible_archetypes
            .iter()
            .find(|c| c.id == arch_id)
            .cloned()
        {
            self.selected_archetype_id = cap.id.clone();
            self.selected_archetype = cap.role_archetype;
            self.archetype_manually_pinned = true;
            self.manual_archetype_locked = true;
            if self
                .switch_hint
                .as_ref()
                .is_some_and(|h| h.archetype_id == cap.id)
            {
                self.switch_hint = None;
            }
            self.recompute(db, 0);
        }
    }

    pub fn accept_switch_hint(&mut self, db: &MidwayDb) {
        if let Some(hint) = self.switch_hint.take() {
            self.select_archetype_id(db, &hint.archetype_id);
        }
    }

    pub fn dismiss_switch_hint(&mut self) {
        if let Some(hint) = self.switch_hint.take() {
            self.dismissed_switch_hints.insert(hint.archetype_id);
        }
    }

    /// Return the active archetype's combat playstyle guide (`guide_zh`).
    pub fn active_guide_zh<'a>(&'a self, db: &'a MidwayDb) -> &'a str {
        if let Some(cap) = self
            .visible_archetypes
            .iter()
            .find(|c| c.id == self.selected_archetype_id)
        {
            if !cap.guide_zh.is_empty() {
                return cap.guide_zh.as_str();
            }
        }
        db.archetype_guide_zh(&self.hero_npc, &self.selected_archetype_id)
    }

    /// Return the active archetype's concise Chinese name (e.g. `格斗集结`).
    pub fn active_archetype_name_zh<'a>(&'a self, db: &'a MidwayDb) -> &'a str {
        if let Some(cap) = self
            .visible_archetypes
            .iter()
            .find(|c| c.id == self.selected_archetype_id)
        {
            return cap.name_zh.as_str();
        }
        db.build_archetype(&self.hero_npc, &self.selected_archetype_id)
            .map(|a| a.name_zh.as_str())
            .unwrap_or_else(|| self.selected_archetype.zh())
    }

    /// Fast shutter exit: immediately clear shop boxes when the 40Hz sign shutter detects shop closed.
    pub fn clear_shop_fast(&mut self) {
        self.overlay.shop_open = false;
        self.overlay.boxes.clear();
        self.overlay.show_reroll_hint = false;
        self.overlay.occluded_hint = false;
        self.overlay.is_final_shop = false;
        self.overlay.no_starred_targets = false;
        self.stabilizer.reset();
        if let Some(ref mut a) = self.last_mom_analysis {
            a.shop.open = false;
        }
    }

    pub fn select_other_category(&mut self, cat: OtherCategory) {
        self.other_category = cat;
    }

    pub fn select_hero(&mut self, db: &MidwayDb, hero_npc: &str) {
        if let Some(h) = db.hero(hero_npc) {
            if self.hero_npc != h.npc {
                self.hero_npc = h.npc.clone();
                self.selected_archetype_id = db
                    .default_build_archetype(&h.npc)
                    .map(|a| a.id.clone())
                    .unwrap_or_default();
                self.archetype_manually_pinned = false;
                self.manual_archetype_locked = false;
                self.opening_auto_switched = false;
                self.switch_hint = None;
                self.dismissed_switch_hints.clear();
                self.expanded_items.clear();
                self.recompute(db, 0);
                self.other_category = OtherCategory::from_archetype(self.selected_archetype);
            }
        }
    }

    pub fn toggle_expand_item(&mut self, item_id: &str) {
        if !self.expanded_items.remove(item_id) {
            self.expanded_items.insert(item_id.to_string());
        }
    }

    pub fn cycle_recipe_variant(&mut self, db: &MidwayDb, item_id: &str) {
        if let Some(it) = db.item(item_id) {
            if it.recipes.len() > 1 {
                let cur = self.forced_variants.get(item_id).copied().unwrap_or(0);
                self.forced_variants
                    .insert(item_id.to_string(), (cur + 1) % it.recipes.len());
                self.recompute(db, 0);
            }
        }
    }

    pub fn toggle_teammate_aura(&mut self, db: &MidwayDb, aura_key: &str) {
        if self.teammate_auras.remove(aura_key) {
            self.manually_excluded_auras.insert(aura_key.to_string());
        } else {
            self.manually_excluded_auras.remove(aura_key);
            self.teammate_auras.insert(aura_key.to_string());
        }
        self.recompute(db, 0);
    }

    pub fn set_round_manual(&mut self, db: &MidwayDb, round: i32, now_ms: u64) {
        self.round = round.clamp(1, 15);
        self.round_manually_pinned = true;
        self.recompute(db, now_ms);
    }

    /// Apply OCR-detected round from the top-bar stage sign.
    /// Respects a manual user round override until a strictly newer (larger) round is detected.
    pub fn apply_detected_round(&mut self, db: &MidwayDb, detected: i32, now_ms: u64) {
        let clamped = detected.clamp(1, 15);
        if clamped == self.round {
            return;
        }
        if !self.round_manually_pinned || clamped > self.round {
            self.round = clamped;
            self.round_manually_pinned = false;
            self.recompute(db, now_ms);
        }
    }

    /// Record a socketed augment on `item_id` so subsequent socket availability checks account for used slots.
    pub fn record_socket_used(&mut self, db: &MidwayDb, item_id: &str) {
        if let Some(entry) = self
            .estimated_used_sockets
            .iter_mut()
            .find(|(k, _)| k == item_id)
        {
            entry.1 = entry.1.saturating_add(1);
        } else {
            self.estimated_used_sockets.push((item_id.to_string(), 1));
        }
        self.recompute(db, 0);
    }

    pub fn toggle_souvenir(&mut self, db: &MidwayDb, souv_short: &str) {
        if let Some(pos) = self.souvenirs.iter().position(|s| s == souv_short) {
            self.souvenirs.remove(pos);
        } else {
            self.souvenirs.push(souv_short.to_string());
        }
        self.recompute(db, 0);
    }

    pub fn set_early_fill(&mut self, db: &MidwayDb, enabled: bool) {
        self.early_fill_enabled = enabled;
        self.recompute(db, 0);
    }

    /// Reset current-match manual overrides (souvenirs, teammates, team auras, round, expanded craft trees,
    /// forced recipe variants, archetype pin, and shop stabilizer) WITHOUT clearing the player's persisted
    /// per-(hero, archetype) Star lists.
    pub fn reset_match_overrides(&mut self, db: &MidwayDb, now_ms: u64) {
        self.round = 1;
        self.round_manually_pinned = false;
        self.live_match_active = false;
        self.gold = 600;
        self.bag.clear();
        self.item_slots = Default::default();
        self.has_shard = false;
        self.has_scepter = false;
        self.teammates.clear();
        self.teammate_auras.clear();
        self.manually_excluded_auras.clear();
        self.estimated_used_sockets.clear();
        self.souvenirs.clear();
        self.expanded_items.clear();
        self.forced_variants.clear();
        self.archetype_manually_pinned = false;
        self.manual_archetype_locked = false;
        self.opening_auto_switched = false;
        self.switch_hint = None;
        self.dismissed_switch_hints.clear();
        self.selected_archetype_id = db
            .default_build_archetype(&self.hero_npc)
            .map(|a| a.id.clone())
            .unwrap_or_default();
        self.lives = None;
        self.hero_pick_recs.clear();
        self.manual_hero_preview = false;
        self.in_combat = false;
        self.combat_debounce.force_safe();
        self.skill_hint = None;
        self.last_hud_plus_buttons.clear();
        self.hud_plus_miss_streak = 0;
        self.reward = None;
        self.unread_since_ms = None;
        self.last_mom_analysis = None;
        self.stabilizer.reset();
        self.recompute(db, now_ms);
    }

    pub fn apply_teammates(&mut self, db: &MidwayDb, mates: Vec<String>, now_ms: u64) {
        if !mates.is_empty() && self.teammates != mates {
            self.teammates = mates;
            self.recompute(db, now_ms);
        }
    }

    pub fn apply_detected_teammate_auras(&mut self, db: &MidwayDb, auras: &[String], now_ms: u64) {
        let mut changed = false;
        for a in auras {
            if !self.manually_excluded_auras.contains(a) && self.teammate_auras.insert(a.clone()) {
                changed = true;
            }
        }
        if changed {
            self.recompute(db, now_ms);
        }
    }

    /// Apply a live Valve GSI snapshot (hero, gold, bag items, shard/scepter, game phase, skills).
    pub fn apply_gsi(&mut self, db: &MidwayDb, snap: &GsiSnapshot, now_ms: u64) {
        self.apply_gsi_with_hero_ids(db, snap, now_ms, |_| 0);
    }

    pub fn apply_gsi_with_hero_ids<F>(
        &mut self,
        db: &MidwayDb,
        snap: &GsiSnapshot,
        now_ms: u64,
        hero_id_of: F,
    ) where
        F: Fn(&str) -> u16,
    {
        let prev_phase = self.phase;
        self.phase = snap.phase;
        if let Some(ref hero_npc) = snap.my_hero_npc {
            if let Some(h) = db.hero(hero_npc) {
                if self.hero_npc != h.npc {
                    self.hero_npc = h.npc.clone();
                    self.selected_archetype_id = db
                        .default_build_archetype(&h.npc)
                        .map(|a| a.id.clone())
                        .unwrap_or_default();
                    self.archetype_manually_pinned = false;
                    self.manual_archetype_locked = false;
                    self.opening_auto_switched = false;
                    self.switch_hint = None;
                    self.dismissed_switch_hints.clear();
                    self.expanded_items.clear();
                }
            }
        }
        // Strict live_match_active invariant: ONLY `GamePhase::InGame` (PRE_GAME / GAME_IN_PROGRESS)
        // displays real gold & craft-cost diffs. Idle / HeroSelection / StrategyTime / PostGame
        // MUST stay `live_match_active == false` so default starting 600g never leaks into hero pick!
        if snap.phase == GamePhase::InGame {
            self.live_match_active = true;
            if let Some(g) = snap.gold {
                self.gold = g;
            }
            self.bag = snap.items.clone();
            self.item_slots = snap.mom_game.item_slots.clone();
        } else {
            self.live_match_active = false;
            if matches!(
                snap.phase,
                GamePhase::Idle | GamePhase::HeroSelection | GamePhase::PostGame
            ) {
                self.bag.clear();
                self.item_slots = Default::default();
            }
        }
        self.has_shard = snap.has_shard;
        self.has_scepter = snap.has_scepter;

        // Merge any souvenirs reported in GSI permanent_buffs
        for s in &snap.mom_game.souvs {
            if !self.souvenirs.contains(s) {
                self.souvenirs.push(s.clone());
            }
        }

        // Only show Window 2 `推荐英雄` during HeroSelection BEFORE the local player locks a hero.
        // The instant GSI reports `my_hero_npc.is_some()` (locked hero) or phase leaves HeroSelection,
        // immediately clear `hero_pick_recs` so the full panel is dedicated to the locked hero's build.
        if snap.phase == GamePhase::HeroSelection && snap.my_hero_npc.is_none() {
            if prev_phase != GamePhase::HeroSelection {
                self.manual_hero_preview = false;
            }
            self.hero_pick_recs =
                recommend_hero_picks_with_ids(db, &self.teammates, &[], &hero_id_of);
            self.combat_debounce.force_safe();
            self.in_combat = false;
            self.skill_hint = None;
            self.last_hud_plus_buttons.clear();
            self.hud_plus_miss_streak = 0;
        } else {
            self.hero_pick_recs.clear();
            self.manual_hero_preview = false;
            if !snap.is_game_in_progress() {
                self.combat_debounce.force_safe();
                self.in_combat = false;
            }
            // Strict InGame (incl. PRE_GAME intro stage `介绍 1:29`) + Midway mode + valid 31-hero gate:
            // - Real Valve Dota 2 GSI omits `hero.ability_points` (`None`), so only explicit `Some(<= 0)`
            //   short-circuits here; when `None`, `recommend_skill_up_gsi` -> `advise::skills` derives
            //   `free = (level - spent - attr + gift).max(0)` and returns `None` when `free == 0`.
            // - StrategyTime / HeroSelection / Idle / PostGame / unpicked / placeholder hero MUST yield None!
            let valid_midway_hero = snap
                .my_hero_npc
                .as_deref()
                .is_some_and(|npc| db.hero(npc).is_some());
            let gsi_allows_skill_points = snap.mom_game.ability_points.map_or(true, |ap| ap > 0);
            if snap.phase == GamePhase::InGame
                && snap.is_dark_carnival()
                && valid_midway_hero
                && snap.mom_game.level >= 1
                && !snap.mom_game.skills.is_empty()
                && gsi_allows_skill_points
            {
                self.skill_hint =
                    recommend_skill_up_gsi(embedded_mom_data_zh(), &snap.mom_game, &self.souvenirs);
            } else {
                self.skill_hint = None;
            }
            if self.skill_hint.is_none() {
                self.last_hud_plus_buttons.clear();
                self.hud_plus_miss_streak = 0;
            }
        }
        self.recompute(db, now_ms);
    }

    /// Populate a shared `MidwayCaptureCtx` snapshot from this live session so the WGC scanner
    /// always passes real `gold`, `round`, `diff`, `bag`, `scepter`, `shard`, `souvs`, `team`,
    /// `mate_items`, and `factor` into `MomVisionEngine::analyze_shot`.
    pub fn sync_capture_ctx(&self, db: &MidwayDb, dst: &mut MidwayCaptureCtx) {
        dst.hero = self.hero_npc.clone();
        dst.diff = self.difficulty.max(1);
        dst.round = self.round.clamp(1, 15);
        dst.gold = if self.live_match_active {
            self.gold.max(0)
        } else {
            0
        };
        dst.gsi_gold_active = self.live_match_active;
        if dst.bag != self.bag {
            dst.bag = self.bag.clone();
            dst.bag_updated_at = std::time::Instant::now();
        }
        dst.item_slots = self.item_slots.clone();
        dst.scepter = self.has_scepter;
        dst.shard = self.has_shard;
        dst.souvs = self.souvenirs.clone();
        dst.team = self.teammates.clone();
        dst.lives = self.lives;
        dst.ability_points = if self.skill_hint.as_ref().is_some_and(|h| h.ready_now) {
            1
        } else {
            0
        };
        dst.mate_items = self
            .teammate_auras
            .iter()
            .filter_map(|key| {
                db.raw
                    .team_auras
                    .iter()
                    .find(|g| &g.key == key)
                    .and_then(|g| g.ids.first().cloned())
            })
            .collect();
        if let Some(ref a) = self.last_mom_analysis {
            if a.shop.factor > 0.5 {
                dst.factor = a.shop.factor;
            }
        }
    }

    /// Apply a full `MomFrameAnalysis` produced by `MomVisionEngine` (PP-OCRv6 + mom-core).
    pub fn apply_mom_analysis(
        &mut self,
        db: &MidwayDb,
        mut analysis: MomFrameAnalysis,
        now_ms: u64,
    ) {
        if !self.live_match_active
            || self.skill_hint.is_none()
            || analysis.shop.open
            || analysis.reward.is_some()
            || analysis.hero_pick_scan.is_some()
            || analysis.perk_modal_scan.is_some()
            || analysis.socket_picker_scan.is_some()
        {
            self.last_hud_plus_buttons.clear();
            self.hud_plus_miss_streak = 0;
            analysis.hud_plus_buttons.clear();
        } else if !analysis.hud_plus_buttons.is_empty() {
            self.last_hud_plus_buttons = analysis.hud_plus_buttons.clone();
            self.hud_plus_miss_streak = 0;
        } else if analysis.has_live_frame {
            self.hud_plus_miss_streak = self.hud_plus_miss_streak.saturating_add(1);
            if self.hud_plus_miss_streak <= 2 && !self.last_hud_plus_buttons.is_empty() {
                analysis.hud_plus_buttons = self.last_hud_plus_buttons.clone();
            } else {
                self.last_hud_plus_buttons.clear();
            }
        }
        if let Some((r, _)) = analysis.round {
            self.apply_detected_round(db, r, now_ms);
        }
        if let Some(lv) = analysis.lives {
            self.lives = Some(lv);
        }
        if !analysis.souvenirs.is_empty() {
            for s in &analysis.souvenirs {
                if !self.souvenirs.contains(s) {
                    self.souvenirs.push(s.clone());
                }
            }
        }
        if !analysis.mates.is_empty() && self.teammates != analysis.mates {
            self.teammates = analysis.mates.clone();
        }
        // Never let OCR shop.gold overwrite authoritative Valve GSI gold when live_match_active == true.
        if !self.live_match_active {
            if let Some(g) = analysis.shop.gold {
                self.gold = g;
            }
        }
        self.in_combat = self.combat_debounce.update(analysis.combat_signal, now_ms);
        self.reward = analysis.reward.clone();

        if analysis.shop.open && analysis.shop.unread > 0 {
            if self.unread_since_ms.is_none() {
                self.unread_since_ms = Some(now_ms);
            }
        } else {
            self.unread_since_ms = None;
        }

        self.stabilizer.state = if !analysis.shop.open {
            StabilityState::Idle
        } else if analysis.shop.unread == 0 {
            StabilityState::Locked
        } else {
            StabilityState::Unstable
        };

        self.last_mom_analysis = Some(analysis);
        self.recompute(db, now_ms);
    }

    /// Ingest a shop vision frame into the strict 2-frame anti-jitter state machine.
    pub fn apply_shop_frame(&mut self, db: &MidwayDb, frame: RawShopFrame) {
        let ts = frame.timestamp_ms;
        self.stabilizer.ingest(frame);
        self.recompute(db, ts);
    }

    /// Rebuild visible top-bar capsules & evaluate souvenir-driven archetype transitions:
    /// - R0 (`round <= 1`) + `!opening_auto_switched && !manual_archetype_locked`:
    ///   ONE-TIME auto-switch on double-gated hero opening souvenir or high-WR neutral souvenir.
    /// - R1+ (`round > 1`) OR already switched / manually locked:
    ///   NEVER mutate `selected_archetype_id`; dynamically append owned neutral capsule and emit `switch_hint`.
    fn refresh_archetypes_and_transitions(&mut self, db: &MidwayDb) {
        let mut capsules: Vec<ArchetypeCapsule> = Vec::new();
        let hero_archs = db.hero_build_archetypes(&self.hero_npc);
        if !hero_archs.is_empty() {
            for a in hero_archs {
                capsules.push(ArchetypeCapsule {
                    id: a.id.clone(),
                    name_zh: a.name_zh.clone(),
                    win_rate: a.win_rate,
                    role_archetype: a.role_archetype,
                    is_neutral: false,
                    guide_zh: a.guide_zh.clone(),
                });
            }
        } else {
            for &a in &self.archetype_rec.available {
                capsules.push(ArchetypeCapsule {
                    id: format!("legacy:{}", a.key()),
                    name_zh: a.zh().to_string(),
                    win_rate: 0.0,
                    role_archetype: a,
                    is_neutral: false,
                    guide_zh: String::new(),
                });
            }
        }

        // Only attach neutral souvenir capsules when the player ACTUALLY owns that neutral souvenir
        // (strictly zero neutral capsules in idle state or when unowned).
        for s in &self.souvenirs {
            if let Some(n) = db.match_neutral_souvenir_archetype(s) {
                if !capsules.iter().any(|c| c.id == n.id) {
                    capsules.push(ArchetypeCapsule {
                        id: n.id.clone(),
                        name_zh: n.name_zh.clone(),
                        win_rate: db.neutral_hero_win_rate(n, &self.hero_npc),
                        role_archetype: n.role_archetype,
                        is_neutral: true,
                        guide_zh: n.guide_zh.clone(),
                    });
                }
            }
        }
        self.visible_archetypes = capsules;

        // Ensure `selected_archetype_id` is valid for current hero/capsules
        if !self
            .visible_archetypes
            .iter()
            .any(|c| c.id == self.selected_archetype_id)
        {
            if let Some(first) = self.visible_archetypes.first() {
                self.selected_archetype_id = first.id.clone();
                self.selected_archetype = first.role_archetype;
            }
        }

        let def_wr = db
            .default_build_archetype(&self.hero_npc)
            .map(|a| a.win_rate)
            .unwrap_or(0.0);
        let cur_wr = self
            .visible_archetypes
            .iter()
            .find(|c| c.id == self.selected_archetype_id)
            .map(|c| c.win_rate)
            .unwrap_or(def_wr);

        // Collect all souvenir-triggered archetype candidates from currently owned souvenirs:
        // (arch_id, name_zh, unbiased_display_wr, passes_r0_auto_gate, trigger_souv)
        let mut candidates: Vec<(String, String, f32, bool, String)> = Vec::new();
        for s in &self.souvenirs {
            let short = s.trim().trim_start_matches("item_dark_carnival_relic_");
            if let Some(n) = db.match_neutral_souvenir_archetype(short) {
                let wr = db.neutral_hero_win_rate(n, &self.hero_npc);
                let passes_r0 = n.hero_adj_lift >= 3.0 && wr >= def_wr + 2.0;
                candidates.push((
                    n.id.clone(),
                    n.name_zh.clone(),
                    wr,
                    passes_r0,
                    n.souvenir_short.clone(),
                ));
            }
            if let Some(arch_id) = db.match_opening_souvenir_archetype(&self.hero_npc, short) {
                if let Some(a) = db.build_archetype(&self.hero_npc, arch_id) {
                    let cond_wr = a
                        .opening_souvenir_wr
                        .get(short)
                        .copied()
                        .unwrap_or(a.win_rate);
                    let passes_r0 = cond_wr >= def_wr + 2.0 && a.win_rate >= def_wr - 3.0;
                    candidates.push((
                        a.id.clone(),
                        a.name_zh.clone(),
                        a.win_rate,
                        passes_r0,
                        short.to_string(),
                    ));
                }
            }
        }
        candidates.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

        let can_auto_switch =
            self.round <= 1 && !self.opening_auto_switched && !self.manual_archetype_locked;
        if can_auto_switch {
            // Opening R0 ONE-TIME auto-switch: explicitly gated by dual threshold
            if let Some((cand_id, _, _, _, _)) = candidates
                .iter()
                .find(|c| c.0 != self.selected_archetype_id && c.3)
                .cloned()
            {
                self.selected_archetype_id = cand_id;
                self.opening_auto_switched = true;
                self.switch_hint = None;
            } else {
                self.switch_hint = None;
            }
        } else {
            // Mid-run R1+ or already switched/locked: NEVER auto-switch; only emit switch_hint
            // when the target archetype's unbiased WR is strictly higher than current WR.
            if let Some((cand_id, cand_name, cand_wr, _, trigger_souv)) = candidates
                .iter()
                .find(|c| {
                    c.0 != self.selected_archetype_id
                        && c.2 > cur_wr
                        && !self.dismissed_switch_hints.contains(&c.0)
                })
                .cloned()
            {
                self.switch_hint = Some(SwitchHint {
                    archetype_id: cand_id,
                    name_zh: cand_name,
                    win_rate: cand_wr,
                    trigger_souvenir: trigger_souv,
                });
            } else {
                self.switch_hint = None;
            }
        }

        if let Some(cap) = self
            .visible_archetypes
            .iter()
            .find(|c| c.id == self.selected_archetype_id)
        {
            self.selected_archetype = cap.role_archetype;
        }
    }

    pub fn recompute(&mut self, db: &MidwayDb, now_ms: u64) {
        self.archetype_rec =
            recommend_archetype(db, &self.hero_npc, &self.teammates, &self.souvenirs);
        if db.hero_build_archetypes(&self.hero_npc).is_empty() {
            if !self.archetype_manually_pinned
                || !self.archetype_rec.available.contains(&self.selected_archetype)
            {
                self.selected_archetype = self.archetype_rec.recommended;
            }
        }
        self.refresh_archetypes_and_transitions(db);

        let stars = self.current_stars();
        self.board = build_recommendation_board_for_archetype(
            db,
            &self.hero_npc,
            self.selected_archetype,
            &self.selected_archetype_id,
            &self.bag,
            &stars,
            &self.teammate_auras,
            &self.forced_variants,
        );

        if let Some(ref mut analysis) = self.last_mom_analysis {
            if self.item_slots.iter().any(|s| s.is_some()) {
                analysis.item_slots = self.item_slots.clone();
            }
            analysis.has_shard = self.has_shard;
            analysis.has_scepter = self.has_scepter;
            let unread_elapsed = self
                .unread_since_ms
                .map(|t0| now_ms.saturating_sub(t0))
                .unwrap_or(0);
            self.overlay = build_mom_overlay_scene_full(
                analysis,
                db,
                &self.board,
                &self.bag,
                self.gold,
                self.live_match_active,
                unread_elapsed,
                self.skill_hint.clone(),
                self.round,
                self.difficulty,
                &self.estimated_used_sockets,
                self.lives,
            );
        } else {
            let aug_ctx = AugmentCtx {
                hero_npc: &self.hero_npc,
                round: self.round,
                bag: &self.bag,
                has_shard: self.has_shard,
                has_scepter: self.has_scepter,
                souvenirs: &self.souvenirs,
                used_sockets: &self.estimated_used_sockets,
            };
            self.overlay = self.stabilizer.build_overlay_scene(
                db,
                &self.board,
                self.gold,
                self.round,
                self.early_fill_enabled,
                &aug_ctx,
                now_ms,
                Vec::new(),
            );
            if !self.overlay.shop_open {
                self.overlay.reward = self.reward.clone();
                if self.live_match_active && self.reward.is_none() && !self.last_hud_plus_buttons.is_empty() {
                    self.overlay.skill_hint = self.skill_hint.clone();
                    self.overlay.hud_plus_buttons = self.last_hud_plus_buttons.clone();
                }
            }
        }
    }
}

/// Filter the 31 Midway heroes by Chinese name, English name, short slug, or NPC name.
pub fn search_midway_heroes<'a>(db: &'a MidwayDb, query: &str) -> Vec<&'a MidwayHero> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return db.raw.heroes.iter().collect();
    }
    db.raw
        .heroes
        .iter()
        .filter(|h| {
            h.zh.to_ascii_lowercase().contains(&q)
                || h.en.to_ascii_lowercase().contains(&q)
                || h.short.to_ascii_lowercase().contains(&q)
                || h.npc.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::data::*;
    use crate::core::midway::shop::*;

    fn sample_db() -> MidwayDb {
        let mut sniper_items = BTreeMap::new();
        sniper_items.insert("item_greater_crit".into(), (3.4, 20000.0));
        sniper_items.insert("item_dc_ballista".into(), (3.2, 5000.0));
        sniper_items.insert("item_wind_waker".into(), (2.5, 4000.0));
        sniper_items.insert("item_octarine_core".into(), (2.2, 1200.0));
        sniper_items.insert("item_vladmir".into(), (2.4, 1200.0));
        sniper_items.insert("item_falcon_blade".into(), (1.5, 600.0));

        let mut sniper_augs = BTreeMap::new();
        sniper_augs.insert("aug_headshot_crit".into(), (2.4, 900.0));
        sniper_augs.insert("aug_trash".into(), (-1.8, 500.0));

        let mut sniper_souvs = BTreeMap::new();
        sniper_souvs.insert("training_scope".into(), (2.2, 7000.0));
        sniper_souvs.insert("arcane_bolt".into(), (2.5, 4000.0));

        let mut sniper_late = BTreeMap::new();
        sniper_late.insert("item_greater_crit".into(), (62.0, 38.0));
        sniper_late.insert("item_dc_ballista".into(), (65.0, 26.0));
        sniper_late.insert("item_wind_waker".into(), (54.0, 22.0));
        sniper_late.insert("item_octarine_core".into(), (56.0, 28.0));
        sniper_late.insert("item_vladmir".into(), (52.0, 12.0));

        let data = MidwayData {
            schema_version: 1,
            client_build: "7052".into(),
            heroes: vec![
                MidwayHero {
                    npc: "npc_dota_hero_sniper".into(),
                    short: "sniper".into(),
                    zh: "狙击手".into(),
                    en: "Sniper".into(),
                    role: "rphys".into(),
                    archetypes: vec![Archetype::Physical, Archetype::Magic],
                    build_archetypes: vec![],
                    eco: 1.06,
                    team_base: 1.2,
                    item_stats: sniper_items,
                    late_stats: sniper_late,
                    souv_stats: sniper_souvs,
                    aug_stats: sniper_augs,
                },
                MidwayHero {
                    npc: "npc_dota_hero_axe".into(),
                    short: "axe".into(),
                    zh: "斧王".into(),
                    en: "Axe".into(),
                    role: "front".into(),
                    archetypes: vec![Archetype::Frontline],
                    build_archetypes: vec![],
                    eco: 1.0,
                    team_base: 1.5,
                    item_stats: BTreeMap::new(),
                    late_stats: BTreeMap::new(),
                    souv_stats: BTreeMap::new(),
                    aug_stats: BTreeMap::new(),
                },
            ],
            items: vec![
                MidwayItem {
                    id: "item_greater_crit".into(),
                    icon_id: 1,
                    category: ItemCategory::Normal,
                    zh: "代达罗斯之殇".into(),
                    en: "Daedalus".into(),
                    blurb_zh: "普攻高额暴击，物理后期最高输出".into(),
                    cost: 5200,
                    recipe_cost: 1000,
                    recipes: vec![vec!["item_lesser_crit".into(), "item_demon_edge".into()]],
                    heroes: vec!["npc_dota_hero_sniper".into()],
                    sockets: 2,
                    active: false,
                    cooldown: 0.0,
                    archetypes: vec![Archetype::Physical],
                    core_archetypes: vec![Archetype::Physical],
                    utility_archetypes: vec![],
                    is_boots: false,
                },
                MidwayItem {
                    id: "item_lesser_crit".into(),
                    icon_id: 2,
                    category: ItemCategory::Normal,
                    zh: "水晶剑".into(),
                    en: "Crystalys".into(),
                    blurb_zh: "中期高性价比暴击小件".into(),
                    cost: 2000,
                    recipe_cost: 550,
                    recipes: vec![vec!["item_broadsword".into(), "item_blades_of_attack".into()]],
                    heroes: vec!["npc_dota_hero_sniper".into()],
                    sockets: 1,
                    active: false,
                    cooldown: 0.0,
                    archetypes: vec![Archetype::Physical],
                    core_archetypes: vec![Archetype::Physical],
                    utility_archetypes: vec![],
                    is_boots: false,
                },
                MidwayItem {
                    id: "item_demon_edge".into(),
                    icon_id: 3,
                    category: ItemCategory::Normal,
                    zh: "恶魔刀锋".into(),
                    en: "Demon Edge".into(),
                    blurb_zh: "纯加高额攻击力的大剑散件".into(),
                    cost: 2200,
                    recipe_cost: 0,
                    recipes: vec![],
                    heroes: vec![],
                    sockets: 0,
                    active: false,
                    cooldown: 0.0,
                    archetypes: vec![Archetype::Physical],
                    core_archetypes: vec![Archetype::Physical],
                    utility_archetypes: vec![],
                    is_boots: false,
                },
                MidwayItem {
                    id: "item_broadsword".into(),
                    icon_id: 4,
                    category: ItemCategory::Normal,
                    zh: "阔剑".into(),
                    en: "Broadsword".into(),
                    blurb_zh: "基础物理攻击力配件".into(),
                    cost: 1000,
                    recipe_cost: 0,
                    recipes: vec![],
                    heroes: vec![],
                    sockets: 0,
                    active: false,
                    cooldown: 0.0,
                    archetypes: vec![Archetype::Physical],
                    core_archetypes: vec![Archetype::Physical],
                    utility_archetypes: vec![],
                    is_boots: false,
                },
                MidwayItem {
                    id: "item_blades_of_attack".into(),
                    icon_id: 5,
                    category: ItemCategory::Normal,
                    zh: "攻击之爪".into(),
                    en: "Blades of Attack".into(),
                    blurb_zh: "便宜加攻击的基础小件".into(),
                    cost: 450,
                    recipe_cost: 0,
                    recipes: vec![],
                    heroes: vec![],
                    sockets: 0,
                    active: false,
                    cooldown: 0.0,
                    archetypes: vec![Archetype::Physical],
                    core_archetypes: vec![Archetype::Physical],
                    utility_archetypes: vec![],
                    is_boots: false,
                },
                MidwayItem {
                    id: "item_dc_ballista".into(),
                    icon_id: 6,
                    category: ItemCategory::Antique,
                    zh: "弩炮".into(),
                    en: "Ballista".into(),
                    blurb_zh: "远程+350射程，普攻必中还带击退".into(),
                    cost: 6500,
                    recipe_cost: 1000,
                    recipes: vec![vec!["item_demon_edge".into(), "item_broadsword".into()]],
                    heroes: vec!["npc_dota_hero_sniper".into()],
                    sockets: 2,
                    active: false,
                    cooldown: 0.0,
                    archetypes: vec![Archetype::Physical],
                    core_archetypes: vec![Archetype::Physical],
                    utility_archetypes: vec![],
                    is_boots: false,
                },
                MidwayItem {
                    id: "item_wind_waker".into(),
                    icon_id: 7,
                    category: ItemCategory::Normal,
                    zh: "风之杖".into(),
                    en: "Wind Waker".into(),
                    blurb_zh: "吹起自己能移动躲致命伤，也能救队友".into(),
                    cost: 6800,
                    recipe_cost: 1600,
                    recipes: vec![vec!["item_mystic_staff".into()]],
                    heroes: vec!["npc_dota_hero_sniper".into()],
                    sockets: 2,
                    active: true,
                    cooldown: 16.0,
                    archetypes: vec![Archetype::Magic],
                    core_archetypes: vec![],
                    utility_archetypes: vec![Archetype::Magic],
                    is_boots: false,
                },
                MidwayItem {
                    id: "item_mystic_staff".into(),
                    icon_id: 8,
                    category: ItemCategory::Normal,
                    zh: "神秘法杖".into(),
                    en: "Mystic Staff".into(),
                    blurb_zh: "高额智力核心大配件".into(),
                    cost: 2800,
                    recipe_cost: 0,
                    recipes: vec![],
                    heroes: vec![],
                    sockets: 0,
                    active: false,
                    cooldown: 0.0,
                    archetypes: vec![Archetype::Magic],
                    core_archetypes: vec![Archetype::Magic],
                    utility_archetypes: vec![],
                    is_boots: false,
                },
                MidwayItem {
                    id: "item_octarine_core".into(),
                    icon_id: 9,
                    category: ItemCategory::Normal,
                    zh: "玲珑心".into(),
                    en: "Octarine Core".into(),
                    blurb_zh: "全面缩短技能与物品冷却并加血蓝".into(),
                    cost: 5100,
                    recipe_cost: 200,
                    recipes: vec![vec!["item_mystic_staff".into()]],
                    heroes: vec!["npc_dota_hero_sniper".into()],
                    sockets: 2,
                    active: false,
                    cooldown: 0.0,
                    archetypes: vec![Archetype::Magic],
                    core_archetypes: vec![Archetype::Magic],
                    utility_archetypes: vec![],
                    is_boots: false,
                },
                MidwayItem {
                    id: "item_vladmir".into(),
                    icon_id: 10,
                    category: ItemCategory::Normal,
                    zh: "弗拉迪米尔的祭品".into(),
                    en: "Vladmir's Offering".into(),
                    blurb_zh: "全队吸血、攻击力与护甲光环".into(),
                    cost: 2200,
                    recipe_cost: 400,
                    recipes: vec![vec!["item_blades_of_attack".into()]],
                    heroes: vec!["npc_dota_hero_sniper".into()],
                    sockets: 1,
                    active: false,
                    cooldown: 0.0,
                    archetypes: vec![Archetype::Support],
                    core_archetypes: vec![],
                    utility_archetypes: vec![Archetype::Support],
                    is_boots: false,
                },
                MidwayItem {
                    id: "item_falcon_blade".into(),
                    icon_id: 11,
                    category: ItemCategory::Normal,
                    zh: "猎鹰战刃".into(),
                    en: "Falcon Blade".into(),
                    blurb_zh: "前期加血加攻加回蓝的高性价比过渡件".into(),
                    cost: 1125,
                    recipe_cost: 250,
                    recipes: vec![vec!["item_blades_of_attack".into()]],
                    heroes: vec!["npc_dota_hero_sniper".into()],
                    sockets: 0,
                    active: false,
                    cooldown: 0.0,
                    archetypes: vec![Archetype::Physical],
                    core_archetypes: vec![Archetype::Physical],
                    utility_archetypes: vec![],
                    is_boots: false,
                },
                MidwayItem {
                    id: "item_radiance".into(),
                    icon_id: 12,
                    category: ItemCategory::Normal,
                    zh: "辉耀".into(),
                    en: "Radiance".into(),
                    blurb_zh: "周围持续灼烧清群怪并带闪避".into(),
                    cost: 4700,
                    recipe_cost: 0,
                    recipes: vec![vec!["item_broadsword".into()]],
                    heroes: vec!["npc_dota_hero_axe".into()], // Off-pool for Sniper!
                    sockets: 2,
                    active: false,
                    cooldown: 0.0,
                    archetypes: vec![Archetype::Frontline],
                    core_archetypes: vec![Archetype::Frontline],
                    utility_archetypes: vec![],
                    is_boots: false,
                },
            ],
            affixes: vec![
                MidwayAffix {
                    id: "affix_headshot_crit".into(),
                    short: "aug_headshot_crit".into(),
                    zh: "爆头暴击".into(),
                    en: "Headshot Crit".into(),
                    pool: "Hero".into(),
                    hero: "npc_dota_hero_sniper".into(),
                    target: "".into(),
                    tier_vals: vec![],
                    global_delta: 1.5,
                },
                MidwayAffix {
                    id: "affix_trash".into(),
                    short: "aug_trash".into(),
                    zh: "诅咒词条".into(),
                    en: "Eldritch Curse".into(),
                    pool: "Eldritch".into(),
                    hero: "".into(),
                    target: "".into(),
                    tier_vals: vec![],
                    global_delta: -2.0,
                },
            ],
            souvenirs: vec![
                MidwaySouvenir {
                    id: "item_dark_carnival_relic_training_scope".into(),
                    short: "training_scope".into(),
                    zh: "瞄准镜".into(),
                    en: "Training Scope".into(),
                    archetypes: vec![Archetype::Physical],
                    global_delta: 1.5,
                    core_heroes: vec!["npc_dota_hero_sniper".into()],
                    flex_heroes: vec![],
                },
                MidwaySouvenir {
                    id: "item_dark_carnival_relic_arcane_bolt".into(),
                    short: "arcane_bolt".into(),
                    zh: "奥术箭".into(),
                    en: "Arcane Bolt".into(),
                    archetypes: vec![Archetype::Magic],
                    global_delta: 2.0,
                    core_heroes: vec![],
                    flex_heroes: vec![],
                },
            ],
            global_items: BTreeMap::new(),
            team_pairs: BTreeMap::new(),
            team_auras: vec![AuraGroup {
                key: "lifesteal".into(),
                zh: "大祭品".into(),
                ids: vec!["item_vladmir".into()],
            }],
            overlaps: vec![],
            neutral_archetypes: vec![],
        };
        MidwayDb::from_data(data)
    }

    #[test]
    fn star_lock_rules_strictly_enforced_core_and_utility() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);

        // v0.2.8: 0 starred targets -> ZERO items highlighted in shop (`S_core==0 => ∅`, `S_util==0 => ∅`)!
        let t0 = derive_active_targets(&sess.board, 5);
        assert!(t0.finished.is_empty(), "0 stars must highlight ZERO finished items");
        assert!(t0.missing_parts.is_empty(), "0 stars must highlight ZERO parts");

        // Star 1 Core (Ballista) -> ONLY Ballista highlighted in Core, Daedalus excluded!
        sess.toggle_star(&db, "item_dc_ballista");
        let t1 = derive_active_targets(&sess.board, 5);
        assert!(t1.finished.contains_key("item_dc_ballista"));
        assert!(!t1.finished.contains_key("item_greater_crit"), "unstarred core must not highlight when >=1 core starred");
        assert!(!t1.finished.contains_key("item_wind_waker"));

        // Star 1 Utility (Wind Waker) -> Wind Waker now highlighted alongside Ballista!
        sess.toggle_star(&db, "item_wind_waker");
        let t2 = derive_active_targets(&sess.board, 5);
        assert!(t2.finished.contains_key("item_dc_ballista"));
        assert!(t2.finished.contains_key("item_wind_waker"));
    }

    #[test]
    fn switching_archetype_keeps_independent_stars_and_preserves_started_bag_items() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);
        sess.toggle_star(&db, "item_dc_ballista");
        assert!(sess.current_stars().contains("item_dc_ballista"));

        // Switch Sniper to Magic -> Physical stars are NOT mixed into Magic bucket,
        // switching back to Physical immediately restores Ballista!
        sess.select_archetype(&db, Archetype::Magic);
        assert!(!sess.current_stars().contains("item_dc_ballista"));
        sess.toggle_star(&db, "item_octarine_core");

        sess.select_archetype(&db, Archetype::Physical);
        assert!(sess.current_stars().contains("item_dc_ballista"));
        assert!(!sess.current_stars().contains("item_octarine_core"));
    }

    #[test]
    fn stabilizer_never_emits_reroll_while_any_column_unstable_or_unconfirmed() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.gold = 3000;
        // Star a target NOT on the 3-column shelf so `no_starred_targets == false` and `!any_hit`
        sess.toggle_star(&db, "item_dc_ballista");

        let mk_col = |idx: usize, id: Option<&str>| ObservedColumn {
            slot_index: idx,
            item_id: id.map(String::from),
            total_price: 2000,
            pinned: false,
            header_rect: NormRect { x: 0.2 + idx as f32 * 0.15, y: 0.14, w: 0.06, h: 0.08 },
            parts: vec![],
        };

        // Frame 1: Column 0 unread (None) -> Unstable -> MUST NOT emit reroll!
        sess.apply_shop_frame(
            &db,
            RawShopFrame {
                shop_open: true,
                expected_columns: 3,
                columns: vec![
                    mk_col(0, None),
                    mk_col(1, Some("item_vladmir")),
                    mk_col(2, Some("item_wind_waker")),
                ],
                reroll_cost: Some(100),
                reroll_rect: Some(NormRect { x: 0.45, y: 0.85, w: 0.1, h: 0.05 }),
                timestamp_ms: 1000,
                ..Default::default()
            },
        );
        assert_eq!(sess.stabilizer.state, StabilityState::Unstable);
        assert!(!sess.overlay.show_reroll_hint);
        assert!(sess.overlay.show_scanning_dot);

        // Frame 2: All 3 readable (first time seeing this combo) -> Scanning -> STILL MUST NOT emit reroll!
        let miss_frame = RawShopFrame {
            shop_open: true,
            expected_columns: 3,
            columns: vec![
                mk_col(0, Some("item_octarine_core")),
                mk_col(1, Some("item_vladmir")),
                mk_col(2, Some("item_wind_waker")),
            ],
            reroll_cost: Some(100),
            reroll_rect: Some(NormRect { x: 0.45, y: 0.85, w: 0.1, h: 0.05 }),
            timestamp_ms: 1080,
            ..Default::default()
        };
        sess.apply_shop_frame(&db, miss_frame.clone());
        assert_eq!(sess.stabilizer.state, StabilityState::Scanning);
        assert!(!sess.overlay.show_reroll_hint);

        // Frame 3: Identical second consecutive frame -> Locked -> NOW reroll hint is allowed!
        let mut frame3 = miss_frame;
        frame3.timestamp_ms = 1160;
        sess.apply_shop_frame(&db, frame3);
        assert_eq!(sess.stabilizer.state, StabilityState::Locked);
        assert!(sess.overlay.show_reroll_hint);
    }

    #[test]
    fn high_value_augment_on_non_target_part_is_highlighted_and_blocks_reroll() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.gold = 3500;
        sess.round = 3;

        let aug_part = ObservedPart {
            item_id: "item_mystic_staff".into(), // Not a Physical target part
            price: 1200,
            owned: false,
            rect: NormRect { x: 0.2, y: 0.35, w: 0.06, h: 0.06 },
            augment_strip_detected: true,
            augment: Some(ObservedAugment {
                affix_id: "affix_headshot_crit".into(),
                tier: 4, // Legendary
                has_penalty: false,
                price: 1200,
                rect: NormRect { x: 0.2, y: 0.41, w: 0.08, h: 0.05 },
            }),
        };

        let frame = RawShopFrame {
            shop_open: true,
            expected_columns: 3,
            columns: vec![
                ObservedColumn {
                    slot_index: 0,
                    item_id: Some("item_octarine_core".into()),
                    total_price: 5100,
                    pinned: false,
                    header_rect: NormRect { x: 0.2, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![aug_part],
                },
                ObservedColumn {
                    slot_index: 1,
                    item_id: Some("item_vladmir".into()),
                    total_price: 2200,
                    pinned: false,
                    header_rect: NormRect { x: 0.35, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![],
                },
                ObservedColumn {
                    slot_index: 2,
                    item_id: Some("item_wind_waker".into()),
                    total_price: 6800,
                    pinned: false,
                    header_rect: NormRect { x: 0.5, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![],
                },
            ],
            reroll_cost: Some(100),
            timestamp_ms: 2000,
            ..Default::default()
        };

        sess.apply_shop_frame(&db, frame.clone());
        sess.apply_shop_frame(&db, frame);
        assert_eq!(sess.stabilizer.state, StabilityState::Locked);
        assert!(!sess.overlay.show_reroll_hint, "high-value augment must suppress reroll");
        assert!(
            sess.overlay
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::HighValueAugment),
            "must highlight non-target part with high-value augment"
        );
    }

    #[test]
    fn antique_components_ready_sets_wait_shop_roll_and_early_filler_only_on_zero_hit() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);
        sess.gold = 2000;
        sess.round = 4;
        sess.bag = vec!["item_demon_edge".into(), "item_broadsword".into()];
        sess.recompute(&db, 0);

        let ballista = sess
            .board
            .core
            .iter()
            .find(|r| r.item_id == "item_dc_ballista")
            .unwrap();
        assert!(ballista.craft.antique_wait_shop_roll);
        assert_eq!(ballista.craft.remaining_gold_needed, 1000);

        // R4 shop with 0 core hits but Falcon Blade filler -> shows EarlyFiller box!
        let f = RawShopFrame {
            shop_open: true,
            expected_columns: 3,
            columns: vec![
                ObservedColumn {
                    slot_index: 0,
                    item_id: Some("item_falcon_blade".into()),
                    total_price: 1125,
                    pinned: false,
                    header_rect: NormRect { x: 0.2, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![],
                },
                ObservedColumn {
                    slot_index: 1,
                    item_id: Some("item_vladmir".into()),
                    total_price: 2200,
                    pinned: false,
                    header_rect: NormRect { x: 0.35, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![],
                },
                ObservedColumn {
                    slot_index: 2,
                    item_id: Some("item_wind_waker".into()),
                    total_price: 6800,
                    pinned: false,
                    header_rect: NormRect { x: 0.5, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![],
                },
            ],
            timestamp_ms: 3000,
            ..Default::default()
        };
        sess.apply_shop_frame(&db, f.clone());
        sess.apply_shop_frame(&db, f);
        // v0.2.5 (spec §5.1): EarlyFiller / [过渡] is permanently removed.
        assert!(!sess
            .overlay
            .boxes
            .iter()
            .any(|b| b.kind == HighlightKind::EarlyFiller));

        // Round 11 -> still zero EarlyFiller
        sess.round = 11;
        sess.recompute(&db, 3100);
        assert!(!sess
            .overlay
            .boxes
            .iter()
            .any(|b| b.kind == HighlightKind::EarlyFiller));
    }

    #[test]
    fn off_pool_item_can_be_starred_and_teammate_aura_annotates_board() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);
        assert!(sess.board.other.iter().any(|r| r.item_id == "item_radiance"));

        // Star non-native Radiance -> moves into bucket with in_native_pool == false!
        sess.toggle_star(&db, "item_radiance");
        let rad = sess
            .board
            .core
            .iter()
            .chain(sess.board.utility.iter())
            .find(|r| r.item_id == "item_radiance")
            .expect("starred item must surface into active board");
        assert!(!rad.in_native_pool);
        assert!(rad.starred);

        // Toggle teammate Vladmir aura -> board annotates Vladmir with teammate note
        sess.toggle_teammate_aura(&db, "lifesteal");
        let vlad = sess
            .board
            .utility
            .iter()
            .chain(sess.board.other.iter())
            .find(|r| r.item_id == "item_vladmir")
            .unwrap();
        assert!(vlad.teammate_aura_note.as_deref().unwrap_or("").contains("队友已有"));
    }

    #[test]
    fn baked_midway_assets_load_cleanly_with_199_real_icons_and_plain_blurbs() {
        use crate::core::atlas::PortraitAtlas;
        use crate::core::midway::recipe::resolve_craft_tree;
        use crate::core::midway::vision::build_item_templates_from_atlas;

        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        const ATLAS_BYTES: &[u8] = include_bytes!("../../../assets/midway_items.bin");

        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");
        assert_eq!(db.raw.heroes.len(), 31, "expected 31 Midway heroes");
        assert_eq!(db.raw.items.len(), 199, "expected 199 Midway items");
        let antique_count = db
            .raw
            .items
            .iter()
            .filter(|i| i.category == ItemCategory::Antique)
            .count();
        assert_eq!(antique_count, 28, "expected 28 active antiques");

        // Verify 0 blank, 0 dash/semicolon, 100% concise plain-Chinese blurbs across all 199 items
        for it in &db.raw.items {
            let chars = it.blurb_zh.trim().chars().count();
            assert!(
                (8..=28).contains(&chars),
                "item {} ({}) blurb length out of range ({} chars): {}",
                it.id,
                it.zh,
                chars,
                it.blurb_zh
            );
            assert!(
                !it.blurb_zh.contains('—')
                    && !it.blurb_zh.contains('；')
                    && !it.blurb_zh.contains(';')
                    && !it.blurb_zh.contains("AOE")
                    && !it.blurb_zh.contains("单买"),
                "item {} blurb contains forbidden punctuation or jargon: {}",
                it.id,
                it.blurb_zh
            );
        }

        // Verify FPA1 item atlas has all 199 real textured icons
        let atlas = PortraitAtlas::parse(ATLAS_BYTES).expect("baked midway_items.bin must parse");
        assert_eq!(atlas.len(), 199, "expected 199 icons in midway_items.bin");
        let templates = build_item_templates_from_atlas(&atlas, &db);
        assert!(
            templates.len() >= 199,
            "all 199 baked item icons must decode with real texture variance (got {})",
            templates.len()
        );

        // Verify flagship antiques are properly categorized with valid crafting trees
        for antique_id in [
            "item_dc_ballista",
            "item_dc_trident",
            "item_dc_spell_prism",
            "item_dc_penta_edged_sword",
        ] {
            let it = db
                .item(antique_id)
                .unwrap_or_else(|| panic!("missing flagship antique {antique_id}"));
            assert_eq!(it.category, ItemCategory::Antique);
            assert!(
                !it.recipes.is_empty() && !it.recipes[0].is_empty(),
                "antique {antique_id} must have non-empty recipe tree"
            );
            let tree = resolve_craft_tree(&db, antique_id, &[], None)
                .expect("craft tree must resolve");
            assert!(!tree.root.children.is_empty());
            assert!(tree.remaining_gold_needed > 0);
        }

        // Verify ZERO affixes leak raw underscore internal IDs or English residue like DURATION
        assert!(!db.raw.affixes.is_empty());
        for af in &db.raw.affixes {
            assert!(
                !af.zh.trim().is_empty()
                    && !af.zh.contains('_')
                    && !af.zh.contains("DURATION")
                    && !af.zh.contains("COOLDOWN"),
                "affix {} leaked raw/empty/English zh label: {}",
                af.id,
                af.zh
            );
        }

        // Verify against the REAL baked DB: Sniper Magic utility bucket NEVER contains Ballista or Daedalus
        let mut real_sess = MidwaySession::new(&db, BTreeMap::new(), true);
        real_sess.select_hero(&db, "npc_dota_hero_sniper");
        real_sess.select_archetype(&db, Archetype::Magic);
        assert!(
            !real_sess
                .board
                .utility
                .iter()
                .any(|r| r.item_id == "item_dc_ballista" || r.item_id == "item_greater_crit"),
            "Sniper Magic utility bucket must never contain pure physical DPS items/antiques"
        );
    }

    #[test]
    fn utility_bucket_never_contains_mismatched_pure_dps_items_or_antiques() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);

        // Sniper Magic: physical Ballista & Daedalus must NOT enter utility (they go to off_pool)
        sess.select_archetype(&db, Archetype::Magic);
        assert!(
            !sess
                .board
                .utility
                .iter()
                .any(|r| r.item_id == "item_dc_ballista" || r.item_id == "item_greater_crit"),
            "mismatched physical items must never pollute Magic utility bucket"
        );
        assert!(
            sess.board
                .utility
                .iter()
                .any(|r| r.item_id == "item_wind_waker"),
            "wind_waker stays in Magic utility"
        );
        assert!(
            sess.board
                .other
                .iter()
                .any(|r| r.item_id == "item_dc_ballista"),
            "off-archetype antique should route to collapsible other section"
        );

        // Idle session must have live_match_active == false until GSI gold/bag arrives
        assert!(!sess.live_match_active);
        const META_BYTES: &[u8] = include_bytes!("../../../assets/meta_matrix.json");
        let hero_db = crate::core::model::HeroDb::from_json(META_BYTES).expect("meta");
        let snap = crate::core::gsi::parse_gsi_payload(
            br#"{"map":{"game_state":"DOTA_GAMERULES_STATE_GAME_IN_PROGRESS","customgamename":"dark_carnival"},"player":{"gold":1850}}"#,
            &hero_db,
        )
        .expect("valid gsi json");
        sess.apply_gsi(&db, &snap, 100);
        assert!(sess.live_match_active);
        assert_eq!(sess.gold, 1850);

        // Sniper Physical: pure magic Octarine Core must NOT enter utility
        sess.select_archetype(&db, Archetype::Physical);
        assert!(
            !sess
                .board
                .utility
                .iter()
                .any(|r| r.item_id == "item_octarine_core"),
            "mismatched pure magic item must never pollute Physical utility bucket"
        );
    }

    #[test]
    fn reset_match_overrides_preserves_starred_buckets() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);
        sess.toggle_star(&db, "item_dc_ballista");
        sess.select_archetype(&db, Archetype::Magic);
        sess.toggle_star(&db, "item_octarine_core");
        sess.toggle_teammate_aura(&db, "lifesteal");
        sess.toggle_souvenir(&db, "arcane_bolt");
        sess.round = 9;
        sess.teammates = vec!["npc_dota_hero_axe".into()];
        sess.expanded_items.insert("item_octarine_core".into());

        // Reset current-match overrides -> MUST clear match state, MUST preserve all Star lists!
        sess.reset_match_overrides(&db, 5000);
        assert_eq!(sess.round, 1);
        assert!(sess.teammate_auras.is_empty());
        assert!(sess.souvenirs.is_empty());
        assert!(sess.teammates.is_empty());
        assert!(sess.expanded_items.is_empty());
        assert!(!sess.archetype_manually_pinned);

        let phys_key = star_bucket_key("npc_dota_hero_sniper", Archetype::Physical);
        let magic_key = star_bucket_key("npc_dota_hero_sniper", Archetype::Magic);
        assert!(sess
            .stars_by_bucket
            .get(&phys_key)
            .is_some_and(|v| v.contains(&"item_dc_ballista".to_string())));
        assert!(sess
            .stars_by_bucket
            .get(&magic_key)
            .is_some_and(|v| v.contains(&"item_octarine_core".to_string())));
    }

    #[test]
    fn augment_label_never_leaks_raw_underscore_id() {
        use crate::core::midway::augment::{evaluate_augment, sanitize_affix_label};

        assert_eq!(sanitize_affix_label("relic_deploy_turrets_damage"), "强化词条");
        assert_eq!(sanitize_affix_label("  "), "强化词条");
        assert_eq!(sanitize_affix_label("物品基础属性"), "物品基础属性");

        let db = sample_db();
        let ctx = AugmentCtx {
            hero_npc: "npc_dota_hero_sniper",
            round: 4,
            bag: &[],
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
        };
        let eval = evaluate_augment(
            &db,
            &ctx,
            "item_dark_carnival_affix_unknown_raw_id",
            4,
            false,
            1200,
            true,
            false,
        );
        assert!(!eval.affix_zh.contains('_'));
        assert!(!eval.badge_zh.contains('_'));
    }

    #[test]
    fn stabilizer_blocks_lock_on_pending_augment_ocr_and_shields_single_column_hover() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.gold = 3000;
        sess.toggle_star(&db, "item_dc_ballista");

        // Frame with color-prefiltered augment strip whose OCR returned None -> MUST stay Unstable & never emit reroll!
        let pending_frame = RawShopFrame {
            shop_open: true,
            expected_columns: 3,
            columns: vec![
                ObservedColumn {
                    slot_index: 0,
                    item_id: Some("item_octarine_core".into()),
                    total_price: 5100,
                    pinned: false,
                    header_rect: NormRect { x: 0.2, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![ObservedPart {
                        item_id: "item_mystic_staff".into(),
                        price: 2800,
                        owned: false,
                        rect: NormRect { x: 0.2, y: 0.35, w: 0.06, h: 0.06 },
                        augment_strip_detected: true,
                        augment: None,
                    }],
                },
                ObservedColumn {
                    slot_index: 1,
                    item_id: Some("item_vladmir".into()),
                    total_price: 2200,
                    pinned: false,
                    header_rect: NormRect { x: 0.35, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![],
                },
                ObservedColumn {
                    slot_index: 2,
                    item_id: Some("item_wind_waker".into()),
                    total_price: 6800,
                    pinned: false,
                    header_rect: NormRect { x: 0.5, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![],
                },
            ],
            reroll_cost: Some(100),
            reroll_rect: Some(NormRect { x: 0.45, y: 0.85, w: 0.1, h: 0.05 }),
            timestamp_ms: 1000,
            ..Default::default()
        };
        sess.apply_shop_frame(&db, pending_frame.clone());
        sess.apply_shop_frame(&db, pending_frame);
        assert_eq!(sess.stabilizer.state, StabilityState::Unstable);
        assert!(!sess.overlay.show_reroll_hint);

        // Now lock a clean frame containing a target finished item (Ballista), then occlude 1 column (hover):
        // highlights must stay intact for 2 grace frames while reroll hint remains false!
        let locked_frame = RawShopFrame {
            shop_open: true,
            expected_columns: 3,
            columns: vec![
                ObservedColumn {
                    slot_index: 0,
                    item_id: Some("item_dc_ballista".into()),
                    total_price: 2000,
                    pinned: false,
                    header_rect: NormRect { x: 0.2, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![],
                },
                ObservedColumn {
                    slot_index: 1,
                    item_id: Some("item_vladmir".into()),
                    total_price: 2200,
                    pinned: false,
                    header_rect: NormRect { x: 0.35, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![],
                },
                ObservedColumn {
                    slot_index: 2,
                    item_id: Some("item_wind_waker".into()),
                    total_price: 6800,
                    pinned: false,
                    header_rect: NormRect { x: 0.5, y: 0.14, w: 0.06, h: 0.08 },
                    parts: vec![],
                },
            ],
            reroll_cost: Some(100),
            timestamp_ms: 2000,
            ..Default::default()
        };
        sess.apply_shop_frame(&db, locked_frame.clone());
        sess.apply_shop_frame(&db, locked_frame.clone());
        assert_eq!(sess.stabilizer.state, StabilityState::Locked);
        assert!(!sess.overlay.boxes.is_empty());

        let mut hovered = locked_frame;
        hovered.columns[1].item_id = None;
        hovered.timestamp_ms = 2060;
        sess.apply_shop_frame(&db, hovered);
        assert_eq!(sess.stabilizer.state, StabilityState::Unstable);
        assert!(!sess.overlay.boxes.is_empty(), "1-frame hover grace must prevent box flicker");
        assert!(!sess.overlay.show_reroll_hint);
    }

    #[test]
    fn detected_round_updates_automatically_and_respects_manual_override_until_newer_round() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);
        assert_eq!(sess.round, 1);

        sess.apply_detected_round(&db, 5, 1000);
        assert_eq!(sess.round, 5);

        // User manually overrides round to 8 -> older OCR reading (6) is ignored
        sess.set_round_manual(&db, 8, 2000);
        assert_eq!(sess.round, 8);
        sess.apply_detected_round(&db, 6, 2100);
        assert_eq!(sess.round, 8);

        // Strictly newer OCR reading (11) advances round automatically
        sess.apply_detected_round(&db, 11, 3000);
        assert_eq!(sess.round, 11);
    }

    #[test]
    fn manually_excluded_teammate_aura_is_not_readded_by_scanner() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);
        sess.apply_detected_teammate_auras(&db, &["lifesteal".into()], 1000);
        assert!(sess.teammate_auras.contains("lifesteal"));

        // Player manually unchecks it -> scanner must NOT re-add it during the same match
        sess.toggle_teammate_aura(&db, "lifesteal");
        assert!(!sess.teammate_auras.contains("lifesteal"));
        sess.apply_detected_teammate_auras(&db, &["lifesteal".into()], 2000);
        assert!(!sess.teammate_auras.contains("lifesteal"));

        // Match reset clears the exclusion list
        sess.reset_match_overrides(&db, 3000);
        sess.apply_detected_teammate_auras(&db, &["lifesteal".into()], 4000);
        assert!(sess.teammate_auras.contains("lifesteal"));
    }

    #[test]
    fn recorded_used_sockets_exhaust_item_slot_and_block_unusable_augment() {
        use crate::core::midway::augment::{evaluate_placement, AugmentPlacement};

        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);
        sess.round = 6;
        sess.bag = vec!["item_lesser_crit".into()]; // sockets == 1
        sess.recompute(&db, 0);

        let ctx_before = AugmentCtx {
            hero_npc: &sess.hero_npc,
            round: sess.round,
            bag: &sess.bag,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &sess.estimated_used_sockets,
        };
        assert_eq!(
            evaluate_placement(&db, &ctx_before, "affix_headshot_crit"),
            AugmentPlacement::AnySocket
        );

        // Fill the 1 socket on Crystalys -> placement must report no free sockets
        sess.record_socket_used(&db, "item_lesser_crit");
        let ctx_after = AugmentCtx {
            hero_npc: &sess.hero_npc,
            round: sess.round,
            bag: &sess.bag,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &sess.estimated_used_sockets,
        };
        assert_eq!(
            evaluate_placement(&db, &ctx_after, "affix_headshot_crit"),
            AugmentPlacement::Unusable("背包暂无空镶孔")
        );
    }

    #[test]
    fn all_31_midway_heroes_resolve_in_hero_db_and_portrait_atlas() {
        use crate::core::atlas::PortraitAtlas;
        use crate::core::model::HeroDb;

        let midway_db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json valid");
        let hero_db = HeroDb::from_json(include_bytes!("../../../assets/meta_matrix.json"))
            .expect("meta_matrix.json valid");
        let atlas = PortraitAtlas::parse(include_bytes!("../../../assets/hero_portraits.bin"))
            .expect("hero_portraits.bin valid");

        assert_eq!(midway_db.raw.heroes.len(), 31);
        for h in &midway_db.raw.heroes {
            let hid = hero_db
                .hero_id_by_npc(&h.npc)
                .unwrap_or_else(|| panic!("missing hero_id for {}", h.npc));
            let jpeg = atlas
                .get(hid)
                .unwrap_or_else(|| panic!("missing portrait in atlas for {} (id={})", h.npc, hid));
            assert!(
                jpeg.len() > 256 && jpeg.starts_with(&[0xFF, 0xD8]),
                "invalid JPEG bytes for {} (id={})",
                h.npc,
                hid
            );
        }
    }

    #[test]
    fn live_match_active_and_hero_pick_recs_phase_transitions() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json valid");
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);

        let mk_snap = |phase: GamePhase, raw_state: &str, hero: Option<&str>, gold: Option<i32>| {
            GsiSnapshot {
                phase,
                my_side: None,
                my_hero_id: hero.map(|_| 23),
                my_hero_npc: hero.map(String::from),
                custom_game_name: Some("dark_carnival".to_string()),
                match_id: Some("12345".to_string()),
                gold,
                items: vec![],
                has_shard: false,
                has_scepter: false,
                is_spectator: false,
                draft: None,
                spectator_radiant_heroes: [None; 5],
                spectator_dire_heroes: [None; 5],
                mom_game: crate::core::midway::mom::game::Game::default(),
                raw_state: raw_state.to_string(),
            }
        };

        // 1. Idle -> live_match_active == false, no hero_pick_recs
        sess.apply_gsi(&db, &mk_snap(GamePhase::Idle, "DOTA_GAMERULES_STATE_INIT", None, Some(600)), 1000);
        assert!(!sess.live_match_active);
        assert!(sess.hero_pick_recs.is_empty());

        // 2. HeroSelection unlocked (gold=600) -> STILL live_match_active == false, shows hero_pick_recs
        sess.apply_gsi(
            &db,
            &mk_snap(GamePhase::HeroSelection, "DOTA_GAMERULES_STATE_HERO_SELECTION", None, Some(600)),
            2000,
        );
        assert!(!sess.live_match_active, "HeroSelection default 600g must NOT activate live_match_active");
        assert!(!sess.hero_pick_recs.is_empty(), "unlocked HeroSelection must show hero_pick_recs");

        // 3. HeroSelection locked (my_hero_npc = Some("npc_dota_hero_kunkka"), gold=600) ->
        //    IMMEDIATELY collapses hero_pick_recs AND keeps live_match_active == false!
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::HeroSelection,
                "DOTA_GAMERULES_STATE_HERO_SELECTION",
                Some("npc_dota_hero_kunkka"),
                Some(600),
            ),
            3000,
        );
        assert_eq!(sess.hero_npc, "npc_dota_hero_kunkka");
        assert!(sess.hero_pick_recs.is_empty(), "locking hero must immediately collapse hero_pick_recs");
        assert!(!sess.live_match_active);

        // 4. StrategyTime (gold=600) -> STILL live_match_active == false, hero_pick_recs empty
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::StrategyTime,
                "DOTA_GAMERULES_STATE_STRATEGY_TIME",
                Some("npc_dota_hero_kunkka"),
                Some(600),
            ),
            4000,
        );
        assert!(!sess.live_match_active);
        assert!(sess.hero_pick_recs.is_empty());

        // 5. InGame (gold=600) -> live_match_active == true, gold == 600, hero_pick_recs empty
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::InGame,
                "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS",
                Some("npc_dota_hero_kunkka"),
                Some(600),
            ),
            5000,
        );
        assert!(sess.live_match_active);
        assert_eq!(sess.gold, 600);
        assert!(sess.hero_pick_recs.is_empty());

        // 6. PostGame -> live_match_active resets to false
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::PostGame,
                "DOTA_GAMERULES_STATE_POST_GAME",
                Some("npc_dota_hero_kunkka"),
                Some(900),
            ),
            6000,
        );
        assert!(!sess.live_match_active);

        // 7. Next match HeroSelection (gold=600, unlocked) -> live_match_active == false, recs reappear
        sess.apply_gsi(
            &db,
            &mk_snap(GamePhase::HeroSelection, "DOTA_GAMERULES_STATE_HERO_SELECTION", None, Some(600)),
            7000,
        );
        assert!(!sess.live_match_active);
        assert!(!sess.hero_pick_recs.is_empty());
    }

    #[test]
    fn v027_archetype_state_machine_r0_auto_switch_and_midrun_hint_only() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json");
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);

        // 1. Select Kunkka in idle state: ZERO neutral capsules visible
        sess.select_hero(&db, "npc_dota_hero_kunkka");
        assert!(
            sess.visible_archetypes.iter().all(|c| !c.is_neutral),
            "idle state must show ZERO neutral capsules"
        );
        let default_id = sess.selected_archetype_id.clone();
        assert!(!default_id.is_empty());

        // 2. Kunkka R0 gets Iron Sail Cutlass (admirals_cutlass) -> MUST NOT auto-switch!
        sess.round = 1;
        sess.toggle_souvenir(&db, "admirals_cutlass");
        assert_eq!(
            sess.selected_archetype_id, default_id,
            "Kunkka admirals_cutlass must NEVER trigger auto-switch"
        );
        assert!(!sess.opening_auto_switched);

        // 3. Kunkka R0 gets Keen Beacon (deploy_turrets) -> ONE-TIME auto-switch to neutral:deploy_turrets
        sess.toggle_souvenir(&db, "deploy_turrets");
        assert_eq!(
            sess.selected_archetype_id, "neutral:deploy_turrets",
            "R0 deploy_turrets must auto-switch once"
        );
        assert!(sess.opening_auto_switched);
        assert!(
            sess.visible_archetypes
                .iter()
                .any(|c| c.id == "neutral:deploy_turrets" && c.is_neutral),
            "owned neutral capsule must appear in visible_archetypes"
        );
        assert!(sess.switch_hint.is_none());

        // 4. Mid-run (R3) when currently on default archetype (58.4%) and getting Side Gunner (61.4% > 58.4%):
        //    MUST NOT auto-switch; emits switch_hint only!
        sess.select_archetype_id(&db, &default_id);
        sess.round = 3;
        sess.toggle_souvenir(&db, "side_gunner");
        assert_eq!(
            sess.selected_archetype_id, default_id,
            "R1+ / after opening switch must NEVER mutate selected_archetype_id"
        );
        assert!(
            sess.visible_archetypes
                .iter()
                .any(|c| c.id == "neutral:side_gunner" && c.is_neutral),
            "newly owned neutral souvenir must append its capsule"
        );
        let hint = sess
            .switch_hint
            .as_ref()
            .expect("mid-run strictly higher-WR neutral souvenir must emit switch_hint");
        assert!(
            hint.archetype_id == "neutral:side_gunner" || hint.archetype_id == "neutral:deploy_turrets",
            "expected higher-WR neutral switch_hint, got {}",
            hint.archetype_id
        );

        // 5. Clicking × dismisses hint without switching
        sess.dismiss_switch_hint();
        assert_eq!(sess.selected_archetype_id, default_id);

        // 6. Fresh match on Sniper at R4 (mid-run, never auto-switched) gets deploy_turrets -> hint only, no auto-switch
        sess.select_hero(&db, "npc_dota_hero_sniper");
        sess.reset_match_overrides(&db, 100);
        let sniper_def = sess.selected_archetype_id.clone();
        sess.round = 4;
        sess.toggle_souvenir(&db, "deploy_turrets");
        assert_eq!(
            sess.selected_archetype_id, sniper_def,
            "R4 mid-run must NEVER auto-switch even if opening_auto_switched is false"
        );
        assert_eq!(
            sess.switch_hint.as_ref().map(|h| h.archetype_id.as_str()),
            Some("neutral:deploy_turrets")
        );

        // 7. Clicking switch hint switches archetype and locks manual
        sess.accept_switch_hint(&db);
        assert_eq!(sess.selected_archetype_id, "neutral:deploy_turrets");
        assert!(sess.manual_archetype_locked);
        assert!(sess.switch_hint.is_none());
    }

    #[test]
    fn v027_all_31_heroes_and_neutrals_hygiene_hard_asserts() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json");
        assert_eq!(db.raw.heroes.len(), 31);

        let check_name = |owner: &str, name: &str| {
            let chars: Vec<char> = name.chars().collect();
            assert!(
                (2..=5).contains(&chars.len()),
                "{owner}: archetype name `{name}` must be 2..=5 chars"
            );
            assert!(
                !chars.iter().any(|c| c.is_ascii_digit()),
                "{owner}: archetype name `{name}` must NOT contain ASCII digits"
            );
            assert!(
                !chars.iter().any(|c| matches!(
                    *c,
                    '！' | '!' | '？' | '?' | '：' | ':' | '，' | ',' | '。' | '.'
                )),
                "{owner}: archetype name `{name}` must NOT contain punctuation"
            );
            assert!(
                !name.ends_with('之') && !name.ends_with('的'),
                "{owner}: archetype name `{name}` must NOT end with dangling particle"
            );
            if chars.len() >= 4 {
                for i in 0..=(chars.len() - 4) {
                    assert!(
                        !(chars[i] == chars[i + 2] && chars[i + 1] == chars[i + 3]),
                        "{owner}: archetype name `{name}` must NOT contain repeated bigram"
                    );
                }
            }
        };

        for h in &db.raw.heroes {
            let archs = &h.build_archetypes;
            assert!(
                (1..=3).contains(&archs.len()),
                "hero {} must have 1..=3 archetypes, got {}",
                h.short,
                archs.len()
            );
            let def_wr = archs[0].win_rate;
            for (idx, a) in archs.iter().enumerate() {
                check_name(&h.short, &a.name_zh);
                if idx > 0 {
                    assert!(
                        !(a.win_rate < 48.0 && (def_wr - a.win_rate) > 6.0),
                        "hero {} non-default archetype {} ({:.1}% vs def {:.1}%) violates weak-niche filter",
                        h.short,
                        a.name_zh,
                        a.win_rate,
                        def_wr
                    );
                }
            }
            if h.short == "kunkka" {
                for a in archs {
                    assert!(
                        !a.opening_souvenirs.iter().any(|s| s == "blade_dance" || s == "admirals_cutlass"),
                        "Kunkka {} must NEVER list blade_dance or admirals_cutlass in opening_souvenirs",
                        a.name_zh
                    );
                }
            }
        }

        // Neutral archetypes: strictly 5 genuine build-defining systems, ZERO `old_pebble`
        let neutrals = db.neutral_archetypes();
        assert_eq!(
            neutrals.len(),
            5,
            "expected exactly 5 neutral archetypes, got {:?}",
            neutrals.iter().map(|n| &n.souvenir_short).collect::<Vec<_>>()
        );
        let expected_set: HashSet<&str> = [
            "side_gunner",
            "deploy_turrets",
            "tag_team",
            "death_ward",
            "arcane_bolt",
        ]
        .into_iter()
        .collect();
        for n in neutrals {
            check_name(&n.id, &n.name_zh);
            assert!(
                expected_set.contains(n.souvenir_short.as_str()),
                "unexpected neutral archetype {}",
                n.souvenir_short
            );
            assert_ne!(n.souvenir_short, "old_pebble");
        }
    }

    #[test]
    fn v027_runtime_dual_gate_and_r0_unbiased_wr_regression() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json");
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);

        // 1. Kunkka R0 getting blade_dance OR admirals_cutlass MUST NEVER auto-switch
        sess.select_hero(&db, "npc_dota_hero_kunkka");
        let kunkka_def = sess.selected_archetype_id.clone();
        sess.round = 1;
        sess.toggle_souvenir(&db, "blade_dance");
        assert_eq!(sess.selected_archetype_id, kunkka_def, "blade_dance must never auto-switch Kunkka");
        assert!(!sess.opening_auto_switched);
        sess.toggle_souvenir(&db, "admirals_cutlass");
        assert_eq!(sess.selected_archetype_id, kunkka_def, "admirals_cutlass must never auto-switch Kunkka");
        assert!(!sess.opening_auto_switched);

        // 2. Neutral capsule displays unbiased R0 win rate (hero_win_rates or r0_win_rate)
        let turrets = db
            .neutral_archetype("neutral:deploy_turrets")
            .expect("deploy_turrets exists");
        let expected_wr = turrets
            .hero_win_rates
            .get("npc_dota_hero_kunkka")
            .copied()
            .unwrap_or(turrets.r0_win_rate);
        assert!(
            (db.neutral_hero_win_rate(turrets, "npc_dota_hero_kunkka") - expected_wr).abs() < 1e-4
        );

        // 3. R1+ getting a LOWER-WR neutral souvenir MUST NOT emit switch_hint
        sess.select_hero(&db, "npc_dota_hero_kunkka");
        sess.reset_match_overrides(&db, 10);
        sess.round = 1;
        sess.toggle_souvenir(&db, "side_gunner");
        let cur_wr = sess
            .visible_archetypes
            .iter()
            .find(|c| c.id == sess.selected_archetype_id)
            .map(|c| c.win_rate)
            .unwrap_or(0.0);
        // Find a neutral souvenir whose unbiased WR for Kunkka is strictly below cur_wr
        let lower_neutral = db
            .neutral_archetypes()
            .iter()
            .find(|n| {
                n.id != sess.selected_archetype_id
                    && db.neutral_hero_win_rate(n, "npc_dota_hero_kunkka") < cur_wr
            })
            .expect("at least one lower-WR neutral exists for Kunkka");
        sess.round = 4;
        sess.toggle_souvenir(&db, &lower_neutral.souvenir_short);
        assert!(
            sess.switch_hint.is_none(),
            "R1+ lower-WR neutral {} ({:.1}% <= cur {:.1}%) must NEVER emit switch_hint",
            lower_neutral.id,
            db.neutral_hero_win_rate(lower_neutral, "npc_dota_hero_kunkka"),
            cur_wr
        );

        // 4. Neutral arch_item_score has ZERO silent 0.35x fallback to default hero archetype
        assert_eq!(
            db.arch_item_score("npc_dota_hero_kunkka", "neutral:deploy_turrets", "item_nonexistent_test"),
            (0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn v0211_skill_hint_ghost_guards_and_reset_cleanup() {
        use crate::core::midway::mom::game::{Game, Skill};
        use crate::core::midway::mom::read::ShopRead;
        use crate::core::midway::mom_engine::CombatSignal;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json");
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);

        let mk_mom_game = |hero: &str, level: i32, ability_points: Option<i32>| -> Game {
            let mut item_slots: [Option<String>; 9] = Default::default();
            item_slots[5] = Some("item_dc_ballista".to_string());
            Game {
                event: true,
                id: "99901".into(),
                state: "game_in_progress".into(),
                alive: true,
                hero: hero.to_string(),
                level,
                gold: 1200,
                ability_points,
                skills: vec![
                    Skill {
                        name: "sniper_shrapnel".into(),
                        level: 0,
                        ult: false,
                        passive: false,
                    },
                    Skill {
                        name: "sniper_headshot".into(),
                        level: 0,
                        ult: false,
                        passive: false,
                    },
                    Skill {
                        name: "sniper_take_aim".into(),
                        level: 0,
                        ult: false,
                        passive: false,
                    },
                    Skill {
                        name: "sniper_assassinate".into(),
                        level: 0,
                        ult: true,
                        passive: false,
                    },
                ],
                items: vec!["item_dc_ballista".into()],
                item_slots,
                shard: true,
                scepter: false,
                souvs: vec![],
                ..Default::default()
            }
        };

        let mk_snap = |phase: GamePhase, hero_npc: Option<&str>, mom_game: Game| -> GsiSnapshot {
            GsiSnapshot {
                phase,
                my_side: None,
                my_hero_id: hero_npc.map(|_| 35),
                my_hero_npc: hero_npc.map(String::from),
                custom_game_name: Some("dark_carnival".to_string()),
                match_id: Some("99901".to_string()),
                gold: Some(1200),
                items: mom_game.items.clone(),
                has_shard: mom_game.shard,
                has_scepter: mom_game.scepter,
                is_spectator: false,
                draft: None,
                spectator_radiant_heroes: [None; 5],
                spectator_dire_heroes: [None; 5],
                mom_game,
                raw_state: match phase {
                    GamePhase::InGame => "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS".to_string(),
                    GamePhase::HeroSelection => "DOTA_GAMERULES_STATE_HERO_SELECTION".to_string(),
                    GamePhase::StrategyTime => "DOTA_GAMERULES_STATE_STRATEGY_TIME".to_string(),
                    _ => "DOTA_GAMERULES_STATE_INIT".to_string(),
                },
            }
        };

        // 1. HeroSelection with ability_points=1 -> MUST NOT emit ghost skill_hint!
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::HeroSelection,
                Some("npc_dota_hero_sniper"),
                mk_mom_game("npc_dota_hero_sniper", 1, Some(1)),
            ),
            1000,
        );
        assert!(sess.skill_hint.is_none(), "HeroSelection must never emit skill_hint");
        assert!(sess.overlay.skill_hint.is_none());

        // 2. StrategyTime with ability_points=1 -> MUST NOT emit ghost skill_hint!
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::StrategyTime,
                Some("npc_dota_hero_sniper"),
                mk_mom_game("npc_dota_hero_sniper", 1, Some(1)),
            ),
            1100,
        );
        assert!(sess.skill_hint.is_none(), "StrategyTime must never emit skill_hint");
        assert!(sess.overlay.skill_hint.is_none());

        // 3. InGame with placeholder / non-Midway hero -> MUST NOT emit ghost skill_hint!
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::InGame,
                Some("npc_dota_hero_wisp"),
                mk_mom_game("npc_dota_hero_wisp", 1, Some(1)),
            ),
            1200,
        );
        assert!(sess.skill_hint.is_none(), "non-Midway placeholder hero must never emit skill_hint");

        // 4. InGame with valid Midway hero + ability_points=1 -> session computes skill_hint,
        //    but a real live frame with ZERO detected `+` buttons MUST suppress overlay.skill_hint!
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::InGame,
                Some("npc_dota_hero_sniper"),
                mk_mom_game("npc_dota_hero_sniper", 1, Some(1)),
            ),
            1300,
        );
        assert!(sess.skill_hint.is_some(), "InGame valid hero with ability_points=1 should compute skill_hint");
        assert_eq!(sess.item_slots[5].as_deref(), Some("item_dc_ballista"));

        let mk_live_analysis = |shop_open: bool, plus: Vec<NormRect>| MomFrameAnalysis {
            shop: ShopRead {
                open: shop_open,
                ..Default::default()
            },
            round: Some((1, false)),
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: true,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            combat_signal: CombatSignal::ExplicitSafe,
            in_combat: false,
            hud_plus_buttons: plus,
            hero_from_screen: None,
            screen_lines: vec![],
        };

        // 4a. Live frame with 0 `+` buttons -> overlay MUST refuse to show skill_hint
        sess.apply_mom_analysis(&db, mk_live_analysis(false, vec![]), 1400);
        assert!(
            sess.overlay.skill_hint.is_none(),
            "live frame without visible gold + buttons must suppress overlay.skill_hint"
        );

        // 4b. Live frame WITH visible `+` buttons -> overlay shows skill_hint + buttons
        let plus_rect = NormRect {
            x: 0.440,
            y: 0.875,
            w: 0.028,
            h: 0.015,
        };
        sess.apply_mom_analysis(&db, mk_live_analysis(false, vec![plus_rect]), 1500);
        assert!(sess.overlay.skill_hint.is_some());
        assert_eq!(sess.overlay.hud_plus_buttons.len(), 1);

        // 5. Shop opens -> MUST immediately clear cached `+` buttons and suppress overlay.skill_hint
        sess.apply_mom_analysis(&db, mk_live_analysis(true, vec![plus_rect]), 1600);
        assert!(sess.overlay.skill_hint.is_none(), "shop open must suppress overlay.skill_hint");
        assert!(sess.last_hud_plus_buttons.is_empty(), "shop open must clear last_hud_plus_buttons");
        assert_eq!(sess.hud_plus_miss_streak, 0);

        // Re-populate `+` buttons & match state, then test match reset cleanup
        sess.apply_mom_analysis(&db, mk_live_analysis(false, vec![plus_rect]), 1700);
        assert!(!sess.last_hud_plus_buttons.is_empty());
        assert!(sess.last_mom_analysis.is_some());

        // 6. reset_match_overrides -> MUST wipe all cross-match state cleanly
        sess.reset_match_overrides(&db, 2000);
        assert!(!sess.live_match_active);
        assert!(sess.bag.is_empty());
        assert!(sess.item_slots.iter().all(|s| s.is_none()));
        assert!(!sess.has_shard);
        assert!(!sess.has_scepter);
        assert!(sess.skill_hint.is_none());
        assert!(sess.last_hud_plus_buttons.is_empty());
        assert_eq!(sess.hud_plus_miss_streak, 0);
        assert!(sess.last_mom_analysis.is_none());
        assert!(sess.reward.is_none());
        assert!(sess.unread_since_ms.is_none());
        assert!(sess.overlay.skill_hint.is_none());
        assert!(sess.overlay.hud_plus_buttons.is_empty());
    }

    #[test]
    fn v0212_gsi_omitted_ability_points_and_pregame_oracle_skill_hint() {
        use crate::core::midway::mom::game::{Game, Skill};

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json");
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);

        let mk_oracle_game = |state: &str, id: &str, level: i32, q_lvl: i32, ap: Option<i32>, souvs: Vec<String>| Game {
            event: true,
            id: id.into(),
            state: state.into(),
            alive: true,
            hero: "npc_dota_hero_oracle".into(),
            level,
            gold: 50,
            ability_points: ap,
            skills: vec![
                Skill { name: "oracle_fortunes_end_dc".into(), level: q_lvl, ult: false, passive: false },
                Skill { name: "oracle_fates_edict_dc".into(), level: 0, ult: false, passive: false },
                Skill { name: "oracle_purifying_flames_dc".into(), level: 0, ult: false, passive: false },
                Skill { name: "oracle_prognosticate".into(), level: 1, ult: false, passive: true },
                Skill { name: "oracle_false_promise_dc".into(), level: 0, ult: true, passive: false },
            ],
            items: vec!["item_boots".into()],
            souvs,
            ..Default::default()
        };

        let mk_snap = |phase: GamePhase, raw_state: &str, custom: Option<&str>, mom_game: Game| GsiSnapshot {
            phase,
            my_side: None,
            my_hero_id: Some(111),
            my_hero_npc: Some("npc_dota_hero_oracle".into()),
            custom_game_name: custom.map(String::from),
            match_id: if mom_game.id.is_empty() { None } else { Some(mom_game.id.clone()) },
            gold: Some(50),
            items: mom_game.items.clone(),
            has_shard: false,
            has_scepter: false,
            is_spectator: false,
            draft: None,
            spectator_radiant_heroes: [None; 5],
            spectator_dire_heroes: [None; 5],
            mom_game,
            raw_state: raw_state.into(),
        };

        // 1. Real Valve GSI in PRE_GAME (`介绍 1:29`) with `ability_points: None` and empty match_id:
        //    Oracle Lv1 with 0 spent -> MUST recommend Q (`oracle_fortunes_end_dc`)!
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::InGame,
                "DOTA_GAMERULES_STATE_PRE_GAME",
                Some("dark_carnival"),
                mk_oracle_game("pre_game", "", 1, 0, None, vec![]),
            ),
            1000,
        );
        let hint_q = sess
            .skill_hint
            .clone()
            .expect("PRE_GAME Oracle Lv1 with omitted ability_points must emit Q hint");
        assert_eq!(hint_q.key_label, "Q");
        assert_eq!(hint_q.ability_id, "oracle_fortunes_end_dc");

        // 2. With `虚妄先知的手稿` (`false_prophets_manuscripts`, allows R at Lv1) + omitted ability_points:
        //    MUST recommend R (`oracle_false_promise_dc`)!
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::InGame,
                "DOTA_GAMERULES_STATE_PRE_GAME",
                Some("dark_carnival"),
                mk_oracle_game(
                    "pre_game",
                    "88123",
                    1,
                    0,
                    None,
                    vec!["item_dark_carnival_relic_false_prophets_manuscripts".into()],
                ),
            ),
            1100,
        );
        let hint_r = sess
            .skill_hint
            .clone()
            .expect("Oracle Lv1 with false_prophets_manuscripts must emit R hint");
        assert_eq!(hint_r.key_label, "R");
        assert_eq!(hint_r.ability_id, "oracle_false_promise_dc");

        // 3. Once Lv1 skill point is spent (`q_lvl = 1`, `ability_points = None`) -> `free == 0` -> MUST return None!
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::InGame,
                "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS",
                Some("dark_carnival"),
                mk_oracle_game("game_in_progress", "88123", 1, 1, None, vec![]),
            ),
            1200,
        );
        assert!(
            sess.skill_hint.is_none(),
            "spent Lv1 point with omitted ability_points must return None"
        );

        // 4. Explicit `ability_points = Some(0)` -> MUST still return None even if q_lvl = 0!
        sess.apply_gsi(
            &db,
            &mk_snap(
                GamePhase::InGame,
                "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS",
                Some("dark_carnival"),
                mk_oracle_game("game_in_progress", "88123", 1, 0, Some(0), vec![]),
            ),
            1300,
        );
        assert!(
            sess.skill_hint.is_none(),
            "explicit ability_points=Some(0) must return None"
        );

        // 5. StrategyTime / HeroSelection / non-Midway with `ability_points = None` -> MUST return None!
        for (phase, raw, custom) in [
            (GamePhase::HeroSelection, "DOTA_GAMERULES_STATE_HERO_SELECTION", Some("dark_carnival")),
            (GamePhase::StrategyTime, "DOTA_GAMERULES_STATE_STRATEGY_TIME", Some("dark_carnival")),
            (GamePhase::Idle, "DOTA_GAMERULES_STATE_INIT", Some("dark_carnival")),
            (GamePhase::PostGame, "DOTA_GAMERULES_STATE_POST_GAME", Some("dark_carnival")),
            (GamePhase::InGame, "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS", None),
        ] {
            sess.apply_gsi(
                &db,
                &mk_snap(
                    phase,
                    raw,
                    custom,
                    mk_oracle_game("game_in_progress", "88123", 1, 0, None, vec![]),
                ),
                1400,
            );
            assert!(
                sess.skill_hint.is_none(),
                "phase={phase:?} custom={custom:?} must never emit skill_hint"
            );
        }
    }

    #[test]
    fn v0211_should_prompt_reroll_star_and_economy_gates() {
        use crate::core::midway::shop::should_prompt_reroll;

        // 1. no_starred_targets == true MUST NEVER prompt reroll (even with 5000g or free rerolls!)
        assert!(!should_prompt_reroll(true, false, true, false, 5, 5000, Some((100, 0))));
        assert!(!should_prompt_reroll(true, false, true, false, 5, 5000, Some((0, 2))));
        assert!(!should_prompt_reroll(true, false, true, true, 14, 5000, Some((100, 0))));

        // 2. Normal non-boss round (R3): accounts for next-round auto free refresh!
        //    Requires eff_gold >= 2000 && eff_gold - cost >= 1200 && cost <= 0.10 * eff_gold.
        assert!(!should_prompt_reroll(true, false, false, false, 3, 1500, Some((125, 0))));
        assert!(!should_prompt_reroll(true, false, false, false, 3, 2000, Some((250, 0))));
        assert!(should_prompt_reroll(true, false, false, false, 3, 2000, Some((175, 0))));
        // Any hit or unread > 0 still suppresses reroll
        assert!(!should_prompt_reroll(true, true, false, false, 3, 2500, Some((125, 0))));
        assert!(!should_prompt_reroll(false, false, false, false, 3, 2500, Some((125, 0))));

        // 3. Boss key rounds (R5, R10, R13): relaxed to eff_gold >= 1200 && eff_gold - cost >= 600
        //    && cost <= REROLL_SHARE * (round >= 13 ? 2.0 : 1.0) * eff_gold
        assert!(!should_prompt_reroll(true, false, false, false, 5, 700, Some((125, 0))));
        assert!(!should_prompt_reroll(true, false, false, false, 5, 1100, Some((125, 0))));
        assert!(should_prompt_reroll(true, false, false, false, 5, 1200, Some((125, 0))));
        assert!(should_prompt_reroll(true, false, false, false, 10, 1200, Some((150, 0))));
        assert!(should_prompt_reroll(true, false, false, false, 13, 1200, Some((350, 0))));

        // 4. Free reroll: >= 450g -> TRUE; < 450g -> FALSE
        assert!(should_prompt_reroll(true, false, false, false, 3, 450, Some((0, 1))));
        assert!(!should_prompt_reroll(true, false, false, false, 3, 449, Some((0, 1))));

        // 5. Final shop (R14/R15, no next-round free refresh) aligns strictly with mom::plan.rs
        assert!(should_prompt_reroll(true, false, false, true, 14, 250, Some((0, 1))));
        assert!(!should_prompt_reroll(true, false, false, true, 14, 249, Some((0, 1))));
        assert!(should_prompt_reroll(true, false, false, true, 14, 500, Some((125, 0))));
        assert!(!should_prompt_reroll(true, false, false, true, 14, 400, Some((125, 0))));
        assert!(should_prompt_reroll(true, false, false, true, 15, 1000, Some((350, 0))));
    }
}
