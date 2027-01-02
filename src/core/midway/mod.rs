pub mod archetype;
pub mod augment;
pub mod data;
pub mod hud_skill_snap;
pub mod models_sync;
pub mod mom;
pub mod mom_engine;
pub mod mom_icons;
pub mod mom_place;
pub mod ocr_nn;
pub mod overlay_layout;
pub mod perk_tree_d6;
pub mod pregame;
pub mod recipe;
pub mod recommend;
pub mod shop;
pub mod shop_card_snap;
pub mod shop_d6_ev;
pub mod socket_ev;
pub mod visitor_item_picker;

use crate::core::gsi::{GamePhase, GsiSnapshot};
use crate::core::midway::archetype::{
    recommend_archetype, star_bucket_key_for_id, ArchetypeRecommendation,
};
use crate::core::midway::data::{Archetype, MidwayAffix, MidwayDb, MidwayHero};
use crate::core::midway::mom::build::OwnAug;
use crate::core::midway::mom::game::Game as MomGame;
use crate::core::midway::mom_engine::{
    apply_archetype_reward_deltas_full, build_mom_overlay_scene_full_with_augs,
    compute_skill_gift, embedded_mom_data_zh,
    recommend_skill_up_gsi_for_arch_with_live_plus_and_prio, CombatDebounce, MidwayCaptureCtx,
    MomFrameAnalysis, RewardDecisionCtx, RewardOverlayState, SkillUpHint,
};
use crate::core::midway::recommend::{
    build_recommendation_board_for_archetype_with_kit, recommend_hero_picks_with_ids,
    HeldVisitorItem, HeroPickRec, OtherCategory, RecommendationBoard,
};
use crate::core::midway::shop::{NormRect, OverlayScene, StabilityState};
use crate::core::model::MidwayPrefs;
use std::collections::{BTreeMap, HashMap, HashSet};

/// One visible build-archetype capsule in the top bar (hero-native, owned neutral, or optional Aghanim).
#[derive(Debug, Clone, PartialEq)]
pub struct ArchetypeCapsule {
    pub id: String,
    pub name_zh: String,
    pub clear_share: f32,
    pub role_archetype: Archetype,
    pub is_neutral: bool,
    pub is_aghanim: bool,
    pub guide_zh: String,
}

/// Check whether an OCR/localized visitor name refers to Rubick across all 10 Dota 2 languages.
pub fn is_rubick_visitor_name(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    lower == "rubick"
        || lower == "npc_dota_hero_rubick"
        || lower.contains("rubick")
        || lower.contains("拉比克")
        || lower.contains("рубик")
        || lower.contains("ルービック")
        || lower.contains("루빅")
}

fn has_tome_of_aghanim_in_bag(bag: &[String], slots: &[Option<String>; 9]) -> bool {
    const TOME: &str = "item_dark_carnival_tome_of_aghanim";
    bag.iter().any(|id| id == TOME) || slots.iter().any(|s| s.as_deref() == Some(TOME))
}

fn has_scroll_of_aghanim_in_bag(bag: &[String], slots: &[Option<String>; 9]) -> bool {
    const SCROLL: &str = "item_dark_carnival_scroll_of_aghanim";
    bag.iter().any(|id| id == SCROLL) || slots.iter().any(|s| s.as_deref() == Some(SCROLL))
}

/// Check whether an OCR/localized visitor name refers to Shifty (`老滑头` / `AugmentSmith`,
/// 2-round item-custody visitor that fills empty augment slots).
pub fn is_shifty_visitor_name(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    lower == "shifty"
        || lower == "augmentsmith"
        || lower.contains("shifty")
        || lower.contains("augmentsmith")
        || lower.contains("老滑头")
        || lower.contains("老滑頭")
        || lower.contains("希夫蒂")
}

/// Non-intrusive mid-run suggestion banner (`可转 <流派短名> (<XX%>)` + `×`).
/// NEVER mutates `selected_archetype_id` automatically after R0..1 / manual lock.
#[derive(Debug, Clone, PartialEq)]
pub struct SwitchHint {
    pub archetype_id: String,
    pub name_zh: String,
    pub clear_share: f32,
    pub trigger_souvenir: String,
}

/// Unified runtime session for Mode 2 (Midway of Madness).
/// Drives both the unified side panel (DBT main window) and the full-screen transparent overlay.
/// Hard steady-state latch for an open 3×3 Augment Socket-Picker / Upgrader modal.
/// Once locked, hover-zoom animations or Dota 2 tooltip occlusion over individual cells/gears
/// NEVER jump the recommended highlight ring/frame to a different slot or flicker the overlay off.
#[derive(Debug, Clone)]
struct LatchedSocketPicker {
    mode: pregame::SocketPickerMode,
    affix_id: String,
    overlay: pregame::SocketPickerOverlay,
    miss_streak: u8,
}

/// Hard steady-state latch for an open backstage visitor `CHOOSE AN ITEM` 3×3 sub-modal.
/// Prevents hover tooltips over individual cells from flickering or jumping `#1`/`LEAVE`.
#[derive(Debug, Clone)]
struct LatchedVisitorItemPicker {
    kind: visitor_item_picker::VisitorItemModalKind,
    overlay: visitor_item_picker::VisitorItemPickerOverlay,
    miss_streak: u8,
}

/// Hard steady-state latch for an open 3-pick-1 Visitor / Augment Reward modal.
/// Prevents hover-glow / tooltip OCR dropout from flipping `pick_idx` or flickering cards off.
#[derive(Debug, Clone)]
struct LatchedReward {
    npc_en: String,
    overlay: RewardOverlayState,
    miss_streak: u8,
}

