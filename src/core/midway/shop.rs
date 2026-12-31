//! Unified Four-Layer Serial `Sim` Shop Decision Engine & Minimalist Window 1 Overlay Scene.
//!
//! Architecture (aligned with `OVERHAUL_EXEC_SPEC.md` §1.4–1.5 & `STRATEGY_AUDIT.md` §5):
//! - Step 0: Survival Floor — `lives == 0` hard-freezes `life_price` (with original-tool free-reroll-first
//!   when no other shelf buys exist); `lives == 1` enters unified EV competition (`3.5 / 4.0 pts`).
//! - Step 1–2: Timing-aware target urgency with early-maturity discount `phi_time(I, r)`, exclusive
//!   `SharedBagLedger` part allocation, and LTO vs pinnable-column net-EV comparison (`gold < price` silent).
//! - Step 3: Part-induction (`h: 0 -> 1` beats wasting a pin slot) + closed-form `B_pin > C_slot` pin/unpin
//!   with crowding multiplier `K / (K - m)` from real `offers.json` & `economy.json` + `keep` next-round
//!   craft reserve + strictly-starred-pool-only augment highlights.
//! - Step 4: Reroll gating (`cost == 0` when `sim_gold >= 450 && free_cols >= 1`; `cost > 0` gated on
//!   `free_cols >= 2` for `r <= 12`, `keep == 0`, post-roll `>= 600`, `c_eff <= g_free * share`) and
//!   strict anti-misclick hiding of `刷新` whenever any unbought `Buy`/`Finish` remains on the shelf.

use crate::core::midway::augment::{
    evaluate_augment, evaluate_augment_gold_value, is_augment_starred, shop_max_item_cost,
    AugmentCtx, AugmentPlacement, ITEM_AFFIX_GOLD_COST,
};
use crate::core::midway::data::{ItemCategory, KitTier, MidwayDb};
use crate::core::midway::mom::tune;
use crate::core::midway::mom_engine::{
    embedded_mom_data_zh, RewardOverlayState, SkillUpHint,
};
use crate::core::midway::pregame::{HeroPickGridOverlay, PerkTreeOverlay, SocketPickerOverlay};
use crate::core::midway::recommend::RecommendationBoard;
use std::collections::{HashMap, HashSet};

/// Single-source-of-truth reroll prompt gate.
/// Strictly enforces:
/// 1. Clean read (`unread == 0`), `!any_buy` (hide `刷新` while buys remain), and `!no_starred_targets`.
/// 2. Free reroll (`cost == 0 || free > 0`): `sim_gold >= 450` (250 in R14+ final shop) and `free_cols >= 1`.
/// 3. Paid reroll (`cost > 0`):
///    - Hard-banned if `free_cols <= 1 && round <= 12` (effective cost explodes `3x`).
///    - Requires `keep_gold == 0`, `g_free - cost >= 600`, and `c_eff <= g_free * share`
///      where `c_eff = cost * K / free_cols` and `share = 0.16` (`r <= 12`) or `0.32` (`r >= 13`).
#[allow(clippy::too_many_arguments)]
pub fn should_prompt_reroll_with_pins(
    is_clean_read: bool,
    any_buy: bool,
    no_starred_targets: bool,
    is_final_shop: bool,
    round: i32,
    sim_gold: i32,
    keep_gold: i32,
    total_cols: usize,
    pinned_cols: usize,
    reroll: Option<(i32, i32)>,
) -> bool {
    if !is_clean_read || any_buy || no_starred_targets {
        return false;
    }
    let Some((cost, free)) = reroll else {
        return false;
    };
    let k = total_cols.max(3);
    let free_cols = k.saturating_sub(pinned_cols);
    if free_cols == 0 {
        return false;
    }
    if free > 0 || cost == 0 {
        let min_gold = if is_final_shop {
            250
        } else {
            tune::FREE_REROLL_KEEP
        };
        return sim_gold >= min_gold;
    }
    // Paid reroll
    if round <= 12 && free_cols <= 1 {
        return false;
    }
    if keep_gold > 0 {
        return false;
    }
    let g_free = (sim_gold - keep_gold).max(0);
    let min_after = if is_final_shop { 300 } else { tune::REROLL_KEEP };
    if g_free - cost < min_after {
        return false;
    }
    let c_eff = (cost as f64) * (k as f64) / (free_cols as f64);
    let share = if round <= 12 { 0.16 } else { 0.32 };
    c_eff <= (g_free as f64) * share
}

/// Legacy compatibility wrapper (assumes 3 free columns, 0 pinned, 0 keep).
pub fn should_prompt_reroll(
    is_clean_read: bool,
    any_hit: bool,
    no_starred_targets: bool,
    is_final_shop: bool,
    round: i32,
    eff_gold: i32,
    reroll: Option<(i32, i32)>,
) -> bool {
    should_prompt_reroll_with_pins(
        is_clean_read,
        any_hit,
        no_starred_targets,
        is_final_shop,
        round,
        eff_gold,
        0,
        3,
        0,
        reroll,
    )
}

/// Round-cap reroll gate (`m_nShopMaxItemCost[round]`):
/// Returns `true` iff at least one uncompleted starred target, its unowned intermediate,
/// or one of its missing components has base cost `<= shop_max_item_cost(round)`.
pub fn has_rollable_target_for_round(db: &MidwayDb, targets: &ActiveTargets, round: i32) -> bool {
    if round >= 14 {
        return !targets.finished.is_empty();
    }
    let cap = shop_max_item_cost(round);
    for id in targets.finished.keys() {
        if db.item(id).is_some_and(|it| it.cost <= cap) {
            return true;
        }
    }
    for id in targets.intermediate_finished.keys() {
        if db.item(id).is_some_and(|it| it.cost <= cap) {
            return true;
        }
    }
    for id in targets.missing_parts.keys() {
        if db.item(id).is_some_and(|it| it.cost <= cap) {
            return true;
        }
    }
    false
}

/// Normalized rectangle (0.0..=1.0 in 16:9 game client coordinates) for transparent overlay drawing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NormRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StabilityState {
    Idle,
    Scanning,
    Unstable,
    Locked,
}

/// Original-tool minimalist 3-role visual language for Window 1 in-game shop overlay:
/// - `PrimaryBuy`: ONLY clickable purchases this turn get a crisp `#4ADE80` rounded frame + solid pill.
/// - `SuggestPin`: NO column box — compact `#C4A1FF` lavender `锁定` pill `+4 DIP` right of pin icon.
/// - `SuggestUnpin`: NO column box — compact `#FBBF24` amber `解锁` pill `+4 DIP` right of pin icon.
/// Everything else (already-pinned valid columns, unaffordable LTOs, alt parts, non-targets) is 100% silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightKind {
    PrimaryBuy,
    SuggestPin,
    SuggestUnpin,
}

/// Minimalist action-only overlay tags (compressed from 17 jargon tags down to 4 crystal-clear verbs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayTag {
    /// Column header or bottom craft strip completion (`合成 N` / `FINISH N`).
    Finish(u8),
    /// Direct purchase of finished item, intermediate, part, LTO, augment, souvenir, or extra life (`购买 N` / `BUY N`).
    Buy(u8),
    /// Pin an unpinned high-value target column (`锁定` / `PIN`).
    Pin,
    /// Unpin a stale, over-crowded, or zero-recipe-ready pinned column/augment (`解锁` / `UNPIN`).
    Unpin,
}