#[derive(Debug, Clone)]
pub struct MidwaySession {
    pub hero_npc: String,
    /// True only once GSI has confirmed a real locked/selected hero for the current match
    /// (prevents displaying placeholder `heroes[0]` in the status bar before hero lock).
    pub hero_confirmed: bool,
    pub round: i32,
    /// True once OCR (or manual override) has actually confirmed the current match's round,
    /// preventing default `round == 1` from false-triggering Stage 1 visitors when launched mid-match.
    pub round_confirmed: bool,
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
    /// Previous unobstructed shop frame's canonical souvenir list for 2-frame authoritative confirmation.
    last_visual_souvenirs: Option<Vec<String>>,
    /// Previous unobstructed non-shop HUD frame's high-confidence souvenir list for 2-frame confirmation.
    last_hud_visual_souvenirs: Option<Vec<String>>,
    /// Round in which shop/HUD souvenir slots completed 2-frame authoritative visual reconciliation.
    souvenirs_visual_synced_round: Option<i32>,
    /// Ghost souvenir IDs pruned by authoritative 2-frame visual reconciliation (blocked from GSI re-injection
    /// until observed in visual slots or match reset).
    visual_excluded_souvenirs: HashSet<String>,
    /// Last observed non-empty GSI match ID (used to clear match-scoped souvenirs on back-to-back matches).
    last_match_id: Option<String>,
    /// Unique team aura keys owned by teammates (confirmed by vision or toggled manually).
    pub teammate_auras: HashSet<String>,
    /// Aura keys explicitly unchecked by the player so the scanner never re-adds them during this match.
    pub manually_excluded_auras: HashSet<String>,
    /// Session-tracked used socket counts per item_id (since Valve GSI does not report socketed augments).
    pub estimated_used_sockets: Vec<(String, i32)>,
    /// Authoritative visual bottom-HUD 6-slot socket scan: `(item_id, used_sockets, empty_sockets)`.
    pub bar_item_sockets: Vec<(String, u8, u8)>,
    /// Session-tracked owned/socketed augments & Eldritch curses observed via shop purchases & 3×3 picker.
    pub tracked_augs: Vec<OwnAug>,
    /// Last active 3×3 socket-picker augment (recorded into `tracked_augs` & `estimated_used_sockets` on apply).
    pending_socket_picker_aug: Option<(String, usize)>,
    /// Pre-socket filled counts per item when the 3×3 socket picker opened (to bind `OwnAug.on` accurately on close).
    pending_socket_picker_baseline: HashMap<String, u8>,
    /// Observed host item whose filled socket count increased while the 3×3 socket picker was open.
    pending_socket_picker_host: Option<String>,
    /// Hard steady-state latch for an active 3×3 augment modal (prevents hover/tooltip jumping).
    latched_socket_picker: Option<LatchedSocketPicker>,
    /// Hard steady-state latch for an active backstage visitor `CHOOSE AN ITEM` 3×3 sub-modal.
    latched_visitor_item_picker: Option<LatchedVisitorItemPicker>,
    /// Last seen service visitor (`Ditto` / `Smitty` / `Recycleseus` / `Rubick`) to resolve
    /// `CHOOSE AN ITEM` sub-modals even if the left visitor header is momentarily occluded.
    last_visitor_item_kind: Option<visitor_item_picker::VisitorItemModalKind>,
    /// Hard steady-state latch for an active 3-pick-1 visitor/augment reward modal.
    latched_reward: Option<LatchedReward>,
    /// Set by `apply_mom_analysis` right before `recompute` so latch miss counters only tick on fresh OCR frames.
    pending_ocr_latch_tick: bool,
    /// Equal 5-dimension cross-match favorites (`§2.1`: items, augments, skill_prio, souvenirs, heroes/archetypes).
    pub midway_prefs: MidwayPrefs,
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
    /// Visible top-bar archetype capsules (hero archetypes + ONLY owned neutral archetypes + Stage 1 Rubick Aghanim).
    pub visible_archetypes: Vec<ArchetypeCapsule>,
    /// True once Stage 1 Rubick is detected (or Tome of Aghanim is held in bag),
    /// surfacing the optional manual-click Aghanim archetype capsule without auto-switching.
    pub rubick_stage1_seen: bool,
    /// Items temporarily held by a 2-round custody visitor (Shifty / AugmentSmith).
    /// Treated as temporarily owned for shop recommendations; auto-cleared on return, expiry, or new match.
    pub held_visitor_items: Vec<HeldVisitorItem>,
    /// Round when a Shifty visitor popup was observed (arms automatic GSI bag-removal capture).
    shifty_armed_round: Option<i32>,
    /// Previous live GSI bag & gold for detecting Shifty custody handover & Rubick Tome/Scroll consumption.
    prev_gsi_bag: Vec<String>,
    prev_gsi_gold: i32,
    prev_gsi_has_shard: bool,
    prev_gsi_has_scepter: bool,
    /// Active round ceiling for temporary Aghanim's Shard granted by Rubick's Scroll of Aghanim (3 stages).
    pub temp_shard_until_round: Option<i32>,
    /// Active round ceiling for temporary Aghanim's Scepter granted by Rubick's Tome of Aghanim (3 stages).
    pub temp_scepter_until_round: Option<i32>,
    /// Round when any Rubick visitor dialog was observed.
    rubick_dialog_seen_round: Option<i32>,
    rubick_tome_seen_in_bag: bool,
    rubick_scroll_seen_in_bag: bool,
    /// Observed remaining team lives (forwarded into `mom::build::Ctx.lives`).
    pub lives: Option<i32>,
    /// Multi-recipe variant override per item_id.
    pub forced_variants: HashMap<String, usize>,
    /// Expanded craft-tree item IDs in the side panel.
    pub expanded_items: HashSet<String>,
    /// Currently expanded 6-slot kit card index in Window 2 (inline 432 DIP craft-tree + flex drawer).
    pub expanded_kit_idx: Option<usize>,
    /// Show collapsible `其他` section.
    pub show_other: bool,
    /// Active 5-category filter tab inside `其他`.
    pub other_category: OtherCategory,
    /// Legacy early transition filler toggle (disabled in v0.2.5 UI).
    pub early_fill_enabled: bool,
    pub phase: GamePhase,
    /// True once at least one live Valve GSI snapshot has been received in this session.
    /// Allows suppressing all pregame/in-game overlays whenever GSI explicitly reports `Idle` / `PostGame`.
    pub gsi_ever_seen: bool,
    pub hero_pick_recs: Vec<HeroPickRec>,
    /// Live-scanned available hero pool from the 31-hero pick grid (single source of truth for both side panel & grid badges).
    pub hero_pick_available_pool: Vec<String>,
    /// True when the user clicked a hero card or picker during HeroSelection to preview builds.
    pub manual_hero_preview: bool,
    /// True strictly when `MomVisionEngine` + `CombatDebounce` confirm active combat
    /// (false in safe room / shop / reward / intro / hero selection).
    pub in_combat: bool,
    /// Anti-jitter combat-state debouncer (2-frame enter, instant explicit-safe exit, 3-frame / 2.5s ambiguous hold).
    pub combat_debounce: CombatDebounce,
    /// Latest pure-GSI skill-up hint (`[Q] 学习 · 技能名`).
    pub skill_hint: Option<SkillUpHint>,
    /// Last live-match GSI `MomGame` snapshot (enables ground-truth `+` fallback when GSI `free` undercounts).
    last_mom_game: Option<MomGame>,
    /// Tracked per-match gifted/free skill levels `(spent + attr - level).max(0)` (matches `mom/engine.rs:193`).
    skill_gift: i32,
    /// Lightweight 2-frame anti-flicker hold for live bottom-HUD gold `+` buttons
    /// (immediately cleared on shop_open / reward / non-InGame / ability_points == 0).
    last_hud_plus_buttons: Vec<NormRect>,
    hud_plus_miss_streak: u8,
    /// Stage 2A zero-jitter multi-frame hysteresis tracker for 40Hz HUD skill `+` buttons.
    hud_skill_tracker: hud_skill_snap::HudSkillPlusTracker,
    /// Stage 2C remembered last observed live shop life price (fallback when OCR misses a frame).
    pub session_last_life_price: Option<i32>,
    /// Latest Crumpy / Door Prize / 17-visitor reward overlay state.
    pub reward: Option<RewardOverlayState>,
    /// Unread shop duration tracking (ms) for non-blocking 1500ms occlusion pill.
    pub unread_since_ms: Option<u64>,
    /// Latest MomVisionEngine frame analysis (enables instant overlay rebuild on star/archetype toggle).
    pub last_mom_analysis: Option<MomFrameAnalysis>,
    /// Current shop frame stability state (unified from `MomFrameAnalysis`).
    pub shop_stability: StabilityState,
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
        let mut prefs = MidwayPrefs::default();
        for (k, items) in stars_by_bucket {
            if !items.is_empty() {
                prefs.buckets.entry(k).or_default().pinned_extra_items = items;
            }
        }
        Self::new_with_prefs(db, prefs, early_fill_enabled)
    }

    pub fn new_with_prefs(
        db: &MidwayDb,
        midway_prefs: MidwayPrefs,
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
        let (default_arch_id, starred_locked) =
            resolve_initial_archetype_for_hero(db, &midway_prefs, &default_hero);
        let mut s = Self {
            hero_npc: default_hero.clone(),
            hero_confirmed: false,
            round: 1,
            round_confirmed: false,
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
            last_visual_souvenirs: None,
            last_hud_visual_souvenirs: None,
            souvenirs_visual_synced_round: None,
            visual_excluded_souvenirs: HashSet::new(),
            last_match_id: None,
            teammate_auras: HashSet::new(),
            manually_excluded_auras: HashSet::new(),
            estimated_used_sockets: Vec::new(),
            bar_item_sockets: Vec::new(),
            tracked_augs: Vec::new(),
            pending_socket_picker_aug: None,
            pending_socket_picker_baseline: HashMap::new(),
            pending_socket_picker_host: None,
            latched_socket_picker: None,
            latched_visitor_item_picker: None,
            last_visitor_item_kind: None,
            latched_reward: None,
            pending_ocr_latch_tick: false,
            midway_prefs,
            selected_archetype: arch,
            archetype_manually_pinned: starred_locked,
            archetype_rec: rec,
            selected_archetype_id: default_arch_id.clone(),
            opening_auto_switched: false,
            manual_archetype_locked: starred_locked,
            switch_hint: None,
            dismissed_switch_hints: HashSet::new(),
            visible_archetypes: Vec::new(),
            rubick_stage1_seen: false,
            held_visitor_items: Vec::new(),
            shifty_armed_round: None,
            prev_gsi_bag: Vec::new(),
            prev_gsi_gold: 600,
            prev_gsi_has_shard: false,
            prev_gsi_has_scepter: false,
            temp_shard_until_round: None,
            temp_scepter_until_round: None,
            rubick_dialog_seen_round: None,
            rubick_tome_seen_in_bag: false,
            rubick_scroll_seen_in_bag: false,
            lives: None,
            forced_variants: HashMap::new(),
            expanded_items: HashSet::new(),
            expanded_kit_idx: None,
            show_other: false,
            other_category: OtherCategory::from_archetype(arch),
            early_fill_enabled,
            phase: GamePhase::Idle,
            gsi_ever_seen: false,
            hero_pick_recs: Vec::new(),
            hero_pick_available_pool: Vec::new(),
            manual_hero_preview: false,
            in_combat: false,
            combat_debounce: CombatDebounce::default(),
            skill_hint: None,
            last_mom_game: None,
            skill_gift: 0,
            last_hud_plus_buttons: Vec::new(),
            hud_plus_miss_streak: 0,
            hud_skill_tracker: hud_skill_snap::HudSkillPlusTracker::new(),
            session_last_life_price: None,
            reward: None,
            unread_since_ms: None,
            last_mom_analysis: None,
            shop_stability: StabilityState::Idle,
            board: RecommendationBoard {
                hero_npc: default_hero,
                archetype: arch,
                archetype_id: default_arch_id,
                selected_kit_idx: 0,
                kits: Vec::new(),
                core: Vec::new(),
                utility: Vec::new(),
                other: Vec::new(),
                core_skill_profile: Default::default(),
                dynamic_slots: Default::default(),
            },
            overlay: OverlayScene::default(),
        };
        s.recompute(db, 0);
        s
    }

    pub fn current_star_bucket_key(&self) -> String {
        star_bucket_key_for_id(
            &self.hero_npc,
            &self.selected_archetype_id,
            self.selected_archetype,
        )
    }

    pub fn current_item_stars(&self) -> &[String] {
        let key = self.current_star_bucket_key();
        self.midway_prefs
            .buckets
            .get(&key)
            .map(|b| b.pinned_extra_items.as_slice())
            .unwrap_or(&[])
    }

    /// Extra user-pinned items outside the active kit (`★自选` pure mechanical reminders).
    pub fn current_stars(&self) -> HashSet<String> {
        let key = self.current_star_bucket_key();
        self.midway_prefs
            .buckets
            .get(&key)
            .map(|b| b.pinned_extra_items.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Currently active 6-item kit index (`selected_kit_idx.unwrap_or(0)`).
    pub fn selected_kit_idx(&self) -> usize {
        let key = self.current_star_bucket_key();
        self.midway_prefs
            .buckets
            .get(&key)
            .and_then(|b| b.selected_kit_idx)
            .unwrap_or(0)
    }

    /// Single-select switch of the active 6-item kit driving 100% of smart shop recommendations.
    pub fn select_kit(&mut self, db: &MidwayDb, kit_idx: usize) {
        let key = self.current_star_bucket_key();
        let bucket = self.midway_prefs.buckets.entry(key).or_default();
        bucket.selected_kit_idx = if kit_idx == 0 { None } else { Some(kit_idx) };
        self.midway_prefs.prune_empty_buckets();
        self.recompute(db, 0);
    }

    /// Toggle an extra user-pinned item (`pinned_extra_items`) for mechanical `★自选` reminder.
    pub fn toggle_star(&mut self, db: &MidwayDb, item_id: &str) {
        let key = self.current_star_bucket_key();
        let bucket = self.midway_prefs.buckets.entry(key).or_default();
        if let Some(pos) = bucket.pinned_extra_items.iter().position(|x| x == item_id) {
            bucket.pinned_extra_items.remove(pos);
        } else {
            bucket.pinned_extra_items.push(item_id.to_string());
        }
        self.midway_prefs.prune_empty_buckets();
        self.recompute(db, 0);
    }

    /// Toggle an extra user-pinned augment (`pinned_extra_augments`) for mechanical `★自选` reminder.
    /// NEVER shuts off automatic augment recommendation or mutates archetype skill weights.
    pub fn toggle_augment_star(&mut self, db: &MidwayDb, aug_key: &str) {
        let trimmed = aug_key.trim();
        if trimmed.is_empty() {
            return;
        }
        let key = self.current_star_bucket_key();
        let bucket = self.midway_prefs.buckets.entry(key).or_default();
        let norm_short = trimmed.trim_start_matches("item_dark_carnival_affix_");
        if let Some(pos) = bucket.pinned_extra_augments.iter().position(|x| {
            x == trimmed || x.trim_start_matches("item_dark_carnival_affix_") == norm_short
        }) {
            bucket.pinned_extra_augments.remove(pos);
        } else {
            bucket.pinned_extra_augments.push(norm_short.to_string());
        }
        self.midway_prefs.prune_empty_buckets();
        self.recompute(db, 0);
    }

    pub fn current_starred_augments(&self) -> &[String] {
        let key = self.current_star_bucket_key();
        self.midway_prefs
            .buckets
            .get(&key)
            .map(|b| b.pinned_extra_augments.as_slice())
            .unwrap_or(&[])
    }

    /// Extra user-pinned augments (`pinned_extra_augments`) for UI display & mechanical `★自选` reminders.
    pub fn effective_starred_augments(&self, _db: &MidwayDb) -> Vec<String> {
        self.current_starred_augments().to_vec()
    }

    /// Active Equipment section mode (`Kit` = default smart ordering, `Custom` = pure custom pins).
    pub fn items_mode(&self) -> crate::core::model::MidwaySectionMode {
        let key = self.current_star_bucket_key();
        self.midway_prefs
            .buckets
            .get(&key)
            .map(|b| b.items_mode)
            .unwrap_or(crate::core::model::MidwaySectionMode::Kit)
    }

    pub fn set_items_mode(&mut self, db: &MidwayDb, mode: crate::core::model::MidwaySectionMode) {
        let key = self.current_star_bucket_key();
        let bucket = self.midway_prefs.buckets.entry(key).or_default();
        bucket.items_mode = mode;
        self.midway_prefs.prune_empty_buckets();
        self.recompute(db, 0);
    }

    /// Copy the active preset kit's 6 items into `pinned_extra_items` and switch to Custom items mode
    /// so players can tweak a preset (e.g. swap 1–2 items) without rebuilding from scratch.
    pub fn import_active_kit_to_custom(&mut self, db: &MidwayDb) {
        let kit_items: Vec<String> = self
            .board
            .active_kit()
            .or_else(|| self.board.kits.first())
            .map(|k| k.slots.iter().map(|s| s.item_id.clone()).collect())
            .unwrap_or_default();
        let key = self.current_star_bucket_key();
        let bucket = self.midway_prefs.buckets.entry(key).or_default();
        bucket.pinned_extra_items.clear();
        for id in kit_items {
            if !bucket.pinned_extra_items.iter().any(|x| x == &id) {
                bucket.pinned_extra_items.push(id);
            }
        }
        bucket.items_mode = crate::core::model::MidwaySectionMode::Custom;
        self.midway_prefs.prune_empty_buckets();
        self.recompute(db, 0);
    }

    /// Clear all custom starred target items in the current bucket.
    pub fn clear_custom_items(&mut self, db: &MidwayDb) {
        let key = self.current_star_bucket_key();
        let bucket = self.midway_prefs.buckets.entry(key).or_default();
        bucket.pinned_extra_items.clear();
        self.midway_prefs.prune_empty_buckets();
        self.recompute(db, 0);
    }

    /// Active Augments section mode (`Kit` = smart part-avoidance + souvenir augs + socket hints, `Custom` = pure pins).
    pub fn augments_mode(&self) -> crate::core::model::MidwaySectionMode {
        let key = self.current_star_bucket_key();
        self.midway_prefs
            .buckets
            .get(&key)
            .map(|b| b.augments_mode)
            .unwrap_or(crate::core::model::MidwaySectionMode::Kit)
    }

    pub fn set_augments_mode(
        &mut self,
        db: &MidwayDb,
        mode: crate::core::model::MidwaySectionMode,
    ) {
        let key = self.current_star_bucket_key();
        let bucket = self.midway_prefs.buckets.entry(key).or_default();
        bucket.augments_mode = mode;
        self.midway_prefs.prune_empty_buckets();
        self.recompute(db, 0);
    }

    /// Active Skill Route section mode (`Kit` = baked archetype `skill_order`, `Custom` = manual Q/W/E/R `skill_prio`).
    pub fn skill_mode(&self) -> crate::core::model::MidwaySectionMode {
        let key = self.current_star_bucket_key();
        self.midway_prefs
            .buckets
            .get(&key)
            .map(|b| b.skill_mode)
            .unwrap_or(crate::core::model::MidwaySectionMode::Kit)
    }

    pub fn set_skill_mode(&mut self, db: &MidwayDb, mode: crate::core::model::MidwaySectionMode) {
        let key = self.current_star_bucket_key();
        let bucket = self.midway_prefs.buckets.entry(key).or_default();
        bucket.skill_mode = mode;
        self.midway_prefs.prune_empty_buckets();
        self.refresh_skill_hint_from_last_game(db);
        self.recompute(db, 0);
    }

    /// Effective custom skill priority passed into the in-game skill-up advisor:
    /// - In `Kit` mode: always returns empty `&[]` so the baked archetype `skill_order` is strictly followed.
    /// - In `Custom` mode: returns the user's Q/W/E/R priority order (`effective_skill_prio`).
    pub fn active_custom_skill_prio(&self, db: &MidwayDb) -> Vec<String> {
        if self.skill_mode().is_custom() {
            self.effective_skill_prio(db)
        } else {
            Vec::new()
        }
    }

    /// ③ Set custom skill-up priority order (e.g. `["R", "W", "Q", "E"]`) for the active bucket.
    pub fn set_skill_prio(&mut self, db: &MidwayDb, prio: Vec<String>) {
        let mut norm = Vec::with_capacity(4);
        for k in prio {
            let up = k.trim().to_ascii_uppercase();
            if matches!(up.as_str(), "Q" | "W" | "E" | "R") && !norm.contains(&up) {
                norm.push(up);
            }
        }
        let key = self.current_star_bucket_key();
        let bucket = self.midway_prefs.buckets.entry(key).or_default();
        bucket.skill_mode = if norm.is_empty() {
            crate::core::model::MidwaySectionMode::Kit
        } else {
            crate::core::model::MidwaySectionMode::Custom
        };
        bucket.skill_prio = norm;
        self.midway_prefs.prune_empty_buckets();
        self.refresh_skill_hint_from_last_game(db);
        self.recompute(db, 0);
    }

    /// Derive the archetype's real default `Q/W/E/R` skill priority order from `db.arch_skill_order`
    /// (falling back to `skills.json` when an archetype omits `skill_order`). Zero hardcoded `"R>Q>W>E"`.
    pub fn default_skill_prio(&self, db: &MidwayDb) -> Vec<String> {
        default_arch_skill_prio_keys(db, &self.hero_npc, &self.selected_archetype_id)
    }

    /// Effective skill priority order: user's saved `skill_prio` if non-empty, else real archetype default.
    pub fn effective_skill_prio(&self, db: &MidwayDb) -> Vec<String> {
        let custom = self.current_skill_prio();
        if custom.is_empty() {
            self.default_skill_prio(db)
        } else {
            custom.to_vec()
        }
    }

    /// ③ Adjacent ±1 skill-priority reorder (`MoveSkillPrio { skill_key, delta }`) for the Skill Route section:
    /// initializes from the archetype's real `arch_skill_order` if unset and swaps with the adjacent slot.
    pub fn move_skill_prio(&mut self, db: &MidwayDb, slot_key: &str, delta: i8) {
        let up = slot_key.trim().to_ascii_uppercase();
        if !matches!(up.as_str(), "Q" | "W" | "E" | "R") || delta == 0 {
            return;
        }
        let default_order = self.default_skill_prio(db);
        let key = self.current_star_bucket_key();
        let bucket = self.midway_prefs.buckets.entry(key).or_default();
        if bucket.skill_prio.is_empty() {
            bucket.skill_prio = default_order;
        }
        bucket.skill_mode = crate::core::model::MidwaySectionMode::Custom;
        if let Some(pos) = bucket.skill_prio.iter().position(|x| x == &up) {
            let len = bucket.skill_prio.len();
            if len >= 2 {
                let target = (pos as isize + if delta < 0 { -1 } else { 1 })
                    .clamp(0, (len - 1) as isize) as usize;
                if target != pos {
                    bucket.skill_prio.swap(pos, target);
                }
            }
        }
        self.refresh_skill_hint_from_last_game(db);
        self.recompute(db, 0);
    }

    /// ③ Click-to-promote helper for legacy tests:
    /// moves `slot_key` one slot earlier, initializing from the archetype's real `arch_skill_order` if unset.
    pub fn promote_skill_prio(&mut self, db: &MidwayDb, slot_key: &str) {
        let up = slot_key.trim().to_ascii_uppercase();
        if !matches!(up.as_str(), "Q" | "W" | "E" | "R") {
            return;
        }
        let default_order = self.default_skill_prio(db);
        let key = self.current_star_bucket_key();
        let bucket = self.midway_prefs.buckets.entry(key).or_default();
        if bucket.skill_prio.is_empty() {
            bucket.skill_prio = default_order;
        }
        bucket.skill_mode = crate::core::model::MidwaySectionMode::Custom;
        if let Some(pos) = bucket.skill_prio.iter().position(|x| x == &up) {
            if pos > 0 {
                bucket.skill_prio.swap(pos - 1, pos);
            }
        } else {
            bucket.skill_prio.insert(0, up);
        }
        self.refresh_skill_hint_from_last_game(db);
        self.recompute(db, 0);
    }

    pub fn current_skill_prio(&self) -> &[String] {
        let key = self.current_star_bucket_key();
        self.midway_prefs
            .buckets
            .get(&key)
            .map(|b| b.skill_prio.as_slice())
            .unwrap_or(&[])
    }

    /// `[↺]` Reset custom `skill_prio` for the active `(hero|arch)` bucket.
    pub fn reset_skill_prio(&mut self, db: &MidwayDb) {
        let key = self.current_star_bucket_key();
        if let Some(bucket) = self.midway_prefs.buckets.get_mut(&key) {
            bucket.skill_prio.clear();
        }
        self.midway_prefs.prune_empty_buckets();
        self.refresh_skill_hint_from_last_game(db);
        self.recompute(db, 0);
    }

    /// `[↺]` Whole-bucket reset (`ResetArchStars`) clearing all dimensions ①..④ for the active `(hero|arch)`.
    pub fn reset_arch_stars(&mut self, db: &MidwayDb) {
        let key = self.current_star_bucket_key();
        self.midway_prefs.buckets.remove(&key);
        self.refresh_skill_hint_from_last_game(db);
        self.recompute(db, 0);
    }

    pub fn current_bucket_has_any_stars(&self) -> bool {
        let key = self.current_star_bucket_key();
        self.midway_prefs
            .buckets
            .get(&key)
            .is_some_and(|b| !b.is_empty())
    }

    fn refresh_skill_hint_from_last_game(&mut self, db: &MidwayDb) {
        if let Some(ref game) = self.last_mom_game {
            let prio = self.active_custom_skill_prio(db);
            self.skill_hint = recommend_skill_up_gsi_for_arch_with_live_plus_and_prio(
                embedded_mom_data_zh(),
                game,
                &self.souvenirs,
                db.arch_skill_order(&self.hero_npc, &self.selected_archetype_id),
                self.skill_gift,
                &self.last_hud_plus_buttons,
                1920,
                1080,
                &prio,
            );
        }
    }

    pub fn toggle_expand_kit(&mut self, idx: usize) {
        if self.expanded_kit_idx == Some(idx) {
            self.expanded_kit_idx = None;
        } else {
            self.expanded_kit_idx = Some(idx);
        }
    }

    pub fn starred_count(&self) -> usize {
        self.current_stars().len()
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
            self.latched_socket_picker = None;
            self.latched_visitor_item_picker = None;
            self.latched_reward = None;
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

    /// Fast-path `<0.3ms` bottom-HUD gold `+` button update (bypasses full-frame OCR so leveling up
    /// lights up the single `+` skill-up box within ~100ms instead of waiting for the next OCR cycle).
    /// Also acts as live ground-truth fallback when glowing `+` buttons are visible on the HUD
    /// while GSI derived `free == 0`.
    pub fn apply_fast_hud_plus(
        &mut self,
        db: &MidwayDb,
        btns: Vec<crate::core::midway::shop::NormRect>,
    ) -> bool {
        if !self.live_match_active || self.overlay.shop_open || self.reward.is_some() {
            self.hud_skill_tracker.reset();
            return false;
        }
        let place = crate::core::midway::mom_place::Place::of(
            crate::core::midway::mom_place::PixelRect::new(0, 0, 1920, 1080),
        );
        let gsi_slots = self
            .skill_hint
            .as_ref()
            .map(|h| h.total_slots)
            .unwrap_or(4);
        let stable = self.hud_skill_tracker.update(&place, gsi_slots, &btns);
        if stable.is_empty() {
            if !self.overlay.hud_plus_buttons.is_empty() {
                self.last_hud_plus_buttons.clear();
                self.overlay.hud_plus_buttons.clear();
                return true;
            }
            return false;
        }
        if self.skill_hint.is_none() {
            if let Some(ref game) = self.last_mom_game {
                let prio = self.current_skill_prio().to_vec();
                self.skill_hint = recommend_skill_up_gsi_for_arch_with_live_plus_and_prio(
                    embedded_mom_data_zh(),
                    game,
                    &self.souvenirs,
                    db.arch_skill_order(&self.hero_npc, &self.selected_archetype_id),
                    self.skill_gift,
                    &stable,
                    1920,
                    1080,
                    &prio,
                );
            }
        }
        if self.skill_hint.is_none() || stable == self.last_hud_plus_buttons {
            return false;
        }
        self.last_hud_plus_buttons = stable.clone();
        self.hud_plus_miss_streak = 0;
        self.overlay.skill_hint = self.skill_hint.clone();
        self.overlay.hud_plus_buttons = stable;
        true
    }

    /// Fast shutter exit: immediately clear shop boxes when the 40Hz sign shutter detects shop closed.
    pub fn clear_shop_fast(&mut self) {
        self.overlay.shop_open = false;
        self.overlay.boxes.clear();
        self.overlay.show_reroll_hint = false;
        self.overlay.is_final_shop = false;
        self.overlay.no_starred_targets = false;
        self.overlay.save_for_item_id = None;
        self.overlay.held_visitor_item_id = None;
        self.shop_stability = StabilityState::Idle;
        if let Some(ref mut a) = self.last_mom_analysis {
            a.shop.open = false;
        }
    }

    /// Fast shutter exit (`<=66ms`): immediately clear visitor reward & 3×3 socket-picker overlays
    /// when the high-frequency shutter detects the modal closed without waiting for full OCR.
    pub fn clear_modals_fast(&mut self) {
        self.overlay.reward = None;
        self.overlay.socket_picker = None;
        self.overlay.visitor_item_picker = None;
        self.latched_socket_picker = None;
        self.latched_visitor_item_picker = None;
        self.latched_reward = None;
        if let Some(ref mut a) = self.last_mom_analysis {
            a.reward = None;
            a.raw_reward = None;
            a.socket_picker_scan = None;
            a.visitor_item_picker_scan = None;
        }
    }

    pub fn select_other_category(&mut self, cat: OtherCategory) {
        self.other_category = cat;
    }

    /// Mark that Stage 1 Rubick has been encountered (or Tome of Aghanim acquired),
    /// revealing the optional manual-click Aghanim archetype capsule without auto-switching.
    pub fn mark_rubick_stage1_seen(&mut self, db: &MidwayDb) {
        if !self.rubick_stage1_seen {
            self.rubick_stage1_seen = true;
            self.recompute(db, 0);
        }
    }

    /// Clear match-scoped souvenir inventory, visual reconciliation caches, and auto-switch hints.
    fn clear_souvenir_state(&mut self) {
        self.souvenirs.clear();
        self.last_visual_souvenirs = None;
        self.last_hud_visual_souvenirs = None;
        self.souvenirs_visual_synced_round = None;
        self.visual_excluded_souvenirs.clear();
        self.opening_auto_switched = false;
        self.switch_hint = None;
        self.dismissed_switch_hints.clear();
    }

    pub fn select_hero(&mut self, db: &MidwayDb, hero_npc: &str) {
        if let Some(h) = db.hero(hero_npc) {
            if self.hero_npc != h.npc {
                self.hero_npc = h.npc.clone();
                let (init_arch_id, starred_locked) =
                    resolve_initial_archetype_for_hero(db, &self.midway_prefs, &h.npc);
                self.selected_archetype_id = init_arch_id;
                self.archetype_manually_pinned = starred_locked;
                self.manual_archetype_locked = starred_locked;
                self.clear_souvenir_state();
                self.round_confirmed = false;
                self.rubick_stage1_seen = false;
                self.held_visitor_items.clear();
                self.shifty_armed_round = None;
                self.tracked_augs.clear();
                self.pending_socket_picker_aug = None;
                self.latched_socket_picker = None;
                self.latched_reward = None;
                self.estimated_used_sockets.clear();
                self.prev_gsi_bag.clear();
                self.temp_shard_until_round = None;
                self.temp_scepter_until_round = None;
                self.rubick_dialog_seen_round = None;
                self.rubick_tome_seen_in_bag = false;
                self.rubick_scroll_seen_in_bag = false;
                self.expanded_items.clear();
                self.expanded_kit_idx = None;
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
        self.round_confirmed = true;
        self.round_manually_pinned = true;
        self.recompute(db, now_ms);
    }

    /// Apply OCR-detected round from the top-bar stage sign.
    /// Respects a manual user round override until a strictly newer (larger) round is detected.
    /// When the round regresses back to R1 from a higher round (`prev_round > 1`), clears match-scoped
    /// souvenirs so back-to-back games on the same hero never carry over previous-match souvenirs.
    pub fn apply_detected_round(&mut self, db: &MidwayDb, detected: i32, now_ms: u64) {
        self.round_confirmed = true;
        let prev_round = self.round;
        let clamped = detected.clamp(1, 15);
        if clamped == self.round {
            return;
        }
        if !self.round_manually_pinned || clamped > self.round {
            self.round = clamped;
            self.round_manually_pinned = false;
            if clamped == 1 && prev_round > 1 {
                self.clear_souvenir_state();
                if self.selected_archetype_id.starts_with("neutral:") {
                    let (init_arch_id, starred_locked) =
                        resolve_initial_archetype_for_hero(db, &self.midway_prefs, &self.hero_npc);
                    self.selected_archetype_id = init_arch_id;
                    self.archetype_manually_pinned = starred_locked;
                    self.manual_archetype_locked = starred_locked;
                }
            }
            self.recompute(db, now_ms);
        }
    }

    /// Record a socketed augment on `item_id` so subsequent socket availability checks account for used slots.
    pub fn record_socket_used(&mut self, db: &MidwayDb, item_id: &str) {
        let canonical = db.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);
        if let Some(entry) = self
            .estimated_used_sockets
            .iter_mut()
            .find(|(k, _)| k == canonical)
        {
            entry.1 = entry.1.saturating_add(1);
        } else {
            self.estimated_used_sockets.push((canonical.to_string(), 1));
        }
        self.recompute(db, 0);
    }

    /// Record an observed owned/socketed augment (or Eldritch curse) for runtime visitor & stack checks.
    pub fn record_owned_aug(&mut self, db: &MidwayDb, aug: OwnAug) {
        if aug.id.is_empty() {
            return;
        }
        if let Some(ref on_item) = aug.on {
            let canonical = db.item(on_item).map(|i| i.id.as_str()).unwrap_or(on_item.as_str());
            if let Some(entry) = self
                .estimated_used_sockets
                .iter_mut()
                .find(|(k, _)| k == canonical)
            {
                entry.1 = entry.1.saturating_add(1);
            } else {
                self.estimated_used_sockets.push((canonical.to_string(), 1));
            }
        }
        self.tracked_augs.push(aug);
        self.recompute(db, 0);
    }

    /// Derive `(key, stack_count)` pairs from `tracked_augs` covering BOTH Valve's skill target IDs
    /// (`m_flWeightBonusPerAffix`) and exact affix short IDs (for `affix_stack_decay`).
    /// Synchronizes against live `effective_bag_with_held` so augments attached to sold/removed items
    /// are no longer counted monotonically forever!
    pub fn owned_skill_stacks(&self, db: &MidwayDb) -> Vec<(String, u32)> {
        let active_bag = self.effective_bag_with_held();
        let active_set: HashSet<&str> = active_bag.iter().map(|s| s.as_str()).collect();
        let mut counts: HashMap<String, u32> = HashMap::new();
        for aug in &self.tracked_augs {
            if crate::core::midway::data::is_eldritch_curse_affix_id(&aug.id) {
                continue;
            }
            if let Some(ref host_id) = aug.on {
                if !active_set.is_empty()
                    && !active_set.contains(host_id.as_str())
                    && !active_bag.iter().any(|b| db.is_component_of(host_id, b))
                {
                    continue;
                }
            }
            if let Some(af) = db.affix(&aug.id) {
                *counts.entry(af.short.clone()).or_insert(0) += 1;
                let tgt = af.target.trim();
                if !tgt.is_empty() && !matches!(af.pool.as_str(), "Item" | "Eldritch" | "EventNPC") {
                    *counts.entry(tgt.to_string()).or_insert(0) += 1;
                }
            } else {
                let short = aug.id.trim_start_matches("item_dark_carnival_affix_");
                if !short.is_empty() {
                    *counts.entry(short.to_string()).or_insert(0) += 1;
                }
            }
        }
        let mut out: Vec<(String, u32)> = counts.into_iter().collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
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
        self.round_confirmed = false;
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
        self.tracked_augs.clear();
        self.pending_socket_picker_aug = None;
        self.latched_socket_picker = None;
        self.latched_reward = None;
        self.souvenirs.clear();
        self.last_visual_souvenirs = None;
        self.last_hud_visual_souvenirs = None;
        self.souvenirs_visual_synced_round = None;
        self.visual_excluded_souvenirs.clear();
        self.last_match_id = None;
        self.expanded_items.clear();
        self.forced_variants.clear();
        let (init_arch_id, starred_locked) =
            resolve_initial_archetype_for_hero(db, &self.midway_prefs, &self.hero_npc);
        self.archetype_manually_pinned = starred_locked;
        self.manual_archetype_locked = starred_locked;
        self.opening_auto_switched = false;
        self.rubick_stage1_seen = false;
        self.held_visitor_items.clear();
        self.shifty_armed_round = None;
        self.prev_gsi_bag.clear();
        self.prev_gsi_gold = 600;
        self.prev_gsi_has_shard = false;
        self.prev_gsi_has_scepter = false;
        self.temp_shard_until_round = None;
        self.temp_scepter_until_round = None;
        self.rubick_dialog_seen_round = None;
        self.rubick_tome_seen_in_bag = false;
        self.rubick_scroll_seen_in_bag = false;
        self.switch_hint = None;
        self.dismissed_switch_hints.clear();
        self.selected_archetype_id = init_arch_id;
        self.lives = None;
        self.hero_confirmed = false;
        self.hero_pick_recs.clear();
        self.hero_pick_available_pool.clear();
        self.manual_hero_preview = false;
        self.in_combat = false;
        self.combat_debounce.force_safe();
        self.skill_hint = None;
        self.last_mom_game = None;
        self.skill_gift = 0;
        self.last_hud_plus_buttons.clear();
        self.hud_plus_miss_streak = 0;
        self.hud_skill_tracker.reset();
        self.session_last_life_price = None;
        self.reward = None;
        self.unread_since_ms = None;
        self.last_mom_analysis = None;
        self.shop_stability = StabilityState::Idle;
        self.recompute(db, now_ms);
    }

    /// Record an item temporarily held by a 2-round custody visitor (Shifty / AugmentSmith).
    /// Auto-expires after `taken_round + 2` or as soon as the item returns to the player's bag.
    pub fn record_visitor_held_item(&mut self, db: &MidwayDb, item_id: &str, taken_round: i32) {
        let canonical = db.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);
        let item_zh = db
            .item(canonical)
            .map(|i| i.zh.clone())
            .unwrap_or_else(|| canonical.to_string());
        if let Some(existing) = self
            .held_visitor_items
            .iter_mut()
            .find(|h| h.item_id == canonical)
        {
            existing.taken_round = taken_round;
            existing.expire_round = taken_round + 2;
        } else {
            self.held_visitor_items.push(HeldVisitorItem {
                item_id: canonical.to_string(),
                item_zh,
                taken_round,
                expire_round: taken_round + 2,
            });
        }
    }

    /// Auto-clear visitor-held items once returned into `self.bag` or expired past `expire_round`.
    pub fn reconcile_held_visitor_items(&mut self) {
        let bag = &self.bag;
        let round = self.round;
        let round_confirmed = self.round_confirmed;
        self.held_visitor_items.retain(|h| {
            let returned = bag.iter().any(|b| b == &h.item_id);
            let expired = round_confirmed && round > h.expire_round;
            !returned && !expired
        });
    }

    /// Localized player-facing notice for visitor item custody (zero round tags).
    pub fn held_visitor_notice(&self, lang: crate::core::i18n::Language) -> Option<String> {
        if self.held_visitor_items.is_empty() {
            return None;
        }
        let prefix = crate::core::i18n::tr(lang, crate::core::i18n::UiKey::VisitorHeldPrefix);
        let sep = match lang {
            crate::core::i18n::Language::ZhCn
            | crate::core::i18n::Language::ZhTw
            | crate::core::i18n::Language::JaJp => "、",
            _ => ", ",
        };
        let names: Vec<String> = self
            .held_visitor_items
            .iter()
            .map(|h| crate::core::i18n::item_name(lang, &h.item_id, &h.item_zh, &h.item_id))
            .collect();
        Some(format!("{prefix} · {}", names.join(sep)))
    }

    /// Pure player-facing Chinese notice for visitor item custody (strictly `访客寄存 · {item_zh}`, zero round tags).
    pub fn held_visitor_notice_zh(&self) -> Option<String> {
        self.held_visitor_notice(crate::core::i18n::Language::ZhCn)
    }

    /// Combined bag for shop recommendation / craft-tree ownership checks:
    /// includes real GSI bag plus temporarily visitor-held items so the shop never re-recommends
    /// buying a held item or its components while Shifty is holding it.
    pub fn effective_bag_with_held(&self) -> Vec<String> {
        let mut out = self.bag.clone();
        for h in &self.held_visitor_items {
            if !out.iter().any(|b| b == &h.item_id) {
                out.push(h.item_id.clone());
            }
        }
        out
    }

    /// True while Rubick's temporary Aghanim's Shard (Scroll of Aghanim, exactly 3 rounds: `r, r+1, r+2`) is active.
    pub fn is_temp_shard_active(&self) -> bool {
        self.has_shard
            && self
                .temp_shard_until_round
                .is_some_and(|until| !self.round_confirmed || self.round < until)
    }

    /// True while Rubick's temporary Aghanim's Scepter (Tome of Aghanim, exactly 3 rounds: `r, r+1, r+2`) is active
    /// and the player does not hold a permanent `item_ultimate_scepter`.
    pub fn is_temp_scepter_active(&self) -> bool {
        self.has_scepter
            && !self.bag.iter().any(|b| b == "item_ultimate_scepter")
            && self
                .temp_scepter_until_round
                .is_some_and(|until| !self.round_confirmed || self.round < until)
    }

    /// Permanent Shard ownership for shop gating: Rubick's temporary Shard NEVER blocks permanent Shard buys.
    pub fn has_permanent_shard(&self) -> bool {
        self.has_shard && !self.is_temp_shard_active()
    }

    /// Permanent Scepter ownership for shop gating: Rubick's temporary Scepter NEVER blocks permanent Scepter buys.
    pub fn has_permanent_scepter(&self) -> bool {
        (self.has_scepter && !self.is_temp_scepter_active())
            || self.bag.iter().any(|b| b == "item_ultimate_scepter")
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
        self.gsi_ever_seen = true;
        if let Some(ref mid) = snap.match_id {
            if !mid.is_empty() {
                if self
                    .last_match_id
                    .as_deref()
                    .is_some_and(|prev| prev != mid.as_str())
                {
                    self.clear_souvenir_state();
                    self.round = 1;
                    self.round_confirmed = false;
                    self.round_manually_pinned = false;
                    if self.selected_archetype_id.starts_with("neutral:") {
                        let (init_arch_id, starred_locked) = resolve_initial_archetype_for_hero(
                            db,
                            &self.midway_prefs,
                            &self.hero_npc,
                        );
                        self.selected_archetype_id = init_arch_id;
                        self.archetype_manually_pinned = starred_locked;
                        self.manual_archetype_locked = starred_locked;
                    }
                }
                self.last_match_id = Some(mid.clone());
            }
        }
        if let Some(ref hero_npc) = snap.my_hero_npc {
            if let Some(h) = db.hero(hero_npc) {
                self.hero_confirmed = true;
                if self.hero_npc != h.npc {
                    self.hero_npc = h.npc.clone();
                    let (init_arch_id, starred_locked) =
                        resolve_initial_archetype_for_hero(db, &self.midway_prefs, &h.npc);
                    self.selected_archetype_id = init_arch_id;
                    self.archetype_manually_pinned = starred_locked;
                    self.manual_archetype_locked = starred_locked;
                    self.clear_souvenir_state();
                    self.round_confirmed = false;
                    self.rubick_stage1_seen = false;
                    self.expanded_items.clear();
                    self.expanded_kit_idx = None;
                }
            }
        }
        // Strict live_match_active invariant: ONLY `GamePhase::InGame` (PRE_GAME / GAME_IN_PROGRESS)
        // displays real gold & craft-cost diffs. Idle / HeroSelection / StrategyTime / PostGame
        // MUST stay `live_match_active == false` so default starting 600g never leaks into hero pick!
        if snap.phase == GamePhase::InGame {
            let prev_bag = std::mem::take(&mut self.prev_gsi_bag);
            let prev_gold = self.prev_gsi_gold;
            let prev_had_shard = self.prev_gsi_has_shard;
            let prev_had_scepter = self.prev_gsi_has_scepter;

            self.live_match_active = true;
            if let Some(g) = snap.gold {
                self.gold = g;
            }
            self.bag = snap
                .items
                .iter()
                .map(|raw| db.canonical_item_id(raw).to_string())
                .collect();
            self.item_slots = snap.mom_game.item_slots.clone();
            for slot in &mut self.item_slots {
                if let Some(raw) = slot.as_deref() {
                    let canon = db.canonical_item_id(raw);
                    if canon != raw {
                        *slot = Some(canon.to_string());
                    }
                }
            }
            let has_tome_now = has_tome_of_aghanim_in_bag(&self.bag, &self.item_slots);
            let has_scroll_now = has_scroll_of_aghanim_in_bag(&self.bag, &self.item_slots);
            if has_tome_now {
                self.rubick_stage1_seen = true;
                self.rubick_tome_seen_in_bag = true;
            }
            if has_scroll_now {
                self.rubick_scroll_seen_in_bag = true;
            }

            let shop_open = self
                .last_mom_analysis
                .as_ref()
                .is_some_and(|a| a.shop.open);

            // Track attached augments & Eldritch curses when a newly bought shop part enters GSI bag.
            // Match strictly by exact gold delta (`prev_gold - self.gold`) so a clean part bought from
            // one column NEVER gets misattributed an Eldritch curse from a same-named part in another column!
            if shop_open && self.gold < prev_gold {
                if let Some(ref analysis) = self.last_mom_analysis {
                    let gold_spent = prev_gold.saturating_sub(self.gold);
                    let newly_added: Vec<&String> = self
                        .bag
                        .iter()
                        .filter(|cur| !prev_bag.iter().any(|old| old == *cur))
                        .collect();
                    for added_id in newly_added {
                        let candidates: Vec<&crate::core::midway::mom::read::Part> = analysis
                            .shop
                            .cols
                            .iter()
                            .flat_map(|col| col.parts.iter())
                            .filter(|p| p.id == *added_id && !p.owned)
                            .collect();
                        if candidates.is_empty() {
                            continue;
                        }
                        // Narrow to exact price-matching candidates (within ±20g) when gold delta is known.
                        let price_matched: Vec<&crate::core::midway::mom::read::Part> =
                            if gold_spent > 0 {
                                let exact: Vec<_> = candidates
                                    .iter()
                                    .copied()
                                    .filter(|p| p.price > 0 && (p.price - gold_spent).abs() <= 20)
                                    .collect();
                                if !exact.is_empty() {
                                    exact
                                } else {
                                    candidates
                                }
                            } else {
                                candidates
                            };
                        // If multiple columns still tie on the same item+price, only record curse/augment
                        // when every tied candidate agrees (zero cross-column false curse attribution!).
                        let part = price_matched[0];
                        let all_agree_aug = price_matched.iter().all(|p| p.aug == part.aug);
                        let all_agree_eldritch = price_matched
                            .iter()
                            .all(|p| p.eldritch.is_some() == part.eldritch.is_some());
                        if all_agree_aug {
                            if let Some(ref a) = part.aug {
                                self.tracked_augs.push(OwnAug {
                                    id: a.id.clone(),
                                    tier: a.tier,
                                    on: Some(added_id.clone()),
                                });
                                if a.pen.is_some() {
                                    self.tracked_augs.push(OwnAug {
                                        id: "item_dark_carnival_affix_eldritch_attached".into(),
                                        tier: 1,
                                        on: Some(added_id.clone()),
                                    });
                                }
                                if let Some(entry) = self
                                    .estimated_used_sockets
                                    .iter_mut()
                                    .find(|(k, _)| k == added_id)
                                {
                                    entry.1 = entry.1.saturating_add(1);
                                } else {
                                    self.estimated_used_sockets.push((added_id.clone(), 1));
                                }
                            }
                        }
                        if part.aug.is_none() && all_agree_eldritch && part.eldritch.is_some() {
                            self.tracked_augs.push(OwnAug {
                                id: "item_dark_carnival_affix_eldritch_curse".into(),
                                tier: 1,
                                on: Some(added_id.clone()),
                            });
                        }
                    }
                }
            }

            // Synchronize `tracked_augs` on bag removals/upgrades:
            // - If a removed component was upgraded into a newly added higher-tier item, migrate its `on` host.
            // - If a removed item was genuinely sold/scrapped (not held by Shifty and not upgraded),
            //   prune its attached augments so `owned_skill_stacks` reflects the real live inventory!
            if !prev_bag.is_empty() && self.bag != prev_bag {
                let held_ids: HashSet<&str> = self
                    .held_visitor_items
                    .iter()
                    .map(|h| h.item_id.as_str())
                    .collect();
                let newly_added_ids: Vec<&String> = self
                    .bag
                    .iter()
                    .filter(|cur| !prev_bag.iter().any(|old| old == *cur))
                    .collect();
                for old_id in &prev_bag {
                    let still_in_bag = self.bag.iter().any(|cur| cur == old_id);
                    if still_in_bag || held_ids.contains(old_id.as_str()) {
                        continue;
                    }
                    if let Some(upgraded_to) = newly_added_ids
                        .iter()
                        .find(|new_id| db.is_component_of(old_id, new_id))
                    {
                        for aug in &mut self.tracked_augs {
                            if aug.on.as_deref() == Some(old_id.as_str()) {
                                aug.on = Some((*upgraded_to).clone());
                            }
                        }
                    } else {
                        self.tracked_augs
                            .retain(|aug| aug.on.as_deref() != Some(old_id.as_str()));
                        self.estimated_used_sockets
                            .retain(|(k, _)| k != old_id);
                    }
                }
            }

            // Detect 2-round item-custody handover (Shifty / AugmentSmith): while armed in the same round,
            // a socketed finished item disappears from bag without a gold gain (not scrapped/sold)
            // and without crafting a new finished item.
            if let Some(armed_r) = self.shifty_armed_round {
                if !shop_open && (self.round - armed_r).abs() <= 1 && self.gold <= prev_gold {
                    let removed: Vec<&String> = prev_bag
                        .iter()
                        .filter(|old_id| {
                            !self.bag.iter().any(|cur| cur == *old_id)
                                && db.item(old_id).is_some_and(|it| it.sockets > 0 && it.cost >= 1000)
                        })
                        .collect();
                    let added_finished = self.bag.iter().any(|cur| {
                        !prev_bag.iter().any(|old| old == cur)
                            && db.item(cur).is_some_and(|it| it.sockets > 0)
                    });
                    if removed.len() == 1 && !added_finished {
                        let taken_id = removed[0].clone();
                        let r = self.round;
                        self.record_visitor_held_item(db, &taken_id, r);
                        self.shifty_armed_round = None;
                    }
                } else if self.round > armed_r + 1 {
                    self.shifty_armed_round = None;
                }
            }

            // Detect Rubick temporary Aghanim's Shard (Scroll of Aghanim consumed -> 3 stages)
            let prev_had_scroll = prev_bag
                .iter()
                .any(|id| id == "item_dark_carnival_scroll_of_aghanim");
            let recent_rubick = self
                .rubick_dialog_seen_round
                .is_some_and(|r| (self.round - r).abs() <= 1);
            if snap.has_shard && !prev_had_shard {
                if (prev_had_scroll && !has_scroll_now)
                    || (!shop_open && (self.rubick_scroll_seen_in_bag || recent_rubick))
                {
                    self.temp_shard_until_round = Some(self.round + 3);
                    self.rubick_scroll_seen_in_bag = false;
                }
            } else if !snap.has_shard {
                self.temp_shard_until_round = None;
            } else if self.temp_shard_until_round.is_some() {
                // P1-2: If the player buys a permanent Aghanim's Shard while Rubick's temp Shard
                // is active (either briefly visible in bag as `item_aghanims_shard` or consumed in
                // shop for ~1400g with unchanged bag), immediately clear the temporary marker.
                let gold_spent = self.prev_gsi_gold - snap.gold.unwrap_or(self.prev_gsi_gold);
                let bought_perm_shard = self.bag.iter().any(|b| b == "item_aghanims_shard")
                    || (shop_open
                        && (1300..=1500).contains(&gold_spent)
                        && self.bag == prev_bag);
                if bought_perm_shard {
                    self.temp_shard_until_round = None;
                }
            }

            // Detect Rubick temporary Aghanim's Scepter (Tome of Aghanim consumed -> 3 stages)
            let prev_had_tome = prev_bag
                .iter()
                .any(|id| id == "item_dark_carnival_tome_of_aghanim");
            let owns_perm_scepter = self.bag.iter().any(|id| id == "item_ultimate_scepter");
            if snap.has_scepter && !prev_had_scepter && !owns_perm_scepter {
                if (prev_had_tome && !has_tome_now)
                    || (!shop_open && (self.rubick_tome_seen_in_bag || recent_rubick))
                {
                    self.temp_scepter_until_round = Some(self.round + 3);
                }
            } else if !snap.has_scepter || owns_perm_scepter {
                self.temp_scepter_until_round = None;
            }

            self.reconcile_held_visitor_items();
            self.prev_gsi_bag = self.bag.clone();
            self.prev_gsi_gold = self.gold;
            self.prev_gsi_has_shard = snap.has_shard;
            self.prev_gsi_has_scepter = snap.has_scepter;
        } else {
            self.live_match_active = false;
            if matches!(
                snap.phase,
                GamePhase::Idle | GamePhase::HeroSelection | GamePhase::PostGame
            ) {
                self.bag.clear();
                self.item_slots = Default::default();
                self.round_confirmed = false;
                self.rubick_stage1_seen = false;
                self.held_visitor_items.clear();
                self.shifty_armed_round = None;
                self.tracked_augs.clear();
                self.pending_socket_picker_aug = None;
                self.latched_socket_picker = None;
                self.latched_reward = None;
                self.estimated_used_sockets.clear();
                self.prev_gsi_bag.clear();
                self.temp_shard_until_round = None;
                self.temp_scepter_until_round = None;
                self.rubick_dialog_seen_round = None;
                self.rubick_tome_seen_in_bag = false;
                self.rubick_scroll_seen_in_bag = false;
                self.clear_souvenir_state();
                if self.selected_archetype_id.starts_with("neutral:")
                    || self.selected_archetype_id.ends_with("_aghanim")
                {
                    let (init_arch_id, starred_locked) =
                        resolve_initial_archetype_for_hero(db, &self.midway_prefs, &self.hero_npc);
                    self.selected_archetype_id = init_arch_id;
                    self.archetype_manually_pinned = starred_locked;
                    self.manual_archetype_locked = starred_locked;
                }
            }
        }
        self.has_shard = snap.has_shard;
        self.has_scepter = snap.has_scepter;

        // Merge any souvenirs reported in GSI permanent_buffs only during active gameplay phases,
        // respecting authoritative shop/HUD visual reconciliation.
        if !matches!(
            snap.phase,
            GamePhase::Idle | GamePhase::HeroSelection | GamePhase::PostGame
        ) {
            for s in &snap.mom_game.souvs {
                if self.visual_excluded_souvenirs.contains(s) {
                    continue;
                }
                if self.souvenirs_visual_synced_round == Some(self.round) {
                    continue;
                }
                if !self.souvenirs.contains(s) {
                    self.souvenirs.push(s.clone());
                }
            }
        }

        // Only show Window 2 `推荐英雄` during HeroSelection BEFORE the local player locks a hero.
        // The instant GSI reports `my_hero_npc.is_some()` (locked hero) or phase leaves HeroSelection,
        // immediately clear `hero_pick_recs` so the full panel is dedicated to the locked hero's build.
        if snap.phase == GamePhase::HeroSelection && snap.my_hero_npc.is_none() {
            self.hero_confirmed = false;
            if prev_phase != GamePhase::HeroSelection {
                self.manual_hero_preview = false;
            }
            self.hero_pick_recs = recommend_hero_picks_with_ids(
                db,
                &self.teammates,
                &self.hero_pick_available_pool,
                &hero_id_of,
            );
            self.combat_debounce.force_safe();
            self.in_combat = false;
            self.skill_hint = None;
            self.last_mom_game = None;
            self.last_hud_plus_buttons.clear();
            self.hud_plus_miss_streak = 0;
        } else {
            if matches!(snap.phase, GamePhase::Idle | GamePhase::PostGame)
                && snap.my_hero_npc.is_none()
            {
                self.hero_confirmed = false;
            }
            self.hero_pick_recs.clear();
            self.hero_pick_available_pool.clear();
            self.manual_hero_preview = false;
            if !snap.is_game_in_progress() {
                self.combat_debounce.force_safe();
                self.in_combat = false;
            }
            // Strict InGame (incl. PRE_GAME intro stage `介绍 1:29`) + Midway mode + valid 31-hero gate:
            // - Real Valve Dota 2 GSI omits `hero.ability_points` (`None`), so only explicit `Some(<= 0)`
            //   short-circuits here; when `None`, `recommend_skill_up_gsi_for_arch_with_gift` -> `advise::skills`
            //   derives `free = (level - spent - attr + skill_gift).max(0)` and returns `None` when `free == 0`.
            // - StrategyTime / HeroSelection / Idle / PostGame / unpicked / placeholder hero MUST yield None!
            let valid_midway_hero = snap
                .my_hero_npc
                .as_deref()
                .is_some_and(|npc| db.hero(npc).is_some());
            let gsi_allows_skill_points = snap.mom_game.ability_points.is_none_or(|ap| ap > 0);
            if snap.phase == GamePhase::InGame
                && snap.is_dark_carnival()
                && valid_midway_hero
                && snap.mom_game.level >= 1
                && !snap.mom_game.skills.is_empty()
            {
                let arch_order = db.arch_skill_order(&self.hero_npc, &self.selected_archetype_id);
                if snap.mom_game.alive {
                    let g = compute_skill_gift(embedded_mom_data_zh(), &snap.mom_game, arch_order);
                    if g > self.skill_gift {
                        self.skill_gift = g;
                    }
                }
                self.last_mom_game = Some(snap.mom_game.clone());
                if gsi_allows_skill_points {
                    let prio = self.active_custom_skill_prio(db);
                    self.skill_hint = recommend_skill_up_gsi_for_arch_with_live_plus_and_prio(
                        embedded_mom_data_zh(),
                        &snap.mom_game,
                        &self.souvenirs,
                        arch_order,
                        self.skill_gift,
                        &[],
                        1920,
                        1080,
                        &prio,
                    );
                } else {
                    self.skill_hint = None;
                }
            } else {
                self.skill_hint = None;
                self.last_mom_game = None;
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
        dst.perm_scepter = self.has_permanent_scepter();
        dst.perm_shard = self.has_permanent_shard();
        dst.souvs = self.souvenirs.clone();
        dst.augs = self.tracked_augs.clone();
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
        // Defense-in-depth lobby gate: when Valve GSI explicitly reports Idle (main menu lobby)
        // or PostGame, suppress all pregame/in-game modal & HUD overlays (0 false triggers in lobby).
        if self.gsi_ever_seen && matches!(self.phase, GamePhase::Idle | GamePhase::PostGame) {
            analysis.hero_pick_scan = None;
            analysis.perk_modal_scan = None;
            analysis.socket_picker_scan = None;
            analysis.visitor_item_picker_scan = None;
            analysis.reward = None;
            analysis.hud_plus_buttons.clear();
        }
        let skill_hud_blocked = !self.live_match_active
            || analysis.shop.open
            || analysis.reward.is_some()
            || analysis.hero_pick_scan.is_some()
            || analysis.perk_modal_scan.is_some()
            || analysis.socket_picker_scan.is_some()
            || analysis.visitor_item_picker_scan.is_some();
        if !skill_hud_blocked && self.skill_hint.is_none() && !analysis.hud_plus_buttons.is_empty()
        {
            if let Some(ref game) = self.last_mom_game {
                let prio = self.active_custom_skill_prio(db);
                self.skill_hint = recommend_skill_up_gsi_for_arch_with_live_plus_and_prio(
                    embedded_mom_data_zh(),
                    game,
                    &self.souvenirs,
                    db.arch_skill_order(&self.hero_npc, &self.selected_archetype_id),
                    self.skill_gift,
                    &analysis.hud_plus_buttons,
                    1920,
                    1080,
                    &prio,
                );
            }
        }
        // Stage 2C: Remember live shop life price across frames & fallback to last-seen (or D6 800g)
        // when the shop is open, not at max lives, and single-frame OCR missed the life price.
        if analysis.shop.open && !analysis.shop.life_max {
            if let Some(lp) = analysis.shop.life.filter(|&p| p > 0) {
                self.session_last_life_price = Some(lp);
            } else if analysis.shop.life.is_none() {
                analysis.shop.life = Some(
                    self.session_last_life_price
                        .unwrap_or(shop_d6_ev::DIFF6_DEFAULT_LIFE_PRICE),
                );
            }
        }
        if skill_hud_blocked || self.skill_hint.is_none() {
            self.last_hud_plus_buttons.clear();
            self.hud_plus_miss_streak = 0;
            self.hud_skill_tracker.reset();
            analysis.hud_plus_buttons.clear();
        } else if !analysis.hud_plus_buttons.is_empty() {
            self.last_hud_plus_buttons = analysis.hud_plus_buttons.clone();
            self.hud_plus_miss_streak = 0;
        } else if analysis.has_live_frame {
            self.hud_plus_miss_streak = self.hud_plus_miss_streak.saturating_add(1);
            if self.hud_plus_miss_streak < hud_skill_snap::HudSkillPlusTracker::VANISH_FRAMES
                && !self.last_hud_plus_buttons.is_empty()
            {
                analysis.hud_plus_buttons = self.last_hud_plus_buttons.clone();
            } else {
                self.last_hud_plus_buttons.clear();
                self.hud_skill_tracker.reset();
            }
        }
        if let Some((r, _)) = analysis.round {
            self.apply_detected_round(db, r, now_ms);
            self.reconcile_held_visitor_items();
        }
        let mut resolved_bar_sockets: Vec<(String, u8, u8)> = Vec::new();
        let slots_ref = if self.item_slots.iter().any(|s| s.is_some()) {
            &self.item_slots
        } else {
            &analysis.item_slots
        };
        if slots_ref[..6].iter().any(|s| s.is_some())
            && analysis.bar_slot_dots.iter().any(|&(u, e)| u > 0 || e > 0)
        {
            for i in 0..6 {
                if let Some(ref iid) = slots_ref[i] {
                    let (u, e) = analysis.bar_slot_dots[i];
                    resolved_bar_sockets.push((iid.clone(), u, e));
                }
            }
        } else if !analysis.bar_item_sockets.is_empty() {
            resolved_bar_sockets = analysis.bar_item_sockets.clone();
        }
        if !resolved_bar_sockets.is_empty() {
            self.bar_item_sockets = resolved_bar_sockets;
            let mut bar_used_totals: HashMap<String, u8> = HashMap::new();
            for (iid, used, _empty) in &self.bar_item_sockets {
                let entry = bar_used_totals.entry(iid.clone()).or_insert(0);
                *entry = entry.saturating_add(*used);
                if let Some(e) = self.estimated_used_sockets.iter_mut().find(|(k, _)| k == iid) {
                    e.1 = *used as i32;
                } else if *used > 0 {
                    self.estimated_used_sockets.push((iid.clone(), *used as i32));
                }
            }
            // Ground-truth visual calibration: any main-bar item with 0 filled sockets (and not also
            // held in backpack slots 6..9) CANNOT carry any socketed augments or Eldritch curses!
            let backpack_items: HashSet<&str> = slots_ref[6..9]
                .iter()
                .filter_map(|s| s.as_deref())
                .collect();
            for (iid, &total_used) in &bar_used_totals {
                if total_used == 0 && !backpack_items.contains(iid.as_str()) {
                    self.tracked_augs
                        .retain(|a| a.on.as_deref() != Some(iid.as_str()));
                }
            }
            let total_bar_used: u32 = bar_used_totals.values().map(|&u| u as u32).sum();
            if total_bar_used == 0 && backpack_items.is_empty() {
                // Entire live inventory has 0 filled sockets -> zero augments & zero curses!
                self.tracked_augs.clear();
            }
        }
        // Sync real visual filled socket counts, calibrate curses/tiers, & track socketed augments from 3×3 modal
        if let Some(ref sp) = analysis.socket_picker_scan {
            let slots_ref = if self.item_slots.iter().any(|s| s.is_some()) {
                &self.item_slots
            } else {
                &analysis.item_slots
            };
            // Calibrate `tracked_augs` curses directly against real 3×3 visual socket scan
            // (eliminates stale/cleansed Eldritch curses immediately on live visual proof).
            if let Some(ref detailed) = sp.detailed_gears {
                let mut visual_cursed_by_item: HashMap<String, usize> = HashMap::new();
                let mut visual_filled_by_item: HashMap<String, usize> = HashMap::new();
                for (i, slot) in slots_ref.iter().enumerate() {
                    if let Some(ref iid) = slot {
                        let filled_n = detailed[i].len();
                        let cursed_n = detailed[i].iter().filter(|g| g.is_cursed).count();
                        *visual_filled_by_item.entry(iid.clone()).or_insert(0) += filled_n;
                        *visual_cursed_by_item.entry(iid.clone()).or_insert(0) += cursed_n;
                    }
                }
                for (iid, &filled_n) in &visual_filled_by_item {
                    if filled_n == 0 {
                        self.tracked_augs
                            .retain(|a| a.on.as_deref() != Some(iid.as_str()));
                    } else if visual_cursed_by_item.get(iid).copied().unwrap_or(0) == 0 {
                        self.tracked_augs.retain(|a| {
                            !(a.on.as_deref() == Some(iid.as_str())
                                && crate::core::midway::data::is_eldritch_curse_affix_id(&a.id))
                        });
                    }
                }
                let total_visual_cursed: usize = visual_cursed_by_item.values().sum();
                if total_visual_cursed == 0 && !visual_filled_by_item.is_empty() {
                    self.tracked_augs
                        .retain(|a| !crate::core::midway::data::is_eldritch_curse_affix_id(&a.id));
                }
            }
            if sp.mode == crate::core::midway::pregame::SocketPickerMode::Apply
                && !sp.affix_id.is_empty()
            {
                let is_new_picker = self
                    .pending_socket_picker_aug
                    .as_ref()
                    .is_none_or(|(prev_id, _)| prev_id != &sp.affix_id);
                if let Some(ref gears) = sp.slot_gears {
                    let mut counts_by_item: HashMap<String, u8> = HashMap::new();
                    for (i, slot) in slots_ref.iter().enumerate() {
                        if let Some(ref iid) = slot {
                            let entry = counts_by_item.entry(iid.clone()).or_insert(0);
                            *entry = entry.saturating_add(gears[i].filled);
                        }
                    }
                    if is_new_picker {
                        self.pending_socket_picker_baseline = counts_by_item.clone();
                        self.pending_socket_picker_host = None;
                    } else {
                        for (iid, &filled) in &counts_by_item {
                            let base = self
                                .pending_socket_picker_baseline
                                .get(iid)
                                .copied()
                                .unwrap_or(0);
                            if filled > base {
                                self.pending_socket_picker_host = Some(iid.clone());
                                break;
                            }
                        }
                    }
                    for (iid, filled) in counts_by_item {
                        if filled > 0 {
                            let f_i32 = filled as i32;
                            if let Some(e) = self
                                .estimated_used_sockets
                                .iter_mut()
                                .find(|(k, _)| k == &iid)
                            {
                                e.1 = e.1.max(f_i32);
                            } else {
                                self.estimated_used_sockets.push((iid, f_i32));
                            }
                        }
                    }
                } else if is_new_picker {
                    self.pending_socket_picker_baseline.clear();
                    self.pending_socket_picker_host = None;
                }
                self.pending_socket_picker_aug = Some((sp.affix_id.clone(), sp.tier as usize));
            } else if sp.mode == crate::core::midway::pregame::SocketPickerMode::Cleanse {
                // Record active Cleanse modal so closing it clears one Eldritch curse if used.
                self.pending_socket_picker_aug = Some(("__cleanse_tool__".to_string(), 0));
                self.pending_socket_picker_baseline.clear();
                self.pending_socket_picker_host = None;
            }
        } else if self
            .latched_socket_picker
            .as_ref()
            .is_none_or(|l| l.miss_streak >= 2)
        {
            if let Some((affix_id, tier)) = self.pending_socket_picker_aug.take() {
                if affix_id == "__cleanse_tool__" {
                    // Cleanse modal closed: remove one tracked Eldritch curse entry (further calibrated on next scan).
                    if let Some(pos) = self
                        .tracked_augs
                        .iter()
                        .position(|a| crate::core::midway::data::is_eldritch_curse_affix_id(&a.id))
                    {
                        self.tracked_augs.remove(pos);
                    }
                    self.pending_socket_picker_baseline.clear();
                    self.pending_socket_picker_host = None;
                } else {
                    // Modal just closed: bind `OwnAug.on` to the real host item whose filled socket count
                    // increased (comparing post-close `bar_item_sockets` or in-modal `slot_gears` delta
                    // against `pending_socket_picker_baseline`) so selling a transition item clears `owned_skill_stacks`!
                    let mut detected_host = self.pending_socket_picker_host.take();
                    if detected_host.is_none() && !self.bar_item_sockets.is_empty() {
                        let mut bar_counts: HashMap<&str, u8> = HashMap::new();
                        for (iid, used, _empty) in &self.bar_item_sockets {
                            let entry = bar_counts.entry(iid.as_str()).or_insert(0);
                            *entry = entry.saturating_add(*used);
                        }
                        for (iid, used) in bar_counts {
                            let base = self
                                .pending_socket_picker_baseline
                                .get(iid)
                                .copied()
                                .unwrap_or(0);
                            if used > base {
                                detected_host = Some(iid.to_string());
                                break;
                            }
                        }
                    }
                    self.pending_socket_picker_baseline.clear();
                    self.tracked_augs.push(OwnAug {
                        id: affix_id,
                        tier,
                        on: detected_host,
                    });
                }
            }
        }

        // Detect 2-round item-custody visitor (Shifty / AugmentSmith) & Rubick dialog sightings
        let saw_custody_visitor = analysis.reward.as_ref().is_some_and(|r| {
            is_shifty_visitor_name(&r.npc_en) || is_shifty_visitor_name(&r.npc_zh)
        }) || analysis
            .raw_reward
            .as_ref()
            .is_some_and(|r| is_shifty_visitor_name(&r.npc));
        if saw_custody_visitor {
            self.shifty_armed_round = Some(self.round);
        }
        let saw_any_rubick = analysis.reward.as_ref().is_some_and(|r| {
            is_rubick_visitor_name(&r.npc_en)
                || is_rubick_visitor_name(&r.npc_zh)
                || r.cards.iter().any(|c| {
                    c.id == "buy_item_dark_carnival_tome_of_aghanim"
                        || c.id == "buy_item_dark_carnival_scroll_of_aghanim"
                })
        }) || analysis
            .raw_reward
            .as_ref()
            .is_some_and(|r| is_rubick_visitor_name(&r.npc));
        if saw_any_rubick {
            self.rubick_dialog_seen_round = Some(self.round);
        }
        // Stage 1 Rubick detection:
        // - Primary: Rubick visitor with confirmed/frame stage <= 2 (prevents false trigger when
        //   launched mid-match at Stage 13 while round is still unconfirmed `None`).
        // - Rescue: Tome of Aghanim in bag (unconditional; only obtainable from Stage 1 Rubick).
        let stage1_round_ok =
            analysis.round.is_some_and(|(r, _)| r <= 2) || (self.round_confirmed && self.round <= 2);
        let rubick_visitor_stage1 = stage1_round_ok
            && (analysis.reward.as_ref().is_some_and(|r| {
                is_rubick_visitor_name(&r.npc_en)
                    || is_rubick_visitor_name(&r.npc_zh)
                    || r.cards.iter().any(|c| {
                        c.id == "buy_item_dark_carnival_tome_of_aghanim"
                            || c.id == "buy_item_dark_carnival_scroll_of_aghanim"
                    })
            }) || analysis
                .raw_reward
                .as_ref()
                .is_some_and(|r| is_rubick_visitor_name(&r.npc)));
        if rubick_visitor_stage1
            || has_tome_of_aghanim_in_bag(&self.bag, &analysis.item_slots)
            || has_tome_of_aghanim_in_bag(&self.bag, &self.item_slots)
        {
            self.rubick_stage1_seen = true;
        }
        if let Some(lv) = analysis.lives {
            self.lives = Some(lv);
        }
        let shop_souv_observable = analysis.shop.open
            && analysis.shop.unread == 0
            && analysis.reward.is_none()
            && analysis.socket_picker_scan.is_none()
            && analysis.visitor_item_picker_scan.is_none();
        let in_non_match_phase = self.gsi_ever_seen
            && matches!(
                self.phase,
                GamePhase::Idle | GamePhase::PostGame | GamePhase::HeroSelection
            );
        let hud_souv_observable = !analysis.shop.open
            && analysis.shop.unread == 0
            && analysis.reward.is_none()
            && analysis.socket_picker_scan.is_none()
            && analysis.visitor_item_picker_scan.is_none()
            && !in_non_match_phase;

        if shop_souv_observable {
            self.last_hud_visual_souvenirs = None;
            let mut cur_canon: Vec<String> = analysis.souvenirs.clone();
            cur_canon.sort();
            cur_canon.dedup();
            let two_frame_consistent = self
                .last_visual_souvenirs
                .as_ref()
                .is_some_and(|prev| prev == &cur_canon);
            self.last_visual_souvenirs = Some(cur_canon.clone());

            if two_frame_consistent {
                let cur_set: HashSet<&str> = cur_canon.iter().map(|s| s.as_str()).collect();
                for prev_id in &self.souvenirs {
                    if !cur_set.contains(prev_id.as_str()) {
                        self.visual_excluded_souvenirs.insert(prev_id.clone());
                    }
                }
                for id in &cur_canon {
                    self.visual_excluded_souvenirs.remove(id);
                }
                let mut deduped = Vec::with_capacity(analysis.souvenirs.len());
                for s in &analysis.souvenirs {
                    if !deduped.contains(s) {
                        deduped.push(s.clone());
                    }
                }
                self.souvenirs = deduped;
                self.souvenirs_visual_synced_round = Some(self.round);
            } else {
                for s in &analysis.souvenirs_high_conf {
                    if !self.souvenirs.contains(s) {
                        self.visual_excluded_souvenirs.remove(s);
                        self.souvenirs.push(s.clone());
                    }
                }
            }
        } else {
            self.last_visual_souvenirs = None;
            let filtered_high_conf: Vec<String> = analysis
                .souvenirs_high_conf
                .iter()
                .filter(|s| !self.visual_excluded_souvenirs.contains(s.as_str()))
                .cloned()
                .collect();
            if hud_souv_observable && !filtered_high_conf.is_empty() {
                let mut cur_canon: Vec<String> = filtered_high_conf.clone();
                cur_canon.sort();
                cur_canon.dedup();
                let two_frame_consistent = self
                    .last_hud_visual_souvenirs
                    .as_ref()
                    .is_some_and(|prev| prev == &cur_canon);
                self.last_hud_visual_souvenirs = Some(cur_canon.clone());

                if two_frame_consistent {
                    let cur_set: HashSet<&str> = cur_canon.iter().map(|s| s.as_str()).collect();
                    for prev_id in &self.souvenirs {
                        if !cur_set.contains(prev_id.as_str()) {
                            self.visual_excluded_souvenirs.insert(prev_id.clone());
                        }
                    }
                    let mut deduped = Vec::with_capacity(filtered_high_conf.len());
                    for s in &filtered_high_conf {
                        if !deduped.contains(s) {
                            deduped.push(s.clone());
                        }
                    }
                    self.souvenirs = deduped;
                    self.souvenirs_visual_synced_round = Some(self.round);
                } else {
                    for s in &filtered_high_conf {
                        if !self.souvenirs.contains(s) {
                            self.souvenirs.push(s.clone());
                        }
                    }
                }
            } else {
                self.last_hud_visual_souvenirs = None;
                if !in_non_match_phase {
                    for s in &filtered_high_conf {
                        if !self.souvenirs.contains(s) {
                            self.souvenirs.push(s.clone());
                        }
                    }
                }
            }
        }
        if !analysis.mates.is_empty() && self.teammates != analysis.mates {
            self.teammates = analysis.mates.clone();
        }
        // Never let OCR shop.gold overwrite authoritative Valve GSI gold when live_match_active == true.
        // Defense-in-depth lobby gate: when Valve GSI explicitly reports Idle (main menu lobby)
        // or PostGame, suppress all pregame/in-game modal & HUD overlays (0 false triggers in lobby).
        if self.gsi_ever_seen && matches!(self.phase, GamePhase::Idle | GamePhase::PostGame) {
            analysis.hero_pick_scan = None;
            analysis.perk_modal_scan = None;
            analysis.socket_picker_scan = None;
            analysis.visitor_item_picker_scan = None;
            analysis.reward = None;
            analysis.hud_plus_buttons.clear();
        }
        if !self.live_match_active {
            if let Some(g) = analysis.shop.gold {
                self.gold = g;
            }
        }
        if let Some(ref scan) = analysis.hero_pick_scan {
            let mate_set: HashSet<&str> = self.teammates.iter().map(|s| s.as_str()).collect();
            let avail_vec: Vec<String> = scan
                .available_slots
                .iter()
                .filter(|(npc, _)| !mate_set.contains(npc.as_str()))
                .map(|(npc, _)| npc.clone())
                .collect();
            if !avail_vec.is_empty() {
                self.hero_pick_available_pool = avail_vec;
                if !self.hero_confirmed
                    && (self.phase == GamePhase::HeroSelection || !self.hero_pick_recs.is_empty())
                {
                    let id_map: HashMap<String, u16> = self
                        .hero_pick_recs
                        .iter()
                        .filter(|r| r.hero_id != 0)
                        .map(|r| (r.hero_npc.clone(), r.hero_id))
                        .collect();
                    self.hero_pick_recs = recommend_hero_picks_with_ids(
                        db,
                        &self.teammates,
                        &self.hero_pick_available_pool,
                        |npc| id_map.get(npc).copied().unwrap_or(0),
                    );
                }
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

        self.shop_stability = if !analysis.shop.open {
            StabilityState::Idle
        } else if analysis.shop.unread == 0 {
            StabilityState::Locked
        } else {
            StabilityState::Unstable
        };

        self.last_mom_analysis = Some(analysis);
        self.pending_ocr_latch_tick = true;
        self.recompute(db, now_ms);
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
                    clear_share: a.clear_share,
                    role_archetype: a.role_archetype,
                    is_neutral: false,
                    is_aghanim: false,
                    guide_zh: a.guide_zh.clone(),
                });
            }
        } else {
            for &a in &self.archetype_rec.available {
                let id = format!("legacy:{}", a.key());
                capsules.push(ArchetypeCapsule {
                    id,
                    name_zh: a.zh().to_string(),
                    clear_share: 0.0,
                    role_archetype: a,
                    is_neutral: false,
                    is_aghanim: false,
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
                        clear_share: db.neutral_hero_clear_share(n, &self.hero_npc),
                        role_archetype: n.role_archetype,
                        is_neutral: true,
                        is_aghanim: false,
                        guide_zh: n.guide_zh.clone(),
                    });
                }
            }
        }

        // Only attach the standalone Aghanim (Apex Mage) capsule after Stage 1 Rubick is seen
        // (or Tome of Aghanim is held). NEVER added to auto-switch `candidates` — manual click only.
        if self.rubick_stage1_seen {
            if let Some(ag) = db.hero_aghanim_archetype(&self.hero_npc) {
                if !capsules.iter().any(|c| c.id == ag.id) {
                    capsules.push(ArchetypeCapsule {
                        id: ag.id.clone(),
                        name_zh: ag.name_zh.clone(),
                        clear_share: ag.clear_share,
                        role_archetype: ag.role_archetype,
                        is_neutral: false,
                        is_aghanim: true,
                        guide_zh: ag.guide_zh.clone(),
                    });
                }
            }
        }
        self.visible_archetypes = capsules;

        // Re-resolve `selected_archetype_id` by stable archetype ID whenever `visible_archetypes` mutates:
        // - If the previously selected archetype is still present (even at a different index), preserve it.
        // - If a previously selected neutral/Aghanim tab was removed (e.g. souvenir reconciled away),
        //   cleanly reset to `resolve_initial_archetype_for_hero` instead of shifting onto an adjacent tab.
        if !self
            .visible_archetypes
            .iter()
            .any(|c| c.id == self.selected_archetype_id)
        {
            let was_neutral = self.selected_archetype_id.starts_with("neutral:");
            let (init_arch_id, starred_locked) =
                resolve_initial_archetype_for_hero(db, &self.midway_prefs, &self.hero_npc);
            if let Some(cap) = self
                .visible_archetypes
                .iter()
                .find(|c| c.id == init_arch_id)
                .or_else(|| self.visible_archetypes.first())
            {
                self.selected_archetype_id = cap.id.clone();
                self.selected_archetype = cap.role_archetype;
            }
            if was_neutral && !self.manual_archetype_locked {
                self.opening_auto_switched = false;
                self.archetype_manually_pinned = starred_locked;
                self.manual_archetype_locked = starred_locked;
            }
        }

        // Collect all souvenir-triggered archetype candidates from currently owned souvenirs:
        // (arch_id, name_zh, display_share, passes_gate, trigger_souv)
        // Gate (§3.2): hero opening souvenir `cond_share >= 55% && C >= 10`,
        // or neutral souvenir `C_h >= 15 && hero_share >= 12%`.
        let mut candidates: Vec<(String, String, f32, bool, String)> = Vec::new();
        for s in &self.souvenirs {
            let short = s.trim().trim_start_matches("item_dark_carnival_relic_");
            if let Some(n) = db.match_neutral_souvenir_archetype(short) {
                let share = db.neutral_hero_clear_share(n, &self.hero_npc);
                let c_h = db.neutral_hero_clear_count(n, &self.hero_npc);
                let passes = c_h >= 15 && share >= 12.0;
                candidates.push((
                    n.id.clone(),
                    n.name_zh.clone(),
                    share,
                    passes,
                    n.souvenir_short.clone(),
                ));
            }
            if let Some(arch_id) = db.match_opening_souvenir_archetype(&self.hero_npc, short) {
                if let Some(a) = db.build_archetype(&self.hero_npc, arch_id) {
                    let cond_share = a
                        .opening_souvenir_share
                        .get(short)
                        .copied()
                        .unwrap_or(0.0);
                    let cond_n = a.opening_souvenir_n.get(short).copied().unwrap_or(0);
                    let passes = cond_share >= 55.0 && cond_n >= 10;
                    candidates.push((
                        a.id.clone(),
                        a.name_zh.clone(),
                        a.clear_share,
                        passes,
                        short.to_string(),
                    ));
                }
            }
        }
        candidates.sort_by(|a, b| {
            b.3.cmp(&a.3)
                .then_with(|| b.2.total_cmp(&a.2))
                .then_with(|| a.0.cmp(&b.0))
        });

        let can_auto_switch =
            self.round <= 1 && !self.opening_auto_switched && !self.manual_archetype_locked;
        if can_auto_switch {
            // Opening R0..1 ONE-TIME auto-switch when gate passes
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
            // Mid-run R2+ or already switched/locked: NEVER auto-switch; emit switch_hint only when gate passes
            if let Some((cand_id, cand_name, cand_share, _, trigger_souv)) = candidates
                .iter()
                .find(|c| {
                    c.0 != self.selected_archetype_id
                        && c.3
                        && !self.dismissed_switch_hints.contains(&c.0)
                })
                .cloned()
            {
                self.switch_hint = Some(SwitchHint {
                    archetype_id: cand_id,
                    name_zh: cand_name,
                    clear_share: cand_share,
                    trigger_souvenir: trigger_souv,
                });
            } else {
                self.switch_hint = None;
            }
        }

        // Core item deviation soft hint: if bag holds >= 2 non-boot core items exclusive to another
        // archetype's top kit, emit a non-intrusive soft `switch_hint` ordered by `(hits DESC, clear_count DESC)`.
        if self.manual_archetype_locked && self.switch_hint.is_none() && self.bag.len() >= 2 {
            let hero_archs = db.hero_build_archetypes(&self.hero_npc);
            let cur_kit_set: HashSet<&str> = db
                .arch_kits(&self.hero_npc, &self.selected_archetype_id)
                .first()
                .map(|k| k.items.iter().map(|s| s.as_str()).collect())
                .unwrap_or_default();
            let bag_non_boots: HashSet<&str> = self
                .bag
                .iter()
                .map(|s| db.item(s).map(|i| i.id.as_str()).unwrap_or(s.as_str()))
                .filter(|id| db.item(id).is_some_and(|i| !i.is_boots && i.cost >= 2200))
                .collect();
            let cur_hits = bag_non_boots
                .iter()
                .filter(|&&id| cur_kit_set.contains(id))
                .count();
            let mut best_dev: Option<(usize, u32, &crate::core::midway::data::HeroBuildArchetype)> =
                None;
            for other in hero_archs {
                if other.id == self.selected_archetype_id
                    || self.dismissed_switch_hints.contains(&other.id)
                {
                    continue;
                }
                let Some(ok) = other.kits.first() else {
                    continue;
                };
                let exclusive_hits = ok
                    .items
                    .iter()
                    .filter(|id| {
                        let s = id.as_str();
                        bag_non_boots.contains(s) && !cur_kit_set.contains(s)
                    })
                    .count();
                let other_total_hits = ok
                    .items
                    .iter()
                    .filter(|id| bag_non_boots.contains(id.as_str()))
                    .count();
                if exclusive_hits >= 2 && other_total_hits > cur_hits {
                    let better = best_dev.is_none_or(|(bh, bc, _)| {
                        exclusive_hits > bh
                            || (exclusive_hits == bh && other.sample_n > bc)
                    });
                    if better {
                        best_dev = Some((exclusive_hits, other.sample_n, other));
                    }
                }
            }
            if let Some((_, _, other)) = best_dev {
                self.switch_hint = Some(SwitchHint {
                    archetype_id: other.id.clone(),
                    name_zh: other.name_zh.clone(),
                    clear_share: other.clear_share,
                    trigger_souvenir: "core_deviation".to_string(),
                });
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
        if db.hero_build_archetypes(&self.hero_npc).is_empty()
            && (!self.archetype_manually_pinned
                || !self.archetype_rec.available.contains(&self.selected_archetype))
        {
            self.selected_archetype = self.archetype_rec.recommended;
        }
        self.refresh_archetypes_and_transitions(db);

        let stars = self.current_stars();
        let selected_kit_idx = self.selected_kit_idx();
        let effective_bag = self.effective_bag_with_held();
        self.board = build_recommendation_board_for_archetype_with_kit(
            db,
            &self.hero_npc,
            self.selected_archetype,
            &self.selected_archetype_id,
            &effective_bag,
            &stars,
            &self.teammate_auras,
            &self.forced_variants,
            selected_kit_idx,
        );

        let perm_shard = self.has_permanent_shard();
        let perm_scepter = self.has_permanent_scepter();
        let owned_stacks = self.owned_skill_stacks(db);
        let active_starred_augs: Vec<String> = self
            .midway_prefs
            .buckets
            .get(&crate::core::midway::star_bucket_key_for_id(
                &self.hero_npc,
                &self.selected_archetype_id,
                self.board.archetype,
            ))
            .map(|b| b.pinned_extra_augments.clone())
            .unwrap_or_default();
        let active_kit_items: HashSet<String> = if self.items_mode().is_custom() {
            self.current_stars().iter().cloned().collect()
        } else {
            self.board
                .active_kit()
                .map(|k| k.slots.iter().map(|s| s.item_id.clone()).collect())
                .unwrap_or_default()
        };
        let remaining_kit_gold: i32 = if self.items_mode().is_custom() {
            let all_items = self.board.all_optional_items();
            active_kit_items
                .iter()
                .filter_map(|item_id| {
                    all_items
                        .iter()
                        .find(|it| &it.item_id == item_id && !it.craft.completed)
                        .map(|it| it.craft.remaining_gold_needed.max(0))
                })
                .sum()
        } else {
            self.board
                .active_kit()
                .map(|k| {
                    k.slots
                        .iter()
                        .filter(|s| !s.owned)
                        .map(|s| s.craft.remaining_gold_needed.max(0))
                        .sum()
                })
                .unwrap_or(0)
        };
        let rew_ctx = RewardDecisionCtx {
            bag: &self.bag,
            bag_known: self.live_match_active || !self.bag.is_empty() || !self.bar_item_sockets.is_empty(),
            starred_items: &active_kit_items,
            round: self.round,
            round_known: self.round_confirmed,
            lives: self.lives,
            has_perm_shard: perm_shard,
            has_perm_scepter: perm_scepter,
            owned_augs: &self.tracked_augs,
            used_sockets: &self.estimated_used_sockets,
            bar_item_sockets: &self.bar_item_sockets,
            souvenirs: &self.souvenirs,
            owned_skill_stacks: &owned_stacks,
            starred_augments: &active_starred_augs,
            augments_mode: self.augments_mode(),
            gold_known: self.live_match_active,
            current_gold: self.gold,
            remaining_kit_gold,
        };

        if let Some(ref mut rew) = self.reward {
            apply_archetype_reward_deltas_full(
                db,
                &self.hero_npc,
                &self.selected_archetype_id,
                &rew_ctx,
                rew,
            );
        }

        let held_item_id = self.held_visitor_items.first().map(|h| h.item_id.clone());

        if let Some(ref mut analysis) = self.last_mom_analysis {
            if let Some(ref mut rew) = analysis.reward {
                apply_archetype_reward_deltas_full(
                    db,
                    &self.hero_npc,
                    &self.selected_archetype_id,
                    &rew_ctx,
                    rew,
                );
            }
            if let Some(ref rew) = analysis.reward {
                if let Some(k) = visitor_item_picker::VisitorItemModalKind::from_npc_name(&rew.npc_en)
                    .or_else(|| visitor_item_picker::VisitorItemModalKind::from_npc_name(&rew.npc_zh))
                {
                    self.last_visitor_item_kind = Some(k);
                }
            }
            if let Some(ref mut vis_scan) = analysis.visitor_item_picker_scan {
                if let Some(k) = vis_scan.kind {
                    self.last_visitor_item_kind = Some(k);
                } else if let Some(prev_k) = self.last_visitor_item_kind {
                    vis_scan.kind = Some(prev_k);
                }
            }
            if self.item_slots.iter().any(|s| s.is_some()) {
                analysis.item_slots = self.item_slots.clone();
            }
            // If shop is actively offering permanent Aghanim's Shard, a live GSI `has_shard` is
            // temporary (e.g. Rubick's Scroll of Aghanim) and MUST NEVER block permanent Shard buy!
            let shop_offers_shard = analysis.shop.open
                && analysis
                    .shop
                    .offers
                    .iter()
                    .any(|o| o.id == "item_aghanims_shard");
            analysis.has_shard = if shop_offers_shard { false } else { perm_shard };
            analysis.has_scepter = perm_scepter;
            let unread_elapsed = self
                .unread_since_ms
                .map(|t0| now_ms.saturating_sub(t0))
                .unwrap_or(0);
            self.overlay = build_mom_overlay_scene_full_with_augs(
                analysis,
                db,
                &self.board,
                &effective_bag,
                self.gold,
                self.live_match_active,
                unread_elapsed,
                self.skill_hint.clone(),
                self.round,
                self.difficulty,
                &self.estimated_used_sockets,
                self.lives,
                Some(&self.midway_prefs),
                &owned_stacks,
                &self.tracked_augs,
                &self.teammate_auras,
            );
            let scan_key = analysis
                .socket_picker_scan
                .as_ref()
                .map(|s| (s.mode, s.affix_id.clone()));
            let visitor_occluded = analysis
                .visitor_item_picker_scan
                .as_ref()
                .map(|s| s.tooltip_occluded_slots);
            let from_ocr = std::mem::take(&mut self.pending_ocr_latch_tick);
            if self.augments_mode().is_kit() {
                if let (Some(sp), Some((mode, affix_id))) =
                    (self.overlay.socket_picker.clone(), scan_key)
                {
                    let same_session = self.latched_socket_picker.as_ref().is_some_and(|l| {
                        l.mode == mode
                            && (mode != pregame::SocketPickerMode::Apply || l.affix_id == affix_id)
                    });
                    if same_session {
                        if let Some(ref mut l) = self.latched_socket_picker {
                            // Keep target rect, cell_rect, kind & tag 100% locked against hover/tooltip jumping;
                            // only refresh non-positional `tooltip_occluded` fade state.
                            l.overlay.tooltip_occluded = sp.tooltip_occluded;
                            l.miss_streak = 0;
                            self.overlay.socket_picker = Some(l.overlay.clone());
                        }
                    } else {
                        self.latched_socket_picker = Some(LatchedSocketPicker {
                            mode,
                            affix_id,
                            overlay: sp,
                            miss_streak: 0,
                        });
                    }
                    self.latched_reward = None;
                } else if let Some(ref mut l) = self.latched_socket_picker {
                    if from_ocr {
                        l.miss_streak = l.miss_streak.saturating_add(1);
                    }
                    if l.miss_streak <= 2 {
                        self.overlay.socket_picker = Some(l.overlay.clone());
                        self.overlay.reward = None;
                        self.overlay.shop_open = false;
                    } else {
                        self.latched_socket_picker = None;
                    }
                }
            } else {
                self.latched_socket_picker = None;
            }

            if self.overlay.socket_picker.is_none() {
                if let Some(vis) = self.overlay.visitor_item_picker.clone() {
                    let same_vis = self
                        .latched_visitor_item_picker
                        .as_ref()
                        .is_some_and(|l| l.kind == vis.kind);
                    if same_vis {
                        if let Some(ref mut l) = self.latched_visitor_item_picker {
                            // Lock picks & leave decision against hover tooltips; only refresh occlusion fade.
                            if let Some(occ_slots) = visitor_occluded {
                                for lp in &mut l.overlay.picks {
                                    if lp.slot_idx < occ_slots.len() {
                                        lp.tooltip_occluded = occ_slots[lp.slot_idx];
                                    }
                                }
                            }
                            l.miss_streak = 0;
                            self.overlay.visitor_item_picker = Some(l.overlay.clone());
                        }
                    } else {
                        self.latched_visitor_item_picker = Some(LatchedVisitorItemPicker {
                            kind: vis.kind,
                            overlay: vis,
                            miss_streak: 0,
                        });
                    }
                    self.latched_reward = None;
                } else if let Some(ref mut l) = self.latched_visitor_item_picker {
                    if from_ocr {
                        l.miss_streak = l.miss_streak.saturating_add(1);
                    }
                    if l.miss_streak <= 2 {
                        self.overlay.visitor_item_picker = Some(l.overlay.clone());
                        self.overlay.reward = None;
                        self.overlay.shop_open = false;
                    } else {
                        self.latched_visitor_item_picker = None;
                    }
                }
            } else {
                self.latched_visitor_item_picker = None;
            }

            if self.overlay.socket_picker.is_none() && self.overlay.visitor_item_picker.is_none() {
                if let Some(rew) = self.overlay.reward.clone() {
                    let same_modal = self.latched_reward.as_ref().is_some_and(|l| {
                        l.npc_en == rew.npc_en
                            && l.overlay.cards.len() >= rew.cards.len()
                            && rew
                                .cards
                                .iter()
                                .any(|c| l.overlay.cards.iter().any(|lc| lc.id == c.id))
                    });
                    if same_modal {
                        if let Some(ref mut l) = self.latched_reward {
                            l.miss_streak = 0;
                            self.overlay.reward = Some(l.overlay.clone());
                        }
                    } else {
                        self.latched_reward = Some(LatchedReward {
                            npc_en: rew.npc_en.clone(),
                            overlay: rew,
                            miss_streak: 0,
                        });
                    }
                } else if let Some(ref mut l) = self.latched_reward {
                    if from_ocr {
                        l.miss_streak = l.miss_streak.saturating_add(1);
                    }
                    if l.miss_streak <= 2 {
                        self.overlay.reward = Some(l.overlay.clone());
                        self.overlay.shop_open = false;
                    } else {
                        self.latched_reward = None;
                    }
                }
            }

            if self.overlay.shop_open {
                self.overlay.held_visitor_item_id = held_item_id;
            }
        } else {
            let show_skill = self.live_match_active
                && self.reward.is_none()
                && !self.last_hud_plus_buttons.is_empty();
            self.overlay = OverlayScene {
                shop_open: false,
                stability: Some(self.shop_stability),
                reward: self.reward.clone(),
                skill_hint: if show_skill {
                    self.skill_hint.clone()
                } else {
                    None
                },
                hud_plus_buttons: if show_skill {
                    self.last_hud_plus_buttons.clone()
                } else {
                    Vec::new()
                },
                ..OverlayScene::default()
            };
        }
    }
}

/// Smooth 95% Wilson lower confidence bound on archetype cleared-run pick share `p` with `n` clears.
#[inline]
fn wilson_share_lcb(p: f64, n: f64) -> f64 {
    if n <= 0.0 || p <= 0.0 {
        return 0.0;
    }
    let p = p.clamp(0.0, 1.0);
    let denom = (n / p).max(n).max(1.0);
    const Z: f64 = 1.96;
    let z2 = Z * Z;
    let center = p + z2 / (2.0 * denom);
    let margin = Z * ((p * (1.0 - p) / denom) + z2 / (4.0 * denom * denom)).sqrt();
    ((center - margin) / (1.0 + z2 / denom)).clamp(0.0, 1.0)
}

/// Smooth Bayesian lower-confidence-bound score for `(hero_npc, item_id)` inside an archetype.
/// Combines 95% Wilson LCB of cleared-run pick share with Empirical-Bayes shrunk causal lift
/// (zero hard 0.20 support floor so `n=1..8` rare outliers never outrank mainstream optional items).
pub fn compute_item_causal_score(
    hero_npc: &str,
    item_id: &str,
    p_eco: f32,
    sample_n: u32,
    miss_drop: f32,
    miss_eff_n: u32,
) -> f32 {
    if sample_n == 0 || !p_eco.is_finite() || p_eco <= 0.0 {
        return 0.0;
    }
    let mom = embedded_mom_data_zh();
    let m = &mom.model;
    let g = m["g"]["item"][item_id][0].as_f64().unwrap_or(0.0);
    let h_val = m["h"][hero_npc]["item"][item_id][0].as_f64().unwrap_or(0.0);
    let h_n = m["h"][hero_npc]["item"][item_id][1].as_f64().unwrap_or(0.0);
    let b = m["b"]["2"][item_id].as_f64().unwrap_or(0.0);
    let wm_eb = g + (h_n / (h_n + 25.0)) * h_val + b;

    let raw_causal = if miss_eff_n > 0 && miss_drop.is_finite() {
        let eff = miss_eff_n as f64;
        let md_pp = 100.0 * (miss_drop as f64) * (eff / (eff + 15.0));
        0.5 * wm_eb + 0.5 * md_pp
    } else {
        wm_eb
    };

    let p = (p_eco as f64).clamp(0.0, 1.0);
    let n = sample_n as f64;
    let p_lcb = wilson_share_lcb(p, n);
    let share_score = 5.0 * (1.0 + 25.0 * p_lcb).ln();
    let eb_weight = (n / (n + 25.0)) * (p_lcb / (p_lcb + 0.02));
    let causal_eb = raw_causal.clamp(-20.0, 20.0) * eb_weight;
    let score = share_score + causal_eb;
    if score.is_finite() {
        score as f32
    } else {
        0.0
    }
}

/// Empirical gold-to-winrate opportunity cost (percentage points) for occupying one permanent
/// augment socket + buying one augment scroll (`1000g` total: `500g` scroll + `500g` permanent
/// socket opportunity cost, matching `shop.rs`), derived dynamically from `win_model.json`'s
/// Diff-5 `gold` slope (`pp / 1000g`, ~`0.507 pp`). Zero hand-tuned magic constants.
pub fn win_model_socket_occ_pp() -> f32 {
    let mom = embedded_mom_data_zh();
    let slope = mom.model["gold"].as_f64().unwrap_or(0.0);
    if slope.is_finite() && slope > 0.0 {
        slope as f32
    } else {
        0.0
    }
}

/// Total-augment-count-controlled (`count.a0..a8` + gold) Empirical-Bayes marginal win-rate
/// contribution (percentage points) for `(hero_npc, affix_short)` from `win_model.json`:
/// `g_beta + (h_n / (h_n + 25.0)) * h_res`. Returns `None` if neither global nor hero entry exists.
pub fn win_model_aug_eb(hero_npc: &str, affix_short: &str) -> Option<f32> {
    let short = affix_short
        .trim()
        .trim_start_matches("item_dark_carnival_affix_");
    let mom = embedded_mom_data_zh();
    let m = &mom.model;
    let g_opt = m["g"]["aug"][short][0].as_f64();
    let h_opt = m["h"][hero_npc]["aug"][short][0].as_f64();
    if g_opt.is_none() && h_opt.is_none() {
        return None;
    }
    let g = g_opt.unwrap_or(0.0);
    let h_res = h_opt.unwrap_or(0.0);
    let h_n = m["h"][hero_npc]["aug"][short][1].as_f64().unwrap_or(0.0);
    let eb = g + (h_n / (h_n + 25.0)) * h_res;
    eb.is_finite().then_some(eb as f32)
}

/// Equal-wealth Empirical-Bayes marginal win-rate contribution (percentage points) for
/// `(hero_npc, item_id)` from `win_model.json`: `g_beta + (h_n / (h_n + 25.0)) * h_res`.
/// Returns `None` if neither global nor hero entry exists.
pub fn win_model_item_eb(hero_npc: &str, item_id: &str) -> Option<f32> {
    let mom = embedded_mom_data_zh();
    let m = &mom.model;
    let g_opt = m["g"]["item"][item_id][0].as_f64();
    let h_opt = m["h"][hero_npc]["item"][item_id][0].as_f64();
    if g_opt.is_none() && h_opt.is_none() {
        return None;
    }
    let g = g_opt.unwrap_or(0.0);
    let h_res = h_opt.unwrap_or(0.0);
    let h_n = m["h"][hero_npc]["item"][item_id][1].as_f64().unwrap_or(0.0);
    let eb = g + (h_n / (h_n + 25.0)) * h_res;
    eb.is_finite().then_some(eb as f32)
}

fn win_model_aug_has_hero_sample(hero_npc: &str, affix_short: &str) -> bool {
    let short = affix_short
        .trim()
        .trim_start_matches("item_dark_carnival_affix_");
    let mom = embedded_mom_data_zh();
    let entry = &mom.model["h"][hero_npc]["aug"][short];
    entry[0].as_f64().is_some() && entry[1].as_f64().unwrap_or(0.0) > 0.0
}

/// Archetype-conditioned baseline-centered excess equal-wealth (`diff x net_worth`)
/// causal win-rate lift for an augment (in percentage points).
///
/// Uses `db.arch_aug_excess_utility` (`raw_delta - arch_aug_baseline`) so survivorship drift
/// from holding more augments in cleared runs is subtracted out. Falls back to hero-level
/// `win_model.json` `eb_lift_hero` only when an archetype has zero observed strata for this affix.
/// For cross-archetype zero-sample `Souvenir` augments where the hero is outside the souvenir's
/// `core_heroes`/`flex_heroes` pool (and not viewing `neutral:<slug>`), applies conservative `0.25x`
/// shrinkage to prevent off-class global means from outranking hero-observed augments.
pub fn compute_augment_causal_score(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    af: &MidwayAffix,
    _arch_share: f32,
) -> (f32, f32) {
    if db.arch_aug_win_delta(hero_npc, arch_id, &af.short).is_some() {
        let excess = db.arch_aug_excess_utility(hero_npc, arch_id, &af.short);
        return (excess, excess);
    }
    let mut lift_f32 = win_model_aug_eb(hero_npc, &af.short)
        .unwrap_or(if af.global_delta.is_finite() { af.global_delta } else { 0.0 });
    if af.pool == "Souvenir" && !win_model_aug_has_hero_sample(hero_npc, &af.short) {
        let souv_slug = af
            .target
            .trim()
            .trim_start_matches("item_dark_carnival_relic_");
        let is_own_neutral_arch = arch_id.strip_prefix("neutral:") == Some(souv_slug);
        if !is_own_neutral_arch {
            let hero_in_souv_pool = db.souvenir(&af.target).is_some_and(|sv| {
                sv.core_heroes.iter().any(|h| h == hero_npc)
                    || sv.flex_heroes.iter().any(|h| h == hero_npc)
            });
            if !hero_in_souv_pool {
                lift_f32 *= 0.25;
            }
        }
    }
    (lift_f32, lift_f32)
}

/// Fused causal souvenir win lift (percentage points):
/// `0.5 * (g.souv + EB(h.souv)) + 0.5 * EB_RewardDelta(DoorPrize / SouvenirDealer)`.
pub fn compute_souvenir_causal_score(hero_npc: &str, souv_short: &str) -> f32 {
    let short = souv_short
        .trim()
        .trim_start_matches("item_dark_carnival_relic_");
    let mom = embedded_mom_data_zh();
    let m = &mom.model;
    let g = m["g"]["souv"][short][0].as_f64().unwrap_or(0.0);
    let h_val = m["h"][hero_npc]["souv"][short][0].as_f64().unwrap_or(0.0);
    let h_n = m["h"][hero_npc]["souv"][short][1].as_f64().unwrap_or(0.0);
    let wm_eb = g + (h_n / (h_n + 30.0)) * h_val;

    let relic_key = format!("relic:{short}");
    let mut rew_sum = 0.0f64;
    let mut rew_cnt = 0u32;
    for npc in ["DoorPrize", "SouvenirDealer"] {
        let entry = &mom.rewards[npc][&relic_key];
        if let Some(v) = entry["v"].as_f64() {
            let val = entry["h"][hero_npc].as_f64().unwrap_or(v);
            let n = entry["n"].as_f64().unwrap_or(0.0);
            rew_sum += val * n / (n + 600.0);
            rew_cnt += 1;
        }
    }
    let fused = if rew_cnt > 0 {
        0.5 * wm_eb + 0.5 * (rew_sum / rew_cnt as f64)
    } else {
        wm_eb
    };
    if fused.is_finite() {
        (fused * 10.0).round() as f32 / 10.0
    } else {
        0.0
    }
}

/// Returns true if any held souvenir enables learning ultimate at level 1 (`EARLY_ULT`).
pub fn has_early_ult_souvenir(owned_souvenirs: &[String]) -> bool {
    let mom = embedded_mom_data_zh();
    let Some(map) = mom.t["EARLY_ULT"].as_object() else {
        return false;
    };
    owned_souvenirs.iter().any(|s| {
        let short = s.trim().trim_start_matches("item_dark_carnival_relic_");
        let full = format!("item_dark_carnival_relic_{short}");
        map.contains_key(full.as_str()) || map.contains_key(short)
    })
}

/// Resolve initial `(archetype_id, manually_locked)` when entering a hero or starting a match:
/// always starts on the data-optimal default archetype (`manually_locked = false`), supporting
/// in-run manual switching without cross-match archetype locking.
fn resolve_initial_archetype_for_hero(
    db: &MidwayDb,
    _prefs: &MidwayPrefs,
    hero_npc: &str,
) -> (String, bool) {
    let def_id = db
        .default_build_archetype(hero_npc)
        .map(|a| a.id.clone())
        .unwrap_or_default();
    (def_id, false)
}

/// Canonical `[Q, W, E, R]` bare skill slugs (without `_dc` suffix) for all 31 Midway heroes.
pub fn hero_qwer_slots(hero_npc: &str) -> Option<[&'static str; 4]> {
    match hero_npc {
        "npc_dota_hero_arc_warden" => Some(["arc_warden_flux", "arc_warden_magnetic_field", "arc_warden_spark_wraith", "arc_warden_tempest_double"]),
        "npc_dota_hero_axe" => Some(["axe_berserkers_call", "axe_battle_hunger", "axe_counter_helix", "axe_culling_blade"]),
        "npc_dota_hero_bex" => Some(["bex_shriek", "bex_eldritch_grasp", "bex_cosmic_horrors", "bex_howling_mass"]),
        "npc_dota_hero_crystal_maiden" => Some(["crystal_maiden_crystal_nova", "crystal_maiden_frostbite", "crystal_maiden_brilliance_aura", "crystal_maiden_freezing_field"]),
        "npc_dota_hero_dark_seer" => Some(["dark_seer_vacuum", "dark_seer_ion_shell", "dark_seer_surge", "dark_seer_wall_of_replica"]),
        "npc_dota_hero_dawnbreaker" => Some(["dawnbreaker_fire_wreath", "dawnbreaker_celestial_hammer", "dawnbreaker_luminosity", "dawnbreaker_solar_guardian"]),
        "npc_dota_hero_dazzle" => Some(["dazzle_poison_touch", "dazzle_shallow_grave", "dazzle_shadow_wave", "dazzle_nothl_projection"]),
        "npc_dota_hero_gyrocopter" => Some(["gyrocopter_rocket_barrage", "gyrocopter_homing_missile", "gyrocopter_flak_cannon", "gyrocopter_call_down"]),
        "npc_dota_hero_hoodwink" => Some(["hoodwink_acorn_shot", "hoodwink_bushwhack", "hoodwink_scurry", "hoodwink_sharpshooter"]),
        "npc_dota_hero_invoker" => Some(["invoker_quas", "invoker_wex", "invoker_exort", ""]),
        "npc_dota_hero_keeper_of_the_light" => Some(["keeper_of_the_light_illuminate", "keeper_of_the_light_blinding_light", "keeper_of_the_light_chakra_magic", "keeper_of_the_light_spirit_form"]),
        "npc_dota_hero_kez" => Some(["kez_echo_slash", "kez_grappling_claw", "kez_kazurai_katana", "kez_raptor_dance"]),
        "npc_dota_hero_kunkka" => Some(["kunkka_torrent", "kunkka_tidebringer", "kunkka_x_marks_the_spot", "kunkka_ghostship"]),
        "npc_dota_hero_largo" => Some(["largo_dc_catchy_lick", "largo_frogstomp", "largo_croak_of_genius", "largo_amphibian_rhapsody"]),
        "npc_dota_hero_legion_commander" => Some(["legion_commander_overwhelming_odds", "legion_commander_press_the_attack", "legion_commander_moment_of_courage", "legion_commander_gladiators_unite"]),
        "npc_dota_hero_lina" => Some(["lina_dragon_slave", "lina_light_strike_array", "lina_fiery_soul", "lina_laguna_blade"]),
        "npc_dota_hero_marci" => Some(["marci_grapple", "marci_companion_run", "marci_bodyguard", "marci_unleash"]),
        "npc_dota_hero_mars" => Some(["mars_spear", "mars_gods_rebuke", "mars_bulwark", "mars_arena_of_blood"]),
        "npc_dota_hero_mirana" => Some(["mirana_starfall", "mirana_arrow", "mirana_leap", "mirana_solar_flare"]),
        "npc_dota_hero_muerta" => Some(["muerta_dead_shot", "muerta_the_calling", "muerta_gunslinger", "muerta_pierce_the_veil"]),
        "npc_dota_hero_oracle" => Some(["oracle_fortunes_end", "oracle_fates_edict", "oracle_purifying_flames", "oracle_false_promise"]),
        "npc_dota_hero_shredder" => Some(["shredder_whirling_death", "shredder_timber_chain", "shredder_reactive_armor", "shredder_chakram"]),
        "npc_dota_hero_snapfire" => Some(["snapfire_scatterblast", "snapfire_firesnap_cookie", "snapfire_lil_shredder", "snapfire_mortimer_kisses"]),
        "npc_dota_hero_sniper" => Some(["sniper_shrapnel", "sniper_headshot", "sniper_take_aim", "sniper_assassinate"]),
        "npc_dota_hero_spirit_breaker" => Some(["spirit_breaker_charge_of_darkness", "spirit_breaker_bulldoze", "spirit_breaker_greater_bash", "spirit_breaker_nether_strike"]),
        "npc_dota_hero_techies" => Some(["techies_sticky_bomb", "techies_reactive_tazer", "techies_suicide", "techies_land_mines"]),
        "npc_dota_hero_troll_warlord" => Some(["troll_warlord_berserkers_rage", "troll_warlord_whirling_axes_ranged", "troll_warlord_fervor", "troll_warlord_battle_trance"]),
        "npc_dota_hero_ursa" => Some(["ursa_earthshock", "ursa_overpower", "ursa_fury_swipes", "ursa_enrage"]),
        "npc_dota_hero_venomancer" => Some(["venomancer_venomous_gale", "venomancer_snakekiss", "venomancer_plague_ward", "venomancer_noxious_plague"]),
        "npc_dota_hero_void_spirit" => Some(["void_spirit_aether_remnant", "void_spirit_dissimilate", "void_spirit_resonant_pulse", "void_spirit_astral_step"]),
        "npc_dota_hero_windrunner" => Some(["windrunner_shackleshot", "windrunner_powershot", "windrunner_windrun", "windrunner_focusfire"]),
        _ => None,
    }
}

/// Derive the real data-driven `Q/W/E/R` skill priority order for `(hero_npc, arch_id)` from
/// `db.arch_skill_order` (falling back to embedded `skills.json["o"]`).
pub fn default_arch_skill_prio_keys(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
) -> Vec<String> {
    let Some(slots) = hero_qwer_slots(hero_npc) else {
        return vec!["R".into(), "Q".into(), "W".into(), "E".into()];
    };
    let mom_fallback: Vec<String> = embedded_mom_data_zh().skills[hero_npc]["o"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let order_slice: &[String] = db
        .arch_skill_order(hero_npc, arch_id)
        .filter(|s| !s.is_empty())
        .unwrap_or(&mom_fallback);

    let mut counts = [0usize; 4];
    let mut max_lvl = [usize::MAX; 4];
    let mut first_pos = [usize::MAX; 4];
    for (idx, raw) in order_slice.iter().enumerate() {
        let bare = raw.strip_suffix("_dc").unwrap_or(raw);
        for (si, &canon) in slots.iter().enumerate() {
            if !canon.is_empty() && (bare == canon || raw == canon) {
                counts[si] += 1;
                if first_pos[si] == usize::MAX {
                    first_pos[si] = idx;
                }
                if counts[si] == 4 && max_lvl[si] == usize::MAX {
                    max_lvl[si] = idx;
                }
                break;
            }
        }
    }

    const LABELS: [&str; 4] = ["Q", "W", "E", "R"];
    let mut basics: Vec<usize> = (0..3).filter(|&i| !slots[i].is_empty()).collect();
    basics.sort_by(|&a, &b| {
        counts[b]
            .cmp(&counts[a])
            .then_with(|| max_lvl[a].cmp(&max_lvl[b]))
            .then_with(|| first_pos[a].cmp(&first_pos[b]))
            .then_with(|| a.cmp(&b))
    });

    let mut out = Vec::with_capacity(4);
    let has_ult_slot = !slots[3].is_empty();
    if has_ult_slot && counts[3] > 0 {
        out.push("R".to_string());
    }
    for i in basics {
        out.push(LABELS[i].to_string());
    }
    if has_ult_slot && counts[3] == 0 {
        out.push("R".to_string());
    }
    out
}

/// Filter and sort the 31 Midway heroes by cleared-run count DESC (`npc` ASC tie-break).
pub fn search_midway_heroes<'a>(db: &'a MidwayDb, query: &str) -> Vec<&'a MidwayHero> {
    let q = query.trim().to_ascii_lowercase();
    let mut out: Vec<&'a MidwayHero> = if q.is_empty() {
        db.raw.heroes.iter().collect()
    } else {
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
    };
    out.sort_by(|a, b| {
        b.clear_count
            .cmp(&a.clear_count)
            .then_with(|| a.npc.cmp(&b.npc))
    });
    out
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
                    aghanim_archetype: None,
                    eco: 1.06,
                    clear_count: 1200,
                    clear_share: 54.5,
                    mh_win_delta: -5.6,
                    total_runs: 2800,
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
                    aghanim_archetype: None,
                    eco: 1.0,
                    clear_count: 1000,
                    clear_share: 45.5,
                    mh_win_delta: 2.0,
                    total_runs: 2000,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
                    is_toggle: false,
                    behavior: String::new(),
                    mana_cost: 0.0,
                    has_passive_cd: false,
                    is_aoe_scalable: false,
                    stats: Default::default(),
                    stat_passive_gold_value: 0.0,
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
            augment_item_synergy: BTreeMap::new(),
            affix_stack_stats: BTreeMap::new(),
            aug_icon_index: BTreeMap::new(),
        };
        MidwayDb::from_data(data)
    }

    #[test]
    fn star_lock_rules_strictly_enforced_core_and_utility() {
        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);

        // v0.2.8: 0 starred targets -> ZERO items highlighted in shop (`S_core==0 => ∅`, `S_util==0 => ∅`)!
        let t0 = derive_active_targets(&sess.board, &db, 5);
        assert!(t0.finished.is_empty(), "0 stars must highlight ZERO finished items");
        assert!(t0.missing_parts.is_empty(), "0 stars must highlight ZERO parts");

        // Star 1 Core (Ballista) -> ONLY Ballista highlighted in Core, Daedalus excluded!
        sess.toggle_star(&db, "item_dc_ballista");
        let t1 = derive_active_targets(&sess.board, &db, 5);
        assert!(t1.finished.contains_key("item_dc_ballista"));
        assert!(!t1.finished.contains_key("item_greater_crit"), "unstarred core must not highlight when >=1 core starred");
        assert!(!t1.finished.contains_key("item_wind_waker"));

        // Star 1 Utility (Wind Waker) -> Wind Waker now highlighted alongside Ballista!
        sess.toggle_star(&db, "item_wind_waker");
        let t2 = derive_active_targets(&sess.board, &db, 5);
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

        // Verify FPA1 item atlas has all 199 real textured item icons + 1 official recipe scroll icon
        let atlas = PortraitAtlas::parse(ATLAS_BYTES).expect("baked midway_items.bin must parse");
        assert_eq!(
            atlas.len(),
            200,
            "expected 199 item icons + 1 official ui.recipe scroll icon in midway_items.bin"
        );
        assert!(
            atlas.get(crate::core::midway::data::RECIPE_SCROLL_ICON_ID).is_some(),
            "midway_items.bin must contain official ui.recipe scroll icon"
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
        let phys_key = sess.current_star_bucket_key();
        sess.toggle_star(&db, "item_dc_ballista");
        sess.select_archetype(&db, Archetype::Magic);
        let magic_key = sess.current_star_bucket_key();
        assert_ne!(phys_key, magic_key);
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

        assert!(sess
            .midway_prefs
            .buckets
            .get(&phys_key)
            .is_some_and(|b| b.pinned_extra_items.contains(&"item_dc_ballista".to_string())));
        assert!(sess
            .midway_prefs
            .buckets
            .get(&magic_key)
            .is_some_and(|b| b.pinned_extra_items.contains(&"item_octarine_core".to_string())));
    }

    #[test]
    fn augment_label_never_leaks_raw_underscore_id() {
        use crate::core::midway::augment::{
            evaluate_augment, AugmentCtx, AugmentPlacement, UnusableReason,
        };

        let db = sample_db();
        let ctx = AugmentCtx {
            hero_npc: "npc_dota_hero_sniper",
            archetype_id: "",
            round: 4,
            ..Default::default()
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
        assert!(!eval.is_high_value);
        assert_eq!(
            eval.placement,
            AugmentPlacement::Unusable(UnusableReason::UnknownAffix)
        );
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
        use crate::core::midway::augment::{
            evaluate_placement, AugmentCtx, AugmentPlacement, UnusableReason,
        };

        let db = sample_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);
        sess.round = 6;
        sess.bag = vec!["item_lesser_crit".into()]; // sockets == 1
        sess.recompute(&db, 0);

        let ctx_before = AugmentCtx {
            hero_npc: &sess.hero_npc,
            archetype_id: &sess.selected_archetype_id,
            round: sess.round,
            bag: &sess.bag,
            used_sockets: &sess.estimated_used_sockets,
            ..Default::default()
        };
        assert_eq!(
            evaluate_placement(&db, &ctx_before, "affix_headshot_crit"),
            AugmentPlacement::AnySocket
        );

        // Fill the 1 socket on Crystalys -> placement must report no free sockets
        sess.record_socket_used(&db, "item_lesser_crit");
        let ctx_after = AugmentCtx {
            hero_npc: &sess.hero_npc,
            archetype_id: &sess.selected_archetype_id,
            round: sess.round,
            bag: &sess.bag,
            used_sockets: &sess.estimated_used_sockets,
            ..Default::default()
        };
        assert_eq!(
            evaluate_placement(&db, &ctx_after, "affix_headshot_crit"),
            AugmentPlacement::Unusable(UnusableReason::NoEmptySocket)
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

        // 1. Select Techies in idle state: ZERO neutral capsules visible
        sess.select_hero(&db, "npc_dota_hero_techies");
        assert!(
            sess.visible_archetypes.iter().all(|c| !c.is_neutral),
            "idle state must show ZERO neutral capsules"
        );
        let default_id = sess.selected_archetype_id.clone();
        assert!(!default_id.is_empty());

        // 2. Techies R0 gets a sub-gate souvenir (admirals_cutlass) -> MUST NOT auto-switch!
        sess.round = 1;
        sess.toggle_souvenir(&db, "admirals_cutlass");
        assert_eq!(
            sess.selected_archetype_id, default_id,
            "sub-gate souvenir must NEVER trigger auto-switch"
        );
        assert!(!sess.opening_auto_switched);

        // 3. Techies R0 gets Keen Beacon (deploy_turrets, C_h>=15 && share>=12%) -> ONE-TIME auto-switch
        sess.toggle_souvenir(&db, "deploy_turrets");
        assert_eq!(
            sess.selected_archetype_id, "neutral:deploy_turrets",
            "R0 qualifying neutral deploy_turrets must auto-switch once"
        );
        assert!(sess.opening_auto_switched);
        assert!(
            sess.visible_archetypes
                .iter()
                .any(|c| c.id == "neutral:deploy_turrets" && c.is_neutral),
            "owned neutral capsule must appear in visible_archetypes"
        );
        assert!(sess.switch_hint.is_none());

        // 4. Mid-run (R3) when currently on default archetype and getting death_ward (C_h>=15 && share>=12%):
        //    MUST NOT auto-switch; emits switch_hint only!
        sess.select_archetype_id(&db, &default_id);
        sess.round = 3;
        sess.toggle_souvenir(&db, "death_ward");
        assert_eq!(
            sess.selected_archetype_id, default_id,
            "R2+ / after opening switch must NEVER mutate selected_archetype_id"
        );
        assert!(
            sess.visible_archetypes
                .iter()
                .any(|c| c.id == "neutral:death_ward" && c.is_neutral),
            "newly owned neutral souvenir must append its capsule"
        );
        let hint = sess
            .switch_hint
            .as_ref()
            .expect("mid-run qualifying neutral souvenir must emit switch_hint");
        assert!(
            hint.archetype_id == "neutral:death_ward" || hint.archetype_id == "neutral:deploy_turrets",
            "expected qualifying neutral switch_hint, got {}",
            hint.archetype_id
        );

        // 5. Clicking × dismisses hint without switching
        sess.dismiss_switch_hint();
        assert_eq!(sess.selected_archetype_id, default_id);

        // 6. Fresh match on Keeper of the Light at R4 (mid-run, never auto-switched) gets deploy_turrets -> hint only
        sess.select_hero(&db, "npc_dota_hero_keeper_of_the_light");
        sess.reset_match_overrides(&db, 100);
        let kotl_def = sess.selected_archetype_id.clone();
        sess.round = 4;
        sess.toggle_souvenir(&db, "deploy_turrets");
        assert_eq!(
            sess.selected_archetype_id, kotl_def,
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
                (1..=4).contains(&archs.len()),
                "hero {} must have 1..=4 archetypes, got {}",
                h.short,
                archs.len()
            );
            for a in archs {
                check_name(&h.short, &a.name_zh);
                assert!(
                    a.clear_share.is_finite() && a.clear_share >= 0.0 && a.clear_share <= 100.0,
                    "hero {} archetype {} has invalid clear_share {}",
                    h.short,
                    a.name_zh,
                    a.clear_share
                );
            }
            if h.short == "kunkka" {
                for a in archs {
                    for s in &a.opening_souvenirs {
                        let sh = a.opening_souvenir_share.get(s).copied().unwrap_or(0.0);
                        let cn = a.opening_souvenir_n.get(s).copied().unwrap_or(0);
                        assert!(
                            sh >= 55.0 && cn >= 10,
                            "Kunkka {} opening souvenir {s} violates >=55% && C>=10 gate ({sh}%, {cn})",
                            a.name_zh
                        );
                    }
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

        // 1. Kunkka R0 getting sub-gate admirals_cutlass MUST NEVER auto-switch
        sess.select_hero(&db, "npc_dota_hero_kunkka");
        let kunkka_def = sess.selected_archetype_id.clone();
        sess.round = 1;
        sess.toggle_souvenir(&db, "admirals_cutlass");
        assert_eq!(sess.selected_archetype_id, kunkka_def, "admirals_cutlass must never auto-switch Kunkka");
        assert!(!sess.opening_auto_switched);

        // 2. Neutral capsule displays per-hero cleared holding share (hero_clear_shares or clear_share)
        let turrets = db
            .neutral_archetype("neutral:deploy_turrets")
            .expect("deploy_turrets exists");
        let expected_share = turrets
            .hero_clear_shares
            .get("npc_dota_hero_kunkka")
            .copied()
            .unwrap_or(turrets.clear_share);
        assert!(
            (db.neutral_hero_clear_share(turrets, "npc_dota_hero_kunkka") - expected_share).abs() < 1e-4
        );

        // 3. R2+ getting a neutral souvenir below the C_h>=15 && share>=12% gate MUST NOT emit switch_hint
        sess.select_hero(&db, "npc_dota_hero_kunkka");
        sess.reset_match_overrides(&db, 10);
        sess.round = 4;
        if let Some(low_neutral) = db.neutral_archetypes().iter().find(|n| {
            let c_h = db.neutral_hero_clear_count(n, "npc_dota_hero_kunkka");
            let sh = db.neutral_hero_clear_share(n, "npc_dota_hero_kunkka");
            !(c_h >= 15 && sh >= 12.0)
        }) {
            sess.toggle_souvenir(&db, &low_neutral.souvenir_short);
            assert!(
                sess.switch_hint.is_none(),
                "R2+ sub-gate neutral {} must NEVER emit switch_hint",
                low_neutral.id
            );
        }

        // 4. Neutral arch_item_clear_share has ZERO silent fallback to default hero archetype
        assert_eq!(
            db.arch_item_clear_share("npc_dota_hero_kunkka", "neutral:deploy_turrets", "item_nonexistent_test"),
            None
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
                        active: true,
                    },
                    Skill {
                        name: "sniper_headshot".into(),
                        level: 0,
                        ult: false,
                        passive: false,
                        active: true,
                    },
                    Skill {
                        name: "sniper_take_aim".into(),
                        level: 0,
                        ult: false,
                        passive: false,
                        active: true,
                    },
                    Skill {
                        name: "sniper_assassinate".into(),
                        level: 0,
                        ult: true,
                        passive: false,
                        active: true,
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: true,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
                Skill { name: "oracle_fortunes_end_dc".into(), level: q_lvl, ult: false, passive: false, active: true },
                Skill { name: "oracle_fates_edict_dc".into(), level: 0, ult: false, passive: false, active: true },
                Skill { name: "oracle_purifying_flames_dc".into(), level: 0, ult: false, passive: false, active: true },
                Skill { name: "oracle_prognosticate".into(), level: 1, ult: false, passive: true, active: true },
                Skill { name: "oracle_false_promise_dc".into(), level: 0, ult: true, passive: false, active: true },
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
        //    Oracle Lv1 with 0 spent -> MUST emit the archetype's MH-EB Lv1 skill hint (non-empty Q/W/E)!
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
        let hint_lv1 = sess
            .skill_hint
            .clone()
            .expect("PRE_GAME Oracle Lv1 with omitted ability_points must emit Lv1 hint");
        assert!(matches!(hint_lv1.key_label.as_str(), "Q" | "W" | "E"));
        assert!(!hint_lv1.ability_id.is_empty());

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
        use crate::core::midway::shop::{should_prompt_reroll, should_prompt_reroll_with_pins};

        // 1. no_starred_targets == true MUST NEVER prompt reroll (even with 5000g or free rerolls!)
        assert!(!should_prompt_reroll(true, false, true, false, 5, 5000, Some((100, 0))));
        assert!(!should_prompt_reroll(true, false, true, false, 5, 5000, Some((0, 2))));
        assert!(!should_prompt_reroll(true, false, true, true, 14, 5000, Some((100, 0))));

        // 2. Slice 1.4 Step 4 paid reroll formula (`r <= 12`):
        //    Requires `keep == 0`, `free_cols >= 2`, `g_free - cost >= 600`,
        //    and `c_eff = cost * K / free_cols <= g_free * 0.16`.
        assert!(should_prompt_reroll(true, false, false, false, 3, 1500, Some((125, 0))));
        assert!(!should_prompt_reroll(true, false, false, false, 3, 1500, Some((250, 0))));
        assert!(!should_prompt_reroll(true, false, false, false, 3, 700, Some((125, 0))));
        // `free_cols <= 1` (e.g. 2 of 3 cols pinned) hard-blocks paid reroll for `r <= 12`!
        assert!(!should_prompt_reroll_with_pins(true, false, false, false, 3, 2500, 0, 3, 2, Some((125, 0))));
        // `keep_gold > 0` deducts reserved gold into `g_free = (sim_gold - keep_gold).max(0)`:
        // ample surplus (`2500 - 800 = 1700`) still allows paid reroll; tight surplus (`1500 - 800 = 700`) blocks it!
        assert!(should_prompt_reroll_with_pins(true, false, false, false, 3, 2500, 800, 3, 0, Some((125, 0))));
        assert!(!should_prompt_reroll_with_pins(true, false, false, false, 3, 1500, 800, 3, 0, Some((125, 0))));
        // Any hit or unread > 0 still suppresses reroll
        assert!(!should_prompt_reroll(true, true, false, false, 3, 2500, Some((125, 0))));
        assert!(!should_prompt_reroll(false, false, false, false, 3, 2500, Some((125, 0))));

        // 3. R13+ late-game share doubles to 0.32 (`c_eff <= 0.32 * g_free`)
        assert!(should_prompt_reroll(true, false, false, false, 5, 1200, Some((125, 0))));
        assert!(should_prompt_reroll(true, false, false, false, 10, 1200, Some((150, 0))));
        assert!(should_prompt_reroll(true, false, false, false, 13, 1200, Some((350, 0))));

        // 4. Free reroll (non-final shop): zero-cost reroll always allowed when free_cols >= 1 (even < 450g)
        assert!(should_prompt_reroll(true, false, false, false, 3, 450, Some((0, 1))));
        assert!(should_prompt_reroll(true, false, false, false, 3, 340, Some((0, 1))));
        assert!(should_prompt_reroll(true, false, false, false, 3, 0, Some((0, 1))));

        // 5. Final shop (R14/R15, `min_after = 300`, `share = 0.32`)
        assert!(should_prompt_reroll(true, false, false, true, 14, 250, Some((0, 1))));
        assert!(!should_prompt_reroll(true, false, false, true, 14, 249, Some((0, 1))));
        assert!(should_prompt_reroll(true, false, false, true, 14, 500, Some((125, 0))));
        assert!(!should_prompt_reroll(true, false, false, true, 14, 400, Some((125, 0))));
        assert!(should_prompt_reroll(true, false, false, true, 15, 1000, Some((300, 0))));
    }

    #[test]
    fn same_hero_archetype_switch_wires_all_n5_data_and_isolates_stars() {
        use crate::core::midway::augment::evaluate_augment;
        use crate::core::midway::mom::game::{Game, Skill};
        use crate::core::midway::mom_engine::{
            apply_archetype_reward_deltas, embedded_mom_data_zh, recommend_skill_up_gsi_for_arch,
            RewardCardOverlay, RewardOverlayState,
        };

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();

        // 1. Find a hero with >= 2 surviving archetypes sharing the SAME role enum (e.g. Arc Warden or Sniper)
        let (hero_npc, arch_a, arch_b) = db
            .raw
            .heroes
            .iter()
            .find_map(|h| {
                for i in 0..h.build_archetypes.len() {
                    for j in (i + 1)..h.build_archetypes.len() {
                        if h.build_archetypes[i].role_archetype
                            == h.build_archetypes[j].role_archetype
                        {
                            return Some((
                                h.npc.clone(),
                                h.build_archetypes[i].clone(),
                                h.build_archetypes[j].clone(),
                            ));
                        }
                    }
                }
                None
            })
            .expect("must have hero with >=2 archetypes sharing same role enum");

        // 2. P1 #3: Star bucket isolation by exact selected_archetype_id
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.select_hero(&db, &hero_npc);
        sess.select_archetype_id(&db, &arch_a.id);
        let probe_item = arch_a.kits[0].items[0].clone();
        sess.toggle_star(&db, &probe_item);
        assert!(sess.current_stars().contains(&probe_item));

        sess.select_archetype_id(&db, &arch_b.id);
        assert!(
            !sess.current_stars().contains(&probe_item),
            "same-role archetype {} must NOT inherit stars from {}",
            arch_b.id,
            arch_a.id
        );

        // 3. P2 #9: Transition star protection when overlapping a 6-slot kit item
        let (overlap_hero, overlap_arch_id, overlap_kit, overlap_item) = db
            .raw
            .heroes
            .iter()
            .find_map(|h| {
                for a in &h.build_archetypes {
                    for k in &a.kits {
                        for tr in &a.transitions {
                            if k.items.iter().any(|x| x == &tr.item_id) {
                                return Some((
                                    h.npc.clone(),
                                    a.id.clone(),
                                    k.items.clone(),
                                    tr.item_id.clone(),
                                ));
                            }
                        }
                    }
                }
                None
            })
            .expect("must have at least one archetype where a transition item overlaps a 6-slot kit");

        let mut sess_ov = MidwaySession::new(&db, BTreeMap::new(), false);
        sess_ov.select_hero(&db, &overlap_hero);
        sess_ov.select_archetype_id(&db, &overlap_arch_id);
        // Standalone transitions were removed in v0.5 (`RecommendationBoard.transitions` deleted);
        // whole-kit star/unstar toggles all 6 items cleanly.
        let _ = overlap_kit;
        sess_ov.toggle_star(&db, &overlap_item);
        assert!(sess_ov.current_stars().contains(&overlap_item));
        sess_ov.select_kit(&db, 0);
        assert!(sess_ov.board.kits[0].selected);
        sess_ov.toggle_star(&db, &overlap_item);
        assert!(sess_ov.current_stars().is_empty());

        // 4. P0 #1: Archetype skill_order drives recommend_skill_up_gsi_for_arch
        let mom_data = embedded_mom_data_zh();
        let (sk_hero, sk_a, sk_b) = db
            .raw
            .heroes
            .iter()
            .find_map(|h| {
                let skills_arr = mom_data.skills.get(&h.npc)?.get("o")?.as_array()?;
                let mut uniq: Vec<&str> = Vec::new();
                for v in skills_arr {
                    if let Some(s) = v.as_str() {
                        if !uniq.contains(&s) && uniq.len() < 4 {
                            uniq.push(s);
                        }
                    }
                }
                if uniq.len() < 4 {
                    return None;
                }
                let basic = &uniq[0..3];
                for i in 0..h.build_archetypes.len() {
                    for j in (i + 1)..h.build_archetypes.len() {
                        let fa = h.build_archetypes[i]
                            .skill_order
                            .iter()
                            .find(|s| basic.contains(&s.as_str()));
                        let fb = h.build_archetypes[j]
                            .skill_order
                            .iter()
                            .find(|s| basic.contains(&s.as_str()));
                        if let (Some(a0), Some(b0)) = (fa, fb) {
                            if a0 != b0 {
                                return Some((
                                    h.npc.clone(),
                                    h.build_archetypes[i].clone(),
                                    h.build_archetypes[j].clone(),
                                ));
                            }
                        }
                    }
                }
                None
            })
            .expect("must have hero with two archetypes having distinct Lv1 skill_order");
        let gsi_skills: Vec<Skill> = mom_data.skills[&sk_hero]["o"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .fold(Vec::new(), |mut acc, name| {
                if !acc.iter().any(|s: &Skill| s.name == name) && acc.len() < 4 {
                    acc.push(Skill {
                        name: name.to_string(),
                        level: 0,
                        ult: acc.len() == 3,
                        passive: false,
                        active: true,
                    });
                }
                acc
            });
        if gsi_skills.len() == 4 {
            let game = Game {
                hero: sk_hero.clone(),
                level: 1,
                ability_points: Some(1),
                skills: gsi_skills,
                ..Default::default()
            };
            let h_a = recommend_skill_up_gsi_for_arch(
                mom_data,
                &game,
                &[],
                db.arch_skill_order(&sk_hero, &sk_a.id),
            )
            .expect("arch A skill hint");
            let h_b = recommend_skill_up_gsi_for_arch(
                mom_data,
                &game,
                &[],
                db.arch_skill_order(&sk_hero, &sk_b.id),
            )
            .expect("arch B skill hint");
            assert_ne!(
                h_a.ability_id, h_b.ability_id,
                "switching archetype on {sk_hero} must change skill_up recommendation"
            );
        }

        // 5. P0 #1: RewardOverlayState visitor_stats / souv_stats delta changes across archetypes
        let mut found_reward_diff = false;
        'outer_rew: for h in &db.raw.heroes {
            for i in 0..h.build_archetypes.len() {
                for j in (i + 1)..h.build_archetypes.len() {
                    let a = &h.build_archetypes[i];
                    let b = &h.build_archetypes[j];
                    for (k, &va) in &a.visitor_stats {
                        if let Some(&vb) = b.visitor_stats.get(k) {
                            if (va - vb).abs() >= 0.5 {
                                if let Some((npc, opt)) = k.split_once(':') {
                                    let mut r1 = RewardOverlayState {
                                        npc_en: npc.to_string(),
                                        npc_zh: npc.to_string(),
                                        cards: vec![RewardCardOverlay {
                                            id: opt.to_string(),
                                            name_zh: opt.to_string(),
                                            x: 0.5,
                                            y: 0.5,
                                            card_w: 0.145,
                                            raw_win_delta: 0.0,
                                            win_delta: 0.0,
                                            reason: crate::core::midway::mom_engine::RewardReasonTag::None,
                                        }],
                                        pick_idx: Some(0),
                                        skip: false,
                                        banner: None,
                                    };
                                    let mut r2 = r1.clone();
                                    apply_archetype_reward_deltas(&db, &h.npc, &a.id, &mut r1);
                                    apply_archetype_reward_deltas(&db, &h.npc, &b.id, &mut r2);
                                    // Causally anchored to rewards.json with bounded EB archetype residual,
                                    // while still differentiating archetypes when visitor_stats differ.
                                    assert!(
                                        (r1.cards[0].win_delta - r2.cards[0].win_delta).abs() > 0.01
                                            || (va - vb).abs() < 0.2
                                    );
                                    found_reward_diff = true;
                                    break 'outer_rew;
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(found_reward_diff, "visitor_stats must differentiate reward deltas across archetypes");

        // 6. P0 #1: Augment evaluation uses arch_aug_win_points across archetypes
        let mut found_aug_diff = false;
        'outer_aug: for h in &db.raw.heroes {
            for i in 0..h.build_archetypes.len() {
                for j in (i + 1)..h.build_archetypes.len() {
                    let a = &h.build_archetypes[i];
                    let b = &h.build_archetypes[j];
                    for (aff, &va) in &a.aug_stats {
                        if let Some(&vb) = b.aug_stats.get(aff) {
                            if (va - vb).abs() >= 0.5 && db.affix(aff).is_some() {
                                let bag = vec!["item_lesser_crit".to_string()];
                                let ctx_a = crate::core::midway::augment::AugmentCtx {
                                    hero_npc: &h.npc,
                                    archetype_id: &a.id,
                                    round: 6,
                                    bag: &bag,
                                    ..Default::default()
                                };
                                let ctx_b = crate::core::midway::augment::AugmentCtx {
                                    archetype_id: &b.id,
                                    ..ctx_a
                                };
                                let ea = evaluate_augment(&db, &ctx_a, aff, 3, false, 900, false, false);
                                let eb = evaluate_augment(&db, &ctx_b, aff, 3, false, 900, false, false);
                                if (ea.points - eb.points).abs() >= 0.4 {
                                    found_aug_diff = true;
                                    break 'outer_aug;
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(found_aug_diff, "evaluate_augment must vary with active archetype aug_stats");

        // 7. P0 #2: Real Diff-5 lto_stats populated and accessible via arch_lto_delta
        let non_empty_lto = db
            .raw
            .heroes
            .iter()
            .flat_map(|h| h.build_archetypes.iter())
            .filter(|a| !a.lto_stats.is_empty())
            .count();
        assert!(
            non_empty_lto >= 50,
            "expected real Diff-5 lto_stats across archetypes, got only {non_empty_lto}"
        );
        let first_h = &db.raw.heroes[0];
        let first_a = &first_h.build_archetypes[0];
        let (sample_lto_item, &sample_lto_val) = first_a.lto_stats.iter().next().unwrap();
        assert_eq!(
            db.arch_lto_delta(&first_h.npc, &first_a.id, sample_lto_item),
            Some(sample_lto_val)
        );
    }

    #[test]
    fn aghanim_stage1_rubick_five_scenarios_and_31_hero_coverage() {
        use crate::core::midway::mom::read::ShopRead;
        use crate::core::midway::mom_engine::{CombatSignal, RewardCardOverlay, RewardOverlayState};

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway_data.json");

        // All 31 Midway heroes must have a baked `aghanim:<hero_short>` archetype with >= 1 kit & guide.
        assert_eq!(db.raw.heroes.len(), 31);
        for h in &db.raw.heroes {
            let ag = h
                .aghanim_archetype
                .as_ref()
                .unwrap_or_else(|| panic!("hero {} missing aghanim_archetype", h.npc));
            assert_eq!(ag.id, format!("aghanim:{}", h.short));
            assert!(
                !ag.kits.is_empty(),
                "hero {} aghanim_archetype has 0 kits",
                h.npc
            );
            assert!(
                !ag.guide_zh.trim().is_empty(),
                "hero {} aghanim_archetype has empty guide_zh",
                h.npc
            );
        }

        // Verify 10-language Rubick visitor name matcher
        for name in [
            "Rubick",
            "rubick",
            "npc_dota_hero_rubick",
            "拉比克",
            "Рубик",
            "ルービック",
            "루빅",
        ] {
            assert!(is_rubick_visitor_name(name), "must recognize {name}");
        }
        assert!(!is_rubick_visitor_name("Crumpy"));
        assert!(!is_rubick_visitor_name(""));

        let hero_npc = "npc_dota_hero_legion_commander";
        let expected_agh_id = "aghanim:legion_commander";

        // Scenario 1: Unseen Rubick -> Aghanim capsule strictly hidden
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.select_hero(&db, hero_npc);
        let default_arch_id = sess.selected_archetype_id.clone();
        assert!(!sess.rubick_stage1_seen);
        assert!(
            sess.visible_archetypes.iter().all(|c| !c.is_aghanim),
            "Aghanim capsule must be hidden before Stage 1 Rubick"
        );

        let make_rubick_frame = |round: i32, npc_en: &str, npc_zh: &str| MomFrameAnalysis {
            shop: ShopRead::default(),
            raw_reward: None,
            reward: Some(RewardOverlayState {
                npc_en: npc_en.to_string(),
                npc_zh: npc_zh.to_string(),
                cards: vec![RewardCardOverlay {
                    id: if round <= 2 {
                        "buy_item_dark_carnival_tome_of_aghanim".to_string()
                    } else {
                        "give_item".to_string()
                    },
                    name_zh: if round <= 2 {
                        "购买书".to_string()
                    } else {
                        "交出物品".to_string()
                    },
                    x: 0.5,
                    y: 0.5,
                    card_w: 0.145,
                    raw_win_delta: 0.0,
                    win_delta: 0.0,
                    reason: crate::core::midway::mom_engine::RewardReasonTag::None,
                }],
                pick_idx: Some(0),
                skip: false,
                banner: None,
            }),
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: Vec::new(),
            souvenirs_high_conf: Vec::new(),
            mates: Vec::new(),
            lives: None,
            teammate_inv: Vec::new(),
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
            round: Some((round, false)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: Vec::new(),
            hud_plus_buttons: Vec::new(),
        };

        // Scenario 2: R13 Rubick (give_item) must NOT false-trigger Aghanim capsule
        sess.apply_mom_analysis(&db, make_rubick_frame(13, "Rubick", "拉比克"), 1000);
        assert!(
            !sess.rubick_stage1_seen,
            "R13 Rubick must NOT trigger rubick_stage1_seen"
        );
        assert!(sess.visible_archetypes.iter().all(|c| !c.is_aghanim));
        assert_eq!(sess.selected_archetype_id, default_arch_id);

        // Scenario 3a: R1 Rubick shows `is_aghanim: true` capsule but NEVER auto-switches
        sess.reset_match_overrides(&db, 1500);
        sess.apply_mom_analysis(&db, make_rubick_frame(1, "Rubick", "拉比克"), 2000);
        assert!(sess.rubick_stage1_seen);
        let agh_cap = sess
            .visible_archetypes
            .iter()
            .find(|c| c.is_aghanim)
            .expect("R1 Rubick must reveal is_aghanim capsule");
        assert_eq!(agh_cap.id, expected_agh_id);
        assert_eq!(
            sess.selected_archetype_id, default_arch_id,
            "Aghanim capsule must NEVER auto-switch"
        );
        assert!(
            sess.switch_hint.is_none(),
            "Aghanim must not emit auto/switch_hint banner"
        );

        let mk_gsi = |phase: GamePhase, hero: Option<&str>, items: Vec<String>| GsiSnapshot {
            phase,
            my_side: None,
            my_hero_id: None,
            my_hero_npc: hero.map(String::from),
            custom_game_name: Some("dark_carnival".to_string()),
            match_id: Some("99999".to_string()),
            gold: Some(1500),
            items,
            has_shard: false,
            has_scepter: false,
            is_spectator: false,
            draft: None,
            spectator_radiant_heroes: [None; 5],
            spectator_dire_heroes: [None; 5],
            mom_game: crate::core::midway::mom::game::Game::default(),
            raw_state: "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS".to_string(),
        };

        // Scenario 3b: Rescue signal via GSI bag holding `item_dark_carnival_tome_of_aghanim` at any round
        let mut sess_tome = MidwaySession::new(&db, BTreeMap::new(), false);
        sess_tome.select_hero(&db, hero_npc);
        sess_tome.round = 6;
        let snap = mk_gsi(
            GamePhase::InGame,
            Some(hero_npc),
            vec!["item_dark_carnival_tome_of_aghanim".to_string()],
        );
        sess_tome.apply_gsi(&db, &snap, 3000);
        assert!(sess_tome.rubick_stage1_seen);
        assert!(sess_tome.visible_archetypes.iter().any(|c| c.is_aghanim));
        assert_eq!(
            sess_tome.selected_archetype_id, default_arch_id,
            "Tome of Aghanim rescue trigger must NEVER auto-switch"
        );

        // Scenario 4: Manual click switches into Aghanim with full 6-slot kits, guide, skill order,
        // visitor/LTO stats, and isolated Star bucket (`aghanim:<hero_short>`).
        let def_probe = sess.board.kits[0].kit.items[0].clone();
        sess.toggle_star(&db, &def_probe);
        assert!(sess.current_stars().contains(&def_probe));

        sess.select_archetype_id(&db, expected_agh_id);
        assert_eq!(sess.selected_archetype_id, expected_agh_id);
        assert!(sess.current_star_bucket_key().ends_with(expected_agh_id));
        assert!(
            sess.current_stars().is_empty(),
            "Aghanim star bucket must be isolated from default archetype"
        );
        assert!(!sess.board.kits.is_empty());
        assert_eq!(sess.board.kits[0].kit.items.len(), 6);
        assert!(!sess.active_guide_zh(&db).trim().is_empty());
        assert!(
            db.arch_skill_order(hero_npc, expected_agh_id).is_some(),
            "Aghanim archetype must wire skill_order"
        );
        let agh_item = sess.board.kits[0].kit.items[0].clone();
        sess.toggle_star(&db, &agh_item);
        assert!(sess.current_stars().contains(&agh_item));

        // Verify default bucket was untouched
        sess.select_archetype_id(&db, &default_arch_id);
        assert!(sess.current_stars().contains(&def_probe));

        // Scenario 5: Match reset / new match re-hides Aghanim capsule and reverts to default archetype
        sess.select_archetype_id(&db, expected_agh_id);
        sess.reset_match_overrides(&db, 4000);
        assert!(!sess.rubick_stage1_seen);
        assert!(sess.visible_archetypes.iter().all(|c| !c.is_aghanim));
        assert_eq!(sess.selected_archetype_id, default_arch_id);

        // Also verify GSI PostGame/HeroSelection clears rubick_stage1_seen
        sess.mark_rubick_stage1_seen(&db);
        assert!(sess.rubick_stage1_seen);
        let post_snap = mk_gsi(GamePhase::HeroSelection, None, Vec::new());
        sess.apply_gsi(&db, &post_snap, 5000);
        assert!(!sess.rubick_stage1_seen);
        assert!(sess.visible_archetypes.iter().all(|c| !c.is_aghanim));
    }

    #[test]
    fn aghanim_rubick_requires_confirmed_or_frame_stage1_round() {
        use crate::core::midway::mom::read::ShopRead;
        use crate::core::midway::mom_engine::{CombatSignal, RewardCardOverlay, RewardOverlayState};

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway_data.json");
        let hero_npc = "npc_dota_hero_legion_commander";

        let make_rubick_no_round = || MomFrameAnalysis {
            shop: ShopRead::default(),
            raw_reward: None,
            reward: Some(RewardOverlayState {
                npc_en: "Rubick".to_string(),
                npc_zh: "拉比克".to_string(),
                cards: vec![RewardCardOverlay {
                    id: "give_item".to_string(),
                    name_zh: "交出物品".to_string(),
                    x: 0.5,
                    y: 0.5,
                    card_w: 0.145,
                    raw_win_delta: 0.0,
                    win_delta: 0.0,
                    reason: crate::core::midway::mom_engine::RewardReasonTag::None,
                }],
                pick_idx: Some(0),
                skip: false,
                banner: None,
            }),
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: Vec::new(),
            souvenirs_high_conf: Vec::new(),
            mates: Vec::new(),
            lives: None,
            teammate_inv: Vec::new(),
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
            round: None,
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: Vec::new(),
            hud_plus_buttons: Vec::new(),
        };

        // 1. Unconfirmed round (default round=1, round_confirmed=false) + frame round=None -> MUST NOT trigger
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.select_hero(&db, hero_npc);
        let default_arch = sess.selected_archetype_id.clone();
        assert!(!sess.round_confirmed);
        sess.apply_mom_analysis(&db, make_rubick_no_round(), 1000);
        assert!(
            !sess.rubick_stage1_seen,
            "unconfirmed round with analysis.round == None must NOT trigger Aghanim on Rubick"
        );
        assert!(sess.visible_archetypes.iter().all(|c| !c.is_aghanim));

        // 2. Once round=1 is confirmed, even if Rubick modal frame occludes round (`None`), it MUST trigger (without auto-switch)
        sess.apply_detected_round(&db, 1, 1500);
        assert!(sess.round_confirmed);
        sess.apply_mom_analysis(&db, make_rubick_no_round(), 2000);
        assert!(sess.rubick_stage1_seen);
        assert!(sess.visible_archetypes.iter().any(|c| c.is_aghanim));
        assert_eq!(sess.selected_archetype_id, default_arch);

        // 3. Reset clears both round_confirmed and rubick_stage1_seen
        sess.reset_match_overrides(&db, 3000);
        assert!(!sess.round_confirmed);
        assert!(!sess.rubick_stage1_seen);
    }

    #[test]
    fn all_31_heroes_archetype_kits_role_purity_and_lina_dual_split() {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        let is_magic_core = |id: &str| {
            matches!(
                id,
                "item_octarine_core"
                    | "item_bloodstone"
                    | "item_dc_spell_prism"
                    | "item_dc_quickening_charm"
                    | "item_ethereal_blade"
                    | "item_kaya_and_sange"
                    | "item_yasha_and_kaya"
                    | "item_dagon_5"
                    | "item_shivas_guard"
                    | "item_refresher"
                    | "item_dc_timeless_relic"
                    | "item_devastator"
                    | "item_ultimate_scepter"
                    | "item_wind_waker"
                    | "item_sheepstick"
            )
        };
        let is_phys_core = |id: &str| {
            matches!(
                id,
                "item_greater_crit"
                    | "item_dc_ballista"
                    | "item_satanic"
                    | "item_mjollnir"
                    | "item_butterfly"
                    | "item_monkey_king_bar"
                    | "item_skadi"
                    | "item_bloodthorn"
                    | "item_moon_shard"
                    | "item_abyssal_blade"
                    | "item_desolator"
                    | "item_silver_edge"
                    | "item_assault"
                    | "item_swift_blink"
                    | "item_hurricane_pike"
                    | "item_bfury"
                    | "item_rapier"
                    | "item_disperser"
                    | "item_hydras_breath"
            )
        };

        // 1. Lina must have both physical (`lina_phys_fiery`) and magic (`lina_magic_fiery`) archetypes cleanly separated
        let lina = db
            .hero("npc_dota_hero_lina")
            .expect("Lina must exist in midway_data.json");
        let lina_phys = lina
            .build_archetypes
            .iter()
            .find(|a| a.id == "lina_phys_fiery")
            .expect("Lina must have lina_phys_fiery");
        let lina_magic = lina
            .build_archetypes
            .iter()
            .find(|a| a.id == "lina_magic_fiery")
            .expect("Lina must have lina_magic_fiery");
        assert_eq!(lina_phys.role_archetype, Archetype::Physical);
        assert_eq!(lina_magic.role_archetype, Archetype::Magic);
        assert!(!lina_phys.kits.is_empty() && lina_phys.sample_n > 500);
        assert!(!lina_magic.kits.is_empty() && lina_magic.sample_n > 500);

        // 2. Across ALL 31 heroes and ALL build archetypes, enforce hard role-purity invariant
        assert_eq!(db.raw.heroes.len(), 31);
        for hero in &db.raw.heroes {
            for arch in &hero.build_archetypes {
                for kit in &arch.kits {
                    let m = kit.items.iter().filter(|i| is_magic_core(i)).count();
                    let p = kit.items.iter().filter(|i| is_phys_core(i)).count();
                    if arch.role_archetype == Archetype::Physical {
                        assert!(
                            !(m >= 3 && p == 0),
                            "Pure magic kit {:?} polluted physical archetype {}/{}",
                            kit.items,
                            hero.short,
                            arch.id
                        );
                    } else if arch.role_archetype == Archetype::Magic {
                        assert!(
                            !(p >= 3 && m == 0),
                            "Pure physical kit {:?} polluted magic archetype {}/{}",
                            kit.items,
                            hero.short,
                            arch.id
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn v031_asmodeal_gold_trade_doozy_amplifier_and_part_augment_gate() {
        use crate::core::midway::augment::{evaluate_augment, AugmentCtx};
        use crate::core::midway::mom::{advise, build::Ctx, read::{Line, Screen}};
        use crate::core::midway::mom_engine::{
            apply_archetype_reward_deltas, embedded_mom_data_zh, reward_to_overlay,
        };
        use crate::core::midway::mom_place::{PixelRect, Place};

        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");
        let mom_data = embedded_mom_data_zh();

        // 1. Asmodeal 2-card Chinese trade ("阿斯摩蒂尔" / "金色" / "用生命栏位换取800金钱。" / "离开")
        let sc_asmo = Screen {
            ar: 16.0 / 9.0,
            lines: vec![
                Line { s: "Asmodeal".into(), raw: "阿斯摩蒂尔".into(), x: 0.32, y: 0.32, w: 0.08, h: 0.02 },
                Line { s: "GOLD".into(), raw: "金色".into(), x: 0.50, y: 0.415, w: 0.04, h: 0.02 },
                Line { s: "用生命栏位换取800金钱。".into(), raw: "用生命栏位换取800金钱。".into(), x: 0.47, y: 0.445, w: 0.09, h: 0.02 },
                Line { s: "LEAVE".into(), raw: "离开".into(), x: 0.64, y: 0.420, w: 0.04, h: 0.02 },
            ],
            icons: Vec::new(),
            pins: Vec::new(),
        };
        let ctx_lina = Ctx {
            hero: "npc_dota_hero_lina".into(),
            diff: 5,
            round: 2,
            gold: 2500,
            ..Default::default()
        };
        let raw_r = advise::reward(mom_data, &sc_asmo, &ctx_lina)
            .expect("Asmodeal 2-card Chinese gold trade must be detected");
        assert_eq!(raw_r.npc, "Asmodeal");
        assert_eq!(raw_r.opts.len(), 2);
        let mut ov = reward_to_overlay(&raw_r, &Place::of(PixelRect::new(0, 0, 3840, 2160)));
        assert_eq!(ov.npc_zh, "阿斯摩蒂尔");
        apply_archetype_reward_deltas(&db, "npc_dota_hero_lina", "lina_phys_fiery", &mut ov);
        assert_eq!(ov.cards.len(), 2);

        // 2. Doozy Augment Amplifier uses real rewards.json stats (no hand-coded -1.0 "few augments" penalty)
        let sc_doozy = Screen {
            ar: 16.0 / 9.0,
            lines: vec![
                Line { s: "AUGMENT AMPLIFIER".into(), raw: "强化增幅器".into(), x: 0.48, y: 0.41, w: 0.10, h: 0.02 },
                Line { s: "1000".into(), raw: "1000".into(), x: 0.51, y: 0.44, w: 0.03, h: 0.02 },
                Line { s: "LEAVE".into(), raw: "离开".into(), x: 0.64, y: 0.41, w: 0.04, h: 0.02 },
            ],
            icons: Vec::new(),
            pins: Vec::new(),
        };
        let r_doozy = advise::reward(mom_data, &sc_doozy, &ctx_lina)
            .expect("Doozy 2-card amplifier must be detected");
        let amp = r_doozy.opts.iter().find(|o| o.id == "amplifier").expect("amplifier option");
        assert!(
            amp.score > -1.0,
            "Doozy Amplifier must reflect measured rewards.json score without hand-coded -1.0 penalty: {:?}",
            amp
        );

        // 3. Part-attached augments: Blue Eldritch (tier=2, has_penalty=true) & Green Common (tier=1)
        // must NEVER trigger is_high_value
        let bag = vec!["item_power_treads".to_string()];
        let actx = AugmentCtx {
            hero_npc: "npc_dota_hero_lina",
            archetype_id: "lina_phys_fiery",
            round: 2,
            bag: &bag,
            ..Default::default()
        };
        let blue_eldritch = evaluate_augment(
            &db, &actx, "lina_dragon_slave_AbilityCooldown", 2, true, 750, true, false,
        );
        assert!(!blue_eldritch.is_high_value, "blue eldritch part augment must not highlight");
        let green_common = evaluate_augment(
            &db, &actx, "lina_light_strike_array_AbilityCooldown", 1, false, 1150, true, false,
        );
        assert!(!green_common.is_high_value, "green common part augment must not highlight");
    }

    #[test]
    fn v032_unbiased_transitions_and_no_kit_component_duplication() {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        // 1. Venomancer transitions must exclude non-native / expensive / off-role items
        let banned_venom = [
            "item_pipe",
            "item_consecrated_wraps",
            "item_blink",
            "item_radiance",
            "item_mask_of_madness",
        ];
        let venom = db.hero("npc_dota_hero_venomancer").expect("venomancer");
        for arch in &venom.build_archetypes {
            for tr in &arch.transitions {
                assert!(
                    !banned_venom.contains(&tr.item_id.as_str()),
                    "Venomancer arch {} leaked banned transition {}: {:?}",
                    arch.id,
                    tr.item_id,
                    tr
                );
                assert!(
                    tr.delta_pct > 0.0 && tr.delta_pct < 25.0,
                    "Venomancer arch {} transition {} has implausible delta_pct={}",
                    arch.id,
                    tr.item_id,
                    tr.delta_pct
                );
                assert!(
                    tr.buy_p50_round >= 1 && tr.buy_p50_round <= 7,
                    "Venomancer arch {} transition {} buy_p50={} out of range",
                    arch.id,
                    tr.item_id,
                    tr.buy_p50_round
                );
                assert!(tr.replace_rate >= 40.0 && tr.sample_n >= 40);
                assert!(
                    db.is_native_to_hero(&tr.item_id, "npc_dota_hero_venomancer"),
                    "Venomancer transition {} not in native pool",
                    tr.item_id
                );
            }
        }

        // 2. Across all 31 heroes, no transition item has survivorship spike >= 25% or cost > 3200
        for hero in &db.raw.heroes {
            for arch in &hero.build_archetypes {
                for tr in &arch.transitions {
                    let it = db.item(&tr.item_id).expect("transition item must exist");
                    assert!(it.cost <= 3200, "expensive transition {} ({}g)", it.id, it.cost);
                    assert_ne!(it.category, ItemCategory::Antique);
                    assert!(
                        tr.delta_pct > 0.0 && tr.delta_pct < 25.0,
                        "hero {} arch {} transition {} delta_pct={} out of unbiased range",
                        hero.short,
                        arch.id,
                        tr.item_id,
                        tr.delta_pct
                    );
                }
            }
        }

        // 3. Dawnbreaker Kit #1 starred: whole-kit star covers all 6 items (standalone transitions removed in v0.5).
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.select_hero(&db, "npc_dota_hero_dawnbreaker");
        if !sess.board.kits.is_empty() {
            sess.select_kit(&db, 0);
            assert!(sess.board.kits[0].selected);
        }
    }

    #[test]
    fn v032_augment_3tier_global_best_component_inheritance_and_suggest_pin() {
        use crate::core::midway::augment::{evaluate_augment, evaluate_placement, AugmentCtx, AugmentPlacement};
        use crate::core::midway::mom::read::{Offer, ShopRead};
        use crate::core::midway::mom_engine::CombatSignal;
        use crate::core::midway::mom_place::{PixelRect, Place};
        use crate::core::midway::pregame::{resolve_socket_picker_overlay, SocketPickerKind};
        use crate::core::midway::shop::HighlightKind;

        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        // 1. 3-tier global-best + component inheritance:
        // Starred: Greater Crit + Assault + Satanic + Echo Sabre
        // Bag: Echo Sabre (slot0), Boots (slot1), Claymore (slot2, component of Satanic!)
        let starred = vec![
            "item_greater_crit".to_string(),
            "item_assault".to_string(),
            "item_satanic".to_string(),
            "item_echo_sabre".to_string(),
        ];
        let bag_with_comp = vec![
            "item_echo_sabre".to_string(),
            "item_boots".to_string(),
            "item_claymore".to_string(),
        ];
        let ctx_comp = AugmentCtx {
            hero_npc: "npc_dota_hero_dawnbreaker",
            archetype_id: "",
            round: 4,
            bag: &bag_with_comp,
            starred_targets: &starred,
            ..Default::default()
        };

        // 1a. item_extra_charge -> Tier 1 BestItem on Echo Sabre
        let p_charge = evaluate_placement(&db, &ctx_comp, "item_extra_charge");
        assert!(
            matches!(&p_charge, AugmentPlacement::BestItem { item_id, .. } if item_id == "item_echo_sabre"),
            "item_extra_charge must target Echo Sabre: {:?}",
            p_charge
        );

        // 1b. item_active_bonus -> globally picks Satanic, finds Claymore in bag -> Tier 2 BestComponent!
        let p_active_comp = evaluate_placement(&db, &ctx_comp, "item_active_bonus");
        assert!(
            matches!(
                &p_active_comp,
                AugmentPlacement::BestComponent { component_id, final_item_id, .. }
                if component_id == "item_claymore" && final_item_id == "item_satanic"
            ),
            "item_active_bonus must inherit via Claymore -> Satanic: {:?}",
            p_active_comp
        );

        // 1c. Without Claymore in bag -> Tier 3 ReserveForStarred (NEVER falls back to Echo Sabre!)
        let bag_no_comp = vec!["item_echo_sabre".to_string(), "item_boots".to_string()];
        let ctx_no_comp = AugmentCtx {
            bag: &bag_no_comp,
            ..ctx_comp
        };
        let p_active_res = evaluate_placement(&db, &ctx_no_comp, "item_active_bonus");
        assert!(
            matches!(&p_active_res, AugmentPlacement::ReserveForStarred { item_id, .. } if item_id == "item_satanic"),
            "without Satanic component, must ReserveForStarred(Satanic), never Echo Sabre: {:?}",
            p_active_res
        );

        // 1d. 3x3 socket picker modal mirrors Tier 2 (`先装入 · 继承给撒旦之邪力`) & Tier 3 (`先留着 · 等出撒旦之邪力再装`)
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.select_hero(&db, "npc_dota_hero_dawnbreaker");
        for id in &starred {
            sess.toggle_star(&db, id);
        }
        let place = Place::of(PixelRect::new(0, 0, 3840, 2160));
        let mut slots_comp: [Option<String>; 9] = Default::default();
        slots_comp[0] = Some("item_echo_sabre".to_string());
        slots_comp[1] = Some("item_boots".to_string());
        slots_comp[2] = Some("item_claymore".to_string());
        let sp_comp = resolve_socket_picker_overlay(
            &place,
            &db,
            &sess.board,
            "npc_dota_hero_dawnbreaker",
            4,
            &slots_comp,
            &bag_with_comp,
            false,
            false,
            &[],
            &[],
            None,
            "item_active_bonus",
            "主动技能加成",
        );
        assert_eq!(sp_comp.kind, SocketPickerKind::BestItem);
        assert_eq!(sp_comp.target_slot, Some(2));
        assert_eq!(
            sp_comp.tag,
            crate::core::midway::pregame::SocketHintTag::InheritTo {
                final_item_id: "item_satanic".to_string()
            }
        );

        let mut slots_no_comp: [Option<String>; 9] = Default::default();
        slots_no_comp[0] = Some("item_echo_sabre".to_string());
        slots_no_comp[1] = Some("item_boots".to_string());
        let sp_res = resolve_socket_picker_overlay(
            &place,
            &db,
            &sess.board,
            "npc_dota_hero_dawnbreaker",
            4,
            &slots_no_comp,
            &bag_no_comp,
            false,
            false,
            &[],
            &[],
            None,
            "item_active_bonus",
            "主动技能加成",
        );
        assert_eq!(sp_res.kind, SocketPickerKind::Unusable);
        assert_eq!(sp_res.target_slot, None);
        assert_eq!(
            sp_res.tag,
            crate::core::midway::pregame::SocketHintTag::HoldFor {
                item_id: "item_satanic".to_string()
            }
        );

        // 2. Right-side unaffordable 2400g legendary `item_active_bonus` at 205g on Venomancer
        // with Arcane Boots in bag -> emits SuggestPin targeting starred item, NEVER Arcane Boots!
        let mut vsess = MidwaySession::new(&db, BTreeMap::new(), false);
        vsess.select_hero(&db, "npc_dota_hero_venomancer");
        // Use an active-item Venomancer archetype (`venomancer_venomous_gale`) where `item_active_bonus`
        // has genuine positive equal-wealth causal lift (+5.14pp) in Diff-5 data.
        vsess.select_archetype_id(&db, "venomancer_venomous_gale");
        if !vsess.board.kits.is_empty() {
            vsess.select_kit(&db, 0);
        }
        let vbag = vec![
            "item_arcane_boots".to_string(),
            "item_veil_of_discord".to_string(),
            "item_kaya".to_string(),
        ];
        let mut shop = ShopRead {
            open: true,
            gold: Some(205),
            ..Default::default()
        };
        shop.offers.push(Offer {
            id: "item_dark_carnival_affix_item_active_bonus".to_string(),
            tier: 4,
            price: 2400,
            was: 2400,
            pen: None,
            x: 0.78,
            y: 0.20,
            lto: false,
            sure: true,
            ..Default::default()
        });
        let analysis = MomFrameAnalysis {
            shop,
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: true,
            souvenirs: Vec::new(),
            souvenirs_high_conf: Vec::new(),
            mates: Vec::new(),
            lives: Some(3),
            teammate_inv: Vec::new(),
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
            round: Some((7, false)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: Vec::new(),
            hud_plus_buttons: Vec::new(),
        };
        // Slice 1.3 starred-pool sole truth: starring `item_active_bonus` in user prefs enables SuggestPin;
        // unstarred non-default augments stay silent!
        if !vsess
            .effective_starred_augments(&db)
            .iter()
            .any(|s| s == "item_active_bonus")
        {
            vsess.toggle_augment_star(&db, "item_dark_carnival_affix_item_active_bonus");
        }
        let scene = crate::core::midway::mom_engine::build_mom_overlay_scene_full_with_prefs(
            &analysis,
            &db,
            &vsess.board,
            &vbag,
            205,
            true,
            0,
            None,
            7,
            6,
            &[],
            Some(3),
            Some(&vsess.midway_prefs),
        );
        let pin_box = scene
            .boxes
            .iter()
            .find(|b| matches!(b.kind, HighlightKind::SuggestPin | HighlightKind::ExtraPin))
            .expect("unaffordable 2400g legendary item_active_bonus at 205g must emit SuggestPin or ExtraPin");
        assert!(
            matches!(pin_box.tag, OverlayTag::Pin | OverlayTag::ExtraPin),
            "expected Pin or ExtraPin tag: {:?}",
            pin_box
        );
        // Verify Arcane Boots is never recommended by evaluate_augment either
        let v_eval = evaluate_augment(
            &db,
            &AugmentCtx {
                hero_npc: "npc_dota_hero_venomancer",
                archetype_id: &vsess.selected_archetype_id,
                round: 7,
                bag: &vbag,
                starred_targets: &vsess.board.kits[0].kit.items,
                ..Default::default()
            },
            "item_active_bonus",
            4,
            false,
            2400,
            false,
            false,
        );
        assert_ne!(
            v_eval.placement.target_item_id(),
            Some("item_arcane_boots")
        );
    }

    #[test]
    fn v032_ditto_visitor_custody_and_rubick_temp_shard_scepter() {
        use crate::core::midway::mom::read::ShopRead;
        use crate::core::midway::mom_engine::{CombatSignal, RewardCardOverlay, RewardOverlayState};

        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        let mk_gsi = |items: Vec<String>, gold: i32, has_shard: bool, has_scepter: bool, match_id: &str| GsiSnapshot {
            phase: GamePhase::InGame,
            my_side: None,
            my_hero_id: None,
            my_hero_npc: Some("npc_dota_hero_dawnbreaker".to_string()),
            custom_game_name: Some("dark_carnival".to_string()),
            match_id: Some(match_id.to_string()),
            gold: Some(gold),
            items,
            has_shard,
            has_scepter,
            is_spectator: false,
            draft: None,
            spectator_radiant_heroes: [None; 5],
            spectator_dire_heroes: [None; 5],
            mom_game: crate::core::midway::mom::game::Game::default(),
            raw_state: "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS".to_string(),
        };

        // 1. Shifty (AugmentSmith) 2-round item custody
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.round = 5;
        sess.apply_gsi(
            &db,
            &mk_gsi(vec!["item_satanic".to_string(), "item_boots".to_string()], 800, false, false, "m1"),
            1000,
        );
        sess.toggle_star(&db, "item_satanic");

        // Observe Shifty visitor popup
        let shifty_analysis = MomFrameAnalysis {
            shop: ShopRead::default(),
            raw_reward: None,
            reward: Some(RewardOverlayState {
                npc_en: "AugmentSmith".to_string(),
                npc_zh: "Shifty".to_string(),
                cards: vec![RewardCardOverlay {
                    id: "fill".to_string(),
                    name_zh: "Fill Augment Slots".to_string(),
                    x: 0.5,
                    y: 0.5,
                    card_w: 0.145,
                    raw_win_delta: 0.0,
                    win_delta: 0.0,
                    reason: crate::core::midway::mom_engine::RewardReasonTag::None,
                }],
                pick_idx: Some(0),
                skip: false,
                banner: None,
            }),
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: true,
            souvenirs: Vec::new(),
            souvenirs_high_conf: Vec::new(),
            mates: Vec::new(),
            lives: Some(3),
            teammate_inv: Vec::new(),
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
            round: Some((5, false)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: Vec::new(),
            hud_plus_buttons: Vec::new(),
        };
        sess.apply_mom_analysis(&db, shifty_analysis, 1100);

        // Next GSI tick: Satanic disappears from bag with unchanged gold (handed to Shifty, not sold)
        sess.apply_gsi(
            &db,
            &mk_gsi(vec!["item_boots".to_string()], 800, false, false, "m1"),
            1200,
        );
        assert_eq!(sess.held_visitor_items.len(), 1);
        assert_eq!(sess.held_visitor_items[0].item_id, "item_satanic");
        assert_eq!(
            sess.held_visitor_notice_zh().as_deref(),
            Some("访客寄存 · 撒旦之邪力")
        );
        // ActiveTargets must NOT recommend re-buying Satanic while held by Shifty!
        assert!(
            sess.effective_bag_with_held().iter().any(|id| id == "item_satanic"),
            "effective_bag_with_held must include Shifty-held item"
        );
        let active = crate::core::midway::shop::derive_active_targets(&sess.board, &db, 0);
        assert!(
            !active.finished.contains_key("item_satanic"),
            "held item must be treated as owned and not re-recommended"
        );

        // Returning Satanic to bag immediately clears custody
        sess.apply_gsi(
            &db,
            &mk_gsi(vec!["item_satanic".to_string(), "item_boots".to_string()], 800, false, false, "m1"),
            2000,
        );
        assert!(sess.held_visitor_items.is_empty());
        assert!(sess.held_visitor_notice_zh().is_none());

        // 2. Rubick temporary Shard (Scroll of Aghanim) / Scepter (Tome of Aghanim)
        // must NOT block permanent Shard/Scepter purchases in shop!
        let mut rsess = MidwaySession::new(&db, BTreeMap::new(), false);
        rsess.round = 3;
        rsess.apply_gsi(
            &db,
            &mk_gsi(
                vec![
                    "item_dark_carnival_scroll_of_aghanim".to_string(),
                    "item_dark_carnival_tome_of_aghanim".to_string(),
                ],
                1500,
                false,
                false,
                "m2",
            ),
            1000,
        );
        // Player consumes Scroll & Tome -> GSI reports has_shard=true & has_scepter=true with unchanged gold
        rsess.apply_gsi(&db, &mk_gsi(vec![], 1500, true, true, "m2"), 1500);
        assert!(rsess.temp_shard_until_round.is_some());
        assert!(rsess.temp_scepter_until_round.is_some());
        assert!(
            !rsess.has_permanent_shard(),
            "Rubick temp Shard must not count as permanent Shard"
        );
        assert!(
            !rsess.has_permanent_scepter(),
            "Rubick temp Scepter must not count as permanent Scepter"
        );
        // New match clears both
        rsess.apply_gsi(&db, &mk_gsi(vec![], 600, false, false, "m3"), 3000);
        assert!(rsess.temp_shard_until_round.is_none());
        assert!(rsess.temp_scepter_until_round.is_none());
    }

    #[test]
    fn v034_reward_overlay_zero_jitter_across_gsi_ticks_and_archetype_switches() {
        use crate::core::midway::mom::advise::{Opt, Reward};
        use crate::core::midway::mom::read::ShopRead;
        use crate::core::midway::mom_engine::{reward_to_overlay, CombatSignal, MomFrameAnalysis};
        use crate::core::midway::mom_place::{PixelRect, Place};

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway_data.json");
        let place = Place::of(PixelRect::new(0, 0, 1920, 1080));

        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        let mk_shredder_gsi = |gold: i32| GsiSnapshot {
            phase: GamePhase::InGame,
            my_side: None,
            my_hero_id: None,
            my_hero_npc: Some("npc_dota_hero_shredder".to_string()),
            custom_game_name: Some("dark_carnival".to_string()),
            match_id: Some("shredder_tubby_test".to_string()),
            gold: Some(gold),
            items: vec!["item_kaya".to_string()],
            has_shard: false,
            has_scepter: false,
            is_spectator: false,
            draft: None,
            spectator_radiant_heroes: [None; 5],
            spectator_dire_heroes: [None; 5],
            mom_game: crate::core::midway::mom::game::Game {
                event: true,
                id: "shredder_tubby_test".to_string(),
                hero: "npc_dota_hero_shredder".to_string(),
                gold,
                items: vec!["item_kaya".to_string()],
                ..Default::default()
            },
            raw_state: "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS".to_string(),
        };
        sess.apply_gsi(&db, &mk_shredder_gsi(1750), 1000);
        sess.select_archetype_id(&db, "shredder_shredder_chakram_damage");

        // Ingest Tubby 3-pick WGC analysis
        let raw_tubby = Reward {
            npc: "Tubby".to_string(),
            close: false,
            opts: vec![
                Opt {
                    id: "item_dark_carnival_affix_event_npc_tiny_grow".to_string(),
                    name: "长大强化".to_string(),
                    score: -0.3,
                    why: "+25%最大生命值，-15移动速度".to_string(),
                    x: 0.45,
                    y: 0.42,
                    icon: String::new(),
                },
                Opt {
                    id: "item_dark_carnival_affix_event_npc_tiny_shrink".to_string(),
                    name: "缩小强化".to_string(),
                    score: 1.5,
                    why: "+65移动速度，-10%最大生命值".to_string(),
                    x: 0.58,
                    y: 0.42,
                    icon: String::new(),
                },
                Opt {
                    id: "gold".to_string(),
                    name: "拿走金钱".to_string(),
                    score: 0.5,
                    why: "用于你的出装".to_string(),
                    x: 0.71,
                    y: 0.42,
                    icon: String::new(),
                },
            ],
        };
        let tubby_analysis = MomFrameAnalysis {
            shop: ShopRead::default(),
            raw_reward: Some(raw_tubby.clone()),
            reward: Some(reward_to_overlay(&raw_tubby, &place)),
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: true,
            souvenirs: Vec::new(),
            souvenirs_high_conf: Vec::new(),
            mates: Vec::new(),
            lives: Some(3),
            teammate_inv: Vec::new(),
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
            round: Some((3, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: Vec::new(),
            hud_plus_buttons: Vec::new(),
        };
        sess.apply_mom_analysis(&db, tubby_analysis, 1200);

        let chakram_deltas = |s: &MidwaySession| -> Vec<f32> {
            s.overlay
                .reward
                .as_ref()
                .expect("Tubby reward present")
                .cards
                .iter()
                .map(|c| c.win_delta)
                .collect()
        };
        let _expected_centered = |aid: &str| -> (Vec<f32>, Option<usize>) {
            let raw = ["grow", "shrink", "gold"].map(|k| {
                db.arch_visitor_delta("npc_dota_hero_shredder", aid, "Tubby", k)
                    .expect("Tubby visitor delta must exist")
            });
            let mean = (raw[0] + raw[1] + raw[2]) / 3.0;
            let vals: Vec<f32> = raw
                .iter()
                .map(|&v| ((v - mean) * 10.0).round() / 10.0)
                .collect();
            let pick = vals
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(i, _)| i);
            (vals, pick)
        };
        let first = chakram_deltas(&sess);
        assert_eq!(first.len(), 3);
        let exp_pick = first
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i);
        assert_eq!(sess.overlay.reward.as_ref().unwrap().pick_idx, exp_pick);

        // 10 consecutive GSI ticks must keep all 3 percentages bit-for-bit identical.
        for tick in 0..10 {
            sess.apply_gsi(&db, &mk_shredder_gsi(1750), 1500 + tick * 500);
            assert_eq!(
                chakram_deltas(&sess),
                first,
                "Tubby win_delta drifted on GSI tick #{tick}"
            );
        }

        // Switching archetypes while reward overlay is open must cleanly recompute without drift:
        sess.select_archetype_id(&db, "shredder_shredder_whirling_death");
        let whirl = chakram_deltas(&sess);
        let exp_pick_whirl = whirl
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i);
        assert_eq!(sess.overlay.reward.as_ref().unwrap().pick_idx, exp_pick_whirl);

        // Switching back to Chakram returns bit-for-bit to `first`.
        sess.select_archetype_id(&db, "shredder_shredder_chakram_damage");
        assert_eq!(chakram_deltas(&sess), first);
        assert_eq!(sess.overlay.reward.as_ref().unwrap().pick_idx, exp_pick);
    }

    #[test]
    fn v05_3dim_bucket_isolation_reset_and_legacy_prefs_compat() {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        // Legacy 5-dim prefs.json with removed starred_heroes / starred_archetypes / global_souvenirs / souvenirs
        // MUST deserialize silently with zero error and retain items / augments / skill_prio.
        let legacy_json = br#"{
            "comfort_heroes": [25],
            "window_x": null,
            "window_y": null,
            "pinned_topmost": true,
            "collapsed": false,
            "hotkey": "Alt+B",
            "midway_prefs": {
                "starred_heroes": ["npc_dota_hero_lina"],
                "starred_archetypes": {"npc_dota_hero_lina": "lina_magic_fiery"},
                "global_souvenirs": ["refresher_shard"],
                "buckets": {
                    "npc_dota_hero_lina|lina_magic_fiery": {
                        "items": ["item_octarine_core"],
                        "augments": ["skill:lina_dragon_slave"],
                        "skill_prio": ["R", "Q", "W", "E"],
                        "souvenirs": ["anvil"]
                    }
                }
            }
        }"#;
        let parsed = crate::core::model::UserPrefs::from_json_bytes(legacy_json)
            .expect("legacy 5-dim prefs.json must deserialize silently");
        assert!(parsed.comfort_heroes.contains(&25));
        let b = parsed
            .midway_prefs
            .buckets
            .get("npc_dota_hero_lina|lina_magic_fiery")
            .expect("bucket retained");
        assert_eq!(b.pinned_extra_items, vec!["item_octarine_core"]);
        assert_eq!(b.pinned_extra_augments, vec!["skill:lina_dragon_slave"]);
        assert_eq!(b.skill_prio, vec!["R", "Q", "W", "E"]);

        let mut sess = MidwaySession::new_with_prefs(&db, MidwayPrefs::default(), false);
        sess.select_hero(&db, "npc_dota_hero_lina");

        // Switch to lina_magic_fiery and populate all 3 retained bucket dimensions
        sess.select_archetype_id(&db, "lina_magic_fiery");
        sess.toggle_star(&db, "item_octarine_core");
        sess.toggle_augment_star(&db, "skill:lina_dragon_slave");
        sess.set_skill_prio(&db, vec!["R".into(), "Q".into(), "W".into(), "E".into()]);
        assert!(sess.current_bucket_has_any_stars());

        // Bucket isolation: switch to lina_phys_fiery -> bucket dims are empty
        sess.select_archetype_id(&db, "lina_phys_fiery");
        assert!(!sess.current_bucket_has_any_stars());
        assert!(sess.current_stars().is_empty());
        assert!(sess.current_starred_augments().is_empty());
        assert!(sess.current_skill_prio().is_empty());

        // Manual switch to lina_magic_fiery + owning >= 2 exclusive phys core items emits soft switch_hint ONLY
        sess.select_archetype_id(&db, "lina_magic_fiery");
        let magic_kit: HashSet<&str> = db
            .arch_kits("npc_dota_hero_lina", "lina_magic_fiery")[0]
            .items
            .iter()
            .map(|s| s.as_str())
            .collect();
        let phys_exclusive: Vec<String> = db
            .arch_kits("npc_dota_hero_lina", "lina_phys_fiery")[0]
            .items
            .iter()
            .filter(|id| {
                !magic_kit.contains(id.as_str())
                    && db.item(id).is_some_and(|i| !i.is_boots && i.cost >= 2200)
            })
            .take(2)
            .cloned()
            .collect();
        assert!(phys_exclusive.len() >= 2);
        sess.bag = phys_exclusive;
        sess.recompute(&db, 100);
        assert_eq!(
            sess.selected_archetype_id, "lina_magic_fiery",
            "manually pinned archetype must NEVER auto-switch"
        );
        assert_eq!(
            sess.switch_hint.as_ref().map(|h| h.archetype_id.as_str()),
            Some("lina_phys_fiery"),
            "owning >= 2 exclusive core items of another archetype must emit soft switch_hint"
        );

        // reset_skill_prio clears only skill_prio; reset_arch_stars clears whole bucket
        sess.reset_skill_prio(&db);
        assert!(sess.current_skill_prio().is_empty());
        assert!(!sess.current_stars().is_empty());
        assert!(!sess.current_starred_augments().is_empty());

        sess.reset_arch_stars(&db);
        assert!(!sess.current_bucket_has_any_stars());
    }

    #[test]
    fn zero_default_stars_across_all_heroes_and_dimensions() {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        let mut sess = MidwaySession::new_with_prefs(&db, MidwayPrefs::default(), false);
        for h in &db.raw.heroes {
            sess.select_hero(&db, &h.npc);
            assert!(
                sess.current_stars().is_empty(),
                "fresh profile {} must have 0 starred items",
                h.npc
            );
            assert!(
                sess.current_starred_augments().is_empty(),
                "fresh profile {} must have 0 starred augments",
                h.npc
            );
            assert!(
                sess.effective_starred_augments(&db).is_empty(),
                "fresh profile {} must have 0 effective starred augments",
                h.npc
            );
            assert!(
                sess.current_skill_prio().is_empty(),
                "fresh profile {} must have 0 custom skill prio overrides",
                h.npc
            );
            assert!(
                !sess.current_bucket_has_any_stars(),
                "fresh profile {} must have 0 bucket stars across all dimensions",
                h.npc
            );
            let vms = crate::core::midway::recommend::build_midway_section_vms(
                &db,
                &sess,
                &sess.board,
                crate::core::i18n::Language::ZhCn,
            );
            assert_eq!(
                vms.augments.iter().filter(|a| a.starred).count(),
                0,
                "fresh profile {} augment VM must have 0 starred rows",
                h.npc
            );
        }

        // Clicking a single augment star must ONLY star that 1 augment (never materialize Top-8)
        sess.select_hero(&db, "npc_dota_hero_hoodwink");
        sess.toggle_augment_star(&db, "hoodwink_acorn_shot_level");
        assert_eq!(
            sess.effective_starred_augments(&db),
            vec!["hoodwink_acorn_shot_level".to_string()]
        );
        // Clicking it again returns to 0
        sess.toggle_augment_star(&db, "hoodwink_acorn_shot_level");
        assert!(sess.effective_starred_augments(&db).is_empty());
    }

    #[test]
    fn v05_review_p1_1_real_arch_skill_prio() {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        // Real default skill priority derived from `db.arch_skill_order` (MH-EB optimal, never hardcoded)
        let axe_def = default_arch_skill_prio_keys(&db, "npc_dota_hero_axe", "axe_counter_helix");
        assert_eq!(axe_def, vec!["R", "E", "W", "Q"]);
        let arc_def = default_arch_skill_prio_keys(
            &db,
            "npc_dota_hero_arc_warden",
            db.default_build_archetype("npc_dota_hero_arc_warden")
                .unwrap()
                .id
                .as_str(),
        );
        assert_eq!(arc_def.len(), 4);
        assert_eq!(arc_def[0], "R");
        assert_ne!(arc_def[1], "E", "Arc Warden MH-EB must not default to maxing Spark Wraith (E)");

        let mut sess = MidwaySession::new_with_prefs(&db, MidwayPrefs::default(), false);
        sess.select_hero(&db, "npc_dota_hero_axe");
        sess.select_archetype_id(&db, "axe_counter_helix");
        assert_eq!(sess.effective_skill_prio(&db), vec!["R", "E", "W", "Q"]);
        sess.promote_skill_prio(&db, "W");
        assert_eq!(sess.current_skill_prio(), &["R", "W", "E", "Q"]);
    }

    #[test]
    fn v070_per_archetype_hierarchical_eb_aug_deltas_invoker_and_dual_role_heroes() {
        use crate::core::i18n::Language;
        use crate::core::midway::recommend::build_midway_section_vms;

        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        // 1. Invoker: Alacrity / Meteor / EMP MUST have distinct per-archetype win_lift_pp & rankings,
        //    and `invoker_exort_level` MUST NOT be #1 or positive in Meteor build!
        let mut inv_sess = MidwaySession::new_with_prefs(&db, MidwayPrefs::default(), false);
        inv_sess.select_hero(&db, "npc_dota_hero_invoker");

        let mut inv_top1: Vec<String> = Vec::new();
        let mut exort_lifts: Vec<(&str, f32, bool, usize)> = Vec::new();
        for arch_id in [
            "invoker_magic_alacrity",
            "invoker_magic_meteor",
            "invoker_magic_emp",
        ] {
            inv_sess.select_archetype_id(&db, arch_id);
            let vms = build_midway_section_vms(&db, &inv_sess, &inv_sess.board, Language::ZhCn);
            assert!(!vms.augments.is_empty(), "{arch_id} must produce augment rows");
            let top1 = vms.augments[0].affix_id.clone();
            inv_top1.push(top1);
            let exort_pos = vms
                .augments
                .iter()
                .position(|r| r.affix_id == "invoker_exort_level")
                .expect("invoker_exort_level must be present in Invoker augment list");
            let exort_row = &vms.augments[exort_pos];
            exort_lifts.push((
                arch_id,
                exort_row.win_lift_pp.expect("exort must have win_lift_pp"),
                exort_row.is_recommended,
                exort_pos,
            ));
        }

        // Alacrity: Exort is genuinely strong (+5pp+ and recommended)
        assert!(
            exort_lifts[0].1 > 5.0 && exort_lifts[0].2,
            "Alacrity exort must stay strong & recommended: {:?}",
            exort_lifts[0]
        );
        // Meteor: Exort is a negative-WR trap -> strictly negative, NOT #1, NOT recommended!
        assert!(
            exort_lifts[1].1 < 0.0 && exort_lifts[1].3 > 0 && !exort_lifts[1].2,
            "Meteor exort must be negative, sunk below #1, and NOT recommended: {:?}",
            exort_lifts[1]
        );
        // All 3 archetypes have genuinely distinct `invoker_exort_level` win_lift_pp (zero frozen hero-level pool!)
        assert!(
            (exort_lifts[0].1 - exort_lifts[1].1).abs() > 5.0
                && (exort_lifts[1].1 - exort_lifts[2].1).abs() > 5.0
                && (exort_lifts[0].1 - exort_lifts[2].1).abs() > 1.0,
            "Invoker 3 archetypes must have distinct real exort lifts: {:?}",
            exort_lifts
        );
        // Top-1 recommended augment differs across archetypes (never all locked to Exort!)
        assert_ne!(inv_top1[0], inv_top1[1], "Alacrity & Meteor #1 must differ: {:?}", inv_top1);
        assert_ne!(inv_top1[1], inv_top1[2], "Meteor & EMP #1 must differ: {:?}", inv_top1);

        // 2. Dual-role heroes (Snapfire physical vs magic, Lina physical vs magic, Axe Helix vs Hunger)
        //    must have distinct per-archetype win_lift_pp and distinct #1 recommended augments.
        for (hero, a1, a2) in [
            (
                "npc_dota_hero_snapfire",
                "snapfire_phys_shredder",
                "snapfire_mortimer_kisses",
            ),
            ("npc_dota_hero_lina", "lina_phys_fiery", "lina_magic_fiery"),
            (
                "npc_dota_hero_axe",
                "axe_axe_counter_helix",
                "axe_battle_hunger",
            ),
        ] {
            let mut s = MidwaySession::new_with_prefs(&db, MidwayPrefs::default(), false);
            s.select_hero(&db, hero);
            s.select_archetype_id(&db, a1);
            let vm1 = build_midway_section_vms(&db, &s, &s.board, Language::ZhCn);
            s.select_archetype_id(&db, a2);
            let vm2 = build_midway_section_vms(&db, &s, &s.board, Language::ZhCn);

            assert_ne!(
                vm1.augments[0].affix_id, vm2.augments[0].affix_id,
                "{hero}: {a1} and {a2} must have distinct #1 augments ({} vs {})",
                vm1.augments[0].affix_id, vm2.augments[0].affix_id
            );
            let stat1 = vm1
                .augments
                .iter()
                .find(|r| r.affix_id == "item_stat_bonus")
                .and_then(|r| r.win_lift_pp)
                .unwrap();
            let stat2 = vm2
                .augments
                .iter()
                .find(|r| r.affix_id == "item_stat_bonus")
                .and_then(|r| r.win_lift_pp)
                .unwrap();
            assert!(
                (stat1 - stat2).abs() > 0.5,
                "{hero}: item_stat_bonus win_lift_pp must differ across {a1} ({stat1}) vs {a2} ({stat2})"
            );
        }
    }

    #[test]
    fn v074_fix3_shop_souvenir_two_frame_reconcile_and_cross_arch_zero_sample_decay() {
        use crate::core::midway::mom_engine::CombatSignal;
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let hero = "npc_dota_hero_sniper";
        let mut s = MidwaySession::new_with_prefs(&db, MidwayPrefs::default(), false);
        s.select_hero(&db, hero);
        s.select_archetype_id(&db, "sniper_sniper_headshot_damage");
        s.set_round_manual(&db, 2, 1000);

        // Part A: GSI initially injects ghost `deploy_turrets` alongside real `moon_glaive`.
        let gsi_snap = crate::core::gsi::GsiSnapshot {
            phase: GamePhase::InGame,
            my_side: None,
            my_hero_id: None,
            my_hero_npc: Some(hero.to_string()),
            custom_game_name: Some("dark_carnival".to_string()),
            match_id: Some("match_v074".to_string()),
            gold: Some(500),
            items: vec![],
            has_shard: false,
            has_scepter: false,
            is_spectator: false,
            draft: None,
            spectator_radiant_heroes: [None; 5],
            spectator_dire_heroes: [None; 5],
            mom_game: crate::core::midway::mom::game::Game {
                event: true,
                id: "match_v074".to_string(),
                state: "game_in_progress".to_string(),
                hero: hero.to_string(),
                souvs: vec![
                    "item_dark_carnival_relic_moon_glaive".to_string(),
                    "item_dark_carnival_relic_deploy_turrets".to_string(),
                ],
                ..Default::default()
            },
            raw_state: "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS".to_string(),
        };
        s.apply_gsi(&db, &gsi_snap, 1000);
        assert!(s.souvenirs.contains(&"item_dark_carnival_relic_deploy_turrets".to_string()));

        let mk_shop_frame = |round: i32, souvs: Vec<&str>, high_conf: Vec<&str>| MomFrameAnalysis {
            shop: crate::core::midway::mom::read::ShopRead {
                open: true,
                unread: 0,
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: true,
            souvenirs: souvs.into_iter().map(String::from).collect(),
            souvenirs_high_conf: high_conf.into_iter().map(String::from).collect(),
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            bar_item_sockets: vec![],
            bar_slot_dots: [(0, 0); 6],
            round: Some((round, false)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: Some(hero.to_string()),
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        // Frame 1: low-confidence false hit (`eldwurms_heart`) MUST NOT be added on a single frame.
        s.apply_mom_analysis(
            &db,
            mk_shop_frame(
                2,
                vec![
                    "item_dark_carnival_relic_moon_glaive",
                    "item_dark_carnival_relic_eldwurms_heart",
                ],
                vec!["item_dark_carnival_relic_moon_glaive"],
            ),
            1100,
        );
        assert!(
            !s.souvenirs
                .contains(&"item_dark_carnival_relic_eldwurms_heart".to_string()),
            "Low-confidence single-frame souvenir read must NOT be added"
        );

        // Frame 2 + Frame 3: 2 consecutive consistent unobstructed shop frames seeing ONLY `moon_glaive`
        // authoritatively overwrite `self.souvenirs` and prune ghost `deploy_turrets`!
        s.apply_mom_analysis(
            &db,
            mk_shop_frame(
                2,
                vec!["item_dark_carnival_relic_moon_glaive"],
                vec!["item_dark_carnival_relic_moon_glaive"],
            ),
            1200,
        );
        s.apply_mom_analysis(
            &db,
            mk_shop_frame(
                2,
                vec!["item_dark_carnival_relic_moon_glaive"],
                vec!["item_dark_carnival_relic_moon_glaive"],
            ),
            1300,
        );
        assert_eq!(
            s.souvenirs,
            vec!["item_dark_carnival_relic_moon_glaive".to_string()],
            "2 consecutive consistent shop frames must authoritatively prune ghost deploy_turrets"
        );

        // Subsequent GSI ticks (same round AND next round R3) MUST NOT re-inject excluded `deploy_turrets`!
        s.apply_gsi(&db, &gsi_snap, 1400);
        assert_eq!(s.souvenirs, vec!["item_dark_carnival_relic_moon_glaive".to_string()]);
        s.set_round_manual(&db, 3, 1450);
        s.apply_gsi(&db, &gsi_snap, 1500);
        assert_eq!(
            s.souvenirs,
            vec!["item_dark_carnival_relic_moon_glaive".to_string()],
            "Visually excluded ghost souvenir must remain blocked from GSI re-injection across rounds"
        );

        // If player genuinely acquires `deploy_turrets` in R3 and shop visual slots show both for 2 frames,
        // authoritative reconciliation restores it!
        s.apply_mom_analysis(
            &db,
            mk_shop_frame(
                3,
                vec![
                    "item_dark_carnival_relic_moon_glaive",
                    "item_dark_carnival_relic_deploy_turrets",
                ],
                vec![
                    "item_dark_carnival_relic_moon_glaive",
                    "item_dark_carnival_relic_deploy_turrets",
                ],
            ),
            1600,
        );
        s.apply_mom_analysis(
            &db,
            mk_shop_frame(
                3,
                vec![
                    "item_dark_carnival_relic_moon_glaive",
                    "item_dark_carnival_relic_deploy_turrets",
                ],
                vec![
                    "item_dark_carnival_relic_moon_glaive",
                    "item_dark_carnival_relic_deploy_turrets",
                ],
            ),
            1700,
        );
        assert_eq!(s.souvenirs.len(), 2);
        assert!(s.souvenirs.contains(&"item_dark_carnival_relic_deploy_turrets".to_string()));

        // Part B: Cross-archetype zero-sample souvenir augment conservative 0.25x shrinkage.
        let turret_dmg = db.affix("relic_deploy_turrets_damage").unwrap();
        let glaive_falloff = db.affix("relic_moon_glaive_falloff").unwrap();
        let (turret_hs, _) = compute_augment_causal_score(
            &db,
            hero,
            "sniper_sniper_headshot_damage",
            turret_dmg,
            0.0,
        );
        let (glaive_hs, _) = compute_augment_causal_score(
            &db,
            hero,
            "sniper_sniper_headshot_damage",
            glaive_falloff,
            0.0,
        );
        assert!(
            turret_hs < 2.5 && turret_hs < glaive_hs,
            "Off-class zero-sample deploy_turrets_damage ({turret_hs:.2}) must decay (0.25x) below Sniper's observed moon_glaive_falloff ({glaive_hs:.2})"
        );

        // When user explicitly switches to `neutral:deploy_turrets`, keep full un-decayed score!
        let (turret_neutral, _) =
            compute_augment_causal_score(&db, hero, "neutral:deploy_turrets", turret_dmg, 0.0);
        assert!(
            turret_neutral > turret_hs * 2.0,
            "Switching to neutral:deploy_turrets must preserve full score ({turret_neutral:.2} vs decayed {turret_hs:.2})"
        );
    }

    #[test]
    fn v076_screenshot11_match_boundary_clears_souvenirs_preserves_tab_and_filters_locked_upgrades() {
        use crate::core::i18n::Language;
        use crate::core::midway::mom_engine::CombatSignal;
        use crate::core::midway::recommend::build_midway_section_vms;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let mut s = MidwaySession::new_with_prefs(&db, MidwayPrefs::default(), false);

        let mk_gsi = |phase: GamePhase, hero: Option<&str>, match_id: Option<&str>, souvs: Vec<&str>| {
            let g = crate::core::midway::mom::game::Game {
                souvs: souvs.into_iter().map(String::from).collect(),
                ..Default::default()
            };
            crate::core::gsi::GsiSnapshot {
                phase,
                my_side: None,
                my_hero_id: None,
                my_hero_npc: hero.map(String::from),
                custom_game_name: Some("dark_carnival".to_string()),
                match_id: match_id.map(String::from),
                gold: Some(600),
                items: Vec::new(),
                has_shard: false,
                has_scepter: false,
                is_spectator: false,
                draft: None,
                spectator_radiant_heroes: [None; 5],
                spectator_dire_heroes: [None; 5],
                mom_game: g,
                raw_state: String::new(),
            }
        };

        // 1. Game 1: Windranger ends match holding `tag_team` (Cobalt Snowball)
        s.apply_gsi(
            &db,
            &mk_gsi(
                GamePhase::InGame,
                Some("npc_dota_hero_windrunner"),
                Some("match_g1"),
                vec!["item_dark_carnival_relic_tag_team"],
            ),
            1000,
        );
        assert!(
            s.souvenirs
                .iter()
                .any(|id| id.contains("tag_team")),
            "Game 1 Windranger should hold tag_team"
        );

        // Transition via PostGame -> HeroSelection -> Game 2 Ursa: ghost `tag_team` MUST be cleared!
        s.apply_gsi(
            &db,
            &mk_gsi(
                GamePhase::PostGame,
                Some("npc_dota_hero_windrunner"),
                Some("match_g1"),
                vec!["item_dark_carnival_relic_tag_team"],
            ),
            1100,
        );
        assert!(
            s.souvenirs.is_empty(),
            "PostGame boundary must clear match-scoped souvenirs"
        );

        // Also verify direct hero change without PostGame clears souvenirs!
        s.apply_gsi(
            &db,
            &mk_gsi(
                GamePhase::InGame,
                Some("npc_dota_hero_windrunner"),
                Some("match_g1b"),
                vec!["item_dark_carnival_relic_tag_team"],
            ),
            1200,
        );
        assert!(!s.souvenirs.is_empty());
        s.apply_gsi(
            &db,
            &mk_gsi(
                GamePhase::InGame,
                Some("npc_dota_hero_ursa"),
                Some("match_g2"),
                vec![],
            ),
            1300,
        );
        assert!(
            s.souvenirs.is_empty(),
            "Switching hero via GSI must clear previous hero's souvenirs"
        );

        // 2. Game 2 Ursa picks `side_gunner` (share ~1.1% < 12.0%) at R1:
        //    - Visible tabs are ONLY Ursa hero builds + `neutral:side_gunner` (NO `neutral:tag_team`)
        //    - Active tab stays Ursa default hero build (`selected_archetype_id == visible_archetypes[0].id`, NOT hijacked!)
        //    - Right-panel augments contain ZERO `relic_tag_team_*` and ZERO foreign-hero augments!
        let ursa_default_arch = s.selected_archetype_id.clone();
        s.apply_gsi(
            &db,
            &mk_gsi(
                GamePhase::InGame,
                Some("npc_dota_hero_ursa"),
                Some("match_g2"),
                vec!["item_dark_carnival_relic_side_gunner"],
            ),
            1400,
        );
        assert!(
            !s.visible_archetypes.iter().any(|c| c.id == "neutral:tag_team"),
            "Ghost tag_team must never leak into Ursa visible_archetypes"
        );
        assert!(
            s.visible_archetypes.iter().any(|c| c.id == "neutral:side_gunner"),
            "Owned side_gunner should appear in Ursa visible_archetypes"
        );
        assert_eq!(
            s.selected_archetype_id, ursa_default_arch,
            "Low-share side_gunner must never hijack Ursa's default archetype"
        );
        let vms = build_midway_section_vms(&db, &s, &s.board, Language::ZhCn);
        assert!(
            !vms.augments.iter().any(|a| a.affix_id.contains("tag_team")),
            "Right-panel augments must contain zero ghost tag_team affixes"
        );
        for row in &vms.augments {
            if let Some(af) = db.affix(&row.affix_id) {
                assert!(
                    af.hero.is_empty() || af.hero == "npc_dota_hero_ursa",
                    "Right-panel augments must contain zero foreign-hero affixes (got {} for {})",
                    af.short,
                    af.hero
                );
            }
        }

        // 3. Stable archetype identity across dynamic neutral tab insertion & non-shop HUD reconciliation:
        //    Select `neutral:tag_team`, then insert `side_gunner` BEFORE `tag_team` in `souvenirs`;
        //    selection MUST remain `neutral:tag_team` (never shift onto `side_gunner`)!
        s.souvenirs = vec!["item_dark_carnival_relic_tag_team".to_string()];
        s.recompute(&db, 1500);
        s.select_archetype_id(&db, "neutral:tag_team");
        assert_eq!(s.selected_archetype_id, "neutral:tag_team");
        s.souvenirs = vec![
            "item_dark_carnival_relic_side_gunner".to_string(),
            "item_dark_carnival_relic_tag_team".to_string(),
        ];
        s.recompute(&db, 1600);
        assert_eq!(
            s.selected_archetype_id, "neutral:tag_team",
            "Inserting side_gunner before tag_team must preserve selected neutral:tag_team"
        );

        // Two consecutive clean non-shop HUD frames showing only `side_gunner` reconcile away ghost `tag_team`
        // and cleanly reset `selected_archetype_id` back to Ursa's default hero archetype!
        let mk_hud_frame = |souvs_hc: Vec<&str>| MomFrameAnalysis {
            shop: crate::core::midway::mom::read::ShopRead {
                open: false,
                unread: 0,
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: true,
            souvenirs: souvs_hc.iter().map(|x| x.to_string()).collect(),
            souvenirs_high_conf: souvs_hc.into_iter().map(String::from).collect(),
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            bar_item_sockets: vec![],
            bar_slot_dots: [(0, 0); 6],
            round: Some((1, false)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: Some("npc_dota_hero_ursa".to_string()),
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };
        s.apply_mom_analysis(
            &db,
            mk_hud_frame(vec!["item_dark_carnival_relic_side_gunner"]),
            1700,
        );
        s.apply_mom_analysis(
            &db,
            mk_hud_frame(vec!["item_dark_carnival_relic_side_gunner"]),
            1800,
        );
        assert_eq!(
            s.souvenirs,
            vec!["item_dark_carnival_relic_side_gunner".to_string()],
            "2 consecutive clean non-shop HUD frames must reconcile away ghost tag_team"
        );
        assert_eq!(
            s.selected_archetype_id, ursa_default_arch,
            "Removing selected neutral tab must reset cleanly to hero's initial archetype"
        );

        // 4. Domain-aligned neutral fallback: foreign-hero affix returns 0.0 utility,
        //    and weak hero-specific item_active_bonus on Ursa neutral:side_gunner is not inflated to +5.16%!
        assert_eq!(
            db.arch_aug_excess_utility(
                "npc_dota_hero_ursa",
                "neutral:side_gunner",
                "windrunner_focusfire_dc_damage"
            ),
            0.0,
            "Foreign-hero affix must never get positive neutral utility"
        );
        let ursa_active_excess = db.arch_aug_excess_utility(
            "npc_dota_hero_ursa",
            "neutral:side_gunner",
            "item_active_bonus",
        );
        assert!(
            ursa_active_excess < 2.0,
            "Ursa neutral:side_gunner item_active_bonus must not be inflated by uncentered global fallback (got {ursa_active_excess:.2})"
        );

        // 5. Locked Shard / Scepter ability augments excluded from right-panel augment recommendations until owned or planned!
        let mut sm = MidwaySession::new_with_prefs(&db, MidwayPrefs::default(), false);
        sm.select_hero(&db, "npc_dota_hero_muerta");
        sm.has_shard = false;
        sm.has_scepter = false;
        sm.bag.clear();
        sm.recompute(&db, 2000);
        let active_has_shard = sm
            .board
            .active_kit()
            .is_some_and(|k| k.slots.iter().any(|sl| sl.item_id == "item_aghanims_shard"));
        if !active_has_shard {
            let m_vms = build_midway_section_vms(&db, &sm, &sm.board, Language::ZhCn);
            for row in &m_vms.augments {
                if let Some(af) = db.affix(&row.affix_id) {
                    if af.requires_shard() {
                        assert!(
                            !row.is_recommended,
                            "Locked Shard augment {} must NOT be recommended when Muerta lacks Shard",
                            af.short
                        );
                    }
                }
            }
            // Once Muerta owns Shard, Shard affixes become eligible again (not blocked by upgrade gate)
            sm.has_shard = true;
            sm.recompute(&db, 2100);
            let m_vms_owned = build_midway_section_vms(&db, &sm, &sm.board, Language::ZhCn);
            let any_shard_present = m_vms_owned
                .augments
                .iter()
                .any(|r| db.affix(&r.affix_id).is_some_and(|a| a.requires_shard()));
            assert!(any_shard_present, "Muerta Shard affixes should exist in augment pool");
        }

        // Also check Windranger Focus Fire without Shard/Scepter excludes locked Shard/Scepter augments
        let mut sw = MidwaySession::new_with_prefs(&db, MidwayPrefs::default(), false);
        sw.select_hero(&db, "npc_dota_hero_windrunner");
        sw.has_shard = false;
        sw.has_scepter = false;
        sw.bag.clear();
        sw.recompute(&db, 2200);
        let wr_plans_shard = sw
            .board
            .active_kit()
            .is_some_and(|k| k.slots.iter().any(|sl| sl.item_id == "item_aghanims_shard"));
        let wr_plans_scepter = sw.board.active_kit().is_some_and(|k| {
            k.slots
                .iter()
                .any(|sl| sl.item_id == "item_ultimate_scepter" || sl.item_id == "item_ultimate_scepter_2")
        });
        let wr_vms = build_midway_section_vms(&db, &sw, &sw.board, Language::ZhCn);
        for row in &wr_vms.augments {
            if let Some(af) = db.affix(&row.affix_id) {
                if af.requires_shard() && !wr_plans_shard {
                    assert!(
                        !row.is_recommended,
                        "Windranger locked Shard augment {} must NOT be recommended without Shard",
                        af.short
                    );
                }
                if af.requires_scepter() && !wr_plans_scepter {
                    assert!(
                        !row.is_recommended,
                        "Windranger locked Scepter augment {} must NOT be recommended without Scepter",
                        af.short
                    );
                }
            }
        }
    }

    #[test]
    fn v077_apply_gsi_canonicalizes_all_dc_aliases_and_toggle_suffixes_in_bag_and_slots() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let mut sess = MidwaySession::new_with_prefs(&db, MidwayPrefs::default(), false);

        let mut item_slots: [Option<String>; 9] = Default::default();
        item_slots[0] = Some("item_vambrace_agi".to_string());
        item_slots[1] = Some("item_apex".to_string());
        item_slots[2] = Some("item_ballista".to_string());
        item_slots[3] = Some("item_spell_prism".to_string());
        item_slots[4] = Some("item_power_treads_str".to_string());

        let snap = GsiSnapshot {
            phase: GamePhase::InGame,
            my_side: None,
            my_hero_id: Some(70),
            my_hero_npc: Some("npc_dota_hero_ursa".to_string()),
            custom_game_name: Some("dark_carnival".to_string()),
            match_id: Some("v077_canon_test".to_string()),
            gold: Some(2500),
            items: vec![
                "item_vambrace_agi".to_string(),
                "item_apex".to_string(),
                "item_ballista".to_string(),
                "item_spell_prism".to_string(),
                "item_power_treads_str".to_string(),
            ],
            has_shard: false,
            has_scepter: false,
            is_spectator: false,
            draft: None,
            spectator_radiant_heroes: [None; 5],
            spectator_dire_heroes: [None; 5],
            mom_game: crate::core::midway::mom::game::Game {
                item_slots,
                ..Default::default()
            },
            raw_state: "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS".to_string(),
        };

        sess.apply_gsi(&db, &snap, 1000);
        assert_eq!(
            sess.bag,
            vec![
                "item_dc_vambrace",
                "item_dc_apex",
                "item_dc_ballista",
                "item_dc_spell_prism",
                "item_power_treads",
            ]
        );
        assert_eq!(sess.item_slots[0].as_deref(), Some("item_dc_vambrace"));
        assert_eq!(sess.item_slots[1].as_deref(), Some("item_dc_apex"));
        assert_eq!(sess.item_slots[2].as_deref(), Some("item_dc_ballista"));
        assert_eq!(sess.item_slots[3].as_deref(), Some("item_dc_spell_prism"));
        assert_eq!(sess.item_slots[4].as_deref(), Some("item_power_treads"));
    }

    #[test]
    fn v077_ditto_does_not_arm_two_round_item_custody() {
        use crate::core::midway::mom::read::ShopRead;
        use crate::core::midway::mom_engine::{CombatSignal, RewardCardOverlay, RewardOverlayState};

        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        let mk_gsi = |items: Vec<String>, gold: i32| GsiSnapshot {
            phase: GamePhase::InGame,
            my_side: None,
            my_hero_id: None,
            my_hero_npc: Some("npc_dota_hero_ursa".to_string()),
            custom_game_name: Some("dark_carnival".to_string()),
            match_id: Some("v077_ditto_no_custody".to_string()),
            gold: Some(gold),
            items,
            has_shard: false,
            has_scepter: false,
            is_spectator: false,
            draft: None,
            spectator_radiant_heroes: [None; 5],
            spectator_dire_heroes: [None; 5],
            mom_game: crate::core::midway::mom::game::Game::default(),
            raw_state: "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS".to_string(),
        };

        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.round = 14;
        sess.round_confirmed = true;
        sess.apply_gsi(
            &db,
            &mk_gsi(vec!["item_satanic".to_string(), "item_boots".to_string()], 5831),
            1000,
        );

        let ditto_analysis = MomFrameAnalysis {
            shop: ShopRead::default(),
            raw_reward: None,
            reward: Some(RewardOverlayState {
                npc_en: "Ditto".to_string(),
                npc_zh: "Ditto".to_string(),
                cards: vec![
                    RewardCardOverlay {
                        id: "duplicate".to_string(),
                        name_zh: "Duplicate Augment".to_string(),
                        x: 0.35,
                        y: 0.5,
                        card_w: 0.145,
                        raw_win_delta: 0.0,
                        win_delta: 0.0,
                        reason: crate::core::midway::mom_engine::RewardReasonTag::None,
                    },
                    RewardCardOverlay {
                        id: "leave".to_string(),
                        name_zh: "Leave".to_string(),
                        x: 0.65,
                        y: 0.5,
                        card_w: 0.145,
                        raw_win_delta: 0.0,
                        win_delta: 0.0,
                        reason: crate::core::midway::mom_engine::RewardReasonTag::None,
                    },
                ],
                pick_idx: None,
                skip: false,
                banner: None,
            }),
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: true,
            souvenirs: Vec::new(),
            souvenirs_high_conf: Vec::new(),
            mates: Vec::new(),
            lives: Some(3),
            teammate_inv: Vec::new(),
            bar_item_sockets: vec![("item_satanic".to_string(), 2, 0)],
            bar_slot_dots: [(0, 0); 6],
            round: Some((14, false)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: Vec::new(),
            hud_plus_buttons: Vec::new(),
        };
        sess.apply_mom_analysis(&db, ditto_analysis, 1100);
        assert!(
            sess.shifty_armed_round.is_none(),
            "Ditto must never arm 2-round item custody"
        );

        // Even if an item leaves the bag after seeing Ditto, it must NOT be recorded as visitor-held
        sess.apply_gsi(&db, &mk_gsi(vec!["item_boots".to_string()], 4231), 1200);
        assert!(
            sess.held_visitor_items.is_empty(),
            "Ditto must never record a 2-round held_visitor_item"
        );
    }

    #[test]
    fn modal_latch_holds_socket_picker_and_reward_steady_under_hover_and_tooltip_dropout() {
        use crate::core::midway::mom_engine::{
            CombatSignal, MomFrameAnalysis, RawSocketPickerScan, RewardCardOverlay,
            RewardReasonTag,
        };
        use crate::core::midway::mom_place::PixelRect;
        use crate::core::midway::pregame::{ScannedSocketGear, SocketPickerMode};

        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).unwrap();
        let mut sess = MidwaySession::new(&db, Default::default(), false);
        sess.select_hero(&db, "npc_dota_hero_legion_commander");
        sess.item_slots[0] = Some("item_desolator".to_string());
        sess.item_slots[1] = Some("item_satanic".to_string());
        sess.bag = vec!["item_desolator".to_string(), "item_satanic".to_string()];
        let base_slots = sess.item_slots.clone();

        let mk_upgrade_frame = |slot0_tier: u8, slot1_tier: u8, occluded0: bool| -> MomFrameAnalysis {
            let mut detailed: [Vec<ScannedSocketGear>; 9] = Default::default();
            if slot0_tier > 0 {
                detailed[0].push(ScannedSocketGear {
                    socket_k: 0,
                    tier: slot0_tier,
                    is_pure_eldritch: false,
                    is_cursed: false,
                    matched_icon_id: None,
                });
            }
            if slot1_tier > 0 {
                detailed[1].push(ScannedSocketGear {
                    socket_k: 0,
                    tier: slot1_tier,
                    is_pure_eldritch: false,
                    is_cursed: false,
                    matched_icon_id: None,
                });
            }
            let mut occ = [false; 9];
            occ[0] = occluded0;
            MomFrameAnalysis {
                shop: Default::default(),
                reward: None,
                raw_reward: None,
                hero_pick_scan: None,
                perk_modal_scan: None,
                socket_picker_scan: Some(RawSocketPickerScan {
                    mode: SocketPickerMode::Upgrade,
                    affix_id: String::new(),
                    affix_zh: String::new(),
                    tier: 0,
                    frame_rect: PixelRect::new(0, 0, 1920, 1080),
                    x_shift: 0.00781,
                    slot_gears: None,
                    detailed_gears: Some(detailed),
                    tooltip_occluded_slots: occ,
                    snapped_gear_rects: None,
                }),
                visitor_item_picker_scan: None,
                hud_buff_auras: vec![],
                item_slots: base_slots.clone(),
                has_shard: false,
                has_scepter: false,
                has_live_frame: true,
                souvenirs: Vec::new(),
                souvenirs_high_conf: Vec::new(),
                mates: Vec::new(),
                lives: Some(3),
                teammate_inv: Vec::new(),
                bar_item_sockets: Vec::new(),
                bar_slot_dots: [(0, 0); 6],
                round: Some((6, false)),
                in_combat: false,
                combat_signal: CombatSignal::ExplicitSafe,
                hero_from_screen: None,
                screen_lines: Vec::new(),
                hud_plus_buttons: Vec::new(),
            }
        };

        // Frame 1: Upgrade modal opens; slot 0 gear is locked as target.
        sess.apply_mom_analysis(&db, mk_upgrade_frame(2, 1, false), 1000);
        let locked = sess
            .overlay
            .socket_picker
            .clone()
            .expect("upgrade socket picker must be open");
        assert!(!locked.tooltip_occluded);

        // Frame 2: Mouse hovers slot 0 -> Dota 2 tooltip covers slot 0's gear so scanner drops slot 0
        // and only sees slot 1. Latch MUST keep target rect 100% locked on slot 0 (zero jump!).
        sess.apply_mom_analysis(&db, mk_upgrade_frame(0, 1, true), 1100);
        let after_hover = sess
            .overlay
            .socket_picker
            .clone()
            .expect("latched socket picker must stay visible on hover");
        assert_eq!(after_hover.rect, locked.rect, "target rect must NEVER jump under hover tooltip");
        assert_eq!(after_hover.cell_rect, locked.cell_rect);

        // Frame 3: Single-frame OCR dropout (`socket_picker_scan = None`): latch holds steady.
        let mut drop_frame = mk_upgrade_frame(0, 0, false);
        drop_frame.socket_picker_scan = None;
        sess.apply_mom_analysis(&db, drop_frame.clone(), 1200);
        assert_eq!(
            sess.overlay.socket_picker.as_ref().map(|s| s.rect),
            Some(locked.rect),
            "1-frame OCR dropout must not flicker modal off"
        );

        // Explicit fast close clears latch immediately.
        sess.clear_modals_fast();
        assert!(sess.overlay.socket_picker.is_none());

        // Also verify 3-pick-1 reward latch holds `pick_idx` steady under partial card dropout.
        let mk_reward_frame = |cards: Vec<RewardCardOverlay>, pick_idx: Option<usize>| -> MomFrameAnalysis {
            let mut f = drop_frame.clone();
            f.reward = Some(RewardOverlayState {
                npc_zh: "嘟奇".to_string(),
                npc_en: "Doozy".to_string(),
                cards,
                pick_idx,
                skip: false,
                banner: None,
            });
            f
        };
        let c0 = RewardCardOverlay {
            id: "card_a".to_string(),
            name_zh: "A".to_string(),
            x: 0.30,
            y: 0.45,
            card_w: 0.14,
            raw_win_delta: 5.0,
            win_delta: 5.0,
            reason: RewardReasonTag::None,
        };
        let c1 = RewardCardOverlay {
            id: "card_b".to_string(),
            name_zh: "B".to_string(),
            x: 0.50,
            y: 0.45,
            card_w: 0.14,
            raw_win_delta: 1.0,
            win_delta: 1.0,
            reason: RewardReasonTag::None,
        };
        let c2 = RewardCardOverlay {
            id: "card_c".to_string(),
            name_zh: "C".to_string(),
            x: 0.70,
            y: 0.45,
            card_w: 0.14,
            raw_win_delta: -2.0,
            win_delta: -2.0,
            reason: RewardReasonTag::None,
        };
        sess.apply_mom_analysis(&db, mk_reward_frame(vec![c0, c1.clone(), c2.clone()], Some(0)), 1300);
        assert_eq!(sess.overlay.reward.as_ref().unwrap().pick_idx, Some(0));

        // Hover obscures card_a so OCR only reads 2 cards and tries to flip pick to card_b:
        // Latch MUST hold all 3 cards and pick_idx == Some(0)!
        sess.apply_mom_analysis(&db, mk_reward_frame(vec![c1, c2], Some(0)), 1400);
        let rew_after = sess.overlay.reward.as_ref().unwrap();
        assert_eq!(rew_after.cards.len(), 3);
        assert_eq!(rew_after.pick_idx, Some(0));
        assert_eq!(rew_after.cards[0].id, "card_a");
    }
}