/// Strongly typed reroll button tag.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RerollTag {
    #[default]
    None,
    FreeReroll {
        free_left: u8,
    },
    PaidReroll {
        cost: i32,
        is_final_shop: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct OverlayBox {
    pub rect: NormRect,
    pub kind: HighlightKind,
    pub is_antique: bool,
    /// Metadata flag: true when this shop column or part carries an Eldritch curse.
    pub cursed: bool,
    /// True when this offer matches a user-starred augment.
    pub is_starred: bool,
    pub tag: OverlayTag,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OverlayScene {
    pub shop_open: bool,
    /// True when `round >= 14 && shop_open` (final shop all-in liquidation: 0 Pin / 0 Save).
    pub is_final_shop: bool,
    /// True when `shop_open` and the active archetype has 0 starred target items.
    pub no_starred_targets: bool,
    pub stability: Option<StabilityState>,
    /// True only when Scanning / Unstable -> show subtle 6px corner pulse dot.
    pub show_scanning_dot: bool,
    /// True ONLY when ALL visible columns are clean AND 0 unbought `Buy`/`Finish` actions remain.
    pub show_reroll_hint: bool,
    pub reroll_rect: Option<NormRect>,
    pub reroll_tag: RerollTag,
    /// Quiet single-line save-gold target (`攒钱合 <目标名>`) shown left of gold readout ONLY when
    /// whole shop has 0 buy & 0 pin actions and player should save for the primary target.
    pub save_for_item_id: Option<String>,
    pub boxes: Vec<OverlayBox>,
    /// Direct 31-hero pick grid overlay.
    pub hero_pick_grid: Option<HeroPickGridOverlay>,
    /// Direct 8×8 Strange Exchange perk tree overlay.
    pub perk_tree: Option<PerkTreeOverlay>,
    /// Crumpy / Door Prize / 17-visitor reward popup overlay state.
    pub reward: Option<RewardOverlayState>,
    /// Direct 3×3 socket-picker modal overlay.
    pub socket_picker: Option<SocketPickerOverlay>,
    /// Pure-GSI skill-up recommendation directly on bottom HUD Q/W/E/R skill icon.
    pub skill_hint: Option<SkillUpHint>,
    /// Live-detected Dota 2 bottom-HUD gold `+` skill-upgrade buttons in screen-normalized `[0, 1]` coords.
    pub hud_plus_buttons: Vec<NormRect>,
}

/// Active highlight targets derived strictly from the player's starred targets (`starred_targets`)
/// using timing-aware urgency and an exclusive `SharedBagLedger`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActiveTargets {
    /// Target finished item IDs -> `is_antique`.
    pub finished: HashMap<String, bool>,
    /// Unowned intermediate recipe items -> list of parent starred `item_id`s they build into.
    pub intermediate_finished: HashMap<String, Vec<String>>,
    /// Missing component IDs -> list of parent starred `item_id`s needing them (exclusive ledger).
    pub missing_parts: HashMap<String, Vec<String>>,
    /// Antique `item_id`s whose components are all owned (waiting for shop roll).
    pub antique_ready_to_roll: Vec<String>,
    /// Computed economic priority tier (`T0..=T3`) per starred target `item_id`.
    pub item_tiers: HashMap<String, KitTier>,
    /// Active target `item_id`s sorted descending by timing-adjusted urgency `U(I, r)`.
    pub goal_order: Vec<String>,
    /// Continuous timing-adjusted urgency `U(I, r)` per active target `item_id`.
    pub goal_priority: HashMap<String, f32>,
    /// Top-priority starred target item IDs.
    pub primary_targets: HashSet<String>,
    /// Target item IDs that are >=65% complete (or antique ready to roll).
    pub almost_done_ids: HashSet<String>,
    /// Remaining gold needed per starred target `item_id` (from exclusive `SharedBagLedger`).
    pub remaining_gold: HashMap<String, i32>,
    /// Estimated completion `p50_round` per starred target `item_id`.
    pub item_p50_round: HashMap<String, i32>,
}

/// True if the active recommendation board has zero starred items across all buckets.
#[inline]
pub fn board_has_no_stars(board: &RecommendationBoard) -> bool {
    !board.kits.iter().any(|k| k.slots.iter().any(|s| s.starred))
        && !board.core.iter().any(|r| r.starred)
        && !board.utility.iter().any(|r| r.starred)
        && !board.other.iter().any(|r| r.starred)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShopTargetMatch {
    Finished { item_id: String, is_antique: bool },
    Intermediate { item_id: String, parent_id: String },
    MissingPart { parent_id: String },
}

fn choose_best_parent(
    targets: &ActiveTargets,
    parent_ids: &[String],
    preferred_parents: &[&str],
) -> String {
    if let Some(pref) = parent_ids
        .iter()
        .filter(|p| preferred_parents.contains(&p.as_str()))
        .max_by(|a, b| {
            let pa = targets.goal_priority.get(a.as_str()).copied().unwrap_or(0.0);
            let pb = targets.goal_priority.get(b.as_str()).copied().unwrap_or(0.0);
            pa.total_cmp(&pb).then_with(|| b.cmp(a))
        })
    {
        return pref.clone();
    }
    parent_ids
        .iter()
        .max_by(|a, b| {
            let pa = targets.goal_priority.get(a.as_str()).copied().unwrap_or(0.0);
            let pb = targets.goal_priority.get(b.as_str()).copied().unwrap_or(0.0);
            pa.total_cmp(&pb).then_with(|| b.cmp(a))
        })
        .cloned()
        .unwrap_or_default()
}

/// Single source of truth for matching any item ID against `ActiveTargets` across every shop zone.
pub fn match_shop_item_target(
    targets: &ActiveTargets,
    _db: &MidwayDb,
    item_id: &str,
    bag_set: &HashSet<&str>,
    preferred_parents: &[&str],
    allow_missing_part: bool,
) -> Option<ShopTargetMatch> {
    if !bag_set.contains(item_id) {
        if let Some(&is_antique) = targets.finished.get(item_id) {
            return Some(ShopTargetMatch::Finished {
                item_id: item_id.to_string(),
                is_antique,
            });
        }
    }
    if let Some(parent_ids) = targets.intermediate_finished.get(item_id) {
        let parent_id = choose_best_parent(targets, parent_ids, preferred_parents);
        return Some(ShopTargetMatch::Intermediate {
            item_id: item_id.to_string(),
            parent_id,
        });
    }
    if allow_missing_part {
        if let Some(parent_ids) = targets.missing_parts.get(item_id) {
            let parent_id = choose_best_parent(targets, parent_ids, preferred_parents);
            return Some(ShopTargetMatch::MissingPart { parent_id });
        }
    }
    None
}

/// Exclusive multi-target shared-component bag ledger (`STRATEGY_AUDIT.md` §5.2):
/// Higher-priority targets exclusively claim shared bag components so lower-priority targets
/// cannot double-count owned parts or steal reserved components.
struct SharedBagLedger {
    counts: HashMap<String, usize>,
}

impl SharedBagLedger {
    fn from_bag(bag: &[String]) -> Self {
        let mut counts = HashMap::new();
        for id in bag {
            *counts.entry(id.clone()).or_insert(0) += 1;
        }
        Self { counts }
    }

    fn to_bag_vec(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (id, &c) in &self.counts {
            for _ in 0..c {
                out.push(id.clone());
            }
        }
        out
    }

    /// Recursively claim owned parts of `item_id` from the ledger so subsequent targets see
    /// only the genuinely remaining unclaimed components.
    fn claim_for_item(&mut self, db: &MidwayDb, item_id: &str) {
        if let Some(cnt) = self.counts.get_mut(item_id) {
            if *cnt > 0 {
                *cnt -= 1;
                if *cnt == 0 {
                    self.counts.remove(item_id);
                }
                return;
            }
        }
        let Some(it) = db.item(item_id) else {
            return;
        };
        if it.recipes.is_empty() {
            return;
        }
        // Pick the recipe variant that consumes the most currently available items
        let mut best_consumed: Vec<String> = Vec::new();
        for recipe in &it.recipes {
            let mut probe = self.counts.clone();
            let mut consumed = Vec::new();
            fn rec(
                db: &MidwayDb,
                id: &str,
                probe: &mut HashMap<String, usize>,
                consumed: &mut Vec<String>,
            ) {
                if let Some(c) = probe.get_mut(id) {
                    if *c > 0 {
                        *c -= 1;
                        consumed.push(id.to_string());
                        return;
                    }
                }
                if let Some(sub) = db.item(id) {
                    if let Some(r0) = sub.recipes.first() {
                        for ing in r0 {
                            rec(db, ing, probe, consumed);
                        }
                    }
                }
            }
            for ing in recipe {
                rec(db, ing, &mut probe, &mut consumed);
            }
            if consumed.len() > best_consumed.len() {
                best_consumed = consumed;
            }
        }
        for c in best_consumed {
            if let Some(cnt) = self.counts.get_mut(&c) {
                if *cnt > 1 {
                    *cnt -= 1;
                } else {
                    self.counts.remove(&c);
                }
            }
        }
    }
}

/// Estimate an item's natural completion `p50_round` from baked `item_timings` (or cost fallback).
fn item_p50_round(db: &MidwayDb, hero_npc: &str, arch_id: &str, item_id: &str) -> i32 {
    if let Some(t) = db.arch_item_timing(hero_npc, arch_id, item_id) {
        if t.p50_round > 0 {
            return t.p50_round as i32;
        }
    }
    let cost = db.item(item_id).map(|i| i.cost).unwrap_or(4000);
    if cost <= 2200 {
        3
    } else if cost <= 4200 {
        7
    } else if cost <= 5800 {
        9
    } else {
        11
    }
}

/// Early-maturity discount `phi_time(I, r)` (`STRATEGY_AUDIT.md` §5.2):
/// When `r < p50(I) - 2` AND an unfinished earlier-p50 target exists, decays urgency by
/// `0.18` per early round (floor `0.25`), preventing premature rushing of late items like Satanic.
fn early_maturity_discount(p50: i32, round: i32, min_unfinished_p50: i32) -> f32 {
    let window_start = p50 - 2;
    if round >= window_start || p50 <= min_unfinished_p50 {
        return 1.0;
    }
    let early_rounds = (window_start - round).max(0) as f32;
    (1.0 - 0.18 * early_rounds).clamp(0.25, 1.0)
}

/// Compute timing-aware `U(I, r)` urgency AND run exclusive `SharedBagLedger` part allocation.
fn derive_targets_internal(
    board: &RecommendationBoard,
    db: &MidwayDb,
    bag: &[String],
    shop_available: Option<&HashSet<String>>,
    round: i32,
) -> ActiveTargets {
    let mut out = ActiveTargets::default();
    let eff_round = round.clamp(1, 15);
    let mut raw_ids: Vec<(String, ItemCategory)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for kit in &board.kits {
        for slot in &kit.slots {
            if slot.starred && !slot.craft.completed && seen.insert(slot.item_id.clone()) {
                raw_ids.push((slot.item_id.clone(), slot.category));
            }
        }
    }
    for item in board
        .core
        .iter()
        .chain(board.utility.iter())
        .chain(board.other.iter())
        .filter(|r| r.starred && !r.craft.completed)
    {
        if seen.insert(item.item_id.clone()) {
            raw_ids.push((item.item_id.clone(), item.category));
        }
    }
    if raw_ids.is_empty() {
        return out;
    }

    let all_ids: Vec<String> = raw_ids.iter().map(|(id, _)| id.clone()).collect();
    out.item_tiers = db.compute_kit_tiers(&board.hero_npc, &board.archetype_id, &all_ids);

    // 1. Pre-compute `p50_round` & minimum unfinished `p50` for early-maturity discount `phi_time`
    let mut min_p50 = i32::MAX;
    for (id, _) in &raw_ids {
        let p50 = item_p50_round(db, &board.hero_npc, &board.archetype_id, id);
        out.item_p50_round.insert(id.clone(), p50);
        min_p50 = min_p50.min(p50);
    }

    let tier_base = |tier: KitTier, r: i32| -> f32 {
        match tier {
            KitTier::T0 => {
                if r <= 3 {
                    4000.0
                } else {
                    2500.0
                }
            }
            KitTier::T1 => 3000.0,
            KitTier::T2 => 2000.0,
            KitTier::T3 => 1000.0,
        }
    };

    // 2. Compute timing-adjusted urgency `U(I, r)` for initial priority order
    let mut order_entries: Vec<(String, ItemCategory, f32)> = raw_ids
        .into_iter()
        .map(|(id, cat)| {
            let tier = out.item_tiers.get(&id).copied().unwrap_or(KitTier::T2);
            let d = db
                .item_miss_drop(&board.hero_npc, &board.archetype_id, &all_ids, &id)
                .clamp(-0.05, 0.35);
            let p50 = out.item_p50_round.get(&id).copied().unwrap_or(8);
            let phi = early_maturity_discount(p50, eff_round, min_p50);
            let u = (tier_base(tier, eff_round) + 2400.0 * d) * phi;
            (id, cat, u)
        })
        .collect();
    order_entries.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

    // 3. Exclusive `SharedBagLedger`: resolve each target in descending `U(I, r)` order,
    // claiming owned shared parts so lower-priority targets never double-count them.
    let mut ledger = SharedBagLedger::from_bag(bag);
    let mut scored: Vec<(String, f32)> = Vec::with_capacity(order_entries.len());

    for (item_id, cat, base_u) in order_entries {
        let cur_bag = ledger.to_bag_vec();
        let resolved = if let Some(shop_avail) = shop_available {
            crate::core::midway::recipe::resolve_craft_tree_for_shop(
                db,
                &item_id,
                &cur_bag,
                None,
                shop_avail,
            )
        } else {
            crate::core::midway::recipe::resolve_craft_tree(db, &item_id, &cur_bag, None)
        };
        let Some(craft) = resolved else {
            continue;
        };
        if craft.completed {
            ledger.claim_for_item(db, &item_id);
            continue;
        }
        // Claim shared parts exclusively for this target
        ledger.claim_for_item(db, &item_id);

        let is_antique = cat == ItemCategory::Antique;
        out.finished.insert(item_id.clone(), is_antique);
        if craft.antique_wait_shop_roll {
            out.antique_ready_to_roll.push(item_id.clone());
        }
        let total = craft.total_cost.max(1);
        let rem = craft.remaining_gold_needed.max(0);
        out.remaining_gold.insert(item_id.clone(), rem);
        let ratio = if craft.antique_wait_shop_roll {
            1.0f32
        } else {
            ((total - rem) as f32 / total as f32).clamp(0.0, 1.0)
        };
        if ratio >= 0.65 || craft.antique_wait_shop_roll {
            out.almost_done_ids.insert(item_id.clone());
            out.primary_targets.insert(item_id.clone());
        }
        let final_u = base_u + ratio * 280.0 + if craft.antique_wait_shop_roll { 150.0 } else { 0.0 };
        out.goal_priority.insert(item_id.clone(), final_u);
        scored.push((item_id.clone(), final_u));

        for inter_id in &craft.intermediate_ids {
            let entry = out.intermediate_finished.entry(inter_id.clone()).or_default();
            if !entry.iter().any(|p| p == &item_id) {
                entry.push(item_id.clone());
            }
        }
        for part_id in &craft.missing_any_ids {
            let entry = out.missing_parts.entry(part_id.clone()).or_default();
            if !entry.iter().any(|p| p == &item_id) {
                entry.push(item_id.clone());
            }
        }
    }

    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if let Some((top_id, _)) = scored.first() {
        out.primary_targets.insert(top_id.clone());
    }
    out.goal_order = scored.into_iter().map(|(id, _)| id).collect();
    out
}

/// Derive active targets without shop availability.
pub fn derive_active_targets(board: &RecommendationBoard, db: &MidwayDb, round: i32) -> ActiveTargets {
    derive_targets_internal(board, db, &[], None, round)
}

/// Shop-aware and round-aware active target derivation with exclusive `SharedBagLedger`.
pub fn derive_active_targets_for_shop(
    board: &RecommendationBoard,
    db: &MidwayDb,
    bag: &[String],
    shop_available: &HashSet<String>,
    round: i32,
) -> ActiveTargets {
    derive_targets_internal(board, db, bag, Some(shop_available), round)
}

// ============================================================================
// Shop Plan Input & Serial `Sim` Helpers
// ============================================================================

#[derive(Debug, Clone)]
pub struct ShopPlanAug {
    pub affix_id: String,
    pub tier: u8,
    pub has_penalty: bool,
}

#[derive(Debug, Clone)]
pub struct ShopPlanPart {
    pub item_id: String,
    pub price: i32,
    pub owned: bool,
    pub cursed: bool,
    pub rect: NormRect,
    pub aug_rect: Option<NormRect>,
    pub aug: Option<ShopPlanAug>,
}

#[derive(Debug, Clone)]
pub struct ShopPlanColumn {
    pub item_id: String,
    pub total_price: i32,
    pub pinned: Option<bool>,
    pub header_rect: NormRect,
    pub parts: Vec<ShopPlanPart>,
}

#[derive(Debug, Clone)]
pub struct ShopPlanCraft {
    pub item_id: String,
    pub price: i32,
    pub rect: NormRect,
}

#[derive(Debug, Clone)]
pub struct ShopPlanOffer {
    pub item_id: String,
    pub price: i32,
    pub was_price: i32,
    pub lto: bool,
    pub tier: u8,
    pub has_penalty: bool,
    pub rect: NormRect,
}

pub struct ShopPlanInput<'a> {
    pub db: &'a MidwayDb,
    pub board: &'a RecommendationBoard,
    pub targets: &'a ActiveTargets,
    pub bag: &'a [String],
    pub starred_targets: &'a [String],
    /// Effective starred augments (`affix_id` / `short` / `"skill:<id>"`):
    /// either user-customized or default Top-K (cap 8). Sole truth for positive augment shop highlights.
    pub starred_augments: &'a [String],
    pub gold: i32,
    pub round: i32,
    pub lives: usize,
    pub has_shard: bool,
    pub has_scepter: bool,
    pub souvenirs: &'a [String],
    pub used_sockets: &'a [(String, i32)],
    pub owned_skill_stacks: &'a [(String, u32)],
    pub columns: Vec<ShopPlanColumn>,
    pub crafts: Vec<ShopPlanCraft>,
    pub offers: Vec<ShopPlanOffer>,
    pub aug_pinned: Option<bool>,
    pub first_aug_rect: Option<NormRect>,
    pub life_offer: Option<(i32, bool, NormRect)>,
    pub reroll: Option<(i32, i32, NormRect)>,
    pub unread: usize,
    pub unread_elapsed_ms: u64,
}

/// Real per-round gold income `Δg_round(r)` backed by `mom_data/economy.json` (Difficulty 6 Insanity median).
fn expected_round_income(round: i32) -> i32 {
    let r = round.clamp(1, 13);
    let mom = embedded_mom_data_zh();
    let delta = mom.held(6, r + 1, 2) - mom.held(6, r, 2);
    if delta.is_finite() && delta >= 600.0 {
        return delta.round() as i32;
    }
    match r {
        ..=3 => 1000,
        4..=5 => 2250,
        6..=9 => 2100,
        _ => 2600,
    }
}

/// True on Boss / pre-Boss spikes (R4, R9, R13, R14).
#[inline]
fn is_pre_boss_round(round: i32) -> bool {
    matches!(round, 4 | 5 | 9 | 10 | 13 | 14)
}

/// Check whether `bag_counts` already contains at least one recursive part of `item_id` (`h = 1`).
fn has_any_part_of_item(db: &MidwayDb, bag_counts: &HashMap<String, usize>, item_id: &str) -> bool {
    let mut parts = HashSet::new();
    crate::core::midway::augment::collect_recipe_components(db, item_id, &mut parts);
    parts
        .iter()
        .any(|p| bag_counts.get(p).copied().unwrap_or(0) > 0)
}

/// Compute closed-form pin benefit `B_pin(I, r)` vs slot crowding cost `C_slot(T_wait, m, r)`
/// (`STRATEGY_AUDIT.md` §5.2 Third Layer) directly from `mom_data/offers.json` & `economy.json`.
#[allow(clippy::too_many_arguments)]
fn compute_pin_benefit_and_wait(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    starred_targets: &[String],
    item_id: &str,
    round: i32,
    need_gold: i32,
    free_gold: i32,
    p50_round: i32,
    has_part_after_buys: bool,
) -> (f32, f32) {
    let r = round.clamp(1, 13);
    let delta_g = expected_round_income(r).max(600) as f32;
    let gold_gap = (need_gold - free_gold).max(0) as f32;
    let gold_wait = (gold_gap / delta_g).ceil().max(1.0);
    let time_wait = (p50_round - 2 - r).max(0) as f32;
    let t_wait = gold_wait.max(time_wait).max(1.0);

    let it = db.item(item_id);
    let recipe_cost = it.map(|i| i.recipe_cost).unwrap_or(0);
    let is_antique = it.is_some_and(|i| i.category == ItemCategory::Antique);
    let gamma_rec: f64 = if recipe_cost == 0 && !is_antique { 0.25 } else { 1.0 };

    let mom = embedded_mom_data_zh();
    let mut miss_prod = 1.0f64;
    for u in (r + 1)..=13 {
        let q = mom.chance(hero_npc, item_id, u, has_part_after_buys);
        miss_prod *= (1.0 - q).clamp(0.0, 1.0);
    }
    let p_miss = (gamma_rec * miss_prod) as f32;

    let p_delay = if t_wait <= 1.0 && r >= p50_round - 2 {
        (1.0 - mom.chance(hero_npc, item_id, r + 1, has_part_after_buys)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };

    let miss_drop = db
        .item_miss_drop(hero_npc, arch_id, starred_targets, item_id)
        .clamp(0.0, 0.35);
    let v_core = (2.5 + miss_drop * 18.0 + if is_antique { 1.5 } else { 0.0 }).clamp(2.5, 8.0);
    let b_pin = v_core * (p_miss + 0.25 * p_delay);
    (b_pin, t_wait)
}

#[inline]
fn compute_slot_cost(t_wait: f32, pinned_m: usize, total_k: usize, n_open_other: usize) -> f32 {
    let k = total_k.max(3) as f32;
    let free = (total_k.max(3).saturating_sub(pinned_m)).max(1) as f32;
    let c0 = 0.30 * (n_open_other as f32 / 2.0).min(1.0);
    c0 * t_wait * (k / free)
}

fn finish_net_slot_delta(
    db: &MidwayDb,
    bag_counts: &HashMap<String, usize>,
    item_id: &str,
) -> (i32, Vec<String>) {
    let Some(it) = db.item(item_id) else {
        return (1, Vec::new());
    };
    if it.recipes.is_empty() {
        return (1, Vec::new());
    }
    let mut best_consumed: Vec<String> = Vec::new();
    for recipe in &it.recipes {
        let mut avail = bag_counts.clone();
        let mut consumed = Vec::new();
        fn consume_rec(
            db: &MidwayDb,
            id: &str,
            avail: &mut HashMap<String, usize>,
            consumed: &mut Vec<String>,
        ) {
            if let Some(cnt) = avail.get_mut(id) {
                if *cnt > 0 {
                    *cnt -= 1;
                    consumed.push(id.to_string());
                    return;
                }
            }
            if let Some(sub) = db.item(id) {
                if let Some(r0) = sub.recipes.first() {
                    for ing in r0 {
                        consume_rec(db, ing, avail, consumed);
                    }
                }
            }
        }
        for ing in recipe {
            consume_rec(db, ing, &mut avail, &mut consumed);
        }
        if consumed.len() > best_consumed.len() {
            best_consumed = consumed;
        }
    }
    let delta = 1 - best_consumed.len() as i32;
    (delta, best_consumed)
}

fn part_closing_merge_delta(
    db: &MidwayDb,
    bag_counts: &HashMap<String, usize>,
    targets: &ActiveTargets,
    part_id: &str,
) -> (i32, Option<(String, Vec<String>)>) {
    let mut bag_vec: Vec<String> = Vec::new();
    for (k, &c) in bag_counts {
        for _ in 0..c {
            bag_vec.push(k.clone());
        }
    }
    let check_ids = targets.intermediate_finished.keys().chain(
        targets
            .finished
            .iter()
            .filter(|(_, &is_ant)| !is_ant)
            .map(|(id, _)| id),
    );
    for candidate_id in check_ids {
        let Some(it) = db.item(candidate_id) else {
            continue;
        };
        if it.category == ItemCategory::Antique || it.recipe_cost > 0 {
            continue;
        }
        let Some(craft) =
            crate::core::midway::recipe::resolve_craft_tree(db, candidate_id, &bag_vec, None)
        else {
            continue;
        };
        if craft.missing_any_ids.len() == 1 && craft.missing_any_ids.contains(part_id) {
            let (delta, consumed) = finish_net_slot_delta(db, bag_counts, candidate_id);
            if !consumed.is_empty() {
                return (delta, Some((candidate_id.clone(), consumed)));
            }
        }
    }
    (1, None)
}

fn apply_consumed_to_bag(
    bag_counts: &mut HashMap<String, usize>,
    consumed: &[String],
    added: &str,
) {
    for c in consumed {
        if let Some(cnt) = bag_counts.get_mut(c) {
            if *cnt > 1 {
                *cnt -= 1;
            } else {
                bag_counts.remove(c);
            }
        }
    }
    *bag_counts.entry(added.to_string()).or_insert(0) += 1;
}

// ============================================================================
// Pure Four-Layer Serial `Sim` Shop Decision Engine
// ============================================================================

pub fn plan_shop_overlay(input: ShopPlanInput<'_>) -> OverlayScene {
    let ShopPlanInput {
        db,
        board,
        targets,
        bag,
        starred_targets,
        starred_augments,
        gold,
        round,
        lives,
        has_shard,
        has_scepter,
        souvenirs,
        used_sockets,
        owned_skill_stacks,
        columns,
        crafts,
        offers,
        aug_pinned,
        first_aug_rect,
        life_offer,
        reroll,
        unread,
        unread_elapsed_ms: _,
    } = input;

    let eff_round = round.clamp(1, 15);
    let is_final_shop = eff_round >= 14;
    let no_starred_targets = board_has_no_stars(board);
    let bag_set: HashSet<&str> = bag.iter().map(|s| s.as_str()).collect();
    let mut bag_counts: HashMap<String, usize> = HashMap::new();
    for id in bag {
        *bag_counts.entry(id.clone()).or_insert(0) += 1;
    }

    let total_cols = columns.len().max(3);
    let initial_pinned_cols = columns.iter().filter(|c| c.pinned == Some(true)).count();
    let reroll_is_free = reroll.is_some_and(|(cost, free, _)| free > 0 || cost == 0);

    let mut sim_gold = gold.max(0);
    let mut sim_free_slots: i32 = (9usize.saturating_sub(bag.len())).min(9) as i32;
    let mut step_seq: u8 = 0;
    let mut boxes: Vec<OverlayBox> = Vec::new();

    // ------------------------------------------------------------------------
    // Step 0: Survival Floor — Buy Life Hard Reservation (`lives == 0`) & 1-Life EV
    // ------------------------------------------------------------------------
    let mut zero_life_reserved: Option<(i32, NormRect)> = None;
    let mut life_bought = false;
    if let Some((life_price, life_max, life_rect)) = life_offer {
        if !life_max && lives == 0 && life_price > 0 && sim_gold >= life_price {
            // Hard-freeze survival reserve BEFORE any equipment craft/part can touch it!
            sim_gold = (sim_gold - life_price).max(0);
            zero_life_reserved = Some((life_price, life_rect));
        }
    }

    let aug_ctx = AugmentCtx {
        hero_npc: &board.hero_npc,
        archetype_id: &board.archetype_id,
        round: eff_round,
        bag,
        starred_targets,
        starred_augments,
        has_shard,
        has_scepter,
        souvenirs,
        used_sockets,
        slot_filled_counts: None,
        owned_skill_stacks,
    };

    let mut col_preferred_parents: Vec<Vec<String>> = vec![Vec::new(); columns.len()];
    let mut col_bought = vec![false; columns.len()];
    for (ci, col) in columns.iter().enumerate() {
        if targets.finished.contains_key(&col.item_id) {
            col_preferred_parents[ci].push(col.item_id.clone());
        }
        if let Some(parents) = targets.intermediate_finished.get(&col.item_id) {
            for p in parents {
                if !col_preferred_parents[ci].contains(p) {
                    col_preferred_parents[ci].push(p.clone());
                }
            }
        }
    }

    // ------------------------------------------------------------------------
    // Step 1–2: LTO vs Pinnable-Column Net-EV Comparison + Finish / Whole-Column / Craft
    // ------------------------------------------------------------------------
    let mut bought_items: HashSet<String> = HashSet::new();
    let mut handled_offers: HashSet<usize> = HashSet::new();
    let mut lto_missing_parts: Vec<(usize, String)> = Vec::new();

    // Check high-EV unpinnable LTO offers that collide with pinnable left-column budget:
    // Because LTOs cannot be pinned while left-column items can be pinned for 1 round,
    // compare Path 1 (`buy LTO + pin left col`) vs Path 2 (`buy left col + forfeit LTO`).
    let top_pinnable_col_cost_and_ev: Option<(i32, f32)> = columns
        .iter()
        .filter_map(|col| {
            let m = match_shop_item_target(targets, db, &col.item_id, &bag_set, &[], false)?;
            let parent_id = match &m {
                ShopTargetMatch::Finished { item_id, .. } => item_id.as_str(),
                ShopTargetMatch::Intermediate { parent_id, .. } => parent_id.as_str(),
                _ => return None,
            };
            if col.total_price <= 0 || col.total_price > sim_gold {
                return None;
            }
            let d = db
                .item_miss_drop(&board.hero_npc, &board.archetype_id, starred_targets, parent_id)
                .clamp(0.0, 0.35);
            let ev = 2.0 + d * 12.0;
            Some((col.total_price, ev))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1));

    let n_open_targets = targets.finished.len().saturating_sub(1);
    let one_round_pin_cost = compute_slot_cost(1.0, initial_pinned_cols, total_cols, n_open_targets);

    for (oi, offer) in offers.iter().enumerate() {
        if !offer.lto {
            continue;
        }
        // Original-tool iron rule: unaffordable LTO is 100% silent zero box!
        if offer.price > 0 && offer.price > sim_gold {
            handled_offers.insert(oi);
            continue;
        }
        // Evaluate LTO souvenir or discounted target item
        if let Some(souv) = db.souvenir(&offer.item_id) {
            let self_souv = board.archetype_id.strip_prefix("neutral:");
            if self_souv == Some(souv.short.as_str())
                || souvenirs.iter().any(|s| s == &souv.short || s == &souv.id)
            {
                handled_offers.insert(oi);
                continue;
            }
            let v_lto = db
                .arch_lto_delta(&board.hero_npc, &board.archetype_id, &offer.item_id)
                .unwrap_or_else(|| {
                    db.arch_souv_utility(&board.hero_npc, &board.archetype_id, &souv.short)
                });
            let threshold = if is_final_shop { 0.5 } else { 1.8 };
            if v_lto >= threshold {
                let collides = top_pinnable_col_cost_and_ev
                    .is_some_and(|(col_price, _)| sim_gold - offer.price < col_price);
                let lto_wins = if let Some((_, v_col)) = top_pinnable_col_cost_and_ev.filter(|_| collides) {
                    (v_lto - one_round_pin_cost) > v_col * 0.85
                } else {
                    true
                };
                if lto_wins {
                    sim_gold = (sim_gold - offer.price.max(0)).max(0);
                    step_seq = step_seq.saturating_add(1);
                    handled_offers.insert(oi);
                    boxes.push(OverlayBox {
                        rect: offer.rect,
                        kind: HighlightKind::PrimaryBuy,
                        is_antique: false,
                        cursed: false,
                        is_starred: false,
                        tag: OverlayTag::Buy(step_seq),
                    });
                }
            }
        } else {
            match match_shop_item_target(targets, db, &offer.item_id, &bag_set, &[], true) {
                Some(ShopTargetMatch::Finished { item_id, is_antique }) => {
                    let (net_delta, consumed) = finish_net_slot_delta(db, &bag_counts, &item_id);
                    if sim_free_slots - net_delta >= 0 {
                        bought_items.insert(item_id.clone());
                        sim_gold = (sim_gold - offer.price.max(0)).max(0);
                        sim_free_slots -= net_delta;
                        apply_consumed_to_bag(&mut bag_counts, &consumed, &item_id);
                        step_seq = step_seq.saturating_add(1);
                        handled_offers.insert(oi);
                        boxes.push(OverlayBox {
                            rect: offer.rect,
                            kind: HighlightKind::PrimaryBuy,
                            is_antique,
                            cursed: false,
                            is_starred: false,
                            tag: if net_delta <= 0 {
                                OverlayTag::Finish(step_seq)
                            } else {
                                OverlayTag::Buy(step_seq)
                            },
                        });
                    }
                }
                Some(ShopTargetMatch::Intermediate { item_id, .. }) => {
                    let (net_delta, consumed) = finish_net_slot_delta(db, &bag_counts, &item_id);
                    if sim_free_slots - net_delta >= 0 {
                        bought_items.insert(item_id.clone());
                        sim_gold = (sim_gold - offer.price.max(0)).max(0);
                        sim_free_slots -= net_delta;
                        apply_consumed_to_bag(&mut bag_counts, &consumed, &item_id);
                        step_seq = step_seq.saturating_add(1);
                        handled_offers.insert(oi);
                        boxes.push(OverlayBox {
                            rect: offer.rect,
                            kind: HighlightKind::PrimaryBuy,
                            is_antique: false,
                            cursed: false,
                            is_starred: false,
                            tag: if net_delta <= 0 {
                                OverlayTag::Finish(step_seq)
                            } else {
                                OverlayTag::Buy(step_seq)
                            },
                        });
                    }
                }
                Some(ShopTargetMatch::MissingPart { parent_id }) => {
                    lto_missing_parts.push((oi, parent_id));
                    handled_offers.insert(oi);
                }
                None => {}
            }
        }
    }

    // Step 1: Column finishes & bottom craft bar sorted by timing-adjusted urgency `U(I, r)` DESC
    #[derive(Clone)]
    enum Step1Source {
        Column(usize),
        Craft,
    }
    struct Step1Cand {
        source: Step1Source,
        item_id: String,
        is_antique: bool,
        price: i32,
        cursed: bool,
        rect: NormRect,
        prio: f32,
        is_craft_bar: bool,
    }

    let mut step1_cands: Vec<Step1Cand> = Vec::new();
    for (ci, col) in columns.iter().enumerate() {
        let col_cursed = col.parts.iter().any(|p| !p.owned && p.cursed);
        match match_shop_item_target(targets, db, &col.item_id, &bag_set, &[], false) {
            Some(ShopTargetMatch::Finished { item_id, is_antique }) => {
                let prio = targets.goal_priority.get(&item_id).copied().unwrap_or(1000.0);
                step1_cands.push(Step1Cand {
                    source: Step1Source::Column(ci),
                    item_id,
                    is_antique,
                    price: col.total_price,
                    cursed: col_cursed,
                    rect: col.header_rect,
                    prio,
                    is_craft_bar: false,
                });
            }
            Some(ShopTargetMatch::Intermediate { item_id, parent_id }) => {
                let prio = targets
                    .goal_priority
                    .get(&parent_id)
                    .copied()
                    .unwrap_or(1000.0);
                step1_cands.push(Step1Cand {
                    source: Step1Source::Column(ci),
                    item_id,
                    is_antique: false,
                    price: col.total_price,
                    cursed: col_cursed,
                    rect: col.header_rect,
                    prio,
                    is_craft_bar: false,
                });
            }
            _ => {}
        }
    }

    let mut matched_craft_ids: HashSet<String> = HashSet::new();
    for craft in &crafts {
        if matched_craft_ids.contains(&craft.item_id) {
            continue;
        }
        match match_shop_item_target(targets, db, &craft.item_id, &bag_set, &[], false) {
            Some(ShopTargetMatch::Finished { item_id, is_antique }) => {
                matched_craft_ids.insert(item_id.clone());
                let prio = targets.goal_priority.get(&item_id).copied().unwrap_or(1000.0) + 50.0;
                step1_cands.push(Step1Cand {
                    source: Step1Source::Craft,
                    item_id,
                    is_antique,
                    price: craft.price,
                    cursed: false,
                    rect: craft.rect,
                    prio,
                    is_craft_bar: true,
                });
            }
            Some(ShopTargetMatch::Intermediate { item_id, parent_id }) => {
                matched_craft_ids.insert(item_id.clone());
                let prio = targets
                    .goal_priority
                    .get(&parent_id)
                    .copied()
                    .unwrap_or(1000.0)
                    + 50.0;
                step1_cands.push(Step1Cand {
                    source: Step1Source::Craft,
                    item_id,
                    is_antique: false,
                    price: craft.price,
                    cursed: false,
                    rect: craft.rect,
                    prio,
                    is_craft_bar: true,
                });
            }
            _ => {}
        }
    }

    step1_cands.sort_by(|a, b| {
        b.prio
            .total_cmp(&a.prio)
            .then_with(|| b.is_craft_bar.cmp(&a.is_craft_bar))
            .then_with(|| a.item_id.cmp(&b.item_id))
    });

    // If `lives == 1`, evaluate 1-life EV (`3.5` pts, `4.0` pts pre-boss) ahead of transition intermediates
    // and non-core items; only yield to a closing top-priority core engine item if gold cannot buy both.
    let life1_ev_per_k = if lives == 1 {
        if let Some((lp, lmax, _)) = life_offer {
            if !lmax && lp > 0 {
                let pts = if is_pre_boss_round(eff_round) { 4.0 } else { 3.5 };
                1000.0 * pts / (lp.max(250) as f32)
            } else {
                0.0
            }
        } else {
            0.0
        }
    } else {
        0.0
    };

    for cand in &step1_cands {
        if bought_items.contains(&cand.item_id) {
            continue;
        }
        // Delay late antiques when early (will be evaluated for Pin in Step 3 via `B_pin > C_slot`)
        if cand.is_antique
            && !is_final_shop
            && !cand.is_craft_bar
            && db.is_early_for_late_antique(
                &board.hero_npc,
                &board.archetype_id,
                &cand.item_id,
                eff_round,
            )
        {
            continue;
        }
        // When `lives == 1`, non-top-core transition intermediates yield to 1-life EV (`3.5–4.0 pts`)
        if lives == 1 && !life_bought && life1_ev_per_k >= 3.0 {
            if let Some((lp, lmax, lrect)) = life_offer {
                let is_top_core_finish = targets
                    .goal_order
                    .first()
                    .is_some_and(|top| top == &cand.item_id)
                    && targets.finished.contains_key(&cand.item_id);
                if !lmax
                    && !is_top_core_finish
                    && sim_gold >= lp
                    && sim_gold - cand.price.max(0) < lp
                {
                    sim_gold = (sim_gold - lp).max(0);
                    step_seq = step_seq.saturating_add(1);
                    life_bought = true;
                    boxes.push(OverlayBox {
                        rect: lrect,
                        kind: HighlightKind::PrimaryBuy,
                        is_antique: false,
                        cursed: false,
                        is_starred: false,
                        tag: OverlayTag::Buy(step_seq),
                    });
                }
            }
        }

        let (net_delta, consumed) = finish_net_slot_delta(db, &bag_counts, &cand.item_id);
        let can_afford = cand.price <= 0 || cand.price <= sim_gold;
        let slot_ok = sim_free_slots - net_delta >= 0;

        if can_afford && slot_ok {
            if let Step1Source::Column(ci) = cand.source {
                col_bought[ci] = true;
            }
            bought_items.insert(cand.item_id.clone());
            sim_gold = (sim_gold - cand.price.max(0)).max(0);
            sim_free_slots -= net_delta;
            apply_consumed_to_bag(&mut bag_counts, &consumed, &cand.item_id);
            step_seq = step_seq.saturating_add(1);

            let is_finish = cand.is_craft_bar || net_delta <= 0;
            boxes.push(OverlayBox {
                rect: cand.rect,
                kind: HighlightKind::PrimaryBuy,
                is_antique: cand.is_antique,
                cursed: cand.cursed,
                is_starred: false,
                tag: if is_finish {
                    OverlayTag::Finish(step_seq)
                } else {
                    OverlayTag::Buy(step_seq)
                },
            });
        }
    }

    // Buy 1-life right after top core finishes (before ordinary parts & secondary spends!)
    if !life_bought && lives == 1 {
        if let Some((lp, lmax, lrect)) = life_offer {
            if !lmax && lp > 0 && sim_gold >= lp && life1_ev_per_k >= 2.5 {
                sim_gold = (sim_gold - lp).max(0);
                step_seq = step_seq.saturating_add(1);
                life_bought = true;
                boxes.push(OverlayBox {
                    rect: lrect,
                    kind: HighlightKind::PrimaryBuy,
                    is_antique: false,
                    cursed: false,
                    is_starred: false,
                    tag: OverlayTag::Buy(step_seq),
                });
            }
        }
    }

    // Buy high-EV Aghanim's Shard if offered and affordable
    for (oi, offer) in offers.iter().enumerate() {
        if handled_offers.contains(&oi) || offer.item_id != "item_aghanims_shard" {
            continue;
        }
        let shard_delta =
            db.arch_lto_delta(&board.hero_npc, &board.archetype_id, "item_aghanims_shard");
        let shard_min = if (offer.lto && offer.was_price > offer.price) || is_final_shop {
            1.5
        } else {
            2.0
        };
        if !has_shard
            && (offer.price <= 0 || sim_gold >= offer.price)
            && shard_delta.is_some_and(|pts| pts >= shard_min)
        {
            sim_gold = (sim_gold - offer.price.max(0)).max(0);
            step_seq = step_seq.saturating_add(1);
            handled_offers.insert(oi);
            boxes.push(OverlayBox {
                rect: offer.rect,
                kind: HighlightKind::PrimaryBuy,
                is_antique: false,
                cursed: false,
                is_starred: false,
                tag: OverlayTag::Buy(step_seq),
            });
        }
    }

    // ------------------------------------------------------------------------
    // Step 3A: Part Purchases (including Part-Induction `h: 0 -> 1` before Pin!)
    // ------------------------------------------------------------------------
    struct PartCand {
        item_id: String,
        parent_id: String,
        parent_prio: f32,
        price: i32,
        actual_premium: i32,
        cursed: bool,
        rect: NormRect,
        is_starred_aug: bool,
        is_overpriced_garbage: bool,
    }

    let mut part_cands: Vec<PartCand> = Vec::new();
    let profile = &board.core_skill_profile;

    for (ci, col) in columns.iter().enumerate() {
        if col_bought[ci] {
            continue;
        }
        let pref_refs: Vec<&str> = col_preferred_parents[ci].iter().map(|s| s.as_str()).collect();
        for part in &col.parts {
            if part.owned {
                continue;
            }
            let matched_parent =
                match match_shop_item_target(targets, db, &part.item_id, &bag_set, &pref_refs, true)
                {
                    Some(ShopTargetMatch::MissingPart { parent_id }) => Some(parent_id),
                    _ => None,
                };

            if let Some(parent_id) = matched_parent {
                if bought_items.contains(&parent_id) {
                    continue;
                }
                if part.price > 0 && part.price > sim_gold {
                    continue;
                }
                let base_cost = db.item(&part.item_id).map(|i| i.cost).unwrap_or(0);
                let mut is_starred_aug = false;
                let mut is_overpriced_garbage = false;
                let mut actual_premium = 0i32;

                if let Some(aug) = &part.aug {
                    let t_idx = (aug.tier as usize).clamp(1, 4);
                    actual_premium = if part.price > base_cost && base_cost > 0 {
                        part.price - base_cost
                    } else {
                        ITEM_AFFIX_GOLD_COST[t_idx]
                    };
                    is_starred_aug = is_augment_starred(db, &aug.affix_id, starred_augments)
                        && !aug.has_penalty;
                    if !is_starred_aug {
                        let gv = evaluate_augment_gold_value(
                            db,
                            &aug_ctx,
                            profile,
                            &aug.affix_id,
                            aug.tier,
                            aug.has_penalty,
                            actual_premium,
                        );
                        // Avoid paying high markup for an unstarred/bad/cursed affix on a required part
                        is_overpriced_garbage =
                            gv.is_overpriced_offbuild || aug.has_penalty || actual_premium >= 500;
                    }
                }

                let parent_prio = targets
                    .goal_priority
                    .get(&parent_id)
                    .copied()
                    .unwrap_or(1000.0);
                part_cands.push(PartCand {
                    item_id: part.item_id.clone(),
                    parent_id,
                    parent_prio,
                    price: part.price,
                    actual_premium,
                    cursed: part.cursed,
                    rect: part.rect,
                    is_starred_aug,
                    is_overpriced_garbage,
                });
            }
        }
    }

    for (oi, parent_id) in lto_missing_parts {
        let offer = &offers[oi];
        if offer.price > 0 && offer.price > sim_gold {
            continue;
        }
        let parent_prio = targets
            .goal_priority
            .get(&parent_id)
            .copied()
            .unwrap_or(1000.0);
        part_cands.push(PartCand {
            item_id: offer.item_id.clone(),
            parent_id,
            parent_prio,
            price: offer.price,
            actual_premium: 0,
            cursed: false,
            rect: offer.rect,
            is_starred_aug: false,
            is_overpriced_garbage: false,
        });
    }

    // Focus order: highest urgency target DESC, non-overpriced first, starred aug first, pricier part first
    part_cands.sort_by(|a, b| {
        b.parent_prio
            .total_cmp(&a.parent_prio)
            .then_with(|| a.parent_id.cmp(&b.parent_id))
            .then_with(|| a.is_overpriced_garbage.cmp(&b.is_overpriced_garbage))
            .then_with(|| b.is_starred_aug.cmp(&a.is_starred_aug))
            .then_with(|| b.price.cmp(&a.price))
            .then_with(|| a.item_id.cmp(&b.item_id))
    });

    let mut halted_by_target: Option<String> = None;
    for cand in part_cands {
        let (net_delta, merge_info) =
            part_closing_merge_delta(db, &bag_counts, targets, &cand.item_id);
        let exempt_cheap_close = cand.actual_premium <= 250
            && net_delta <= 0
            && sim_gold >= cand.price.saturating_add(500);
        if cand.is_overpriced_garbage && !exempt_cheap_close {
            // Silent avoidance: never recommend buying overpriced garbage-enchanted parts
            continue;
        }
        // Leave-1-Slot Guard: closing merges always pass; pure slot consumers need >= 2 free slots
        if net_delta > 0 && sim_free_slots < 2 {
            continue;
        }
        if halted_by_target
            .as_deref()
            .is_some_and(|h| h != cand.parent_id)
        {
            continue;
        }
        if cand.price > 0 && cand.price > sim_gold {
            if halted_by_target.is_none() {
                halted_by_target = Some(cand.parent_id.clone());
            }
            continue;
        }

        sim_gold = (sim_gold - cand.price.max(0)).max(0);
        sim_free_slots -= net_delta;
        if let Some((merged_id, consumed)) = merge_info {
            apply_consumed_to_bag(&mut bag_counts, &consumed, &merged_id);
        } else {
            *bag_counts.entry(cand.item_id.clone()).or_insert(0) += 1;
        }
        step_seq = step_seq.saturating_add(1);
        boxes.push(OverlayBox {
            rect: cand.rect,
            kind: HighlightKind::PrimaryBuy,
            is_antique: false,
            cursed: cand.cursed,
            is_starred: cand.is_starred_aug,
            tag: if net_delta <= 0 {
                OverlayTag::Finish(step_seq)
            } else {
                OverlayTag::Buy(step_seq)
            },
        });
    }

    // ------------------------------------------------------------------------
    // Step 3B: `keep` Next-Round Craft Reserve (Original-tool `keep` formula)
    // ------------------------------------------------------------------------
    let next_income = expected_round_income(eff_round);
    let top_unfinished = targets
        .goal_order
        .iter()
        .find(|id| !bought_items.contains(*id) && targets.finished.contains_key(*id));
    let keep_gold = if is_final_shop {
        0
    } else if let Some(top_id) = top_unfinished {
        let need = targets.remaining_gold.get(top_id).copied().unwrap_or(0);
        if need > 0 && need <= sim_gold + next_income {
            (need - next_income).clamp(0, sim_gold)
        } else {
            0
        }
    } else {
        0
    };
    let mut spendable_extra = (sim_gold - keep_gold).max(0);

    // ------------------------------------------------------------------------
    // Step 3C: Standalone Right-Column Augments & Non-LTO Souvenirs (Strictly Starred Pool Only!)
    // ------------------------------------------------------------------------
    let mut any_aug_offer_needed = false;
    let has_any_starred_aug_on_offer = offers.iter().enumerate().any(|(oi, o)| {
        !handled_offers.contains(&oi)
            && !o.lto
            && o.item_id != "item_aghanims_shard"
            && db.souvenir(&o.item_id).is_none()
            && is_augment_starred(db, &o.item_id, starred_augments)
            && !o.has_penalty
    });

    for (oi, offer) in offers.iter().enumerate() {
        if handled_offers.contains(&oi) {
            continue;
        }
        if let Some(souv) = db.souvenir(&offer.item_id) {
            let self_souv = board.archetype_id.strip_prefix("neutral:");
            if self_souv == Some(souv.short.as_str())
                || souvenirs.iter().any(|s| s == &souv.short || s == &souv.id)
            {
                continue;
            }
            let pts = db
                .arch_lto_delta(&board.hero_npc, &board.archetype_id, &offer.item_id)
                .unwrap_or_else(|| {
                    db.arch_souv_utility(&board.hero_npc, &board.archetype_id, &souv.short)
                });
            let threshold = if is_final_shop { 0.5 } else { 1.8 };
            if pts >= threshold && (offer.price <= 0 || spendable_extra >= offer.price) {
                sim_gold = (sim_gold - offer.price.max(0)).max(0);
                spendable_extra = (spendable_extra - offer.price.max(0)).max(0);
                step_seq = step_seq.saturating_add(1);
                boxes.push(OverlayBox {
                    rect: offer.rect,
                    kind: HighlightKind::PrimaryBuy,
                    is_antique: false,
                    cursed: false,
                    is_starred: false,
                    tag: OverlayTag::Buy(step_seq),
                });
            }
            continue;
        }

        // Standalone right-column augment: STRICTLY starred pool only!
        // (Zero `PASSIVE_CHARGE_SYNERGY_ITEMS` bypass! Only R13-R14 endgame overflow fallback
        // when zero starred augments are offered and player has abundant surplus gold.)
        let eval = evaluate_augment(
            db,
            &aug_ctx,
            &offer.item_id,
            offer.tier.clamp(1, 4),
            offer.has_penalty,
            offer.price.max(0),
            false,
            false,
        );
        let is_usable = !matches!(eval.placement, AugmentPlacement::Unusable(_));
        let is_starred_match = is_augment_starred(db, &offer.item_id, starred_augments);
        let endgame_surplus_fallback = eff_round >= 13
            && !has_any_starred_aug_on_offer
            && is_usable
            && !offer.has_penalty
            && eval.points >= 2.0
            && offer.price > 0
            && spendable_extra >= offer.price + 800;

        let allowed = (is_starred_match && is_usable && !offer.has_penalty) || endgame_surplus_fallback;
        if !allowed {
            continue;
        }

        // Price/tier ROI sanity guard (still honors starred augments cleanly unless absurdly overpriced early)
        let roi = eval.gold_value.total_gold / (offer.price.max(250) as f32);
        let passes_roi = is_starred_match || roi >= 1.10 || is_final_shop;
        if !passes_roi {
            continue;
        }

        any_aug_offer_needed = true;
        if offer.price <= 0 || spendable_extra >= offer.price {
            sim_gold = (sim_gold - offer.price.max(0)).max(0);
            spendable_extra = (spendable_extra - offer.price.max(0)).max(0);
            step_seq = step_seq.saturating_add(1);
            // Minimalist original-tool card: clean green `购买 N` (no socket comparison wall-of-text!)
            boxes.push(OverlayBox {
                rect: offer.rect,
                kind: HighlightKind::PrimaryBuy,
                is_antique: false,
                cursed: false,
                is_starred: is_starred_match,
                tag: OverlayTag::Buy(step_seq),
            });
        } else if !is_final_shop && offer.price > sim_gold && is_starred_match && offer.tier >= 3 {
            // Only suggest pinning right-column augment if unpinned (already-pinned stays 100% silent!)
            if aug_pinned != Some(true) {
                boxes.push(OverlayBox {
                    rect: offer.rect,
                    kind: HighlightKind::SuggestPin,
                    is_antique: false,
                    cursed: false,
                    is_starred: true,
                    tag: OverlayTag::Pin,
                });
            }
        }
    }

    // Buy 2-lives in R14+ final shop ONLY if surplus gold remains
    if !life_bought && lives == 2 && is_final_shop {
        if let Some((lp, lmax, lrect)) = life_offer {
            if !lmax && lp > 0 && sim_gold >= lp {
                sim_gold = (sim_gold - lp).max(0);
                step_seq = step_seq.saturating_add(1);
                boxes.push(OverlayBox {
                    rect: lrect,
                    kind: HighlightKind::PrimaryBuy,
                    is_antique: false,
                    cursed: false,
                    is_starred: false,
                    tag: OverlayTag::Buy(step_seq),
                });
            }
        }
    }

    // ------------------------------------------------------------------------
    // Step 3D: Closed-Form `B_pin > C_slot` Pin / Unpin Allocation (`r <= 13`)
    // ------------------------------------------------------------------------
    struct PinEval {
        col_idx: usize,
        is_antique: bool,
        currently_pinned: bool,
        b_pin: f32,
        t_wait: f32,
        rect: NormRect,
    }

    let mut pin_cands: Vec<PinEval> = Vec::new();
    let mut keep_pinned_cols: HashSet<usize> = HashSet::new();

    if !is_final_shop {
        for (ci, col) in columns.iter().enumerate() {
            if col_bought[ci] {
                continue;
            }
            let Some(m) = match_shop_item_target(targets, db, &col.item_id, &bag_set, &[], false)
            else {
                continue;
            };
            let (target_id, is_antique) = match m {
                ShopTargetMatch::Finished { item_id, is_antique } => (item_id, is_antique),
                ShopTargetMatch::Intermediate { parent_id, .. } => {
                    let is_ant = targets.finished.get(&parent_id).copied().unwrap_or(false);
                    (parent_id, is_ant)
                }
                _ => continue,
            };
            if bought_items.contains(&target_id) {
                continue;
            }
            // If zero-recipe non-antique already has all parts owned -> auto-crafts, never needs pin!
            let it_rec_cost = db.item(&col.item_id).map(|i| i.recipe_cost).unwrap_or(0);
            let need_gold = col.total_price.max(0);
            if it_rec_cost == 0 && !is_antique && need_gold == 0 {
                continue;
            }
            // Use `has_part_after_buys` (reflects part-induction `h: 0 -> 1` from Step 3A!)
            let has_part_after = has_any_part_of_item(db, &bag_counts, &col.item_id);
            let p50 = targets
                .item_p50_round
                .get(&target_id)
                .copied()
                .unwrap_or_else(|| item_p50_round(db, &board.hero_npc, &board.archetype_id, &target_id));
            let (b_pin, t_wait) = compute_pin_benefit_and_wait(
                db,
                &board.hero_npc,
                &board.archetype_id,
                starred_targets,
                &col.item_id,
                eff_round,
                need_gold,
                sim_gold,
                p50,
                has_part_after,
            );
            pin_cands.push(PinEval {
                col_idx: ci,
                is_antique,
                currently_pinned: col.pinned == Some(true),
                b_pin,
                t_wait,
                rect: col.header_rect,
            });
        }

        // Greedily allocate pin slots by highest net surplus (`B_pin - C_slot`), incrementing `m` each time
        let mut active_m = 0usize;
        let mut remaining = pin_cands;
        while !remaining.is_empty() && active_m < total_cols.saturating_sub(1) {
            let best_pos = remaining
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| {
                    let net_a = a.b_pin - compute_slot_cost(a.t_wait, active_m, total_cols, n_open_targets);
                    let net_b = b.b_pin - compute_slot_cost(b.t_wait, active_m, total_cols, n_open_targets);
                    net_a.total_cmp(&net_b)
                })
                .map(|(i, _)| i);
            let Some(pos) = best_pos else { break };
            let cand = remaining.remove(pos);
            let c_slot = compute_slot_cost(cand.t_wait, active_m, total_cols, n_open_targets);
            if cand.b_pin > c_slot {
                keep_pinned_cols.insert(cand.col_idx);
                active_m += 1;
                // Minimalist iron rule: ONLY emit `锁定` for unpinned columns; already-pinned stays 100% silent!
                if !cand.currently_pinned {
                    boxes.push(OverlayBox {
                        rect: cand.rect,
                        kind: HighlightKind::SuggestPin,
                        is_antique: cand.is_antique,
                        cursed: false,
                        is_starred: false,
                        tag: OverlayTag::Pin,
                    });
                }
            } else {
                break;
            }
        }
    }

    // Dynamic Unpin: any currently-pinned column NOT retained by `B_pin > C_slot` (or in R14+) -> `解锁`!
    for (ci, col) in columns.iter().enumerate() {
        if col.pinned == Some(true) && !col_bought[ci] && !keep_pinned_cols.contains(&ci) {
            boxes.push(OverlayBox {
                rect: col.header_rect,
                kind: HighlightKind::SuggestUnpin,
                is_antique: false,
                cursed: false,
                is_starred: false,
                tag: OverlayTag::Unpin,
            });
        }
    }
    if aug_pinned == Some(true) && !any_aug_offer_needed {
        if let Some(aug_rect) = first_aug_rect {
            boxes.push(OverlayBox {
                rect: aug_rect,
                kind: HighlightKind::SuggestUnpin,
                is_antique: false,
                cursed: false,
                is_starred: false,
                tag: OverlayTag::Unpin,
            });
        }
    }

    // ------------------------------------------------------------------------
    // Step 0 Finalize (0-life): Free-Reroll-First vs Immediate `购买 1` Buy Life
    // ------------------------------------------------------------------------
    let effective_pinned_cols = keep_pinned_cols.len();
    let free_cols = total_cols.saturating_sub(effective_pinned_cols);
    let has_other_buy = boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy);

    let mut zero_life_free_reroll_first = false;
    if let Some((_lp, lrect)) = zero_life_reserved {
        if !has_other_buy && reroll_is_free && gold >= tune::FREE_REROLL_KEEP && free_cols >= 1 {
            // Original-tool detail: free reroll does NOT wipe the life offer!
            // Show `刷新` first to inspect the free-rerolled shelf while keeping `life_price` frozen.
            zero_life_free_reroll_first = true;
        } else {
            // Insert Buy Life as `购买 1` and bump existing buy step numbers by +1 so survival is step #1!
            for b in &mut boxes {
                match &mut b.tag {
                    OverlayTag::Buy(n) => *n = n.saturating_add(1),
                    OverlayTag::Finish(n) => *n = n.saturating_add(1),
                    _ => {}
                }
            }
            boxes.insert(
                0,
                OverlayBox {
                    rect: lrect,
                    kind: HighlightKind::PrimaryBuy,
                    is_antique: false,
                    cursed: false,
                    is_starred: false,
                    tag: OverlayTag::Buy(1),
                },
            );
        }
    }

    // ------------------------------------------------------------------------
    // Step 4: Reroll Gating + Hide `刷新` While Any Unbought Item Remains
    // ------------------------------------------------------------------------
    let has_any_buy = boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy);
    let has_rollable = has_rollable_target_for_round(db, targets, eff_round);
    let reroll_tuple = reroll.map(|(c, f, _)| (c, f));
    let show_reroll_hint = if zero_life_free_reroll_first {
        unread == 0
    } else {
        should_prompt_reroll_with_pins(
            unread == 0,
            has_any_buy,
            no_starred_targets || !has_rollable,
            is_final_shop,
            eff_round,
            sim_gold,
            keep_gold,
            total_cols,
            effective_pinned_cols,
            reroll_tuple,
        )
    };
    let reroll_rect = reroll.map(|(_, _, r)| r);
    let reroll_tag = match reroll {
        Some((_, free, _)) if free > 0 => RerollTag::FreeReroll {
            free_left: free.clamp(0, u8::MAX as i32) as u8,
        },
        Some((0, _, _)) => RerollTag::FreeReroll { free_left: 1 },
        Some((cost, _, _)) => RerollTag::PaidReroll {
            cost,
            is_final_shop,
        },
        None => RerollTag::None,
    };

    let save_for_item_id = if unread == 0
        && !no_starred_targets
        && boxes.is_empty()
        && !show_reroll_hint
        && !is_final_shop
    {
        top_unfinished.cloned()
    } else {
        None
    };

    OverlayScene {
        shop_open: true,
        is_final_shop,
        no_starred_targets,
        stability: Some(if unread == 0 {
            StabilityState::Locked
        } else {
            StabilityState::Unstable
        }),
        show_scanning_dot: unread > 0,
        show_reroll_hint,
        reroll_rect,
        reroll_tag,
        save_for_item_id,
        boxes,
        hero_pick_grid: None,
        perk_tree: None,
        reward: None,
        socket_picker: None,
        skill_hint: None,
        hud_plus_buttons: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::data::Archetype;
    use crate::core::midway::recommend::build_recommendation_board_for_archetype;

    fn real_db() -> MidwayDb {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse")
    }

    #[test]
    fn official_valve_names_zero_synthetic_and_zero_pollution_gate() {
        let db = real_db();
        let forbidden = [
            "物品基础属性",
            "物品主动技能",
            "物品额外充能",
            "相邻增幅",
            "强化增幅",
        ];
        for af in &db.raw.affixes {
            for bad in forbidden {
                assert_ne!(
                    af.zh.trim(),
                    bad,
                    "Synthetic affix name `{bad}` still leaked on `{}`!",
                    af.id
                );
            }
        }
        assert_eq!(db.affix("item_stat_bonus").unwrap().zh, "属性和被动加成");
        assert_eq!(db.affix("item_active_bonus").unwrap().zh, "主动技能加成");
        assert_eq!(db.affix("item_extra_charge").unwrap().zh, "额外充能次数");
        assert_eq!(db.affix("support_adjacent").unwrap().zh, "相邻强化威力");
        assert_eq!(db.affix("support_all").unwrap().zh, "强化威力");

        // Item active / cooldown / is_toggle ground truth
        let ballista = db.item("item_dc_ballista").unwrap();
        assert!(!ballista.active && ballista.cooldown > 0.0 && !ballista.is_toggle);
        assert!(!ballista.is_legal_for_affix("item_active_bonus"));
        assert!(ballista.is_legal_for_affix("item_extra_charge"));

        let wind_waker = db.item("item_wind_waker").unwrap();
        assert!(wind_waker.active && wind_waker.cooldown > 0.0 && !wind_waker.is_toggle);
        assert!(wind_waker.is_legal_for_affix("item_active_bonus"));

        let armlet = db.item("item_armlet").unwrap();
        assert!(!armlet.active && armlet.is_toggle);
        assert!(!armlet.is_legal_for_affix("item_active_bonus"));

        // Zero Eldritch/EventNPC pollution in aug_stats & zero self souvenir in neutral souv_stats
        for na in &db.raw.neutral_archetypes {
            let self_short = na.id.strip_prefix("neutral:").unwrap_or("");
            assert!(
                !na.souv_stats.contains_key(self_short),
                "Neutral archetype {} still contains self souvenir `{}`",
                na.id,
                self_short
            );
            for k in na.aug_stats.keys() {
                assert!(
                    !k.starts_with("eldritch_") && !k.starts_with("event_npc_"),
                    "Polluted augment `{k}` found in {}",
                    na.id
                );
            }
        }
        for h in &db.raw.heroes {
            for a in &h.build_archetypes {
                for k in a.aug_stats.keys() {
                    assert!(
                        !k.starts_with("eldritch_") && !k.starts_with("event_npc_"),
                        "Polluted augment `{k}` found in {}.{}",
                        h.npc,
                        a.id
                    );
                }
            }
        }
    }

    #[test]
    fn step0_zero_lives_hard_reserves_life_gold_against_eul_craft() {
        // 1:1 reproduction of the 21:20 4K real incident:
        // R7, Timber 2,191g, 0 lives, life_offer=800g, EUL column=1,853g -> MUST buy life #1!
        let db = real_db();
        let hero = "npc_dota_hero_shredder";
        let arch = "neutral:deploy_turrets";
        let stars: HashSet<String> = [
            "item_wind_waker",
            "item_dc_spell_prism",
            "item_octarine_core",
            "item_ultimate_scepter",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let bag = vec!["item_void_stone".to_string()];
        let board = build_recommendation_board_for_archetype(
            &db, hero, Archetype::Magic, arch, &bag, &stars, &HashSet::new(), &HashMap::new(),
        );
        let shop_avail: HashSet<String> = ["item_cyclone", "item_point_booster"]
            .into_iter()
            .map(String::from)
            .collect();
        let targets = derive_active_targets_for_shop(&board, &db, &bag, &shop_avail, 7);
        let starred_vec: Vec<String> = stars.iter().cloned().collect();

        let life_rect = NormRect { x: 0.67, y: 0.69, w: 0.14, h: 0.10 };
        let eul_rect = NormRect { x: 0.50, y: 0.13, w: 0.14, h: 0.12 };
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            starred_targets: &starred_vec,
            starred_augments: &[],
            gold: 2191,
            round: 7,
            lives: 0,
            has_shard: false,
            has_scepter: false,
            souvenirs: &["deploy_turrets".to_string()],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![ShopPlanColumn {
                item_id: "item_cyclone".into(),
                total_price: 1853,
                pinned: Some(false),
                header_rect: eul_rect,
                parts: vec![],
            }],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: Some((800, false, life_rect)),
            reroll: Some((150, 0, NormRect { x: 0.48, y: 0.80, w: 0.10, h: 0.04 })),
            unread: 0,
            unread_elapsed_ms: 0,
        });

        let life_box = scene
            .boxes
            .iter()
            .find(|b| b.rect == life_rect)
            .expect("0 lives with 2191g MUST highlight 800g Buy Life");
        assert_eq!(life_box.kind, HighlightKind::PrimaryBuy);
        assert_eq!(life_box.tag, OverlayTag::Buy(1));
        assert!(
            !scene.boxes.iter().any(|b| b.rect == eul_rect && b.kind == HighlightKind::PrimaryBuy),
            "1853g EUL must NOT steal the 800g survival reserve (remaining spendable = 1391g)"
        );
        assert!(!scene.show_reroll_hint, "reroll MUST stay hidden while Buy Life is unbought");
    }

    #[test]
    fn step0_zero_lives_free_reroll_first_when_no_other_must_buys() {
        let db = real_db();
        let hero = "npc_dota_hero_shredder";
        let arch = "neutral:deploy_turrets";
        let stars: HashSet<String> = ["item_wind_waker"].into_iter().map(String::from).collect();
        let board = build_recommendation_board_for_archetype(
            &db, hero, Archetype::Magic, arch, &[], &stars, &HashSet::new(), &HashMap::new(),
        );
        let targets = derive_active_targets(&board, &db, 7);
        let starred_vec: Vec<String> = stars.iter().cloned().collect();
        let life_rect = NormRect { x: 0.67, y: 0.69, w: 0.14, h: 0.10 };
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &[],
            starred_targets: &starred_vec,
            starred_augments: &[],
            gold: 1200,
            round: 7,
            lives: 0,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: Some((800, false, life_rect)),
            reroll: Some((0, 2, NormRect { x: 0.48, y: 0.80, w: 0.10, h: 0.04 })),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene.show_reroll_hint,
            "0 lives with free reroll & no other shelf buys must show free reroll FIRST"
        );
        assert!(
            !scene.boxes.iter().any(|b| b.rect == life_rect),
            "life buy is deferred until after seeing the free-rerolled shelf"
        );
    }

    #[test]
    fn closed_form_pin_rejects_early_satanic_and_pins_rare_antique_and_silences_already_pinned() {
        let db = real_db();
        let hero = "npc_dota_hero_troll_warlord";
        let arch = db.default_build_archetype(hero).unwrap().id.clone();
        let stars: HashSet<String> = [
            "item_satanic",
            "item_dc_ballista",
            "item_greater_crit",
            "item_assault",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let board = build_recommendation_board_for_archetype(
            &db, hero, Archetype::Physical, &arch, &[], &stars, &HashSet::new(), &HashMap::new(),
        );
        let targets = derive_active_targets(&board, &db, 7);
        let starred_vec: Vec<String> = stars.iter().cloned().collect();

        let satanic_rect = NormRect { x: 0.19, y: 0.13, w: 0.14, h: 0.12 };
        let ballista_rect = NormRect { x: 0.35, y: 0.13, w: 0.14, h: 0.12 };
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &[],
            starred_targets: &starred_vec,
            starred_augments: &[],
            gold: 900,
            round: 7,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_satanic".into(),
                    total_price: 5050,
                    pinned: Some(false),
                    header_rect: satanic_rect,
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_dc_ballista".into(),
                    total_price: 6500,
                    pinned: Some(false),
                    header_rect: ballista_rect,
                    parts: vec![],
                },
            ],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });

        assert!(
            !scene.boxes.iter().any(|b| b.rect == satanic_rect),
            "R7 unaffordable zero-recipe high-rate Satanic must NOT be pinned: {:?}",
            scene.boxes
        );
        assert!(
            scene.boxes.iter().any(|b| b.rect == ballista_rect && b.kind == HighlightKind::SuggestPin),
            "R7 ultra-rare antique Ballista must satisfy B_pin > C_slot and emit SuggestPin: {:?}",
            scene.boxes
        );

        // When Ballista is ALREADY pinned -> 100% silent zero box zero label!
        let scene_already_pinned = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &[],
            starred_targets: &starred_vec,
            starred_augments: &[],
            gold: 900,
            round: 7,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![ShopPlanColumn {
                item_id: "item_dc_ballista".into(),
                total_price: 6500,
                pinned: Some(true),
                header_rect: ballista_rect,
                parts: vec![],
            }],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene_already_pinned.boxes.iter().any(|b| b.rect == ballista_rect),
            "Already-pinned valid antique column must be 100% silent zero box: {:?}",
            scene_already_pinned.boxes
        );
    }

    #[test]
    fn shop_augments_strictly_obey_starred_pool_zero_backdoor() {
        let db = real_db();
        let hero = "npc_dota_hero_troll_warlord";
        let arch = db.default_build_archetype(hero).unwrap().id.clone();
        let stars: HashSet<String> = ["item_dc_ballista"].into_iter().map(String::from).collect();
        let bag = vec!["item_dc_ballista".to_string()];
        let board = build_recommendation_board_for_archetype(
            &db, hero, Archetype::Physical, &arch, &bag, &stars, &HashSet::new(), &HashMap::new(),
        );
        let targets = derive_active_targets(&board, &db, 9);
        let starred_vec: Vec<String> = stars.iter().cloned().collect();
        let aug_rect = NormRect { x: 0.67, y: 0.25, w: 0.14, h: 0.12 };

        // Unstarred `item_extra_charge` must NOT bypass the starred pool!
        let scene_unstarred = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            starred_targets: &starred_vec,
            starred_augments: &[], // user explicitly unstarred everything
            gold: 2500,
            round: 9,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: "item_dark_carnival_affix_item_extra_charge".into(),
                price: 1200,
                was_price: 1200,
                lto: false,
                tier: 4,
                has_penalty: false,
                rect: aug_rect,
            }],
            aug_pinned: Some(false),
            first_aug_rect: Some(aug_rect),
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_unstarred.boxes.is_empty(),
            "Unstarred item_extra_charge MUST NOT be highlighted via backdoor: {:?}",
            scene_unstarred.boxes
        );

        // Starred `item_extra_charge` -> clean green `Buy(1)`!
        let scene_starred = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            starred_targets: &starred_vec,
            starred_augments: &["item_extra_charge".to_string()],
            gold: 2500,
            round: 9,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: "item_dark_carnival_affix_item_extra_charge".into(),
                price: 1200,
                was_price: 1200,
                lto: false,
                tier: 4,
                has_penalty: false,
                rect: aug_rect,
            }],
            aug_pinned: Some(false),
            first_aug_rect: Some(aug_rect),
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert_eq!(scene_starred.boxes.len(), 1);
        assert_eq!(scene_starred.boxes[0].kind, HighlightKind::PrimaryBuy);
        assert_eq!(scene_starred.boxes[0].tag, OverlayTag::Buy(1));
    }

    #[test]
    fn unaffordable_lto_is_silent_and_paid_reroll_respects_crowding_gate() {
        let db = real_db();
        let hero = "npc_dota_hero_lina";
        let arch = db.default_build_archetype(hero).unwrap().id.clone();
        let stars: HashSet<String> = ["item_wind_waker"].into_iter().map(String::from).collect();
        let board = build_recommendation_board_for_archetype(
            &db, hero, Archetype::Physical, &arch, &[], &stars, &HashSet::new(), &HashMap::new(),
        );
        let targets = derive_active_targets(&board, &db, 8);
        let starred_vec: Vec<String> = stars.iter().cloned().collect();
        let lto_rect = NormRect { x: 0.67, y: 0.48, w: 0.14, h: 0.10 };
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &[],
            starred_targets: &starred_vec,
            starred_augments: &[],
            gold: 1000,
            round: 8,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: "item_wind_waker".into(),
                price: 3500,
                was_price: 5000,
                lto: true,
                tier: 0,
                has_penalty: false,
                rect: lto_rect,
            }],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene.boxes.is_empty(),
            "Unaffordable LTO MUST be 100% silent zero box"
        );
        // Paid reroll hard-banned when 2 of 3 columns are pinned at R8 (`free_cols == 1`)
        assert!(!should_prompt_reroll_with_pins(
            true,
            false,
            false,
            false,
            8,
            2500,
            0,
            3,
            2,
            Some((150, 0)),
        ));
        // Paid reroll allowed when 3 free cols, 0 keep, 2500g, 150g cost (150 <= 2500 * 0.16 = 400)
        assert!(should_prompt_reroll_with_pins(
            true,
            false,
            false,
            false,
            8,
            2500,
            0,
            3,
            0,
            Some((150, 0)),
        ));
    }
}
