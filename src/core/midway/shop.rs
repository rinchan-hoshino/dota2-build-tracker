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
    collect_recipe_components, evaluate_augment, evaluate_augment_gold_value, is_augment_starred,
    is_passive_charge_synergy_item, shop_max_item_cost, AugmentCtx, AugmentPlacement,
    ITEM_AFFIX_GOLD_COST, TIER_POINTS,
};
use crate::core::midway::data::{is_eldritch_curse_affix_id, ItemCategory, KitTier, MidwayDb};
use crate::core::midway::mom::tune;
use crate::core::midway::mom_engine::{
    embedded_mom_data_zh, RewardOverlayState, SkillUpHint,
};
use crate::core::midway::pregame::{
    affix_marginal_tier_gain, host_remaining_survival_weight, HeroPickGridOverlay,
    PerkTreeOverlay, SocketPickerOverlay,
};
use crate::core::midway::recommend::RecommendationBoard;
use crate::core::midway::OwnAug;
use crate::core::model::MidwaySectionMode;
use std::collections::{HashMap, HashSet};

const SOCKET_TOOL_UPGRADE: &str = "item_dark_carnival_socket_tool_upgrade";
const SOCKET_TOOL_CLEANSE: &str = "item_dark_carnival_socket_tool_cleanse";
const SOCKET_TOOL_EXTRACT: &str = "item_dark_carnival_socket_tool_extract";
const SOCKET_TOOL_DUPLICATE: &str = "item_dark_carnival_socket_tool_duplicate";

#[inline]
fn is_lto_socket_tool(item_id: &str) -> bool {
    matches!(
        item_id,
        SOCKET_TOOL_UPGRADE | SOCKET_TOOL_CLEANSE | SOCKET_TOOL_EXTRACT | SOCKET_TOOL_DUPLICATE
    )
}

/// Single-source-of-truth reroll prompt gate.
/// Strictly enforces:
/// 1. Clean read (`unread == 0`), `!any_buy` (hide `刷新` while buys remain), and `!no_starred_targets`.
/// 2. Free reroll (`cost == 0 || free > 0`): `sim_gold >= 450` (250 in R14+ final shop) and `free_cols >= 1`.
/// 3. Paid reroll (`cost > 0`):
///    - Hard-banned if `free_cols <= 1 && round <= 12` (effective cost explodes `3x`).
///    - Uses surplus free gold `g_free = (sim_gold - keep_gold).max(0)` directly:
///      requires `g_free - cost >= 600` (300 in R14+) and `c_eff <= g_free * share`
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
        // Zero-cost free reroll keeps all pinned columns and can surface a core target to pin
        // even with < 450g! Only gate on >= 250g in R14+ final shop where pinning is disabled.
        if is_final_shop {
            return sim_gold >= 250;
        }
        return true;
    }
    // Paid reroll: deduct `keep_gold` first and evaluate purely on surplus `g_free`.
    if round <= 12 && free_cols <= 1 {
        return false;
    }
    let g_free = (sim_gold - keep_gold).max(0);
    let min_after = if is_final_shop { 300 } else { tune::REROLL_KEEP };
    if g_free - cost < min_after {
        return false;
    }
    let c_eff = (cost as f64) * (k as f64) / (free_cols as f64);
    let share = if round <= 12 {
        tune::REROLL_SHARE
    } else {
        tune::REROLL_SHARE * 2.0
    };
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

/// Minimalist 4-role visual language for Window 1 in-game shop overlay:
/// - `PrimaryBuy`: ONLY clickable smart-recommended purchases this turn get a crisp `#4ADE80` rounded frame + solid pill.
/// - `SuggestPin`: compact `#C4A1FF` lavender `锁定` pill.
/// - `SuggestUnpin`: compact `#FBBF24` amber `解锁` pill.
/// - `ExtraPin`: pure mechanical `★自选` reminder for user-pinned items/augments outside the active kit
///   (never hijacks `SharedBagLedger`, `sim_gold`, `auto_mode`, or `show_reroll_hint`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightKind {
    PrimaryBuy,
    SuggestPin,
    SuggestUnpin,
    /// Pure mechanical `★自选` reminder for user-pinned extra items/augments outside active kit.
    ExtraPin,
    /// Distinct amber warning highlight for a needed kit component carrying an overpriced off-build affix
    /// (`is_overpriced_offbuild`), never styled like a clean green `PrimaryBuy` and never silently swallowed.
    OverpricedPartWarn,
}

/// Minimalist action-only overlay tags.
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
    /// Pure mechanical `★自选` reminder for extra user-pinned item or augment.
    ExtraPin,
    /// Needed kit component carrying an overpriced off-build affix (`配件·废词条溢价`).
    PartOverpricedOffbuild,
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
    /// True when this shop column or part carries severe affix-pool pollution / net-loss warning.
    pub risk_warning: bool,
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
    /// whole shop has 0 buy & 0 pin actions, `keep_gold > 0`, and no top-level modal is active.
    pub save_for_item_id: Option<String>,
    /// Active 2-round visitor-custody item (Ditto / Shifty) shown as a quiet shop reminder banner.
    pub held_visitor_item_id: Option<String>,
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
    /// Unstarred shelf items automatically promoted because bag already holds >= 50% cost or >= 2 parts.
    pub sunk_closure_ids: HashSet<String>,
}

/// True only when the active recommendation board has no active kit and no fallback targets.
#[inline]
pub fn board_has_no_stars(board: &RecommendationBoard) -> bool {
    board.active_kit().is_none()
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

    fn from_counts(counts: &HashMap<String, usize>) -> Self {
        Self {
            counts: counts.clone(),
        }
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

/// Core shared target derivation from an explicit list of unfinished `(item_id, category)` targets.
/// Used identically by both `Kit` mode (`board.active_kit()`) and `Custom` mode (`pinned_extra_items`),
/// ensuring continuous `p50_round` timing urgency, exclusive `SharedBagLedger` part allocation, and
/// complete Step 0–4 planning for both modes.
fn derive_targets_from_raw_ids(
    board: &RecommendationBoard,
    db: &MidwayDb,
    bag: &[String],
    shop_available: Option<&HashSet<String>>,
    round: i32,
    raw_ids: Vec<(String, ItemCategory)>,
    allow_zero_star_fallback: bool,
) -> ActiveTargets {
    let mut out = ActiveTargets::default();
    let eff_round = round.clamp(1, 15);
    let has_active_targets = !allow_zero_star_fallback || !raw_ids.is_empty();
    if raw_ids.is_empty() && has_active_targets {
        return out;
    }

    let mut ledger = SharedBagLedger::from_bag(bag);
    let mut scored: Vec<(String, f32)> = Vec::with_capacity(raw_ids.len());

    if !raw_ids.is_empty() {
        let all_ids: Vec<String> = raw_ids.iter().map(|(id, _)| id.clone()).collect();
        out.item_tiers = db.compute_kit_tiers(&board.hero_npc, &board.archetype_id, &all_ids);

        // 1. Pre-compute `p50_round` & minimum unfinished `p50` for smooth early-opportunity discount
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

        // 2. Compute timing-adjusted urgency `U(I, r)` with smooth continuous early-buy opportunity-cost
        // discount (`phi * opp_disc`) so early transitions naturally outrank late items when `r < p25`,
        // without hard-banning `B_pin` or high-discount closures.
        let mut order_entries: Vec<(String, ItemCategory, f32, usize)> = raw_ids
            .into_iter()
            .enumerate()
            .map(|(sel_idx, (id, cat))| {
                let tier = out.item_tiers.get(&id).copied().unwrap_or(KitTier::T2);
                let d = db
                    .item_miss_drop(&board.hero_npc, &board.archetype_id, &all_ids, &id)
                    .clamp(-0.05, 0.35);
                let p50 = out.item_p50_round.get(&id).copied().unwrap_or(8);
                let phi = early_maturity_discount(p50, eff_round, min_p50);
                let opp_disc = if p50 > min_p50 {
                    db.early_opportunity_discount(&board.hero_npc, &board.archetype_id, &id, eff_round)
                } else {
                    1.0
                };
                let u = (tier_base(tier, eff_round) + 2400.0 * d) * (phi * opp_disc).clamp(0.25, 1.0);
                (id, cat, u, sel_idx)
            })
            .collect();
        order_entries.sort_by(|a, b| {
            b.2.total_cmp(&a.2)
                .then_with(|| a.3.cmp(&b.3))
                .then_with(|| a.0.cmp(&b.0))
        });

        // 3. Exclusive `SharedBagLedger`: resolve each target in descending `U(I, r)` order,
        // claiming owned shared parts so lower-priority targets never double-count them.
        for (item_id, cat, base_u, _) in order_entries {
            let cur_bag = ledger.to_bag_vec();
            let resolved = if let Some(shop_avail) = shop_available {
                crate::core::midway::recipe::resolve_craft_tree_for_shop_with_pref(
                    db,
                    &item_id,
                    &cur_bag,
                    None,
                    shop_avail,
                    crate::core::midway::recipe::BranchPreference {
                        hero_npc: &board.hero_npc,
                        arch_id: &board.archetype_id,
                    },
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
    }

    // 4. Bare zero-star fallback ONLY (`!has_active_targets`):
    // Strict invariant: whenever the player has an active kit or any starred targets
    // (`has_active_targets == true`), NEVER inject out-of-kit shelf items into `ActiveTargets`
    // and NEVER steal `SharedBagLedger`-claimed components (e.g. Mirana Scepter's Blade of Alacrity
    // hijacked into Dragon Lance!).
    if !has_active_targets {
        if let Some(shop_avail) = shop_available {
            fn count_owned_subnodes(node: &crate::core::midway::recipe::CraftNode) -> usize {
                if node.owned {
                    return 1;
                }
                node.children.iter().map(count_owned_subnodes).sum()
            }
            struct SunkCand {
                id: String,
                prio: f32,
                is_ant: bool,
                rem: i32,
                p50: i32,
                inter_ids: HashSet<String>,
                missing_ids: HashSet<String>,
            }
            let free_bag = ledger.to_bag_vec();
            let bag_set_local: HashSet<&str> = bag.iter().map(|s| s.as_str()).collect();
            let mut sunk_cands: Vec<SunkCand> = Vec::new();
            for cand_id in shop_avail {
                if out.finished.contains_key(cand_id) || bag_set_local.contains(cand_id.as_str()) {
                    continue;
                }
                let Some(it) = db.item(cand_id) else {
                    continue;
                };
                if it.recipes.is_empty()
                    || it.cost < 3500
                    || it.is_boots
                    || it.category == ItemCategory::Special
                    || !db.is_native_to_hero(cand_id, &board.hero_npc)
                {
                    continue;
                }
                if let Some(st) = db.arch_item_stat(&board.hero_npc, &board.archetype_id, cand_id) {
                    if st.miss_eff_n >= 15 && st.miss_drop < -0.05 {
                        continue;
                    }
                }
                let Some(craft) = crate::core::midway::recipe::resolve_craft_tree_for_shop_with_pref(
                    db,
                    cand_id,
                    &free_bag,
                    None,
                    shop_avail,
                    crate::core::midway::recipe::BranchPreference {
                        hero_npc: &board.hero_npc,
                        arch_id: &board.archetype_id,
                    },
                ) else {
                    continue;
                };
                if craft.completed {
                    continue;
                }
                let total = craft.total_cost.max(1);
                let rem = craft.remaining_gold_needed.max(0);
                let sunk_gold = (total - rem).max(0);
                let sunk_ratio = (sunk_gold as f32 / total as f32).clamp(0.0, 1.0);
                let owned_parts = count_owned_subnodes(&craft.root);
                if sunk_ratio >= 0.50 || owned_parts >= 2 {
                    let p50 = item_p50_round(db, &board.hero_npc, &board.archetype_id, cand_id);
                    let prio = 1850.0 + sunk_ratio * 1200.0 + (owned_parts.min(4) as f32) * 140.0;
                    sunk_cands.push(SunkCand {
                        id: cand_id.clone(),
                        prio,
                        is_ant: it.category == ItemCategory::Antique,
                        rem,
                        p50,
                        inter_ids: craft.intermediate_ids,
                        missing_ids: craft.missing_any_ids,
                    });
                }
            }
            sunk_cands.sort_by(|a, b| b.prio.total_cmp(&a.prio).then_with(|| a.id.cmp(&b.id)));
            for sc in sunk_cands {
                let SunkCand {
                    id: cand_id,
                    prio,
                    is_ant,
                    rem,
                    p50,
                    inter_ids,
                    missing_ids,
                } = sc;
                out.finished.insert(cand_id.clone(), is_ant);
                out.sunk_closure_ids.insert(cand_id.clone());
                out.remaining_gold.insert(cand_id.clone(), rem);
                out.item_p50_round.insert(cand_id.clone(), p50);
                out.goal_priority.insert(cand_id.clone(), prio);
                if rem <= 1600 {
                    out.almost_done_ids.insert(cand_id.clone());
                }
                for inter_id in inter_ids {
                    let entry = out.intermediate_finished.entry(inter_id).or_default();
                    if !entry.iter().any(|p| p == &cand_id) {
                        entry.push(cand_id.clone());
                    }
                }
                for part_id in missing_ids {
                    let entry = out.missing_parts.entry(part_id).or_default();
                    if !entry.iter().any(|p| p == &cand_id) {
                        entry.push(cand_id.clone());
                    }
                }
                scored.push((cand_id, prio));
            }
            scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        }
    }

    if let Some((top_id, _)) = scored.first() {
        out.primary_targets.insert(top_id.clone());
    }
    out.goal_order = scored.into_iter().map(|(id, _)| id).collect();
    out
}

/// Compute timing-aware `U(I, r)` urgency AND run exclusive `SharedBagLedger` part allocation.
/// 100% driven by the active selected 6-item kit (`board.active_kit()`); extra user-pinned items
/// NEVER enter `ActiveTargets` or claim `SharedBagLedger` components in Kit mode.
fn derive_targets_internal(
    board: &RecommendationBoard,
    db: &MidwayDb,
    bag: &[String],
    shop_available: Option<&HashSet<String>>,
    round: i32,
) -> ActiveTargets {
    let mut raw_ids: Vec<(String, ItemCategory)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    if let Some(active_kit) = board.active_kit() {
        for slot in &active_kit.slots {
            if !slot.craft.completed && seen.insert(slot.item_id.clone()) {
                raw_ids.push((slot.item_id.clone(), slot.category));
            }
        }
    } else {
        // Fallback only for synthetic boards with 0 baked kits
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
    }
    let allow_zero_star_fallback = board_has_no_stars(board);
    derive_targets_from_raw_ids(
        board,
        db,
        bag,
        shop_available,
        round,
        raw_ids,
        allow_zero_star_fallback,
    )
}

/// Derive `ActiveTargets` for `items_mode == Custom` strictly from the user's custom target list
/// (`custom_items`). When `custom_items` is empty, returns empty `ActiveTargets` (NEVER falls back
/// to preset `#1` or bare zero-star sunk-cost synthesis!).
pub fn derive_custom_targets_for_shop(
    board: &RecommendationBoard,
    db: &MidwayDb,
    custom_items: &[String],
    bag: &[String],
    shop_available: &HashSet<String>,
    round: i32,
) -> ActiveTargets {
    if custom_items.is_empty() {
        return ActiveTargets::default();
    }
    let bag_set: HashSet<&str> = bag
        .iter()
        .map(|s| db.item(s).map(|i| i.id.as_str()).unwrap_or(s.as_str()))
        .collect();
    let mut raw_ids: Vec<(String, ItemCategory)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for tid in custom_items {
        let Some(it) = db.item(tid) else { continue };
        if bag_set.contains(it.id.as_str()) {
            continue;
        }
        if seen.insert(it.id.clone()) {
            raw_ids.push((it.id.clone(), it.category));
        }
    }
    if raw_ids.is_empty() {
        return ActiveTargets::default();
    }
    derive_targets_from_raw_ids(
        board,
        db,
        bag,
        Some(shop_available),
        round,
        raw_ids,
        false,
    )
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
    /// Optional raw Eldritch penalty text (e.g. `攻击力: -10`, `商店物品价格: +2%`) for role-aware severity scoring.
    pub eldritch_text: Option<String>,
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
    /// Optional authoritative 9-slot carry inventory (`slot0..slot5` main bar + `slot6..slot8` backpack).
    /// Excludes stash (`stash0..5`) when counting carry slots; falls back to `bag.len().min(9)` when `None`.
    pub item_slots: Option<&'a [Option<String>; 9]>,
    /// Active kit target items driving smart recommendations.
    pub starred_targets: &'a [String],
    /// Extra user-pinned items outside the active kit (pure mechanical post-pass `★自选` scan).
    pub pinned_extra_items: &'a [String],
    /// Extra user-pinned augments (`affix_id` / `short` / `"skill:<id>"`) for pure mechanical post-pass `★自选` scan.
    /// NEVER disables automatic smart recommendations or mutates archetype skill profiles.
    pub starred_augments: &'a [String],
    pub gold: i32,
    pub round: i32,
    /// Active run difficulty (`1..=8`, defaults to Diff 6 Insanity when `<= 0`).
    pub diff: i32,
    /// Live shop price factor read from the shop (`shop.factor`, defaults to `1.0` when `<= 0.2`).
    pub shop_factor: f64,
    pub lives: usize,
    pub has_shard: bool,
    pub has_scepter: bool,
    pub souvenirs: &'a [String],
    pub used_sockets: &'a [(String, i32)],
    pub owned_skill_stacks: &'a [(String, u32)],
    /// Session-tracked socketed augments & confirmed Eldritch curses (`OwnAug`) for LTO socket-tool EV.
    pub owned_augs: &'a [OwnAug],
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

/// Conservative per-round gold income `Δg_round(r)` aligned with `midway-of-madness-cn/src/core/src/plan.rs:98`:
/// uses lower-quartile `mom.held(diff, r + 1, 1) - mom.held(diff, r, 1)` scaled by live `shop_factor`.
fn expected_round_income(round: i32, diff: i32, shop_factor: f64) -> i32 {
    let r = round.clamp(1, 13);
    let eff_diff = if diff > 0 { diff.clamp(1, 8) } else { 6 };
    let eff_factor = if shop_factor.is_finite() && shop_factor > 0.2 {
        shop_factor
    } else {
        1.0
    };
    let mom = embedded_mom_data_zh();
    let delta = (mom.held(eff_diff, r + 1, 1) - mom.held(eff_diff, r, 1)).max(500.0);
    (delta * eff_factor).round() as i32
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

/// Compute first-principles Markov pin option value `B_pin(I, r)` vs slot crowding cost `C_slot`:
/// - Incorporates Valve's `m_flAlreadySeenNotBoughtWeightMultiplier = 0.5` penalty when passing a column;
/// - Uses `gamma_col = 0.65` for zero-recipe non-antiques (avoiding the harsh 0.25 cliff);
/// - Continuous `p_delay` supporting `t_wait <= 2.0`;
/// - Core-grade `v_core` floor for user-starred & sunk-cost half-built closure targets.
#[allow(clippy::too_many_arguments)]
fn compute_pin_benefit_and_wait(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    starred_targets: &[String],
    timing_item_id: &str,
    value_target_id: &str,
    round: i32,
    diff: i32,
    shop_factor: f64,
    need_gold: i32,
    free_gold: i32,
    p50_round: i32,
    has_part_after_buys: bool,
    is_sunk_closure: bool,
) -> (f32, f32) {
    let r = round.clamp(1, 13);
    let delta_g = expected_round_income(r, diff, shop_factor).max(500) as f32;
    let gold_gap = (need_gold - free_gold).max(0) as f32;
    let gold_wait = (gold_gap / delta_g).ceil().max(1.0);
    let time_wait = (p50_round - 2 - r).max(0) as f32;
    let t_wait = gold_wait.max(time_wait).max(1.0);

    let it = db.item(timing_item_id);
    let recipe_cost = it.map(|i| i.recipe_cost).unwrap_or(0);
    let is_antique_timing = it.is_some_and(|i| i.category == ItemCategory::Antique);
    let gamma_col: f64 = if recipe_cost == 0 && !is_antique_timing { 0.65 } else { 1.0 };

    // Valve `.vdata`: passing on an already-seen column halves its subsequent roll weight (`0.5×`).
    const ALREADY_SEEN_NOT_BOUGHT_MULT: f64 = 0.5;
    let mom = embedded_mom_data_zh();
    let mut miss_prod = 1.0f64;
    for u in (r + 1)..=13 {
        let q = (mom.chance(hero_npc, timing_item_id, u, has_part_after_buys)
            * ALREADY_SEEN_NOT_BOUGHT_MULT)
            .clamp(0.0, 1.0);
        miss_prod *= (1.0 - q).clamp(0.0, 1.0);
    }
    let p_miss = (gamma_col * miss_prod) as f32;

    // Continuous delay probability up to `t_wait <= 2.0` (eliminates the R6 `t_wait == 2` zero cliff).
    let p_delay = if t_wait <= 2.0 && (is_sunk_closure || r + 2 >= p50_round - 1) {
        let q_next = (mom.chance(hero_npc, timing_item_id, (r + 1).min(13), has_part_after_buys)
            * ALREADY_SEEN_NOT_BOUGHT_MULT)
            .clamp(0.0, 1.0);
        ((1.0 - q_next) as f32) / t_wait.max(1.0)
    } else {
        0.0
    };

    let miss_drop = db
        .item_miss_drop(hero_npc, arch_id, starred_targets, value_target_id)
        .clamp(0.0, 0.35);
    let is_explicit_star = starred_targets.iter().any(|s| s == value_target_id);
    let is_antique_value = is_antique_timing
        || db
            .item(value_target_id)
            .is_some_and(|i| i.category == ItemCategory::Antique);
    let raw_v_core = 2.5 + miss_drop * 18.0 + if is_antique_value { 1.5 } else { 0.0 };
    let v_core_floor = if is_sunk_closure {
        4.2
    } else if is_explicit_star {
        3.8
    } else {
        2.5
    };
    let v_core = raw_v_core.max(v_core_floor).clamp(2.5, 8.0);
    let b_pin = v_core * (p_miss + 0.30 * p_delay);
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
    plan_shop_overlay_with_modes(input, MidwaySectionMode::Kit, MidwaySectionMode::Kit)
}

/// Pure data-driven gold EV (`1% WR = 500g`) for the 4 LTO consumable socket tools:
/// - `socket_tool_upgrade`: shares `AugmentUpgrade` 3×3 formula (`eb_lift_arch × delta_rel × w_surv × 500g`),
///   with cold-attach fallback to empirical `ScrollDealer:buy` ONLY when `owned_augs` has no tracked
///   positive affixes yet AND a permanent kit item in `bag` actually has occupied non-curse sockets.
/// - `socket_tool_cleanse`: strictly requires a confirmed `Eldritch` curse on a permanent Kit target/component
///   in `bag`; `ev_gold = |eldritch_delta| × 500g + permanent_socket_opportunity_gold`.
/// - `socket_tool_extract`: requires a disposable non-Kit transition item in `bag` holding a positive-lift
///   augment AND an open receiving socket on a permanent Kit item/component in `bag`.
/// - `socket_tool_duplicate`: max marginal 2nd-copy value `direct_gold × stack_decay` across owned
///   duplicable augments (respecting `max_effective_stacks`) when a permanent receiving socket exists.
#[allow(clippy::too_many_arguments)]
fn evaluate_lto_socket_tool_ev_gold(
    tool_id: &str,
    db: &MidwayDb,
    board: &RecommendationBoard,
    targets: &ActiveTargets,
    bag: &[String],
    starred_targets: &[String],
    used_sockets: &[(String, i32)],
    owned_augs: &[OwnAug],
    eff_round: i32,
) -> f32 {
    if bag.is_empty() {
        return 0.0;
    }

    let mut kit_items: HashSet<&str> = HashSet::new();
    for tid in starred_targets {
        let canon = db.item(tid).map(|i| i.id.as_str()).unwrap_or(tid.as_str());
        kit_items.insert(canon);
    }
    for tid in targets.finished.keys() {
        let canon = db.item(tid).map(|i| i.id.as_str()).unwrap_or(tid.as_str());
        kit_items.insert(canon);
    }
    let mut kit_components: HashSet<String> = HashSet::new();
    for tid in &kit_items {
        collect_recipe_components(db, tid, &mut kit_components);
    }
    let bag_canon: HashSet<&str> = bag
        .iter()
        .map(|id| db.item(id).map(|i| i.id.as_str()).unwrap_or(id.as_str()))
        .collect();
    let is_permanent_kit = |canon: &str| -> bool {
        kit_items.contains(canon) || kit_components.contains(canon)
    };
    let used_on = |canon: &str| -> i32 {
        let tracked_cnt = used_sockets
            .iter()
            .filter(|(k, _)| {
                db.item(k).map(|i| i.id.as_str()).unwrap_or(k.as_str()) == canon
            })
            .map(|(_, c)| *c)
            .sum::<i32>();
        let aug_cnt = owned_augs
            .iter()
            .filter(|a| {
                a.id != "item_dark_carnival_affix_eldritch_attached"
                    && a.on
                        .as_deref()
                        .map(|o| db.item(o).map(|i| i.id.as_str()).unwrap_or(o))
                        == Some(canon)
            })
            .count() as i32;
        tracked_cnt.max(aug_cnt).max(0)
    };
    let has_open_permanent_socket = || -> bool {
        bag_canon.iter().any(|&canon| {
            is_permanent_kit(canon)
                && db
                    .item(canon)
                    .is_some_and(|it| it.sockets > 0 && it.sockets - used_on(canon) > 0)
        })
    };

    match tool_id {
        SOCKET_TOOL_UPGRADE => {
            let mom = embedded_mom_data_zh();
            let mut has_tracked_positive = false;
            let mut best_ev_gold = 0.0f32;
            let bag_has_perm_socketed = bag_canon.iter().any(|&canon| {
                is_permanent_kit(canon) && db.item(canon).is_some_and(|it| it.sockets > 0)
            });

            for aug in owned_augs {
                if is_eldritch_curse_affix_id(&aug.id) {
                    continue;
                }
                has_tracked_positive = true;
                if !(1..=3).contains(&aug.tier) {
                    continue;
                }
                let w_surv = if let Some(host) = aug.on.as_deref() {
                    let canon = db.item(host).map(|i| i.id.as_str()).unwrap_or(host);
                    if !bag_canon.contains(canon) {
                        continue;
                    }
                    host_remaining_survival_weight(
                        db,
                        &board.hero_npc,
                        &board.archetype_id,
                        &kit_items,
                        &kit_components,
                        canon,
                        eff_round,
                    )
                } else if bag_has_perm_socketed {
                    1.0
                } else {
                    0.0
                };
                if w_surv <= 0.0 {
                    continue;
                }
                let delta_rel = affix_marginal_tier_gain(mom, &aug.id, aug.tier as u8);
                if delta_rel <= 0.0 {
                    continue;
                }
                let short = db
                    .affix(&aug.id)
                    .map(|a| a.short.as_str())
                    .unwrap_or_else(|| aug.id.trim_start_matches("item_dark_carnival_affix_"));
                let eb_lift = db.arch_aug_excess_utility(&board.hero_npc, &board.archetype_id, short);
                if eb_lift <= 0.0 {
                    continue;
                }
                best_ev_gold = best_ev_gold.max(eb_lift * delta_rel * w_surv * 500.0);
            }

            if !has_tracked_positive {
                // Cold-attach fallback when exact socketed affix IDs haven't been scanned yet:
                // require at least one permanent Kit item in bag with occupied non-curse sockets.
                let has_perm_occupied_non_curse = bag_canon.iter().any(|&canon| {
                    if !is_permanent_kit(canon) {
                        return false;
                    }
                    let pure_curses = owned_augs
                        .iter()
                        .filter(|a| {
                            is_eldritch_curse_affix_id(&a.id)
                                && a.id != "item_dark_carnival_affix_eldritch_attached"
                                && a.on
                                    .as_deref()
                                    .map(|o| db.item(o).map(|i| i.id.as_str()).unwrap_or(o))
                                    == Some(canon)
                        })
                        .count() as i32;
                    used_on(canon) > pure_curses
                });
                if has_perm_occupied_non_curse {
                    let sd = &mom.rewards["ScrollDealer"]["buy"];
                    let wr_delta = sd["h"][board.hero_npc.as_str()]
                        .as_f64()
                        .or_else(|| sd["v"].as_f64())
                        .unwrap_or(0.0) as f32;
                    if wr_delta > 0.0 {
                        // Scale by remaining-run horizon (`R1..R14`, keeping endgame boss rounds meaningful)
                        let stage_scale =
                            ((16 - eff_round).clamp(2, 14) as f32 / 14.0).clamp(0.45, 1.0);
                        best_ev_gold = wr_delta * 500.0 * stage_scale;
                    }
                }
            }
            best_ev_gold
        }
        SOCKET_TOOL_CLEANSE => {
            // Compute real mean |global_delta| across all baked Eldritch affixes (zero magic constant).
            let (eld_sum, eld_cnt) = db
                .raw
                .affixes
                .iter()
                .filter(|a| a.pool == "Eldritch" && a.global_delta.abs() > 0.0)
                .fold((0.0f32, 0usize), |(s, c), a| (s + a.global_delta.abs(), c + 1));
            let mean_eld_abs = if eld_cnt > 0 {
                eld_sum / eld_cnt as f32
            } else {
                0.0
            };

            let mut best_ev_gold = 0.0f32;
            for aug in owned_augs {
                if !is_eldritch_curse_affix_id(&aug.id) {
                    continue;
                }
                let Some(host) = aug.on.as_deref() else {
                    continue;
                };
                let canon = db.item(host).map(|i| i.id.as_str()).unwrap_or(host);
                if !bag_canon.contains(canon) || !is_permanent_kit(canon) {
                    continue;
                }
                let delta_abs = db
                    .affix(&aug.id)
                    .filter(|a| a.pool == "Eldritch" && a.global_delta.abs() > 0.0)
                    .map(|a| a.global_delta.abs())
                    .unwrap_or(mean_eld_abs);
                // 1-socket opportunity cost on permanent Kit host (75g base; +75g when all sockets full)
                let host_full = db
                    .item(canon)
                    .is_some_and(|it| it.sockets > 0 && used_on(canon) >= it.sockets);
                let socket_opp_gold = if host_full { 150.0 } else { 75.0 };
                best_ev_gold = best_ev_gold.max(delta_abs * 500.0 + socket_opp_gold);
            }
            best_ev_gold
        }
        SOCKET_TOOL_EXTRACT => {
            if !has_open_permanent_socket() {
                return 0.0;
            }
            let mut best_ev_gold = 0.0f32;
            for aug in owned_augs {
                if is_eldritch_curse_affix_id(&aug.id) {
                    continue;
                }
                let Some(host) = aug.on.as_deref() else {
                    continue;
                };
                let canon = db.item(host).map(|i| i.id.as_str()).unwrap_or(host);
                if !bag_canon.contains(canon) || is_permanent_kit(canon) {
                    continue;
                }
                let w_surv = host_remaining_survival_weight(
                    db,
                    &board.hero_npc,
                    &board.archetype_id,
                    &kit_items,
                    &kit_components,
                    canon,
                    eff_round,
                );
                if w_surv >= 0.5 {
                    continue;
                }
                let short = db
                    .affix(&aug.id)
                    .map(|a| a.short.as_str())
                    .unwrap_or_else(|| aug.id.trim_start_matches("item_dark_carnival_affix_"));
                let arch_delta = db.arch_aug_excess_utility(&board.hero_npc, &board.archetype_id, short);
                if arch_delta <= 0.0 {
                    continue;
                }
                let t_idx = aug.tier.clamp(1, 4);
                let direct_gold = arch_delta * 500.0 + TIER_POINTS[t_idx] * 180.0;
                best_ev_gold = best_ev_gold.max(direct_gold);
            }
            best_ev_gold
        }
        SOCKET_TOOL_DUPLICATE => {
            let has_future_target_socket = targets.finished.keys().any(|tid| {
                db.item(tid).is_some_and(|it| it.sockets > 0)
            });
            if !has_open_permanent_socket() && !has_future_target_socket {
                return 0.0;
            }
            let mut copy_counts: HashMap<&str, u32> = HashMap::new();
            for aug in owned_augs {
                if is_eldritch_curse_affix_id(&aug.id) {
                    continue;
                }
                let short = db
                    .affix(&aug.id)
                    .map(|a| a.short.as_str())
                    .unwrap_or_else(|| aug.id.trim_start_matches("item_dark_carnival_affix_"));
                *copy_counts.entry(short).or_insert(0) += 1;
            }

            let mut best_ev_gold = 0.0f32;
            for aug in owned_augs {
                if is_eldritch_curse_affix_id(&aug.id) {
                    continue;
                }
                if let Some(host) = aug.on.as_deref() {
                    let canon = db.item(host).map(|i| i.id.as_str()).unwrap_or(host);
                    if !bag_canon.contains(canon) {
                        continue;
                    }
                }
                let short = db
                    .affix(&aug.id)
                    .map(|a| a.short.as_str())
                    .unwrap_or_else(|| aug.id.trim_start_matches("item_dark_carnival_affix_"));
                let owned_copies = copy_counts.get(short).copied().unwrap_or(1);
                let max_stacks = db.affix_max_effective_stacks(short) as u32;
                if owned_copies >= max_stacks {
                    continue;
                }
                let arch_delta = db.arch_aug_excess_utility(&board.hero_npc, &board.archetype_id, short);
                if arch_delta <= 0.0 {
                    continue;
                }
                let t_idx = aug.tier.clamp(1, 4);
                let direct_gold = arch_delta * 500.0 + TIER_POINTS[t_idx] * 180.0;
                let stack_decay = db.affix_stack_decay(short);
                best_ev_gold = best_ev_gold.max(direct_gold * stack_decay);
            }
            best_ev_gold
        }
        _ => 0.0,
    }
}

/// Full dual-mode (`Kit | Custom`) shop decision engine:
/// - `items_mode == Kit`: smart `ActiveTargets` derived strictly from `board.active_kit()`, running the
///   full Step 0–4 engine (`SharedBagLedger` + `keep_gold` + `B_pin` + reroll gating + life/shard/LTO).
/// - `items_mode == Custom`: derives `ActiveTargets` strictly from `pinned_extra_items` and runs the EXACT
///   same unified Step 0–4 engine (when `pinned_extra_items` is empty, `ActiveTargets` is empty so preset `#1`
///   is NEVER bought, while life/shard/souvenirs/augments/socket tools still operate normally).
/// - `augments_mode == Kit`: enables overpriced off-build part warnings (`OverpricedPartWarn`), dynamic
///   owned-souvenir augment EV, LTO socket tools, and smart right-column augment recommendations.
/// - `augments_mode == Custom`: disables overpriced part warnings, souvenir augment EV, LTO socket tools,
///   and smart right-column augment recommendations; highlights ONLY user-selected `starred_augments` (`★自选`).
/// - In-game souvenir offers (LTO & non-LTO souvenirs) ALWAYS remain active in both modes.
pub fn plan_shop_overlay_with_modes(
    input: ShopPlanInput<'_>,
    items_mode: MidwaySectionMode,
    augments_mode: MidwaySectionMode,
) -> OverlayScene {
    let ShopPlanInput {
        db,
        board,
        targets,
        bag,
        item_slots,
        starred_targets,
        pinned_extra_items,
        starred_augments,
        gold,
        round,
        diff,
        shop_factor,
        lives,
        has_shard,
        has_scepter,
        souvenirs,
        used_sockets,
        owned_skill_stacks,
        owned_augs,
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
    let eff_diff = if diff > 0 { diff.clamp(1, 8) } else { 6 };
    let eff_factor = if shop_factor.is_finite() && shop_factor > 0.2 {
        shop_factor
    } else {
        1.0
    };
    let is_final_shop = eff_round >= 14;
    let bag_set: HashSet<&str> = bag.iter().map(|s| s.as_str()).collect();
    let mut bag_counts: HashMap<String, usize> = HashMap::new();
    for id in bag {
        *bag_counts.entry(id.clone()).or_insert(0) += 1;
    }

    // Unified ActiveTargets resolution: both `Kit` and `Custom` run the FULL Step 0–4 engine!
    let custom_targets_owned: ActiveTargets;
    let (targets, starred_targets, no_starred_targets) = if items_mode.is_custom() {
        let mut shop_avail: HashSet<String> = HashSet::new();
        for col in &columns {
            shop_avail.insert(col.item_id.clone());
            for part in &col.parts {
                if !part.owned {
                    shop_avail.insert(part.item_id.clone());
                }
            }
        }
        for offer in &offers {
            if offer.lto {
                shop_avail.insert(offer.item_id.clone());
            }
        }
        for craft in &crafts {
            shop_avail.insert(craft.item_id.clone());
        }
        custom_targets_owned = derive_custom_targets_for_shop(
            board,
            db,
            pinned_extra_items,
            bag,
            &shop_avail,
            eff_round,
        );
        (
            &custom_targets_owned,
            pinned_extra_items,
            pinned_extra_items.is_empty(),
        )
    } else {
        (targets, starred_targets, board_has_no_stars(board))
    };

    let total_cols = columns.len().max(3);
    let initial_pinned_cols = columns.iter().filter(|c| c.pinned == Some(true)).count();
    let reroll_is_free = reroll.is_some_and(|(cost, free, _)| free > 0 || cost == 0);

    let mut sim_gold = gold.max(0);
    let (_main_slots_used, initial_carry_slots_used): (usize, usize) = match item_slots {
        Some(slots) if slots.iter().any(|s| s.is_some()) || bag.is_empty() => (
            slots[..6].iter().filter(|s| s.is_some()).count(),
            slots.iter().filter(|s| s.is_some()).count(),
        ),
        _ => (bag.len().min(6), bag.len().min(9)),
    };
    let mut carry_slots_used: i32 = initial_carry_slots_used as i32;
    let mut sim_free_slots: i32 = (9 - carry_slots_used).clamp(0, 9);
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
        owned_augs,
        detailed_gears: None,
        item_slots: None,
        slot_visuals: None,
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
        .chain(crafts.iter().filter_map(|craft| {
            let m = match_shop_item_target(targets, db, &craft.item_id, &bag_set, &[], false)?;
            let parent_id = match &m {
                ShopTargetMatch::Finished { item_id, .. } => item_id.as_str(),
                ShopTargetMatch::Intermediate { parent_id, .. } => parent_id.as_str(),
                _ => return None,
            };
            if craft.price <= 0 || craft.price > sim_gold {
                return None;
            }
            let d = db
                .item_miss_drop(&board.hero_npc, &board.archetype_id, starred_targets, parent_id)
                .clamp(0.0, 0.35);
            let ev = 2.0 + d * 12.0;
            Some((craft.price, ev))
        }))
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
        // Evaluate LTO consumable socket tools (`upgrade` / `cleanse` / `extract` / `duplicate`)
        // using pure data-driven `1% WR = 500g` EV, gated against crowding out higher-EV core items.
        if is_lto_socket_tool(&offer.item_id) {
            handled_offers.insert(oi);
            if augments_mode.is_custom() {
                continue;
            }
            let ev_gold = evaluate_lto_socket_tool_ev_gold(
                &offer.item_id,
                db,
                board,
                targets,
                bag,
                starred_targets,
                used_sockets,
                owned_augs,
                eff_round,
            );
            let price_f = offer.price.max(0) as f32;
            let positive_ev = if offer.item_id == SOCKET_TOOL_CLEANSE {
                ev_gold > 0.0 && ev_gold >= price_f
            } else {
                ev_gold > price_f
            };
            if positive_ev {
                let net_ev_pts = (ev_gold - price_f) / 500.0;
                let collides = top_pinnable_col_cost_and_ev
                    .is_some_and(|(col_price, _)| sim_gold - offer.price.max(0) < col_price);
                let lto_wins = if let Some((_, v_col)) =
                    top_pinnable_col_cost_and_ev.filter(|_| collides)
                {
                    (net_ev_pts - one_round_pin_cost) > v_col * 0.85
                } else {
                    true
                };
                if lto_wins {
                    sim_gold = (sim_gold - offer.price.max(0)).max(0);
                    step_seq = step_seq.saturating_add(1);
                    boxes.push(OverlayBox {
                        rect: offer.rect,
                        kind: HighlightKind::PrimaryBuy,
                        is_antique: false,
                        cursed: false,
                        risk_warning: false,
                        is_starred: false,
                        tag: OverlayTag::Buy(step_seq),
                    });
                }
            }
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
                        risk_warning: false,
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
                        carry_slots_used = (carry_slots_used + net_delta).max(0);
                        apply_consumed_to_bag(&mut bag_counts, &consumed, &item_id);
                        step_seq = step_seq.saturating_add(1);
                        handled_offers.insert(oi);
                        boxes.push(OverlayBox {
                            rect: offer.rect,
                            kind: HighlightKind::PrimaryBuy,
                            is_antique,
                            cursed: false,
                            risk_warning: false,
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
                        carry_slots_used = (carry_slots_used + net_delta).max(0);
                        apply_consumed_to_bag(&mut bag_counts, &consumed, &item_id);
                        step_seq = step_seq.saturating_add(1);
                        handled_offers.insert(oi);
                        boxes.push(OverlayBox {
                            rect: offer.rect,
                            kind: HighlightKind::PrimaryBuy,
                            is_antique: false,
                            cursed: false,
                            risk_warning: false,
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
        rect: NormRect,
        prio: f32,
        is_craft_bar: bool,
    }

    // Pure archetype skill profile (extra pinned augments NEVER mutate CoreSkill weights).
    let pure_profile = db.classify_arch_skills(&board.hero_npc, &board.archetype_id);

    // Evaluate attached affix on a needed part:
    // - Returns `(tie_pts, is_overpriced_offbuild)`.
    // - When `augments_mode == Kit` and `gv.is_overpriced_offbuild == true`, the part is sorted AFTER clean/positive
    //   copies and rendered with a distinct amber `OverpricedPartWarn` (`配件·废词条溢价`) badge instead of green `PrimaryBuy`.
    // - When `augments_mode == Custom`, overpriced off-build avoidance is disabled (`is_overpriced_offbuild = false`).
    let has_passive_charge_carrier = bag
        .iter()
        .chain(starred_targets.iter())
        .any(|id| is_passive_charge_synergy_item(id));

    #[derive(Clone, Copy, Default)]
    struct PartAffixEval {
        tie_pts: f32,
        warn: bool,
        net_ev_gold: f32,
        is_god_roll_part: bool,
    }

    let eval_part_affix = |part: &ShopPlanPart| -> PartAffixEval {
        let base_cost = db.item(&part.item_id).map(|i| i.cost).unwrap_or(0);
        let socket_cost = if part.cursed { -0.15 } else { 0.0 };
        if let Some(aug) = &part.aug {
            let t_idx = (aug.tier as usize).clamp(1, 4);
            let actual_premium = if part.price > 0 && base_cost > 0 {
                (part.price - base_cost).max(0)
            } else {
                ITEM_AFFIX_GOLD_COST[t_idx]
            };
            let gv = evaluate_augment_gold_value(
                db,
                &aug_ctx,
                &pure_profile,
                &aug.affix_id,
                aug.tier,
                aug.has_penalty,
                actual_premium,
            );
            let short = db
                .affix(&aug.affix_id)
                .map(|a| a.short.as_str())
                .unwrap_or_else(|| aug.affix_id.trim_start_matches("item_dark_carnival_affix_"));
            let unmatched_charge_overpriced = short == "item_extra_charge"
                && !has_passive_charge_carrier
                && actual_premium > 0
                && gv.total_gold < actual_premium as f32;
            let warn = augments_mode.is_kit()
                && (gv.is_overpriced_offbuild || unmatched_charge_overpriced);
            let net_ev_gold = -gv.net_loss_gold;
            let is_god_roll_part = augments_mode.is_kit()
                && !warn
                && !gv.is_overpriced_offbuild
                && gv.is_core_part_boost
                && net_ev_gold >= 800.0;
            PartAffixEval {
                tie_pts: (gv.total_gold - actual_premium as f32) / 500.0 + socket_cost,
                warn,
                net_ev_gold,
                is_god_roll_part,
            }
        } else {
            PartAffixEval {
                tie_pts: socket_cost,
                warn: false,
                net_ev_gold: 0.0,
                is_god_roll_part: false,
            }
        }
    };

    // Precompute conservative next-round income + pinned next-round reserve for both pinned
    // target columns and pinned god-roll enchanted sub-part columns.
    let next_income = expected_round_income(eff_round, eff_diff, eff_factor);
    let mut pinned_god_roll_reserve: i32 = 0;
    let mut pinned_god_roll_cols: HashSet<usize> = HashSet::new();
    let mut pinned_god_roll_parents: HashSet<String> = HashSet::new();
    if !is_final_shop {
        let next_round_reach_pre = sim_gold + ((next_income as f32 * 1.35).round() as i32);
        for (ci, col) in columns.iter().enumerate() {
            if col_bought[ci] || col.pinned != Some(true) || !col_preferred_parents[ci].is_empty() {
                continue;
            }
            for part in &col.parts {
                if part.owned || part.price <= sim_gold || part.price > next_round_reach_pre {
                    continue;
                }
                let matched_parent = match match_shop_item_target(
                    targets,
                    db,
                    &part.item_id,
                    &bag_set,
                    &[],
                    true,
                ) {
                    Some(ShopTargetMatch::MissingPart { parent_id })
                    | Some(ShopTargetMatch::Intermediate { parent_id, .. }) => Some(parent_id),
                    _ => None,
                };
                let Some(parent_id) = matched_parent else {
                    continue;
                };
                if bought_items.contains(&parent_id) {
                    continue;
                }
                let affix_eval = eval_part_affix(part);
                if affix_eval.is_god_roll_part {
                    let reserve = (part.price - next_income).clamp(0, sim_gold);
                    if reserve > 0 {
                        pinned_god_roll_reserve = pinned_god_roll_reserve.max(reserve);
                        pinned_god_roll_cols.insert(ci);
                        pinned_god_roll_parents.insert(parent_id);
                    }
                }
            }
        }
    }

    // Continuous empirical sub-item/intermediate timing priority (zero hardcoded item names,
    // zero arbitrary step thresholds): when a sub-item `S` inside an unfinished kit item's craft
    // tree has its own baked Diff-5 `item_timings` (`p50_round`), compute `S`'s own continuous
    // timing urgency at `eff_round` so early-maturing sub-items (e.g. Treads, MoM, Crystalys,
    // Dragon Lance) naturally rise into priority on their real observed acquisition curve!
    let min_target_p50: i32 = targets
        .item_p50_round
        .values()
        .copied()
        .min()
        .unwrap_or(eff_round);
    let subitem_continuous_prio = |sub_id: &str, parent_id: &str, parent_prio: f32| -> f32 {
        let Some(sub_t) = db.arch_item_timing(&board.hero_npc, &board.archetype_id, sub_id) else {
            return parent_prio;
        };
        let sub_p50 = (sub_t.p50_round as i32).clamp(1, 14);
        let parent_p50 = targets
            .item_p50_round
            .get(parent_id)
            .copied()
            .unwrap_or(10);
        if sub_p50 >= parent_p50 {
            return parent_prio;
        }
        let tier = targets
            .item_tiers
            .get(parent_id)
            .copied()
            .unwrap_or(KitTier::T2);
        let base = match tier {
            KitTier::T0 => if eff_round <= 3 { 4000.0 } else { 2500.0 },
            KitTier::T1 => 3000.0,
            KitTier::T2 => 2000.0,
            KitTier::T3 => 1000.0,
        };
        let d = db
            .item_miss_drop(&board.hero_npc, &board.archetype_id, starred_targets, parent_id)
            .clamp(-0.05, 0.35);
        let phi_sub = early_maturity_discount(sub_p50, eff_round, min_target_p50.min(sub_p50));
        let u_sub = (base + 2400.0 * d) * phi_sub.clamp(0.25, 1.0);
        parent_prio.max(u_sub)
    };

    let mut step1_cands: Vec<Step1Cand> = Vec::new();
    for (ci, col) in columns.iter().enumerate() {
        match match_shop_item_target(targets, db, &col.item_id, &bag_set, &[], false) {
            Some(ShopTargetMatch::Finished { item_id, is_antique }) => {
                let prio = targets.goal_priority.get(&item_id).copied().unwrap_or(1000.0);
                step1_cands.push(Step1Cand {
                    source: Step1Source::Column(ci),
                    item_id,
                    is_antique,
                    price: col.total_price,
                    rect: col.header_rect,
                    prio,
                    is_craft_bar: false,
                });
            }
            Some(ShopTargetMatch::Intermediate { item_id, parent_id }) => {
                let parent_prio = targets
                    .goal_priority
                    .get(&parent_id)
                    .copied()
                    .unwrap_or(1000.0);
                let prio = subitem_continuous_prio(&item_id, &parent_id, parent_prio);
                step1_cands.push(Step1Cand {
                    source: Step1Source::Column(ci),
                    item_id,
                    is_antique: false,
                    price: col.total_price,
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
        // Smooth early-buy opportunity cost is already encoded in `goal_priority` (`phi * early_opportunity_discount`),
        // so earlier transitions naturally outrank late items when competing for gold without hard-banning
        // high-discount closures or `B_pin` locking.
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
                        risk_warning: false,
                        is_starred: false,
                        tag: OverlayTag::Buy(step_seq),
                    });
                }
            }
        }

        let (net_delta, consumed) = finish_net_slot_delta(db, &bag_counts, &cand.item_id);
        let can_afford = cand.price <= 0 || cand.price <= sim_gold;
        let slot_ok = sim_free_slots - net_delta >= 0;
        let blocked_by_pinned_god_roll = pinned_god_roll_reserve > 0
            && !pinned_god_roll_parents.contains(&cand.item_id)
            && sim_gold - cand.price.max(0) < pinned_god_roll_reserve;

        if can_afford && slot_ok && !blocked_by_pinned_god_roll {
            if let Step1Source::Column(ci) = cand.source {
                col_bought[ci] = true;
            }
            bought_items.insert(cand.item_id.clone());
            sim_gold = (sim_gold - cand.price.max(0)).max(0);
            sim_free_slots -= net_delta;
            carry_slots_used = (carry_slots_used + net_delta).max(0);
            apply_consumed_to_bag(&mut bag_counts, &consumed, &cand.item_id);
            step_seq = step_seq.saturating_add(1);

            let is_finish = cand.is_craft_bar || net_delta <= 0;
            boxes.push(OverlayBox {
                rect: cand.rect,
                kind: HighlightKind::PrimaryBuy,
                is_antique: cand.is_antique,
                cursed: false,
                risk_warning: false,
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
                    risk_warning: false,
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
                risk_warning: false,
                is_starred: false,
                tag: OverlayTag::Buy(step_seq),
            });
        }
    }

    // ------------------------------------------------------------------------
    // Step 3A: Part Purchases (including Part-Induction `h: 0 -> 1` before Pin!)
    // Needed active-kit components are NEVER rejected for carrying non-core or Eldritch affixes,
    // and can naturally use the last empty bag slot (`sim_free_slots - net_delta >= 0`).
    // ------------------------------------------------------------------------
    // Precompute conservative next-round income + pinned-target next-round craft reserve BEFORE Step 3A:
    // If a pinned target core column (or pinned god-roll sub-part column) cannot be bought this round
    // (`need_gold > sim_gold`) but is reachable next round (`need_gold <= sim_gold + round(next_income * 1.35)`),
    // reserve `need_gold - next_income` so buying unrelated loose parts never delays finishing the pinned pickup.
    let mut pinned_next_round_reserve: i32 = pinned_god_roll_reserve.min(sim_gold);
    let mut pinned_reserve_cols: HashSet<usize> = pinned_god_roll_cols;
    let mut pinned_reserve_parents: HashSet<String> = pinned_god_roll_parents;
    if !is_final_shop {
        let next_round_reach = sim_gold + ((next_income as f32 * 1.35).round() as i32);
        for (ci, col) in columns.iter().enumerate() {
            if col_bought[ci] || col.pinned != Some(true) || col_preferred_parents[ci].is_empty() {
                continue;
            }
            if col_preferred_parents[ci]
                .iter()
                .all(|p| bought_items.contains(p))
            {
                continue;
            }
            let need_gold = col.total_price.max(0);
            if need_gold > sim_gold && need_gold <= next_round_reach {
                let reserve = (need_gold - next_income).clamp(0, sim_gold);
                if reserve > 0 {
                    pinned_next_round_reserve = pinned_next_round_reserve.max(reserve);
                    pinned_reserve_cols.insert(ci);
                    pinned_reserve_parents.insert(col.item_id.clone());
                    for p in &col_preferred_parents[ci] {
                        pinned_reserve_parents.insert(p.clone());
                    }
                }
            }
        }
    }

    struct PartCand {
        item_id: String,
        parent_id: String,
        parent_prio: f32,
        price: i32,
        tie_pts: f32,
        net_ev_gold: f32,
        is_god_roll_part: bool,
        is_overpriced_offbuild: bool,
        source_col: Option<usize>,
        source_part_idx: Option<usize>,
        rect: NormRect,
    }

    let mut part_cands: Vec<PartCand> = Vec::new();
    let mut shelf_missing_part_parents: HashSet<String> = HashSet::new();
    let mut bought_col_parts: HashSet<(usize, usize)> = HashSet::new();

    for (ci, col) in columns.iter().enumerate() {
        if col_bought[ci] {
            continue;
        }
        let pref_refs: Vec<&str> = col_preferred_parents[ci].iter().map(|s| s.as_str()).collect();
        for (pi, part) in col.parts.iter().enumerate() {
            if part.owned {
                continue;
            }
            let matched_parent =
                match match_shop_item_target(targets, db, &part.item_id, &bag_set, &pref_refs, true)
                {
                    Some(ShopTargetMatch::MissingPart { parent_id })
                    | Some(ShopTargetMatch::Intermediate { parent_id, .. }) => Some(parent_id),
                    _ => None,
                };

            if let Some(parent_id) = matched_parent {
                if bought_items.contains(&parent_id) {
                    continue;
                }
                shelf_missing_part_parents.insert(parent_id.clone());
                if part.price > 0 && part.price > sim_gold {
                    continue;
                }
                let affix_eval = eval_part_affix(part);
                let raw_parent_prio = targets
                    .goal_priority
                    .get(&parent_id)
                    .copied()
                    .unwrap_or(1000.0);
                let parent_prio = subitem_continuous_prio(&part.item_id, &parent_id, raw_parent_prio);
                part_cands.push(PartCand {
                    item_id: part.item_id.clone(),
                    parent_id,
                    parent_prio,
                    price: part.price,
                    tie_pts: affix_eval.tie_pts,
                    net_ev_gold: affix_eval.net_ev_gold,
                    is_god_roll_part: affix_eval.is_god_roll_part,
                    is_overpriced_offbuild: affix_eval.warn,
                    source_col: Some(ci),
                    source_part_idx: Some(pi),
                    rect: part.rect,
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
            tie_pts: 0.0,
            net_ev_gold: 0.0,
            is_god_roll_part: false,
            is_overpriced_offbuild: false,
            source_col: None,
            source_part_idx: None,
            rect: offer.rect,
        });
    }

    // Focus order: god-roll core-affix parts strictly before plain/minor parts (ranked by net_ev_gold DESC,
    // then parent_prio DESC, tie_pts DESC), followed by ordinary parts sorted by urgency target DESC,
    // clean/positive copies strictly before overpriced off-build copies, better-affix/cleaner copy first.
    part_cands.sort_by(|a, b| {
        b.is_god_roll_part
            .cmp(&a.is_god_roll_part)
            .then_with(|| {
                if a.is_god_roll_part && b.is_god_roll_part {
                    b.net_ev_gold.total_cmp(&a.net_ev_gold)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .then_with(|| b.parent_prio.total_cmp(&a.parent_prio))
            .then_with(|| a.parent_id.cmp(&b.parent_id))
            .then_with(|| a.is_overpriced_offbuild.cmp(&b.is_overpriced_offbuild))
            .then_with(|| b.tie_pts.total_cmp(&a.tie_pts))
            .then_with(|| b.price.cmp(&a.price))
            .then_with(|| a.item_id.cmp(&b.item_id))
    });

    // Single-target focus (aligned with original `plan.rs:68-85`) + 9-slot carry ceiling & pinned reserve:
    // - Pure loose parts (`net_delta > 0`) may spill into backpack slots 7..9 up to the 9-slot carry cap
    //   (`carry_slots_used + net_delta <= 9 && sim_free_slots - net_delta >= 0`), excluding stash items.
    // - When a pinned target column is reachable next round (`pinned_next_round_reserve > 0`), unrelated
    //   pure loose parts must leave at least `pinned_next_round_reserve` gold unspent so the pinned core
    //   item finishes on schedule next round.
    // - God-roll core-affix parts bypass cross-parent `focused_part_parent` blocking and never overwrite
    //   `focused_part_parent` for subsequent ordinary loose parts.
    // - Once the highest-priority target on shelf has an ordinary part bought or unaffordable, lock focus onto
    //   that single target so the engine never sprawls loose parts across 3–5 unfinished items simultaneously.
    let mut focused_part_parent: Option<String> = None;
    for cand in part_cands {
        if !cand.is_god_roll_part
            && focused_part_parent
                .as_deref()
                .is_some_and(|f| f != cand.parent_id)
        {
            continue;
        }
        let (net_delta, merge_info) =
            part_closing_merge_delta(db, &bag_counts, targets, &cand.item_id);
        let is_pinned_col_part = cand
            .source_col
            .is_some_and(|ci| pinned_reserve_cols.contains(&ci))
            || pinned_reserve_parents.contains(&cand.parent_id);
        if net_delta > 0 {
            if carry_slots_used + net_delta > 9 || sim_free_slots - net_delta < 0 {
                continue;
            }
            if pinned_next_round_reserve > 0
                && !is_pinned_col_part
                && sim_gold - cand.price.max(0) < pinned_next_round_reserve
            {
                continue;
            }
        } else if sim_free_slots - net_delta < 0 {
            continue;
        }
        if cand.is_overpriced_offbuild {
            // Distinct amber warning badge (`配件·废词条溢价`) — never styled like a clean green `PrimaryBuy`,
            // never silently swallowed, and never steals gold/step_seq from clean kit purchases.
            boxes.push(OverlayBox {
                rect: cand.rect,
                kind: HighlightKind::OverpricedPartWarn,
                is_antique: false,
                cursed: false,
                risk_warning: true,
                is_starred: false,
                tag: OverlayTag::PartOverpricedOffbuild,
            });
            continue;
        }
        if cand.price > 0 && cand.price > sim_gold {
            if !cand.is_god_roll_part && focused_part_parent.is_none() {
                focused_part_parent = Some(cand.parent_id.clone());
            }
            continue;
        }

        if !cand.is_god_roll_part && focused_part_parent.is_none() {
            focused_part_parent = Some(cand.parent_id.clone());
        }
        sim_gold = (sim_gold - cand.price.max(0)).max(0);
        if is_pinned_col_part && pinned_next_round_reserve > 0 {
            pinned_next_round_reserve = (pinned_next_round_reserve - cand.price.max(0)).max(0);
        }
        sim_free_slots -= net_delta;
        carry_slots_used = (carry_slots_used + net_delta).max(0);
        if let Some((merged_id, consumed)) = merge_info {
            apply_consumed_to_bag(&mut bag_counts, &consumed, &merged_id);
        } else {
            *bag_counts.entry(cand.item_id.clone()).or_insert(0) += 1;
        }
        if let (Some(ci), Some(pi)) = (cand.source_col, cand.source_part_idx) {
            bought_col_parts.insert((ci, pi));
        }
        step_seq = step_seq.saturating_add(1);
        boxes.push(OverlayBox {
            rect: cand.rect,
            kind: HighlightKind::PrimaryBuy,
            is_antique: false,
            cursed: false,
            risk_warning: false,
            is_starred: false,
            tag: if net_delta <= 0 {
                OverlayTag::Finish(step_seq)
            } else {
                OverlayTag::Buy(step_seq)
            },
        });
    }

    // ------------------------------------------------------------------------
    // Step 3B: `keep` Next-Round Craft Reserve (Aligned with `plan.rs:73-99`)
    // Strictly scoped to an unfinished target ACTUALLY PRESENT on the current shelf
    // (pinned/on-shelf column or missing part on shelf), recomputed from post-buy `bag_counts`
    // scaled by live `eff_factor`. If target is NOT on shelf or `sim_gold >= need`, `keep_gold = 0`!
    // ------------------------------------------------------------------------
    let compute_shelf_later_and_keep =
        |kept_pins_filter: Option<&HashSet<usize>>, cur_gold: i32| -> (Option<String>, i32) {
            if is_final_shop {
                return (None, 0);
            }
            let mut post_ledger = SharedBagLedger::from_counts(&bag_counts);
            for id in &targets.goal_order {
                if bought_items.contains(id) || !targets.finished.contains_key(id) {
                    continue;
                }
                let cur_bag = post_ledger.to_bag_vec();
                let craft_opt = crate::core::midway::recipe::resolve_craft_tree(db, id, &cur_bag, None);
                post_ledger.claim_for_item(db, id);
                let Some(craft) = craft_opt else {
                    continue;
                };
                if craft.completed {
                    continue;
                }
                let col_on_shelf = columns.iter().enumerate().any(|(ci, col)| {
                    if col_bought[ci] {
                        return false;
                    }
                    let matches_id = col.item_id == *id
                        || targets
                            .intermediate_finished
                            .get(&col.item_id)
                            .is_some_and(|ps| ps.iter().any(|p| p == id));
                    if !matches_id {
                        return false;
                    }
                    match kept_pins_filter {
                        Some(kept) => kept.contains(&ci),
                        None => true,
                    }
                });
                let part_on_shelf = shelf_missing_part_parents.contains(id);
                let on_shelf = match kept_pins_filter {
                    // For post-Step-3D `final_keep_gold` and `save_for_item_id`, ONLY genuine kept/pinned
                    // target columns qualify — transient loose parts in unpinned columns vanish next round!
                    Some(_) => col_on_shelf,
                    None => col_on_shelf || part_on_shelf,
                };
                if !on_shelf {
                    continue;
                }
                let need = (craft.remaining_gold_needed.max(0) as f64 * eff_factor).round() as i32;
                if need > 0 && cur_gold < need {
                    let keep = (need - next_income).clamp(0, cur_gold);
                    return (Some(id.clone()), keep);
                }
                // Target is on shelf and already affordable (`cur_gold >= need`) -> keep = 0
                return (None, 0);
            }
            (None, 0)
        };
    let (_pre_later_target, keep_gold) = compute_shelf_later_and_keep(None, sim_gold);
    let mut spendable_extra = (sim_gold - keep_gold).max(0);

    // ------------------------------------------------------------------------
    // Step 3C: Standalone Right-Column Augments & Non-LTO Souvenirs
    // 100% kit & archetype-driven smart recommendation (NEVER disabled by `pinned_extra_augments`!).
    // Dynamically evaluates souvenir augments via `db.owned_souvenir_augment_ev` based on `souvenirs`.
    // ------------------------------------------------------------------------
    let mut any_aug_offer_needed = false;
    let owned_souv_aug_ev =
        db.owned_souvenir_augment_ev(&board.hero_npc, &board.archetype_id, souvenirs);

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
                    risk_warning: false,
                    is_starred: false,
                    tag: OverlayTag::Buy(step_seq),
                });
            }
            continue;
        }

        // When `augments_mode == Custom`, disable dynamic souvenir augment EV & smart standalone augment
        // recommendations (Step 5 handles pure `★自选` highlights for user-selected `starred_augments`).
        if augments_mode.is_custom() {
            continue;
        }

        // Dynamic Souvenir Augment roll offer (or specific `pool == "Souvenir"` affix):
        // Gate strictly on `db.owned_souvenir_augment_ev` so holding 0 augmentable souvenirs
        // (e.g. empty or only `monkeys_paw` / `riftshadow_crystal`) NEVER recommends it!
        let is_generic_souv_aug = offer.item_id == "souvenir_augment" || offer.item_id == "augment";
        if is_generic_souv_aug {
            let Some((mean_ev, max_ev, _cnt)) = owned_souv_aug_ev else {
                continue;
            };
            let souv_pts = mean_ev * 0.65 + max_ev * 0.35;
            if souv_pts >= 0.8 || (is_final_shop && souv_pts > 0.0) {
                any_aug_offer_needed = true;
                if offer.price <= 0 || spendable_extra >= offer.price {
                    sim_gold = (sim_gold - offer.price.max(0)).max(0);
                    spendable_extra = (spendable_extra - offer.price.max(0)).max(0);
                    step_seq = step_seq.saturating_add(1);
                    boxes.push(OverlayBox {
                        rect: offer.rect,
                        kind: HighlightKind::PrimaryBuy,
                        is_antique: false,
                        cursed: false,
                        risk_warning: false,
                        is_starred: false,
                        tag: OverlayTag::Buy(step_seq),
                    });
                }
            }
            continue;
        }

        let is_souvenir_affix = db
            .affix(&offer.item_id)
            .is_some_and(|af| af.pool == "Souvenir");
        if is_souvenir_affix && owned_souv_aug_ev.is_none() {
            continue;
        }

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
        let is_usable = !matches!(
            eval.placement,
            AugmentPlacement::Unusable(_) | AugmentPlacement::HoldAvoidPollution
        );
        if !is_usable {
            continue;
        }

        // Pure data-driven economic EV (zero arbitrary tier>=3 or CoreSkill-only walls!):
        // `total_gold = direct_gold (baseline-centered excess_delta * T_rel(tier) * stack_decay) + snowball_gold`.
        // Socketing a standalone scroll consumes both `offer.price` AND one scarce permanent socket
        // (`SOCKET_EXTRACT_COST = 500g` scaled by remaining free-socket scarcity; 0g at R13+).
        let price_f = offer.price.max(250) as f32;
        let socket_occ_cost = crate::core::midway::augment::permanent_socket_occ_cost(db, &aug_ctx);
        let net_ev_gold = eval.gold_value.total_gold - (price_f + socket_occ_cost);
        let souvenir_high_ev = is_souvenir_affix
            && net_ev_gold > 0.0
            && owned_souv_aug_ev.is_some_and(|(mean_ev, max_ev, _)| {
                eval.points >= 1.5 && (mean_ev >= 0.4 || max_ev >= 1.2)
            });
        let auto_high_value = eval.placement.is_passive_charge()
            || souvenir_high_ev
            || (net_ev_gold > 0.0 && eval.gold_value.direct_gold > 0.0);
        let endgame_surplus_fallback = eff_round >= 13
            && eval.gold_value.direct_gold > 0.0
            && offer.price > 0
            && spendable_extra >= offer.price + 800;

        if !(auto_high_value || endgame_surplus_fallback) {
            continue;
        }

        any_aug_offer_needed = true;
        let is_extra_pinned = is_augment_starred(db, &offer.item_id, starred_augments);
        if offer.price <= 0 || spendable_extra >= offer.price {
            sim_gold = (sim_gold - offer.price.max(0)).max(0);
            spendable_extra = (spendable_extra - offer.price.max(0)).max(0);
            step_seq = step_seq.saturating_add(1);
            boxes.push(OverlayBox {
                rect: offer.rect,
                kind: HighlightKind::PrimaryBuy,
                is_antique: false,
                cursed: false,
                risk_warning: false,
                is_starred: is_extra_pinned,
                tag: OverlayTag::Buy(step_seq),
            });
        } else if !is_final_shop
            && offer.price > sim_gold
            && (eval.placement.is_passive_charge() || net_ev_gold >= price_f * 0.5)
            && aug_pinned != Some(true)
        {
            boxes.push(OverlayBox {
                rect: offer.rect,
                kind: HighlightKind::SuggestPin,
                is_antique: false,
                cursed: false,
                risk_warning: false,
                is_starred: is_extra_pinned,
                tag: OverlayTag::Pin,
            });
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
                    risk_warning: false,
                    is_starred: false,
                    tag: OverlayTag::Buy(step_seq),
                });
            }
        }
    }

    // ------------------------------------------------------------------------
    // Step 3D: First-Principles Markov `B_pin > C_slot` Pin / Unpin + Idle-Shelf Pin Invariant
    // ------------------------------------------------------------------------
    struct PinEval {
        col_idx: usize,
        is_antique: bool,
        currently_pinned: bool,
        prio: f32,
        b_pin: f32,
        t_wait: f32,
        rect: NormRect,
        god_roll_part: Option<(String, i32)>,
    }

    let mut pin_cands: Vec<PinEval> = Vec::new();
    let mut keep_pinned_cols: HashSet<usize> = HashSet::new();
    let mut kept_god_roll_part_pins: HashMap<usize, (String, i32, f32)> = HashMap::new();
    let mut active_m = 0usize;
    let mut unpinned_leftover: Vec<PinEval> = Vec::new();

    if !is_final_shop {
        let post_bag_vec = SharedBagLedger::from_counts(&bag_counts).to_bag_vec();
        let pin_income = (expected_round_income(eff_round, eff_diff, eff_factor).max(500)) as f64;
        for (ci, col) in columns.iter().enumerate() {
            if col_bought[ci] {
                continue;
            }
            if let Some(m) = match_shop_item_target(targets, db, &col.item_id, &bag_set, &[], false)
            {
                let header_target = match m {
                    ShopTargetMatch::Finished { item_id, is_antique } => Some((item_id, is_antique)),
                    ShopTargetMatch::Intermediate { parent_id, .. } => {
                        let is_ant = targets.finished.get(&parent_id).copied().unwrap_or(false);
                        Some((parent_id, is_ant))
                    }
                    _ => None,
                };
                if let Some((target_id, is_antique)) = header_target {
                    if !bought_items.contains(&target_id) {
                        let it_rec_cost = db.item(&col.item_id).map(|i| i.recipe_cost).unwrap_or(0);
                        let need_gold = col.total_price.max(0);
                        if !(it_rec_cost == 0 && !is_antique && need_gold == 0) {
                            let has_part_after = has_any_part_of_item(db, &bag_counts, &col.item_id);
                            let p50 = if let Some(sub_t) = db
                                .arch_item_timing(&board.hero_npc, &board.archetype_id, &col.item_id)
                                .filter(|t| t.p50_round > 0)
                            {
                                sub_t.p50_round as i32
                            } else {
                                let parent_p50 = targets
                                    .item_p50_round
                                    .get(&target_id)
                                    .copied()
                                    .unwrap_or_else(|| {
                                        item_p50_round(
                                            db,
                                            &board.hero_npc,
                                            &board.archetype_id,
                                            &target_id,
                                        )
                                    });
                                if col.item_id != target_id {
                                    (parent_p50 - 3).max(2)
                                } else {
                                    parent_p50
                                }
                            };
                            let is_sunk_closure = targets.sunk_closure_ids.contains(&target_id);
                            let prio = targets
                                .goal_priority
                                .get(&target_id)
                                .copied()
                                .unwrap_or(1000.0);
                            let (b_pin, t_wait) = compute_pin_benefit_and_wait(
                                db,
                                &board.hero_npc,
                                &board.archetype_id,
                                starred_targets,
                                &col.item_id,
                                &target_id,
                                eff_round,
                                eff_diff,
                                eff_factor,
                                need_gold,
                                sim_gold,
                                p50,
                                has_part_after,
                                is_sunk_closure,
                            );
                            pin_cands.push(PinEval {
                                col_idx: ci,
                                is_antique,
                                currently_pinned: col.pinned == Some(true),
                                prio,
                                b_pin,
                                t_wait,
                                rect: col.header_rect,
                                god_roll_part: None,
                            });
                        }
                    }
                }
            }

            // Scan column sub-parts for unaffordable high-EV core-affix parts (`is_god_roll_part`)
            // still missing after Step 3A simulated buys, reachable within 1-2 rounds (`gold_wait <= 2.0`).
            let pref_refs: Vec<&str> = col_preferred_parents[ci].iter().map(|s| s.as_str()).collect();
            let mut best_part_pin: Option<PinEval> = None;
            for (pi, part) in col.parts.iter().enumerate() {
                if part.owned || bought_col_parts.contains(&(ci, pi)) {
                    continue;
                }
                if part.price <= 0 || part.price <= sim_gold {
                    continue;
                }
                let matched_parent = match match_shop_item_target(
                    targets,
                    db,
                    &part.item_id,
                    &bag_set,
                    &pref_refs,
                    true,
                ) {
                    Some(ShopTargetMatch::MissingPart { parent_id })
                    | Some(ShopTargetMatch::Intermediate { parent_id, .. }) => Some(parent_id),
                    _ => None,
                };
                let Some(parent_id) = matched_parent else {
                    continue;
                };
                if bought_items.contains(&parent_id) {
                    continue;
                }
                if let Some(craft) =
                    crate::core::midway::recipe::resolve_craft_tree(db, &parent_id, &post_bag_vec, None)
                {
                    if craft.completed || !craft.missing_any_ids.contains(&part.item_id) {
                        continue;
                    }
                }
                let affix_eval = eval_part_affix(part);
                if !affix_eval.is_god_roll_part {
                    continue;
                }
                let gold_wait = ((part.price - sim_gold) as f64 / pin_income).ceil().max(1.0) as f32;
                if gold_wait > 2.0 {
                    continue;
                }
                let b_pin = (affix_eval.net_ev_gold / 500.0) * 0.85;
                let prio = targets
                    .goal_priority
                    .get(&parent_id)
                    .copied()
                    .unwrap_or(1000.0);
                if best_part_pin.as_ref().is_none_or(|cur| b_pin > cur.b_pin) {
                    best_part_pin = Some(PinEval {
                        col_idx: ci,
                        is_antique: false,
                        currently_pinned: col.pinned == Some(true),
                        prio,
                        b_pin,
                        t_wait: gold_wait,
                        rect: col.header_rect,
                        god_roll_part: Some((part.item_id.clone(), part.price)),
                    });
                }
            }
            if let Some(part_cand) = best_part_pin {
                pin_cands.push(part_cand);
            }
        }

        let mut remaining = pin_cands;
        while !remaining.is_empty() && active_m < total_cols.saturating_sub(1) {
            let best_pos = remaining
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| {
                    let net_a =
                        a.b_pin - compute_slot_cost(a.t_wait, active_m, total_cols, n_open_targets);
                    let net_b =
                        b.b_pin - compute_slot_cost(b.t_wait, active_m, total_cols, n_open_targets);
                    net_a.total_cmp(&net_b)
                })
                .map(|(i, _)| i);
            let Some(pos) = best_pos else { break };
            let cand = remaining.remove(pos);
            if keep_pinned_cols.contains(&cand.col_idx) {
                continue;
            }
            let c_slot = compute_slot_cost(cand.t_wait, active_m, total_cols, n_open_targets);
            if cand.b_pin > c_slot {
                keep_pinned_cols.insert(cand.col_idx);
                if let Some((part_id, part_price)) = cand.god_roll_part {
                    kept_god_roll_part_pins.insert(cand.col_idx, (part_id, part_price, cand.prio));
                }
                active_m += 1;
                if !cand.currently_pinned {
                    boxes.push(OverlayBox {
                        rect: cand.rect,
                        kind: HighlightKind::SuggestPin,
                        is_antique: cand.is_antique,
                        cursed: false,
                        risk_warning: false,
                        is_starred: false,
                        tag: OverlayTag::Pin,
                    });
                }
            } else {
                unpinned_leftover.push(cand);
                unpinned_leftover.extend(remaining);
                break;
            }
        }
    }

    // Idle-Shelf Pin Invariant:
    // Whenever this turn has 0 buy actions and will NOT reroll, if any active-kit target,
    // prerequisite intermediate, or sunk-cost half-built closure target sits on the shelf with
    // `t_wait <= 2.0`, ALWAYS emit `Pin` for the highest-priority one (keeping >= 1 free rolling slot)!
    // Flash god-roll sub-part pins strictly require `B_pin > C_slot` and are excluded from Idle-Shelf fallback.
    if !is_final_shop && active_m < total_cols.saturating_sub(1) && !unpinned_leftover.is_empty() {
        let has_buy_now = boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy);
        let has_rollable_pre = has_rollable_target_for_round(db, targets, eff_round);
        let reroll_tuple_pre = reroll.map(|(c, f, _)| (c, f));
        let would_reroll = should_prompt_reroll_with_pins(
            unread == 0,
            has_buy_now,
            no_starred_targets || !has_rollable_pre,
            is_final_shop,
            eff_round,
            sim_gold,
            keep_gold,
            total_cols,
            keep_pinned_cols.len(),
            reroll_tuple_pre,
        );
        if !has_buy_now && !would_reroll {
            if let Some(best_idle) = unpinned_leftover
                .into_iter()
                .filter(|c| {
                    c.god_roll_part.is_none()
                        && c.t_wait <= 2.0
                        && !keep_pinned_cols.contains(&c.col_idx)
                })
                .max_by(|a, b| {
                    a.prio
                        .total_cmp(&b.prio)
                        .then_with(|| a.b_pin.total_cmp(&b.b_pin))
                        .then_with(|| b.col_idx.cmp(&a.col_idx))
                })
            {
                keep_pinned_cols.insert(best_idle.col_idx);
                if !best_idle.currently_pinned {
                    boxes.push(OverlayBox {
                        rect: best_idle.rect,
                        kind: HighlightKind::SuggestPin,
                        is_antique: best_idle.is_antique,
                        cursed: false,
                        risk_warning: false,
                        is_starred: false,
                        tag: OverlayTag::Pin,
                    });
                }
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
                risk_warning: false,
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
                risk_warning: false,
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
            zero_life_free_reroll_first = true;
        } else {
            for b in &mut boxes {
                match &mut b.tag {
                    OverlayTag::Buy(n) if *n > 0 => *n = n.saturating_add(1),
                    OverlayTag::Finish(n) if *n > 0 => *n = n.saturating_add(1),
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
                    risk_warning: false,
                    is_starred: false,
                    tag: OverlayTag::Buy(1),
                },
            );
        }
    }

    // ------------------------------------------------------------------------
    // Step 4: Reroll Gating + Hide `刷新` While Any Unbought Item Remains
    // Re-evaluate `keep_gold` against actually-kept/pinned columns after Step 3D so any
    // unpinned/unkept column never holds back surplus rerolls or emits false `攒钱合`.
    // ------------------------------------------------------------------------
    let (mut later_target_id, mut final_keep_gold) =
        compute_shelf_later_and_keep(Some(&keep_pinned_cols), sim_gold);
    if !is_final_shop && !kept_god_roll_part_pins.is_empty() {
        let mut best_part_save: Option<(&str, i32, f32)> = None;
        for (part_id, part_price, prio) in kept_god_roll_part_pins.values() {
            if *part_price > 0 && sim_gold < *part_price {
                let part_keep = (*part_price - next_income).clamp(0, sim_gold);
                let replace = best_part_save.is_none_or(|(_, cur_keep, cur_prio)| {
                    part_keep > cur_keep || (part_keep == cur_keep && *prio > cur_prio)
                });
                if replace {
                    best_part_save = Some((part_id.as_str(), part_keep, *prio));
                }
            }
        }
        if let Some((part_id, part_keep, _)) = best_part_save {
            if part_keep > final_keep_gold || (later_target_id.is_none() && part_keep > 0) {
                final_keep_gold = final_keep_gold.max(part_keep);
                later_target_id = Some(part_id.to_string());
            }
        }
    }
    let has_any_buy = boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy);
    let has_any_action = boxes
        .iter()
        .any(|b| matches!(b.kind, HighlightKind::PrimaryBuy | HighlightKind::SuggestPin));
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
            final_keep_gold,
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

    // Only show `攒钱合 XXX` when a target is actually on-shelf/pinned, unaffordable this turn
    // (`final_keep_gold > 0`), 0 buy/pin actions exist, surplus `g_free` cannot afford reroll
    // (`!show_reroll_hint`), and not final shop!
    let save_for_item_id = if unread == 0
        && !no_starred_targets
        && !has_any_action
        && !show_reroll_hint
        && !is_final_shop
        && final_keep_gold > 0
    {
        later_target_id
    } else {
        None
    };

    // ------------------------------------------------------------------------
    // Step 5: Independent Post-Pass Mechanical `★自选` Scan (`pinned_extra_augments`)
    // Strictly orthogonal: runs AFTER smart kit planning & reroll gating so user augment pins NEVER
    // hijack `SharedBagLedger`, `sim_gold`, `keep_gold`, `B_pin`, or `show_reroll_hint`.
    // Equipment items are strictly separated by `items_mode` (`Kit` vs `Custom` unified ActiveTargets)
    // and NEVER mixed into Step 5 in `Kit` mode.
    // ------------------------------------------------------------------------
    if !starred_augments.is_empty() {
        let rect_eq = |a: NormRect, b: NormRect| -> bool {
            (a.x - b.x).abs() < 1e-4
                && (a.y - b.y).abs() < 1e-4
                && (a.w - b.w).abs() < 1e-4
                && (a.h - b.h).abs() < 1e-4
        };
        let mut emit_extra_pin = |rect: NormRect, is_antique: bool| {
            if let Some(existing) = boxes.iter_mut().find(|b| rect_eq(b.rect, rect)) {
                existing.is_starred = true;
            } else {
                boxes.push(OverlayBox {
                    rect,
                    kind: HighlightKind::ExtraPin,
                    is_antique,
                    cursed: false,
                    risk_warning: false,
                    is_starred: true,
                    tag: OverlayTag::ExtraPin,
                });
            }
        };

        for offer in &offers {
            if !offer.lto
                && offer.item_id != "item_aghanims_shard"
                && db.souvenir(&offer.item_id).is_none()
                && is_augment_starred(db, &offer.item_id, starred_augments)
            {
                emit_extra_pin(offer.rect, false);
            }
        }
        for col in &columns {
            for part in &col.parts {
                if !part.owned {
                    if let Some(ref aug) = part.aug {
                        if is_augment_starred(db, &aug.affix_id, starred_augments) {
                            emit_extra_pin(part.aug_rect.unwrap_or(part.rect), false);
                        }
                    }
                }
            }
        }
    }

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
        held_visitor_item_id: None,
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
            item_slots: None,
            starred_targets: &starred_vec,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 2191,
            round: 7,
            diff: 6,
            shop_factor: 1.0,
            lives: 0,
            has_shard: false,
            has_scepter: false,
            souvenirs: &["deploy_turrets".to_string()],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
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
            item_slots: None,
            starred_targets: &starred_vec,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1200,
            round: 7,
            diff: 6,
            shop_factor: 1.0,
            lives: 0,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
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
        let mut board = build_recommendation_board_for_archetype(
            &db, hero, Archetype::Physical, &arch, &[], &stars, &HashSet::new(), &HashMap::new(),
        );
        board.kits.clear();
        let targets = derive_active_targets(&board, &db, 7);
        let starred_vec: Vec<String> = stars.iter().cloned().collect();

        let satanic_rect = NormRect { x: 0.19, y: 0.13, w: 0.14, h: 0.12 };
        let ballista_rect = NormRect { x: 0.35, y: 0.13, w: 0.14, h: 0.12 };
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &[],
            item_slots: None,
            starred_targets: &starred_vec,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 900,
            round: 7,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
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
            scene.boxes.iter().any(|b| b.rect == ballista_rect && b.kind == HighlightKind::SuggestPin),
            "R7 ultra-rare antique Ballista must satisfy B_pin > C_slot and emit SuggestPin: {:?}",
            scene.boxes
        );
        let _ = satanic_rect;

        // When Ballista is ALREADY pinned -> 100% silent zero box zero label!
        let scene_already_pinned = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &[],
            item_slots: None,
            starred_targets: &starred_vec,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 900,
            round: 7,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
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

        // Track A (manual stars non-empty): when user starred another augment, unstarred
        // `item_extra_charge` must NEVER bypass the user's explicit starred pool!
        let scene_other_starred = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &starred_vec,
            pinned_extra_items: &[],
            starred_augments: &["item_stat_bonus".to_string()],
            gold: 2500,
            round: 9,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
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
        // Dual-track orthogonality: pinning another extra augment MUST NEVER shut off smart auto-recommendation
        // of high-value passive-charge `item_extra_charge` on owned Ballista!
        assert!(
            scene_other_starred
                .boxes
                .iter()
                .any(|b| b.rect == aug_rect && b.kind == HighlightKind::PrimaryBuy),
            "Extra pinned augments must NEVER turn off smart auto-recommendation: {:?}",
            scene_other_starred.boxes
        );

        // Track B (0-star default auto mode): passive-charge synergy on owned Ballista auto-triggers!
        let scene_zero_star_auto = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &starred_vec,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 2500,
            round: 9,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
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
        assert_eq!(
            scene_zero_star_auto.boxes.len(),
            1,
            "0-star auto mode MUST recommend high-value passive-charge augment: {:?}",
            scene_zero_star_auto.boxes
        );
        assert_eq!(scene_zero_star_auto.boxes[0].kind, HighlightKind::PrimaryBuy);

        // Starred `item_extra_charge` -> clean green `Buy(1)`!
        let scene_starred = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &starred_vec,
            pinned_extra_items: &[],
            starred_augments: &["item_extra_charge".to_string()],
            gold: 2500,
            round: 9,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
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
            item_slots: None,
            starred_targets: &starred_vec,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1000,
            round: 8,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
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

    #[test]
    fn v063_markov_shop_hud_and_zero_default_regression_gate() {
        use crate::core::midway::mom::build::OwnAug;
        use crate::core::midway::mom::read::{Column, ShopRead};
        use crate::core::midway::mom_engine::{
            apply_archetype_reward_deltas_full, build_mom_overlay_scene_full_with_prefs_and_stacks,
            CombatSignal, MomFrameAnalysis, RawSocketPickerScan,
            RewardCardOverlay, RewardDecisionCtx, RewardOverlayState, RewardReasonTag,
        };
        use crate::core::midway::mom_place::PixelRect;
        use crate::core::midway::pregame::SocketPickerKind;

        let db = real_db();
        let hero = "npc_dota_hero_kez";
        let arch = "kez_phys_katana_3";

        // 1) Kez #1 6-slot real purchase-time ordering: Power Treads -> Echo Sabre -> ... -> Satanic -> Watcher's Gaze
        let kits = db.arch_kits(hero, arch);
        let kit1 = &kits[0].items;
        assert_eq!(kit1[0], "item_power_treads", "slot 0 must be early boots: {kit1:?}");
        assert_eq!(kit1[1], "item_echo_sabre", "slot 1 must be Echo Sabre (first core): {kit1:?}");
        let echo_idx = kit1.iter().position(|x| x == "item_echo_sabre").unwrap();
        let satanic_idx = kit1.iter().position(|x| x == "item_satanic").unwrap();
        let gaze_idx = kit1.iter().position(|x| x == "item_watchers_gaze").unwrap();
        assert!(echo_idx < satanic_idx && satanic_idx < gaze_idx, "bad order: {kit1:?}");

        let stars: HashSet<String> = kit1.iter().cloned().collect();
        let starred_vec: Vec<String> = kit1.to_vec();

        // 2) R6 (2-1) 5052g facing Vladmir / Satanic(4530, claymore -10 attack damage) / MoM -> NEVER bare-rush Satanic!
        let bag_r6 = vec!["item_power_treads".to_string()];
        let board_r6 = build_recommendation_board_for_archetype(
            &db, hero, Archetype::Physical, arch, &bag_r6, &stars, &HashSet::new(), &HashMap::new(),
        );
        let avail_r6: HashSet<String> = ["item_vladmir", "item_satanic", "item_mask_of_madness"]
            .into_iter()
            .map(String::from)
            .collect();
        let targets_r6 = derive_active_targets_for_shop(&board_r6, &db, &bag_r6, &avail_r6, 6);
        let satanic_rect = NormRect { x: 0.35, y: 0.14, w: 0.136, h: 0.102 };
        let scene_r6_satanic = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_r6,
            targets: &targets_r6,
            bag: &bag_r6,
            item_slots: None,
            starred_targets: &starred_vec,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 5052,
            round: 6,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_vladmir".into(),
                    total_price: 2200,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.18, y: 0.14, w: 0.136, h: 0.102 },
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_satanic".into(),
                    total_price: 4530,
                    pinned: Some(false),
                    header_rect: satanic_rect,
                    parts: vec![ShopPlanPart {
                        item_id: "item_claymore".into(),
                        price: 1350,
                        owned: false,
                        cursed: true,
                        eldritch_text: Some("Attack Damage: -10".into()),
                        rect: NormRect { x: 0.35, y: 0.28, w: 0.136, h: 0.056 },
                        aug_rect: None,
                        aug: None,
                    }],
                },
                ShopPlanColumn {
                    item_id: "item_mask_of_madness".into(),
                    total_price: 1900,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.52, y: 0.14, w: 0.136, h: 0.102 },
                    parts: vec![],
                },
            ],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, NormRect { x: 0.48, y: 0.80, w: 0.10, h: 0.04 })),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        // Smooth early-buy opportunity cost: Echo Sabre (earlier p50) ranks strictly ahead of late Satanic
        // in `goal_priority`, without hard-banning Satanic if it is the sole buyable item on the shelf.
        let echo_prio = targets_r6.goal_priority.get("item_echo_sabre").copied().unwrap_or(0.0);
        let satanic_prio = targets_r6.goal_priority.get("item_satanic").copied().unwrap_or(0.0);
        assert!(
            echo_prio > satanic_prio,
            "Smooth early-opportunity discount must prioritize Echo Sabre ({echo_prio}) over R6 Satanic ({satanic_prio})"
        );
        let _ = scene_r6_satanic;
        let _ = satanic_rect;

        // 3) R6 (2-1) 522g facing Echo Sabre (3890) -> MUST emit `Pin` on Echo Sabre (and NOT blank save_for!)
        let echo_rect = NormRect { x: 0.18, y: 0.14, w: 0.136, h: 0.102 };
        let avail_echo: HashSet<String> = ["item_echo_sabre"].into_iter().map(String::from).collect();
        let targets_echo = derive_active_targets_for_shop(&board_r6, &db, &bag_r6, &avail_echo, 6);
        let scene_r6_echo = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_r6,
            targets: &targets_echo,
            bag: &bag_r6,
            item_slots: None,
            starred_targets: &starred_vec,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 522,
            round: 6,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![ShopPlanColumn {
                item_id: "item_echo_sabre".into(),
                total_price: 3890,
                pinned: Some(false),
                header_rect: echo_rect,
                parts: vec![],
            }],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, NormRect { x: 0.48, y: 0.80, w: 0.10, h: 0.04 })),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_r6_echo
                .boxes
                .iter()
                .any(|b| b.rect == echo_rect && b.kind == HighlightKind::SuggestPin && b.tag == OverlayTag::Pin),
            "R6 522g facing Echo Sabre MUST emit SuggestPin: {:?}",
            scene_r6_echo.boxes
        );
        assert!(
            scene_r6_echo.save_for_item_id.is_none(),
            "save_for_item_id must be None when pinning Echo Sabre"
        );

        // 4) R7 (2-2) 531g bag=[Power Treads, Mithril Hammer, Satanic, Blight Stone]
        //    facing Desolator(1600) / Scepter(4700) / Crystalys(with 450g Blades of Attack):
        //    MUST buy 450g Blades of Attack AND pin half-built sunk-cost Desolator (NEVER deadlocked on Echo Sabre)!
        let bag_r7 = vec![
            "item_power_treads".to_string(),
            "item_mithril_hammer".to_string(),
            "item_satanic".to_string(),
            "item_blight_stone".to_string(),
        ];
        let board_r7 = build_recommendation_board_for_archetype(
            &db, hero, Archetype::Physical, arch, &bag_r7, &stars, &HashSet::new(), &HashMap::new(),
        );
        let avail_r7: HashSet<String> = [
            "item_desolator",
            "item_ultimate_scepter",
            "item_lesser_crit",
            "item_blades_of_attack",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let targets_r7 = derive_active_targets_for_shop(&board_r7, &db, &bag_r7, &avail_r7, 7);
        assert!(
            !targets_r7.sunk_closure_ids.contains("item_desolator")
                && !targets_r7.finished.contains_key("item_desolator"),
            "With an active kit selected, unstarred out-of-kit Desolator MUST NOT be injected into ActiveTargets"
        );
        let deso_rect = NormRect { x: 0.18, y: 0.14, w: 0.136, h: 0.102 };
        let blades_rect = NormRect { x: 0.52, y: 0.30, w: 0.136, h: 0.056 };
        let scene_r7 = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_r7,
            targets: &targets_r7,
            bag: &bag_r7,
            item_slots: None,
            starred_targets: &starred_vec,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 531,
            round: 7,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_desolator".into(),
                    total_price: 1600,
                    pinned: Some(false),
                    header_rect: deso_rect,
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_ultimate_scepter".into(),
                    total_price: 4700,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.35, y: 0.14, w: 0.136, h: 0.102 },
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_lesser_crit".into(),
                    total_price: 2000,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.52, y: 0.14, w: 0.136, h: 0.102 },
                    parts: vec![ShopPlanPart {
                        item_id: "item_blades_of_attack".into(),
                        price: 450,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: blades_rect,
                        aug_rect: None,
                        aug: None,
                    }],
                },
            ],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, NormRect { x: 0.48, y: 0.80, w: 0.10, h: 0.04 })),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_r7
                .boxes
                .iter()
                .any(|b| b.rect == blades_rect && b.kind == HighlightKind::PrimaryBuy),
            "R7 2-2 MUST buy affordable 450g Blades of Attack: {:?}",
            scene_r7.boxes
        );
        // Note: `item_desolator` is NOT injected as a top-level finished/sunk target (checked above),
        // but it IS a direct intermediate component of in-kit `item_watchers_gaze` (Antique, own p50=8).
        // With Fix 2 (intermediate own p50_round in Step 3D), R7 with Mithril Hammer + Blight Stone in bag
        // legitimately pins `item_desolator` (1600g remaining) as an intermediate of `item_watchers_gaze`.
        assert!(
            scene_r7.boxes.iter().any(|b| {
                b.rect == deso_rect
                    && b.kind == HighlightKind::SuggestPin
                    && b.is_antique
                    && b.tag == OverlayTag::Pin
            }),
            "R7 2-2 should pin in-kit Watcher's Gaze intermediate Desolator (p50=8): {:?}",
            scene_r7.boxes
        );
        assert!(scene_r7.save_for_item_id.is_none());

        // 4b) Upgraded item completion: Echo Sabre upgraded to Harpoon -> Echo Sabre is completed=true!
        let craft_echo_with_harpoon = crate::core::midway::recipe::resolve_craft_tree(
            &db,
            "item_echo_sabre",
            &["item_harpoon".to_string()],
            None,
        )
        .unwrap();
        assert!(
            craft_echo_with_harpoon.completed,
            "Upgrading Echo Sabre into Harpoon must mark Echo Sabre completed"
        );

        // 5) R8 (2-3) shop.open == true WITH overlaid 3x3 socket picker (`item_stat_bonus` +50%):
        //    MUST preempt underlying shop, suppress shop boxes & save_for_item_id, and target Satanic!
        let bag_r8 = vec![
            "item_satanic".to_string(),
            "item_mithril_hammer".to_string(),
            "item_power_treads".to_string(),
            "item_ogre_axe".to_string(),
            "item_blade_of_alacrity".to_string(),
            "item_blight_stone".to_string(),
        ];
        let mut item_slots_r8: [Option<String>; 9] = Default::default();
        for (i, id) in bag_r8.iter().enumerate() {
            item_slots_r8[i] = Some(id.clone());
        }
        let analysis_r8 = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                cols: vec![Column {
                    id: "item_echo_sabre".into(),
                    total: 2700,
                    x: 0.26,
                    ..Default::default()
                }],
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: Some(RawSocketPickerScan {
                mode: crate::core::midway::pregame::SocketPickerMode::Apply,
                affix_id: "item_dark_carnival_affix_item_stat_bonus".into(),
                affix_zh: "属性和被动加成".into(),
                tier: 3,
                frame_rect: PixelRect::new(0, 0, 3840, 2160),
                x_shift: 0.0,
                slot_gears: None,
                detailed_gears: None,
            }),
            item_slots: item_slots_r8,
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: Vec::new(),
            souvenirs_high_conf: Vec::new(),
            mates: Vec::new(),
            lives: Some(3),
            teammate_inv: Vec::new(),
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
            round: Some((8, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: Vec::new(),
            hud_plus_buttons: Vec::new(),
        };
        let board_r8_zero_star = build_recommendation_board_for_archetype(
            &db, hero, Archetype::Physical, arch, &bag_r8, &HashSet::new(), &HashSet::new(), &HashMap::new(),
        );
        let scene_r8 = build_mom_overlay_scene_full_with_prefs_and_stacks(
            &analysis_r8,
            &db,
            &board_r8_zero_star,
            &bag_r8,
            600,
            true,
            0,
            None,
            8,
            6,
            &[],
            Some(3),
            None,
            &[],
        );
        assert!(
            !scene_r8.shop_open && scene_r8.boxes.is_empty() && scene_r8.save_for_item_id.is_none(),
            "Top-level socket picker MUST suppress underlying shop boxes & save_for_item_id"
        );
        let picker = scene_r8
            .socket_picker
            .as_ref()
            .expect("Socket picker MUST render even when shop.open == true");
        assert_eq!(picker.kind, SocketPickerKind::BestItem);
        assert_eq!(
            picker.target_item_id.as_deref(),
            Some("item_satanic"),
            "item_stat_bonus MUST target Satanic over cheap parts/boots: {picker:?}"
        );

        // 6) Zero-default 0-star T2 core part exemption + manual off-meta starring sovereignty in Ditto & AugmentTuner
        let off_meta_aug = "kez_raptor_dance_aoe";
        let starred_off_meta = vec![off_meta_aug.to_string()];
        let owned_off_meta = vec![OwnAug {
            id: format!("item_dark_carnival_affix_{off_meta_aug}"),
            tier: 3,
            on: Some("item_satanic".into()),
        }];
        let mut ditto_rew = RewardOverlayState {
            npc_en: "Ditto".into(),
            npc_zh: "Ditto".into(),
            pick_idx: Some(0),
            skip: false,
            banner: None,
            cards: vec![RewardCardOverlay {
                id: "duplicate".into(),
                name_zh: "Duplicate".into(),
                x: 0.4,
                y: 0.4,
                card_w: 0.145,
                win_delta: 0.0,
                raw_win_delta: 0.0,
                reason: RewardReasonTag::None,
            }],
        };
        let rew_ctx = RewardDecisionCtx {
            bag: &bag_r8,
            bag_known: true,
            starred_items: &stars,
            round: 8,
            round_known: true,
            lives: Some(3),
            has_perm_shard: false,
            has_perm_scepter: false,
            owned_augs: &owned_off_meta,
            used_sockets: &[],
            bar_item_sockets: &[],
            souvenirs: &[],
            owned_skill_stacks: &[],
            starred_augments: &starred_off_meta,
            augments_mode: MidwaySectionMode::Kit,
        };
        apply_archetype_reward_deltas_full(&db, hero, arch, &rew_ctx, &mut ditto_rew);
        let exp_ditto = db
            .arch_visitor_delta(hero, arch, "Ditto", "duplicate")
            .unwrap_or(0.0);
        assert!(
            (ditto_rew.cards[0].win_delta - exp_ditto).abs() < 1e-4,
            "Ditto must use pure visitor_stats directly (no hand-coded override): {:?}",
            ditto_rew.cards[0]
        );
        let mut tuner_rew = RewardOverlayState {
            npc_en: "Smitty".into(),
            npc_zh: "Smitty".into(),
            pick_idx: Some(0),
            skip: false,
            banner: None,
            cards: vec![RewardCardOverlay {
                id: "reroll".into(),
                name_zh: "Tune".into(),
                x: 0.4,
                y: 0.4,
                card_w: 0.145,
                win_delta: 0.0,
                raw_win_delta: 0.0,
                reason: RewardReasonTag::None,
            }],
        };
        apply_archetype_reward_deltas_full(&db, hero, arch, &rew_ctx, &mut tuner_rew);
        let exp_tuner = db
            .arch_visitor_delta(hero, arch, "AugmentTuner", "reroll")
            .unwrap_or(0.0);
        assert!(
            (tuner_rew.cards[0].win_delta - exp_tuner).abs() < 1e-4,
            "AugmentTuner must use pure visitor_stats directly (no hand-coded -1.5 override): {:?}",
            tuner_rew.cards[0]
        );
    }

    #[test]
    fn pillars_2_3_4_kit_driven_extra_pin_bex_eldritch_and_souvenir_ev() {
        use crate::core::midway::data::is_eldritch_curse_affix_id;
        use crate::core::midway::mom::advise;
        use crate::core::midway::mom::build::OwnAug;
        use crate::core::midway::mom_engine::{
            apply_archetype_reward_deltas_full, reward_to_overlay, RewardDecisionCtx,
            RewardReasonTag,
        };
        use crate::core::midway::mom_place::{PixelRect, Place};
        use crate::core::midway::MidwaySession;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");

        // 1. Kit-driven recommendation + orthogonal `★自选` (`ExtraPin`) never disables auto-mode or mutates core skills
        let mut sess = MidwaySession::new_with_prefs(&db, Default::default(), false);
        sess.select_hero(&db, "npc_dota_hero_sniper");
        assert_eq!(sess.selected_kit_idx(), 0);
        assert!(sess.board.kits[0].selected);

        let extra_item = "item_blink".to_string();
        // Pick a genuine non-positive utility Sniper affix so smart data-EV skips it while Step 5 emits mechanical ExtraPin.
        let extra_aug = db
            .raw
            .affixes
            .iter()
            .find(|a| {
                a.hero == "npc_dota_hero_sniper"
                    && a.pool == "Ability"
                    && db.arch_aug_utility("npc_dota_hero_sniper", &sess.selected_archetype_id, &a.short) <= 0.0
            })
            .map(|a| a.short.clone())
            .unwrap_or_else(|| "sniper_assassinate_damage".to_string());
        sess.toggle_star(&db, &extra_item);
        sess.toggle_augment_star(&db, &extra_aug);
        assert!(sess.current_stars().contains(&extra_item));
        assert!(sess.current_starred_augments().iter().any(|a| a == &extra_aug));

        let bag = vec!["item_dc_ballista".to_string()];
        let targets = derive_active_targets(&sess.board, &db, 9);
        assert!(
            !targets.finished.contains_key(&extra_item),
            "pinned_extra_items must NEVER hijack kit-driven ActiveTargets"
        );
        let kit_targets: Vec<String> = sess
            .board
            .active_kit()
            .unwrap()
            .slots
            .iter()
            .map(|s| s.item_id.clone())
            .collect();
        let blink_rect = NormRect { x: 0.18, y: 0.14, w: 0.136, h: 0.102 };
        let extra_aug_rect = NormRect { x: 0.72, y: 0.28, w: 0.142, h: 0.124 };
        let auto_aug_rect = NormRect { x: 0.72, y: 0.44, w: 0.142, h: 0.124 };
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &kit_targets,
            pinned_extra_items: std::slice::from_ref(&extra_item),
            starred_augments: std::slice::from_ref(&extra_aug),
            gold: 3000,
            round: 9,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![ShopPlanColumn {
                item_id: extra_item.clone(),
                total_price: 2250,
                pinned: Some(false),
                header_rect: blink_rect,
                parts: vec![],
            }],
            crafts: vec![],
            offers: vec![
                ShopPlanOffer {
                    item_id: "item_dark_carnival_affix_item_extra_charge".into(),
                    price: 1200,
                    was_price: 1200,
                    lto: false,
                    tier: 4,
                    has_penalty: false,
                    rect: auto_aug_rect,
                },
                ShopPlanOffer {
                    item_id: extra_aug.clone(),
                    price: 1200,
                    was_price: 1200,
                    lto: false,
                    tier: 1,
                    has_penalty: false,
                    rect: extra_aug_rect,
                },
            ],
            aug_pinned: Some(false),
            first_aug_rect: Some(auto_aug_rect),
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene.boxes.iter().any(|b| b.rect == blink_rect),
            "In Kit mode, pinned_extra_items must NOT mix into Step 5 overlays (strictly separated into Custom mode): {:?}",
            scene.boxes
        );
        assert!(
            scene.boxes.iter().any(|b| b.rect == extra_aug_rect && b.kind == HighlightKind::ExtraPin && b.tag == OverlayTag::ExtraPin),
            "pinned extra augment must emit mechanical ExtraPin (★自选): {:?}",
            scene.boxes
        );
        assert!(
            scene.boxes.iter().any(|b| b.rect == auto_aug_rect && b.kind == HighlightKind::PrimaryBuy),
            "smart auto augment recommendation MUST stay active even when extra augments are pinned: {:?}",
            scene.boxes
        );

        // 2. Bex `bex_eldritch_grasp_*` MUST NEVER be misclassified as an Eldritch curse
        assert!(!is_eldritch_curse_affix_id("bex_eldritch_grasp_damage"));
        assert!(!is_eldritch_curse_affix_id("item_dark_carnival_affix_bex_eldritch_grasp_radius"));
        assert!(is_eldritch_curse_affix_id("item_dark_carnival_affix_eldritch_curse"));
        let place = Place::of(PixelRect::new(0, 0, 3840, 2160));
        let mut pogo = reward_to_overlay(
            &advise::Reward {
                npc: "Pogo".into(),
                close: false,
                opts: vec![
                    advise::Opt {
                        id: "buy".into(),
                        name: "强化升级工具".into(),
                        score: 2.0,
                        why: String::new(),
                        x: 0.35,
                        y: 0.42,
                        icon: String::new(),
                    },
                    advise::Opt {
                        id: "buy_cleanse_tool".into(),
                        name: "强化净化工具".into(),
                        score: -1.0,
                        why: String::new(),
                        x: 0.50,
                        y: 0.42,
                        icon: String::new(),
                    },
                ],
            },
            &place,
        );
        let bex_augs = vec![OwnAug {
            id: "item_dark_carnival_affix_bex_eldritch_grasp_damage".into(),
            tier: 3,
            on: Some("item_kaya_and_sange".into()),
        }];
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_bex",
            db.default_build_archetype("npc_dota_hero_bex").map(|a| a.id.as_str()).unwrap_or(""),
            &RewardDecisionCtx {
                owned_augs: &bex_augs,
                ..RewardDecisionCtx::default()
            },
            &mut pogo,
        );
        assert_ne!(
            pogo.cards[1].reason,
            RewardReasonTag::CleanseCurse,
            "Bex eldritch_grasp skill affix must NEVER trigger Pogo CleanseCurse override!"
        );

        // 3. Non-augmentable souvenirs (`monkeys_paw`, `riftshadow_crystal`) vs high-EV augmentable souvenir
        let non_aug_souvs = vec![
            "item_dark_carnival_relic_monkeys_paw".to_string(),
            "item_dark_carnival_relic_riftshadow_crystal".to_string(),
        ];
        assert!(db
            .owned_souvenir_augment_ev(&sess.board.hero_npc, &sess.board.archetype_id, &non_aug_souvs)
            .is_none());
        let souv_rect = NormRect { x: 0.72, y: 0.32, w: 0.142, h: 0.124 };
        let scene_no_aug_souv = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &kit_targets,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 3000,
            round: 8,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &non_aug_souvs,
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: "souvenir_augment".into(),
                price: 800,
                was_price: 800,
                lto: false,
                tier: 3,
                has_penalty: false,
                rect: souv_rect,
            }],
            aug_pinned: Some(false),
            first_aug_rect: Some(souv_rect),
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_no_aug_souv.boxes.is_empty(),
            "Holding only monkeys_paw/riftshadow_crystal must NEVER recommend souvenir augment: {:?}",
            scene_no_aug_souv.boxes
        );

        let high_ev_souv = db
            .raw
            .souvenirs
            .iter()
            .find(|sv| {
                db.owned_souvenir_augment_ev(
                    &sess.board.hero_npc,
                    &sess.board.archetype_id,
                    std::slice::from_ref(&sv.id),
                )
                .is_some_and(|(mean_ev, max_ev, _)| mean_ev * 0.65 + max_ev * 0.35 >= 0.8)
            })
            .expect("must have at least one high-EV augmentable souvenir for Sniper");
        let scene_high_ev_souv = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &kit_targets,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 3000,
            round: 8,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: std::slice::from_ref(&high_ev_souv.id),
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: "souvenir_augment".into(),
                price: 800,
                was_price: 800,
                lto: false,
                tier: 3,
                has_penalty: false,
                rect: souv_rect,
            }],
            aug_pinned: Some(false),
            first_aug_rect: Some(souv_rect),
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_high_ev_souv
                .boxes
                .iter()
                .any(|b| b.rect == souv_rect && b.kind == HighlightKind::PrimaryBuy),
            "Holding high-EV augmentable souvenir {} must actively recommend souvenir augment: {:?}",
            high_ev_souv.id,
            scene_high_ev_souv.boxes
        );
    }

    #[test]
    fn v066_regression_mirana_sunk_cost_reroll_keep_and_neutral_by_hero_gate() {
        let db = real_db();

        // ------------------------------------------------------------------
        // Regression 1: Mirana R11 1,974g, active neutral:deploy_turrets #1 kit,
        // bag = [Blade of Alacrity, Staff of Wizardry, Point Booster] (parts of Scepter),
        // shelf shows Dragon Lance -> MUST NEVER highlight or mark Dragon Lance as Finish/Buy!
        // ------------------------------------------------------------------
        let mirana = "npc_dota_hero_mirana";
        let turrets = "neutral:deploy_turrets";
        let mirana_kits = db.arch_kits(mirana, turrets);
        assert!(
            !mirana_kits.is_empty(),
            "Mirana neutral:deploy_turrets must have baked hero-specialized kits"
        );
        let mirana_kit1 = &mirana_kits[0].items;
        let bag_mirana = vec![
            "item_blade_of_alacrity".to_string(),
            "item_staff_of_wizardry".to_string(),
            "item_point_booster".to_string(),
        ];
        let stars_mirana: HashSet<String> = mirana_kit1.iter().cloned().collect();
        let board_mirana = build_recommendation_board_for_archetype(
            &db,
            mirana,
            Archetype::Magic,
            turrets,
            &bag_mirana,
            &stars_mirana,
            &HashSet::new(),
            &HashMap::new(),
        );
        let avail_mirana: HashSet<String> = ["item_dragon_lance", "item_vanguard", "item_solar_crest"]
            .into_iter()
            .map(String::from)
            .collect();
        let targets_mirana =
            derive_active_targets_for_shop(&board_mirana, &db, &bag_mirana, &avail_mirana, 11);
        assert!(
            !targets_mirana.finished.contains_key("item_dragon_lance")
                && !targets_mirana.sunk_closure_ids.contains("item_dragon_lance"),
            "Dragon Lance MUST NOT be promoted into ActiveTargets when Mirana has an active kit: {:?}",
            targets_mirana.finished
        );
        let dl_rect = NormRect { x: 0.18, y: 0.14, w: 0.136, h: 0.102 };
        let reroll_rect = NormRect { x: 0.535, y: 0.824, w: 0.102, h: 0.040 };
        let scene_mirana = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_mirana,
            targets: &targets_mirana,
            bag: &bag_mirana,
            item_slots: None,
            starred_targets: mirana_kit1,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1974,
            round: 11,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &["item_dark_carnival_relic_deploy_turrets".to_string()],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_dragon_lance".into(),
                    total_price: 900,
                    pinned: Some(false),
                    header_rect: dl_rect,
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_vanguard".into(),
                    total_price: 1700,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.35, y: 0.14, w: 0.136, h: 0.102 },
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_solar_crest".into(),
                    total_price: 2700,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.52, y: 0.14, w: 0.136, h: 0.102 },
                    parts: vec![],
                },
            ],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene_mirana.boxes.iter().any(|b| b.rect == dl_rect),
            "Dragon Lance MUST NEVER be highlighted or marked Finish/Buy: {:?}",
            scene_mirana.boxes
        );

        // ------------------------------------------------------------------
        // Regression 2: 3,269g, reroll=125, unfinished ~3,800g-4,800g target NOT on shelf
        // -> keep_gold == 0, show_reroll_hint == true, save_for_item_id == None!
        // When target IS pinned on shelf:
        //   - with surplus g_free >= reroll threshold (3,269g vs pinned Octarine/Scepter) -> still rerolls!
        //   - when g_free < reroll threshold (e.g. 1,900g vs pinned 4,200g Scepter, income 2,250g -> keep=1,900, g_free=0) -> save_for_item_id == Some!
        // ------------------------------------------------------------------
        let bag_r11_empty: Vec<String> = Vec::new();
        let target_item = mirana_kit1
            .iter()
            .find(|id| db.item(id).is_some_and(|it| (3800..=5200).contains(&it.cost)))
            .cloned()
            .unwrap_or_else(|| "item_ultimate_scepter".to_string());
        let target_cost = db.item(&target_item).map(|i| i.cost).unwrap_or(4200);
        // Pick a non-kit junk shelf
        let junk_cols = vec![
            ShopPlanColumn {
                item_id: "item_vanguard".into(),
                total_price: 1700,
                pinned: Some(false),
                header_rect: NormRect { x: 0.18, y: 0.14, w: 0.136, h: 0.102 },
                parts: vec![],
            },
            ShopPlanColumn {
                item_id: "item_crimson_guard".into(),
                total_price: 3725,
                pinned: Some(false),
                header_rect: NormRect { x: 0.35, y: 0.14, w: 0.136, h: 0.102 },
                parts: vec![],
            },
            ShopPlanColumn {
                item_id: "item_solar_crest".into(),
                total_price: 2700,
                pinned: Some(false),
                header_rect: NormRect { x: 0.52, y: 0.14, w: 0.136, h: 0.102 },
                parts: vec![],
            },
        ];
        let board_r11 = build_recommendation_board_for_archetype(
            &db,
            mirana,
            Archetype::Magic,
            turrets,
            &bag_r11_empty,
            &stars_mirana,
            &HashSet::new(),
            &HashMap::new(),
        );
        let avail_off_shelf: HashSet<String> =
            ["item_vanguard", "item_crimson_guard", "item_solar_crest"]
                .into_iter()
                .map(String::from)
                .collect();
        let targets_off_shelf =
            derive_active_targets_for_shop(&board_r11, &db, &bag_r11_empty, &avail_off_shelf, 11);
        let scene_off_shelf = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_r11,
            targets: &targets_off_shelf,
            bag: &bag_r11_empty,
            item_slots: None,
            starred_targets: mirana_kit1,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 3269,
            round: 11,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &["item_dark_carnival_relic_deploy_turrets".to_string()],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: junk_cols.clone(),
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_off_shelf.show_reroll_hint,
            "3,269g with off-shelf targets MUST highlight Reroll Shop!"
        );
        assert!(
            scene_off_shelf.save_for_item_id.is_none(),
            "3,269g with off-shelf targets MUST NEVER show save_for_item_id: {:?}",
            scene_off_shelf.save_for_item_id
        );

        // Case 2b: Target IS pinned on shelf, short of buying (3,269g < ~3,800-4,200g),
        // with R11 income=2,250g -> keep = (need - 2250) <= 1,950g, g_free >= 1,319g >= reroll budget -> STILL rerolls!
        let pinned_target = targets_off_shelf
            .goal_order
            .iter()
            .find(|id| db.item(id).is_some_and(|it| it.cost >= 3800 && it.cost <= 4500))
            .cloned()
            .unwrap_or(target_item);
        let pinned_cost = db.item(&pinned_target).map(|i| i.cost).unwrap_or(target_cost);
        let mut avail_pinned = avail_off_shelf.clone();
        avail_pinned.insert(pinned_target.clone());
        let targets_pinned =
            derive_active_targets_for_shop(&board_r11, &db, &bag_r11_empty, &avail_pinned, 11);
        let mut cols_pinned = junk_cols.clone();
        cols_pinned[0] = ShopPlanColumn {
            item_id: pinned_target.clone(),
            total_price: pinned_cost,
            pinned: Some(true),
            header_rect: NormRect { x: 0.18, y: 0.14, w: 0.136, h: 0.102 },
            parts: vec![],
        };
        // With 3,800g-4,200g pinned target and sim_gold = pinned_cost - 300 (can't finish now, plenty of g_free)
        let rich_short_gold = (pinned_cost - 300).max(3269);
        let scene_pinned_reroll = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_r11,
            targets: &targets_pinned,
            bag: &bag_r11_empty,
            item_slots: None,
            starred_targets: mirana_kit1,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: rich_short_gold,
            round: 11,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &["item_dark_carnival_relic_deploy_turrets".to_string()],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: cols_pinned.clone(),
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_pinned_reroll.show_reroll_hint,
            "Pinned {pinned_target} ({pinned_cost}g) with gold={rich_short_gold}g has ample g_free and MUST allow reroll!"
        );
        assert!(scene_pinned_reroll.save_for_item_id.is_none());

        // Case 2c: Same pinned target, tight gold where g_free < 125 (cannot reroll after reserving keep_gold)
        let next_inc = expected_round_income(11, 6, 1.0);
        let tight_gold = (pinned_cost - next_inc + 50).clamp(400, pinned_cost - 100);
        let scene_pinned_save = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_r11,
            targets: &targets_pinned,
            bag: &bag_r11_empty,
            item_slots: None,
            starred_targets: mirana_kit1,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: tight_gold,
            round: 11,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &["item_dark_carnival_relic_deploy_turrets".to_string()],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: cols_pinned,
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene_pinned_save.show_reroll_hint,
            "Tight gold={tight_gold}g with pinned {pinned_target} ({pinned_cost}g, inc={next_inc}g) must NOT reroll"
        );
        assert_eq!(
            scene_pinned_save.save_for_item_id.as_deref(),
            Some(pinned_target.as_str()),
            "Tight gold with pinned target MUST show save_for_item_id for {pinned_target}"
        );

        // ------------------------------------------------------------------
        // Regression 3: Mirana & Lina under neutral:deploy_turrets and neutral:arcane_bolt
        // MUST have hero-specialized kits with ZERO cross-role support item `item_ristuls_devotion`!
        // ------------------------------------------------------------------
        for hero_npc in ["npc_dota_hero_mirana", "npc_dota_hero_lina"] {
            for neut_id in ["neutral:deploy_turrets", "neutral:arcane_bolt"] {
                let ov = db
                    .neutral_hero_override(neut_id, hero_npc)
                    .unwrap_or_else(|| panic!("missing by_hero override for ({hero_npc}, {neut_id})"));
                assert!(
                    !ov.kits.is_empty(),
                    "({hero_npc}, {neut_id}) must have >= 1 hero-specialized kit"
                );
                for (ki, kit) in ov.kits.iter().enumerate() {
                    assert!(
                        !kit.items.iter().any(|id| id == "item_ristuls_devotion"),
                        "({hero_npc}, {neut_id}) kit #{ki} leaked cross-role item_ristuls_devotion: {:?}",
                        kit.items
                    );
                    assert!(
                        !kit.items.iter().any(|id| id == "item_glimmer_cape" || id == "item_guardian_greaves"),
                        "({hero_npc}, {neut_id}) kit #{ki} leaked cross-role support item: {:?}",
                        kit.items
                    );
                }
            }
        }
    }

    #[test]
    fn v070_dual_mode_isolation_and_overpriced_offbuild_part_warning() {
        use crate::core::i18n::{format_overlay_tag, Language};
        use crate::core::midway::data::SkillAffinity;
        use crate::core::midway::mom_engine::{
            apply_archetype_reward_deltas_full, RewardCardOverlay, RewardDecisionCtx,
            RewardOverlayState, RewardReasonTag,
        };
        use crate::core::midway::recommend::build_recommendation_board_for_archetype_with_kit;

        let db = real_db();
        let hero = "npc_dota_hero_lina";
        let arch = "lina_phys_fiery";
        let board = build_recommendation_board_for_archetype_with_kit(
            &db,
            hero,
            crate::core::midway::data::Archetype::Physical,
            arch,
            &[],
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
            0,
        );
        let kit_items: Vec<String> = board
            .active_kit()
            .expect("lina phys kit")
            .slots
            .iter()
            .map(|s| s.item_id.clone())
            .collect();
        let targets = derive_active_targets(&board, &db, 6);

        let (part_id, part_base_cost) = targets
            .missing_parts
            .keys()
            .filter_map(|pid| {
                if targets.intermediate_finished.contains_key(pid)
                    || targets.finished.contains_key(pid)
                {
                    return None;
                }
                let it = db.item(pid)?;
                (it.cost >= 450 && it.cost <= 2000).then_some((pid.clone(), it.cost))
            })
            .next()
            .expect("kit must have an affordable leaf missing component");

        let profile = db.classify_arch_skills(hero, arch);
        let offbuild_affix = db
            .raw
            .affixes
            .iter()
            .find(|a| {
                a.hero == hero
                    && a.pool == "Ability"
                    && db.classify_affix_affinity(hero, arch, &profile, &a.short).0
                        == SkillAffinity::OffBuildSkill
            })
            .expect("lina phys must have an OffBuildSkill affix");

        let rect_overpriced = NormRect { x: 0.14, y: 0.34, w: 0.136, h: 0.056 };
        let rect_clean = NormRect { x: 0.30, y: 0.34, w: 0.136, h: 0.056 };
        let rect_souv_aug = NormRect { x: 0.72, y: 0.34, w: 0.142, h: 0.124 };
        let rect_custom_aug = NormRect { x: 0.72, y: 0.50, w: 0.142, h: 0.124 };
        let rect_reroll = NormRect { x: 0.535, y: 0.824, w: 0.102, h: 0.040 };

        let mk_cols = || {
            vec![
                ShopPlanColumn {
                    item_id: "item_dummy_col_1".into(),
                    total_price: 9999,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![ShopPlanPart {
                        item_id: part_id.clone(),
                        price: part_base_cost + 1200,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: rect_overpriced,
                        aug_rect: None,
                        aug: Some(ShopPlanAug {
                            affix_id: offbuild_affix.short.clone(),
                            tier: 4,
                            has_penalty: false,
                        }),
                    }],
                },
                ShopPlanColumn {
                    item_id: "item_dummy_col_2".into(),
                    total_price: 9999,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.30, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![ShopPlanPart {
                        item_id: part_id.clone(),
                        price: part_base_cost,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: rect_clean,
                        aug_rect: None,
                        aug: None,
                    }],
                },
            ]
        };

        // 1. Kit + Kit: clean copy sorts FIRST as PrimaryBuy; overpriced off-build copy sorts AFTER
        //    with distinct amber `OverpricedPartWarn` (`配件·废词条溢价`)!
        let scene_kit = plan_shop_overlay_with_modes(
            ShopPlanInput {
                db: &db,
                board: &board,
                targets: &targets,
                bag: &[],
                item_slots: None,
                starred_targets: &kit_items,
                pinned_extra_items: &[],
                starred_augments: &[],
                gold: 6000,
                round: 6,
                diff: 6,
                shop_factor: 1.0,
                lives: 2,
                has_shard: false,
                has_scepter: false,
                souvenirs: &[],
                used_sockets: &[],
                owned_skill_stacks: &[],
                owned_augs: &[],
                columns: mk_cols(),
                crafts: vec![],
                offers: vec![],
                aug_pinned: None,
                first_aug_rect: None,
                life_offer: None,
                reroll: Some((200, 0, rect_reroll)),
                unread: 0,
                unread_elapsed_ms: 0,
            },
            MidwaySectionMode::Kit,
            MidwaySectionMode::Kit,
        );
        let clean_pos = scene_kit
            .boxes
            .iter()
            .position(|b| (b.rect.x - rect_clean.x).abs() < 1e-4)
            .expect("clean part must be highlighted");
        let warn_pos = scene_kit
            .boxes
            .iter()
            .position(|b| (b.rect.x - rect_overpriced.x).abs() < 1e-4)
            .expect("overpriced off-build part must NOT be silently swallowed");
        assert!(
            clean_pos < warn_pos,
            "clean copy must sort before overpriced off-build copy (clean={clean_pos}, warn={warn_pos})"
        );
        assert_eq!(scene_kit.boxes[clean_pos].kind, HighlightKind::PrimaryBuy);
        assert_eq!(
            scene_kit.boxes[warn_pos].kind,
            HighlightKind::OverpricedPartWarn
        );
        assert_eq!(
            scene_kit.boxes[warn_pos].tag,
            OverlayTag::PartOverpricedOffbuild
        );
        assert_eq!(
            format_overlay_tag(Language::ZhCn, &scene_kit.boxes[warn_pos].tag),
            "配件·废词条溢价"
        );
        assert_eq!(
            format_overlay_tag(Language::EnUs, &scene_kit.boxes[warn_pos].tag),
            "PART · OFF-BUILD"
        );

        // 2. Kit items + Custom augments: disables OverpricedPartWarn & souvenir_augment dynamic EV,
        //    highlighting ONLY user's custom pinned augment!
        let custom_aug_list = vec![offbuild_affix.short.clone()];
        let high_ev_souv = db
            .raw
            .souvenirs
            .iter()
            .find(|sv| {
                db.owned_souvenir_augment_ev(hero, arch, std::slice::from_ref(&sv.short))
                    .is_some_and(|(m, mx, _)| m * 0.65 + mx * 0.35 >= 0.8)
            })
            .map(|sv| sv.short.clone())
            .unwrap_or_else(|| "blade_dance".to_string());

        let scene_aug_custom = plan_shop_overlay_with_modes(
            ShopPlanInput {
                db: &db,
                board: &board,
                targets: &targets,
                bag: &[],
                item_slots: None,
                starred_targets: &kit_items,
                pinned_extra_items: &[],
                starred_augments: &custom_aug_list,
                gold: 6000,
                round: 6,
                diff: 6,
                shop_factor: 1.0,
                lives: 2,
                has_shard: false,
                has_scepter: false,
                souvenirs: std::slice::from_ref(&high_ev_souv),
                used_sockets: &[],
                owned_skill_stacks: &[],
                owned_augs: &[],
                columns: mk_cols(),
                crafts: vec![],
                offers: vec![
                    ShopPlanOffer {
                        item_id: "souvenir_augment".into(),
                        price: 500,
                        was_price: 0,
                        lto: false,
                        tier: 2,
                        has_penalty: false,
                        rect: rect_souv_aug,
                    },
                    ShopPlanOffer {
                        item_id: offbuild_affix.short.clone(),
                        price: 500,
                        was_price: 0,
                        lto: false,
                        tier: 2,
                        has_penalty: false,
                        rect: rect_custom_aug,
                    },
                ],
                aug_pinned: None,
                first_aug_rect: Some(rect_souv_aug),
                life_offer: None,
                reroll: Some((200, 0, rect_reroll)),
                unread: 0,
                unread_elapsed_ms: 0,
            },
            MidwaySectionMode::Kit,
            MidwaySectionMode::Custom,
        );
        assert!(
            !scene_aug_custom
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::OverpricedPartWarn),
            "Augments Custom mode must disable part overpriced-offbuild avoidance"
        );
        assert!(
            !scene_aug_custom.boxes.iter().any(|b| {
                (b.rect.x - rect_souv_aug.x).abs() < 1e-4
                    && (b.rect.y - rect_souv_aug.y).abs() < 1e-4
            }),
            "Augments Custom mode must disable dynamic souvenir_augment EV recommendations"
        );
        assert!(
            scene_aug_custom.boxes.iter().any(|b| {
                (b.rect.y - rect_custom_aug.y).abs() < 1e-4 && b.kind == HighlightKind::ExtraPin
            }),
            "Augments Custom mode must purely highlight user-pinned custom augment"
        );

        let mut crumpy = RewardOverlayState {
            npc_en: "SouvenirDealer".into(),
            npc_zh: "SouvenirDealer".into(),
            pick_idx: None,
            skip: false,
            banner: None,
            cards: vec![RewardCardOverlay {
                id: "souvenir_augment".into(),
                name_zh: "纪念品强化".into(),
                x: 0.5,
                y: 0.4,
                card_w: 0.145,
                win_delta: 2.5,
                raw_win_delta: 2.5,
                reason: RewardReasonTag::None,
            }],
        };
        apply_archetype_reward_deltas_full(
            &db,
            hero,
            arch,
            &RewardDecisionCtx {
                souvenirs: &[high_ev_souv],
                augments_mode: MidwaySectionMode::Custom,
                ..Default::default()
            },
            &mut crumpy,
        );
        assert_eq!(crumpy.cards[0].win_delta, 0.0);

        // 3. Equipment Custom mode: feeds `pinned_extra_items` directly into unified Step 0–4 engine
        //    so custom target parts get real `PrimaryBuy` (Buy 1) while preset Kit #1 items are ignored!
        let custom_item = "item_greater_crit";
        let custom_missing_part =
            crate::core::midway::recipe::resolve_craft_tree(&db, custom_item, &[], None)
                .expect("greater_crit craft tree")
                .missing_any_ids
                .into_iter()
                .next()
                .expect("greater_crit missing part");
        let rect_custom_part = NormRect { x: 0.14, y: 0.36, w: 0.136, h: 0.056 };
        let rect_other_kit_item = NormRect { x: 0.30, y: 0.19, w: 0.136, h: 0.102 };
        let scene_items_custom = plan_shop_overlay_with_modes(
            ShopPlanInput {
                db: &db,
                board: &board,
                targets: &targets,
                bag: &[],
                item_slots: None,
                starred_targets: &kit_items,
                pinned_extra_items: &[custom_item.to_string()],
                starred_augments: &[],
                gold: 6000,
                round: 6,
                diff: 6,
                shop_factor: 1.0,
                lives: 2,
                has_shard: false,
                has_scepter: false,
                souvenirs: &[],
                used_sockets: &[],
                owned_skill_stacks: &[],
                owned_augs: &[],
                columns: vec![
                    ShopPlanColumn {
                        item_id: "item_dummy_col_custom".into(),
                        total_price: 9999,
                        pinned: Some(false),
                        header_rect: NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 },
                        parts: vec![ShopPlanPart {
                            item_id: custom_missing_part,
                            price: 1000,
                            owned: false,
                            cursed: false,
                            eldritch_text: None,
                            rect: rect_custom_part,
                            aug_rect: None,
                            aug: None,
                        }],
                    },
                    ShopPlanColumn {
                        item_id: kit_items[0].clone(),
                        total_price: 1500,
                        pinned: Some(false),
                        header_rect: rect_other_kit_item,
                        parts: vec![],
                    },
                ],
                crafts: vec![],
                offers: vec![],
                aug_pinned: None,
                first_aug_rect: None,
                life_offer: None,
                reroll: Some((0, 1, rect_reroll)),
                unread: 0,
                unread_elapsed_ms: 0,
            },
            MidwaySectionMode::Custom,
            MidwaySectionMode::Custom,
        );
        assert!(!scene_items_custom.show_reroll_hint);
        assert!(scene_items_custom.save_for_item_id.is_none());
        assert_eq!(scene_items_custom.boxes.len(), 1);
        assert_eq!(scene_items_custom.boxes[0].kind, HighlightKind::PrimaryBuy);
        assert_eq!(scene_items_custom.boxes[0].tag, OverlayTag::Buy(1));
        assert!((scene_items_custom.boxes[0].rect.x - rect_custom_part.x).abs() < 1e-4);
    }

    #[test]
    fn v070_fix3_main_bar_6slot_cap_single_target_focus_free_reroll_and_item_pool_t2_pin() {
        use crate::core::midway::recommend::build_recommendation_board_for_archetype_with_kit;

        let db = real_db();
        let hero = "npc_dota_hero_gyrocopter";
        let arch = db
            .default_build_archetype(hero)
            .expect("gyro default arch")
            .id
            .clone();
        let board = build_recommendation_board_for_archetype_with_kit(
            &db,
            hero,
            crate::core::midway::data::Archetype::Physical,
            &arch,
            &[],
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
            0,
        );
        let kit_items: Vec<String> = board
            .active_kit()
            .expect("gyro kit")
            .slots
            .iter()
            .map(|s| s.item_id.clone())
            .collect();

        // 1) Gyrocopter R12 340g with Uncommon (tier == 2) `item_stat_bonus` (1000g) on right column
        //    MUST emit purple `SuggestPin` (`锁定`), AND zero-cost free reroll with < 450g MUST show reroll!
        let bag_r12 = vec![
            "item_power_treads".to_string(),
            "item_satanic".to_string(),
            "item_greater_crit".to_string(),
        ];
        let targets_r12 = derive_active_targets(&board, &db, 12);
        let rect_aug = NormRect { x: 0.72, y: 0.34, w: 0.142, h: 0.124 };
        let rect_reroll = NormRect { x: 0.535, y: 0.824, w: 0.102, h: 0.040 };
        let scene_gyro_r12 = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets_r12,
            bag: &bag_r12,
            item_slots: None,
            starred_targets: &kit_items,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 340,
            round: 12,
            diff: 6,
            shop_factor: 1.0,
            lives: 2,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_dummy_a".into(),
                    total_price: 5000,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_dummy_b".into(),
                    total_price: 5000,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.30, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_dummy_c".into(),
                    total_price: 5000,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.46, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![],
                },
            ],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: "item_stat_bonus".into(),
                price: 1000,
                was_price: 0,
                lto: false,
                tier: 2,
                has_penalty: false,
                rect: rect_aug,
            }],
            aug_pinned: Some(false),
            first_aug_rect: Some(rect_aug),
            life_offer: None,
            reroll: Some((0, 1, rect_reroll)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_gyro_r12.boxes.iter().any(|b| {
                (b.rect.x - rect_aug.x).abs() < 1e-4 && b.kind == HighlightKind::SuggestPin
            }),
            "Gyro R12 340g with Uncommon tier-2 item_stat_bonus (1000g) MUST emit SuggestPin: {:?}",
            scene_gyro_r12.boxes
        );
        assert!(
            scene_gyro_r12.show_reroll_hint,
            "Zero-cost free reroll with < 450g (340g) and free columns MUST prompt reroll"
        );

        // 2) Strategy 1 (v0.7.4): when 6 main slots are full and no pinned next-round reserve conflicts,
        //    allow buying a core loose part into backpack slots 7..9 (still respecting single-target focus),
        //    while 9/9 full carry slots strictly blocks a 10th pure loose part!
        let targets_r6 = derive_active_targets(&board, &db, 6);
        let mut distinct_parent_parts: Vec<(String, String, i32)> = Vec::new();
        let mut seen_parents: HashSet<String> = HashSet::new();
        for parent_id in &targets_r6.goal_order {
            if let Some((pid, cost)) = targets_r6.missing_parts.iter().find_map(|(p, parents)| {
                if parents.iter().any(|pr| pr == parent_id)
                    && !targets_r6.intermediate_finished.contains_key(p)
                    && !targets_r6.finished.contains_key(p)
                {
                    let it = db.item(p)?;
                    (it.cost >= 300 && it.cost <= 2000).then_some((p.clone(), it.cost))
                } else {
                    None
                }
            }) {
                if seen_parents.insert(parent_id.clone())
                    && !distinct_parent_parts.iter().any(|(_, p, _)| p == &pid)
                {
                    distinct_parent_parts.push((parent_id.clone(), pid, cost));
                }
            }
            if distinct_parent_parts.len() >= 2 {
                break;
            }
        }
        assert!(
            distinct_parent_parts.len() >= 2,
            "kit must have >= 2 distinct unfinished targets with leaf parts"
        );

        let full_6_main_bag = vec![
            "item_boots".to_string(),
            "item_gloves".to_string(),
            "item_belt_of_strength".to_string(),
            "item_robe".to_string(),
            "item_boots_of_elves".to_string(),
            "item_circlet".to_string(),
        ];
        let rect_p1 = NormRect { x: 0.14, y: 0.34, w: 0.136, h: 0.056 };
        let rect_p2 = NormRect { x: 0.30, y: 0.34, w: 0.136, h: 0.056 };
        let mk_two_part_cols = || {
            vec![
                ShopPlanColumn {
                    item_id: "item_dummy_full1".into(),
                    total_price: 9999,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![ShopPlanPart {
                        item_id: distinct_parent_parts[0].1.clone(),
                        price: distinct_parent_parts[0].2,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: rect_p1,
                        aug_rect: None,
                        aug: None,
                    }],
                },
                ShopPlanColumn {
                    item_id: "item_dummy_full2".into(),
                    total_price: 9999,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.30, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![ShopPlanPart {
                        item_id: distinct_parent_parts[1].1.clone(),
                        price: distinct_parent_parts[1].2,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: rect_p2,
                        aug_rect: None,
                        aug: None,
                    }],
                },
            ]
        };
        let scene_6full = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets_r6,
            bag: &full_6_main_bag,
            item_slots: None,
            starred_targets: &kit_items,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 8000,
            round: 6,
            diff: 6,
            shop_factor: 1.0,
            lives: 2,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: mk_two_part_cols(),
            crafts: vec![],
            offers: vec![],
            aug_pinned: None,
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((200, 0, rect_reroll)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        let buys_6full: Vec<&OverlayBox> = scene_6full
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::PrimaryBuy)
            .collect();
        assert_eq!(
            buys_6full.len(),
            1,
            "With 6 main slots full and no pinned conflict, Strategy 1 allows 1 focused core part into slot 7: {:?}",
            scene_6full.boxes
        );

        let full_9_carry_bag = vec![
            "item_boots".to_string(),
            "item_gloves".to_string(),
            "item_belt_of_strength".to_string(),
            "item_robe".to_string(),
            "item_boots_of_elves".to_string(),
            "item_circlet".to_string(),
            "item_branches".to_string(),
            "item_branches".to_string(),
            "item_branches".to_string(),
        ];
        let scene_9full = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets_r6,
            bag: &full_9_carry_bag,
            item_slots: None,
            starred_targets: &kit_items,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 8000,
            round: 6,
            diff: 6,
            shop_factor: 1.0,
            lives: 2,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: mk_two_part_cols(),
            crafts: vec![],
            offers: vec![],
            aug_pinned: None,
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((200, 0, rect_reroll)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene_9full.boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy),
            "When all 9 carry slots are full, MUST NOT buy a 10th pure loose part: {:?}",
            scene_9full.boxes
        );

        // 3) Single-target focus: with open main slots and parts for 2 different unfinished items on shelf,
        //    ONLY buy the higher-priority target's part (never sprawl across multiple unfinished items at once)
        //    AND transient unpinned part columns never trigger false `save_for_item_id`!
        let scene_focus = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets_r6,
            bag: &[],
            item_slots: None,
            starred_targets: &kit_items,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 8000,
            round: 6,
            diff: 6,
            shop_factor: 1.0,
            lives: 2,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_dummy_f1".into(),
                    total_price: 9999,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![ShopPlanPart {
                        item_id: distinct_parent_parts[0].1.clone(),
                        price: distinct_parent_parts[0].2,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: rect_p1,
                        aug_rect: None,
                        aug: None,
                    }],
                },
                ShopPlanColumn {
                    item_id: "item_dummy_f2".into(),
                    total_price: 9999,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.30, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![ShopPlanPart {
                        item_id: distinct_parent_parts[1].1.clone(),
                        price: distinct_parent_parts[1].2,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: rect_p2,
                        aug_rect: None,
                        aug: None,
                    }],
                },
            ],
            crafts: vec![],
            offers: vec![],
            aug_pinned: None,
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((200, 0, rect_reroll)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        let buy_boxes: Vec<&OverlayBox> = scene_focus
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::PrimaryBuy)
            .collect();
        assert_eq!(
            buy_boxes.len(),
            1,
            "Single-target focus MUST buy only the highest-priority target's part (never sprawl across 2 unfinished items): {:?}",
            buy_boxes
        );
        assert!((buy_boxes[0].rect.x - rect_p1.x).abs() < 1e-4);

        // 4) Real baked sub-item / intermediate timings (zero hardcoded item names):
        //    Verify real observed sub-item timings exist in `midway_data.json` with earlier p50 than
        //    their late finished parent (e.g. Crystalys < Daedalus, Power Treads < Treads of Ermacor).
        let lesser_t = db
            .arch_item_timing(hero, &arch, "item_lesser_crit")
            .expect("gyro physical arch must have real baked item_lesser_crit timing");
        let greater_t = db
            .arch_item_timing(hero, &arch, "item_greater_crit")
            .expect("gyro physical arch must have real baked item_greater_crit timing");
        assert!(
            lesser_t.p50_round < greater_t.p50_round,
            "real data must show Crystalys p50 ({}) < Daedalus p50 ({})",
            lesser_t.p50_round,
            greater_t.p50_round
        );
    }

    #[test]
    fn v070_646_mars_extra_charge_zero_synergy_bonus_and_passive_charge_split() {
        use crate::core::i18n::Language;
        use crate::core::midway::augment::{evaluate_placement, PlacementReason, AUGMENT_BASE_POINTS};
        use crate::core::midway::recommend::build_midway_section_vms;
        use crate::core::midway::MidwaySession;

        let db = real_db();
        let hero = "npc_dota_hero_mars";
        let arch = "mars_mars_gods_rebuke";
        let mut sess = MidwaySession::new(&db, std::collections::BTreeMap::new(), false);
        sess.select_hero(&db, hero);
        sess.select_archetype_id(&db, arch);
        let kit_items: Vec<String> = sess
            .board
            .active_kit()
            .expect("Mars gods_rebuke active kit")
            .slots
            .iter()
            .map(|s| s.item_id.clone())
            .collect();
        assert!(
            kit_items.iter().any(|id| id == "item_wind_waker"),
            "Mars gods_rebuke kit #1 should include Wind Waker: {kit_items:?}"
        );
        assert!(
            !kit_items.iter().any(|id| is_passive_charge_synergy_item(id)),
            "Mars gods_rebuke kit #1 has NO passive-CD charge synergy item"
        );

        // 1. Mars holding Wind Waker + Cyclone: ZERO item_synergy_bonus (+2.0% fallacy abolished!),
        //    not `is_high_value` at 2400g scroll or +1200g part attachment.
        let bag_mars = vec!["item_wind_waker".to_string(), "item_cyclone".to_string()];
        let ctx_mars = AugmentCtx {
            hero_npc: hero,
            archetype_id: arch,
            round: 8,
            bag: &bag_mars,
            item_slots: None,
            starred_targets: &kit_items,
            ..Default::default()
        };
        let eval_scroll = evaluate_augment(&db, &ctx_mars, "item_extra_charge", 4, false, 2400, false, false);
        let expected_pts = AUGMENT_BASE_POINTS
            + db.arch_aug_utility(hero, arch, "item_extra_charge")
            + TIER_POINTS[4];
        assert!(
            (eval_scroll.points - expected_pts).abs() < 1e-3,
            "item_extra_charge on Wind Waker must have ZERO item_synergy_bonus: got {}, expected {}",
            eval_scroll.points,
            expected_pts
        );
        assert!(!eval_scroll.is_passive_charge_synergy);
        assert!(!eval_scroll.is_high_value, "Mars 2400g extra_charge scroll must NOT be high value");
        let eval_part = evaluate_augment(&db, &ctx_mars, "item_extra_charge", 4, false, 3800, true, true);
        assert!(!eval_part.is_high_value, "Mars +1200g extra_charge part must NOT be high value");

        // 2. Accidental free `item_extra_charge` with a disposable non-core active transition item
        //    (e.g. `item_force_staff` not in Kit) routes to the disposable item rather than stealing
        //    a precious core socket on permanent `item_wind_waker`.
        let bag_with_disp = vec!["item_wind_waker".to_string(), "item_force_staff".to_string()];
        let ctx_disp = AugmentCtx {
            bag: &bag_with_disp,
            ..ctx_mars.clone()
        };
        let place_disp = evaluate_placement(&db, &ctx_disp, "item_extra_charge");
        assert!(
            matches!(
                place_disp,
                AugmentPlacement::BestItem { ref item_id, reason: PlacementReason::ExtraCharge }
                    if item_id == "item_force_staff"
            ),
            "Free item_extra_charge should prefer disposable active transition over core Wind Waker: {place_disp:?}"
        );

        // 3. Shop: Mars does NOT buy 2400g standalone `item_extra_charge` scroll AND does NOT
        //    buy `+1200g` charge-attached `item_cyclone` (emits OverpricedPartWarn instead of PrimaryBuy).
        let rect_scroll = NormRect { x: 0.72, y: 0.30, w: 0.142, h: 0.124 };
        let rect_cyclone = NormRect { x: 0.14, y: 0.36, w: 0.136, h: 0.056 };
        let targets = derive_active_targets(&sess.board, &db, 8);
        let scene_mars = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &[],
            item_slots: None,
            starred_targets: &kit_items,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 6000,
            round: 8,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![ShopPlanColumn {
                item_id: "item_wind_waker".into(),
                total_price: 6800,
                pinned: Some(false),
                header_rect: NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 },
                parts: vec![ShopPlanPart {
                    item_id: "item_cyclone".into(),
                    price: 3800, // 2600 base + 1200 T4 markup
                    owned: false,
                    cursed: false,
                    eldritch_text: None,
                    rect: rect_cyclone,
                    aug_rect: None,
                    aug: Some(ShopPlanAug {
                        affix_id: "item_dark_carnival_affix_item_extra_charge".into(),
                        tier: 4,
                        has_penalty: false,
                    }),
                }],
            }],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: "item_dark_carnival_affix_item_extra_charge".into(),
                price: 2400,
                was_price: 2400,
                lto: false,
                tier: 4,
                has_penalty: false,
                rect: rect_scroll,
            }],
            aug_pinned: Some(false),
            first_aug_rect: Some(rect_scroll),
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene_mars.boxes.iter().any(|b| b.rect == rect_scroll && b.kind == HighlightKind::PrimaryBuy),
            "Mars without passive-CD carrier must NEVER buy 2400g item_extra_charge scroll: {:?}",
            scene_mars.boxes
        );
        assert!(
            !scene_mars.boxes.iter().any(|b| b.rect == rect_cyclone && b.kind == HighlightKind::PrimaryBuy),
            "Mars without passive-CD carrier must NEVER PrimaryBuy +1200g charge-attached Cyclone: {:?}",
            scene_mars.boxes
        );
        assert!(
            scene_mars.boxes.iter().any(|b| b.rect == rect_cyclone && b.kind == HighlightKind::OverpricedPartWarn),
            "Mars +1200g charge-attached Cyclone should emit OverpricedPartWarn: {:?}",
            scene_mars.boxes
        );

        // 4. Right panel `build_midway_section_vms`: Mars without passive-CD carrier must NOT mark
        //    `item_extra_charge` as recommended and must NEVER show Wind Waker / Cyclone badge.
        let vms_mars = build_midway_section_vms(&db, &sess, &sess.board, Language::ZhCn);
        let row_mars = vms_mars
            .augments
            .iter()
            .find(|r| r.affix_id == "item_extra_charge")
            .expect("item_extra_charge present in optional pool");
        assert!(!row_mars.is_recommended, "Mars without passive-CD item must not recommend item_extra_charge");
        assert!(
            !row_mars.carrier_badge.contains("风之杖") && !row_mars.carrier_badge.contains("吹风"),
            "Right panel must NEVER attach Wind Waker/Cyclone badge: {}",
            row_mars.carrier_badge
        );

        // 5. Echo Sabre holder: `item_extra_charge` gets PassiveCharge high-value recommendation & buys in shop!
        let bag_echo = vec!["item_echo_sabre".to_string()];
        let ctx_echo = AugmentCtx {
            hero_npc: "npc_dota_hero_legion_commander",
            archetype_id: "",
            round: 8,
            bag: &bag_echo,
            item_slots: None,
            starred_targets: &bag_echo,
            ..Default::default()
        };
        let eval_echo = evaluate_augment(&db, &ctx_echo, "item_extra_charge", 4, false, 2400, false, false);
        assert!(eval_echo.is_passive_charge_synergy && eval_echo.is_high_value);
        let mut sess_echo = MidwaySession::new(&db, std::collections::BTreeMap::new(), false);
        sess_echo.select_hero(&db, "npc_dota_hero_legion_commander");
        sess_echo.bag = bag_echo.clone();
        let vms_echo = build_midway_section_vms(&db, &sess_echo, &sess_echo.board, Language::ZhCn);
        let row_echo = vms_echo
            .augments
            .iter()
            .find(|r| r.affix_id == "item_extra_charge")
            .expect("item_extra_charge row for LC");
        assert!(row_echo.is_recommended, "Echo Sabre holder must recommend item_extra_charge");
        assert!(
            row_echo.carrier_badge.contains("回音战刃"),
            "Echo Sabre holder badge should highlight Echo Sabre: {}",
            row_echo.carrier_badge
        );
    }

    #[test]
    fn v070_646_lto_socket_tools_pure_data_ev() {
        use crate::core::midway::MidwaySession;

        let db = real_db();
        let hero = "npc_dota_hero_mars";
        let arch = "mars_mars_gods_rebuke";
        let mut sess = MidwaySession::new(&db, std::collections::BTreeMap::new(), false);
        sess.select_hero(&db, hero);
        sess.select_archetype_id(&db, arch);
        let kit_items: Vec<String> = sess
            .board
            .active_kit()
            .unwrap()
            .slots
            .iter()
            .map(|s| s.item_id.clone())
            .collect();
        let targets = derive_active_targets(&sess.board, &db, 8);
        let rect_lto = NormRect { x: 0.72, y: 0.22, w: 0.142, h: 0.093 };

        let run_lto = |tool_id: &str, price: i32, bag: &[String], augs: &[OwnAug], cols: Vec<ShopPlanColumn>, gold: i32| {
            plan_shop_overlay(ShopPlanInput {
                db: &db,
                board: &sess.board,
                targets: &targets,
                bag,
                item_slots: None,
                starred_targets: &kit_items,
                pinned_extra_items: &[],
                starred_augments: &[],
                gold,
                round: 8,
                diff: 6,
                shop_factor: 1.0,
                lives: 3,
                has_shard: false,
                has_scepter: false,
                souvenirs: &[],
                used_sockets: &[],
                owned_skill_stacks: &[],
                owned_augs: augs,
                columns: cols,
                crafts: vec![],
                offers: vec![ShopPlanOffer {
                    item_id: tool_id.into(),
                    price,
                    was_price: price,
                    lto: true,
                    tier: 0,
                    has_penalty: false,
                    rect: rect_lto,
                }],
                aug_pinned: None,
                first_aug_rect: None,
                life_offer: None,
                reroll: None,
                unread: 0,
                unread_elapsed_ms: 0,
            })
        };

        // 1. Cleanse positive: permanent Kit item (Wind Waker) with heavy Eldritch curse (-1.0% -> 575g >= 500g)
        let bag_ww = vec!["item_wind_waker".to_string()];
        let heavy_curse = vec![OwnAug {
            id: "item_dark_carnival_affix_eldritch_spell_amplification".into(),
            tier: 1,
            on: Some("item_wind_waker".into()),
        }];
        let s_cleanse_pos = run_lto(SOCKET_TOOL_CLEANSE, 500, &bag_ww, &heavy_curse, vec![], 2000);
        assert!(
            s_cleanse_pos.boxes.iter().any(|b| b.rect == rect_lto && b.kind == HighlightKind::PrimaryBuy),
            "Cleanse MUST buy when permanent Kit item has heavy Eldritch curse (-1.0%): {:?}",
            s_cleanse_pos.boxes
        );

        // 2. Cleanse negative: uncursed bag, disposable transition item cursed, or mild curse (-0.2%)
        let s_cleanse_empty = run_lto(SOCKET_TOOL_CLEANSE, 500, &bag_ww, &[], vec![], 2000);
        assert!(s_cleanse_empty.boxes.is_empty(), "Uncursed bag must NEVER buy cleanse");

        let bag_disp = vec!["item_boots_of_elves".to_string()];
        let disp_curse = vec![OwnAug {
            id: "item_dark_carnival_affix_eldritch_spell_amplification".into(),
            tier: 1,
            on: Some("item_boots_of_elves".into()),
        }];
        let s_cleanse_disp = run_lto(SOCKET_TOOL_CLEANSE, 500, &bag_disp, &disp_curse, vec![], 2000);
        assert!(s_cleanse_disp.boxes.is_empty(), "Curse on non-Kit transition item must NEVER buy cleanse");

        let mild_curse = vec![OwnAug {
            id: "item_dark_carnival_affix_eldritch_item_gold_cost".into(),
            tier: 1,
            on: Some("item_wind_waker".into()),
        }];
        let s_cleanse_mild = run_lto(SOCKET_TOOL_CLEANSE, 500, &bag_ww, &mild_curse, vec![], 2000);
        assert!(s_cleanse_mild.boxes.is_empty(), "Mild -0.2% curse (175g < 500g) must NEVER buy cleanse");

        // 3. Upgrade positive: permanent Kit item holds T2 `support_all` (lift +9.02%, rel 0.667 -> ~3008g > 1500g)
        let upg_aug = vec![OwnAug {
            id: "item_dark_carnival_affix_support_all".into(),
            tier: 2,
            on: Some("item_wind_waker".into()),
        }];
        let s_upg_pos = run_lto(SOCKET_TOOL_UPGRADE, 1500, &bag_ww, &upg_aug, vec![], 2500);
        assert!(
            s_upg_pos.boxes.iter().any(|b| b.rect == rect_lto && b.kind == HighlightKind::PrimaryBuy),
            "Upgrade MUST buy for T2 support_all on permanent Wind Waker: {:?}",
            s_upg_pos.boxes
        );

        // 4. Upgrade negative: empty bag OR already maxed T4
        let s_upg_empty = run_lto(SOCKET_TOOL_UPGRADE, 1200, &[], &[], vec![], 2500);
        assert!(s_upg_empty.boxes.is_empty(), "Empty bag must NEVER buy upgrade tool");
        let maxed_aug = vec![OwnAug {
            id: "item_dark_carnival_affix_support_all".into(),
            tier: 4,
            on: Some("item_wind_waker".into()),
        }];
        let s_upg_t4 = run_lto(SOCKET_TOOL_UPGRADE, 1200, &bag_ww, &maxed_aug, vec![], 2500);
        assert!(s_upg_t4.boxes.is_empty(), "T4 maxed augment must NEVER buy upgrade tool");

        // 5. Extract positive: core high-lift augment on disposable non-Kit item + open socket on permanent Wind Waker
        let bag_ext = vec!["item_wind_waker".to_string(), "item_boots_of_elves".to_string()];
        let ext_aug = vec![OwnAug {
            id: "item_dark_carnival_affix_mars_gods_rebuke_dc_crit_mult".into(),
            tier: 2,
            on: Some("item_boots_of_elves".into()),
        }];
        let s_ext_pos = run_lto(SOCKET_TOOL_EXTRACT, 500, &bag_ext, &ext_aug, vec![], 2000);
        assert!(
            s_ext_pos.boxes.iter().any(|b| b.rect == rect_lto && b.kind == HighlightKind::PrimaryBuy),
            "Extract MUST buy when core augment sits on disposable transition with open permanent socket: {:?}",
            s_ext_pos.boxes
        );

        // 6. Duplicate positive vs negative: high-lift core augment (`support_all`, +9.02%) vs low-lift (`mars_spear_dc_stun_duration`)
        let dup_pos = vec![OwnAug {
            id: "item_dark_carnival_affix_support_all".into(),
            tier: 3,
            on: Some("item_wind_waker".into()),
        }];
        let s_dup_pos = run_lto(SOCKET_TOOL_DUPLICATE, 3125, &bag_ww, &dup_pos, vec![], 4000);
        let stack_decay = db.affix_stack_decay("support_all");
        let expected_dup_ev = (db.arch_aug_utility(hero, arch, "support_all") * 500.0 + TIER_POINTS[3] * 180.0) * stack_decay;
        assert_eq!(
            s_dup_pos.boxes.iter().any(|b| b.rect == rect_lto && b.kind == HighlightKind::PrimaryBuy),
            expected_dup_ev > 3125.0,
            "Duplicate must match exact direct_gold * stack_decay ({expected_dup_ev:.1}) > 3125g"
        );
        let dup_neg = vec![OwnAug {
            id: "item_dark_carnival_affix_mars_spear_dc_stun_duration".into(),
            tier: 1,
            on: Some("item_wind_waker".into()),
        }];
        let s_dup_neg = run_lto(SOCKET_TOOL_DUPLICATE, 3125, &bag_ww, &dup_neg, vec![], 4000);
        assert!(s_dup_neg.boxes.is_empty(), "Weak augment must NEVER buy 3125g duplicate tool");

        // 7. Budget collision: low-net-EV cleanse (575-500=+75g) must NOT crowd out an affordable core Kit item!
        let col_rect = NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 };
        let core_col = vec![ShopPlanColumn {
            item_id: "item_ultimate_scepter".into(),
            total_price: 2000,
            pinned: Some(false),
            header_rect: col_rect,
            parts: vec![],
        }];
        let s_collide = run_lto(SOCKET_TOOL_CLEANSE, 500, &bag_ww, &heavy_curse, core_col, 2200);
        assert!(
            !s_collide.boxes.iter().any(|b| b.rect == rect_lto && b.kind == HighlightKind::PrimaryBuy),
            "Cleanse (+75g net EV) must NOT crowd out affordable core Scepter: {:?}",
            s_collide.boxes
        );
        assert!(
            s_collide.boxes.iter().any(|b| b.rect == col_rect && b.kind == HighlightKind::PrimaryBuy),
            "Core Scepter must win budget over low-net-EV cleanse: {:?}",
            s_collide.boxes
        );
    }

    #[test]
    fn v070_657_custom_items_mode_full_step0_to_4_engine_rinko_scenario() {
        use crate::core::i18n::Language;
        use crate::core::midway::recommend::build_midway_section_vms;
        use crate::core::midway::MidwaySession;

        let db = real_db();
        let hero = "npc_dota_hero_sniper";
        let mut sess = MidwaySession::new(&db, std::collections::BTreeMap::new(), false);
        sess.select_hero(&db, hero);

        // Verify `import_active_kit_to_custom` & `clear_custom_items` session actions
        sess.import_active_kit_to_custom(&db);
        assert!(sess.items_mode().is_custom());
        assert!(!sess.current_stars().is_empty());
        sess.clear_custom_items(&db);
        assert!(sess.current_stars().is_empty());

        // Rinko's exact 6 custom items (NO Moon Shard / NO Watcher's Gaze!):
        let rinko_custom: Vec<String> = vec![
            "item_power_treads".into(),
            "item_greater_crit".into(),
            "item_mjollnir".into(),
            "item_hydras_breath".into(),
            "item_butterfly".into(),
            "item_dc_ballista".into(),
        ];
        for id in &rinko_custom {
            sess.toggle_star(&db, id);
        }
        sess.set_items_mode(&db, MidwaySectionMode::Custom);

        let kit_targets = derive_active_targets(&sess.board, &db, 7);
        let rect_moon_shard = NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 };
        let rect_point_booster = NormRect { x: 0.14, y: 0.36, w: 0.136, h: 0.056 };
        let rect_eaglesong = NormRect { x: 0.30, y: 0.36, w: 0.136, h: 0.056 };
        let rect_ballista = NormRect { x: 0.46, y: 0.19, w: 0.136, h: 0.102 };
        let rect_life = NormRect { x: 0.72, y: 0.738, w: 0.142, h: 0.100 };
        let rect_charge = NormRect { x: 0.72, y: 0.34, w: 0.142, h: 0.124 };

        // 1. Custom build runs full Step 0–4:
        //    - Moon Shard column & Watcher's Gaze part (Point Booster, NOT in custom 6) are NEVER bought!
        //    - Eaglesong (Butterfly part, IN custom 6) gets `PrimaryBuy` (`Buy 1/2`), NOT flat `ExtraPin`!
        //    - Early Ballista (unaffordable 6200g antique in custom 6) gets `SuggestPin`!
        //    - `lives == 1` buy-life works normally in Custom mode!
        //    - `item_extra_charge` recognizes Ballista from custom 6 as `PassiveCharge` carrier!
        let scene = plan_shop_overlay_with_modes(
            ShopPlanInput {
                db: &db,
                board: &sess.board,
                targets: &kit_targets,
                bag: &["item_power_treads".into()],
                item_slots: None,
                starred_targets: &[],
                pinned_extra_items: &rinko_custom,
                starred_augments: &[],
                gold: 4800,
                round: 5,
                diff: 6,
                shop_factor: 1.0,
                lives: 1,
                has_shard: false,
                has_scepter: false,
                souvenirs: &[],
                used_sockets: &[],
                owned_skill_stacks: &[],
                owned_augs: &[],
                columns: vec![
                    ShopPlanColumn {
                        item_id: "item_moon_shard".into(),
                        total_price: 4000,
                        pinned: Some(false),
                        header_rect: rect_moon_shard,
                        parts: vec![ShopPlanPart {
                            item_id: "item_point_booster".into(),
                            price: 1200,
                            owned: false,
                            cursed: false,
                            eldritch_text: None,
                            rect: rect_point_booster,
                            aug_rect: None,
                            aug: None,
                        }],
                    },
                    ShopPlanColumn {
                        item_id: "item_butterfly".into(),
                        total_price: 5450,
                        pinned: Some(false),
                        header_rect: NormRect { x: 0.30, y: 0.19, w: 0.136, h: 0.102 },
                        parts: vec![ShopPlanPart {
                            item_id: "item_eagle".into(),
                            price: 2800,
                            owned: false,
                            cursed: false,
                            eldritch_text: None,
                            rect: rect_eaglesong,
                            aug_rect: None,
                            aug: None,
                        }],
                    },
                    ShopPlanColumn {
                        item_id: "item_dc_ballista".into(),
                        total_price: 6200,
                        pinned: Some(false),
                        header_rect: rect_ballista,
                        parts: vec![],
                    },
                ],
                crafts: vec![],
                offers: vec![ShopPlanOffer {
                    item_id: "item_dark_carnival_affix_item_extra_charge".into(),
                    price: 1800,
                    was_price: 1800,
                    lto: false,
                    tier: 4,
                    has_penalty: false,
                    rect: rect_charge,
                }],
                aug_pinned: Some(false),
                first_aug_rect: Some(rect_charge),
                life_offer: Some((1000, false, rect_life)),
                reroll: None,
                unread: 0,
                unread_elapsed_ms: 0,
            },
            MidwaySectionMode::Custom,
            MidwaySectionMode::Kit,
        );
        assert!(
            !scene.boxes.iter().any(|b| b.rect == rect_moon_shard || b.rect == rect_point_booster),
            "Moon Shard / Point Booster (excluded from Rinko custom build) must NEVER be highlighted: {:?}",
            scene.boxes
        );
        assert!(
            scene.boxes.iter().any(|b| b.rect == rect_eaglesong && b.kind == HighlightKind::PrimaryBuy),
            "Butterfly Eaglesong part in Custom build must emit PrimaryBuy: {:?}",
            scene.boxes
        );
        assert!(
            scene.boxes.iter().any(|b| b.rect == rect_ballista && b.kind == HighlightKind::SuggestPin),
            "Unaffordable Ballista antique in Custom build must emit SuggestPin: {:?}",
            scene.boxes
        );
        assert!(
            scene.boxes.iter().any(|b| b.rect == rect_life && b.kind == HighlightKind::PrimaryBuy),
            "1-life survival buy must stay active in Custom items mode: {:?}",
            scene.boxes
        );

        // 2. Right panel in Custom mode recognizes Ballista from `pinned_extra_items` for `item_extra_charge`!
        let vms = build_midway_section_vms(&db, &sess, &sess.board, Language::ZhCn);
        let charge_row = vms
            .augments
            .iter()
            .find(|r| r.affix_id == "item_extra_charge")
            .expect("item_extra_charge row");
        assert!(charge_row.is_recommended, "Custom build containing Ballista must recommend item_extra_charge");
        assert!(
            charge_row.carrier_badge.contains("弩炮"),
            "Custom build containing Ballista must show Ballista badge: {}",
            charge_row.carrier_badge
        );

        // 3. Empty Custom build NEVER falls back to preset Kit #1 items, yet keeps life buy active!
        let preset_item0 = sess.board.active_kit().unwrap().slots[0].item_id.clone();
        let rect_preset0 = NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 };
        let scene_empty_custom = plan_shop_overlay_with_modes(
            ShopPlanInput {
                db: &db,
                board: &sess.board,
                targets: &kit_targets,
                bag: &[],
                item_slots: None,
                starred_targets: &[],
                pinned_extra_items: &[],
                starred_augments: &[],
                gold: 5000,
                round: 5,
                diff: 6,
                shop_factor: 1.0,
                lives: 0,
                has_shard: false,
                has_scepter: false,
                souvenirs: &[],
                used_sockets: &[],
                owned_skill_stacks: &[],
                owned_augs: &[],
                columns: vec![ShopPlanColumn {
                    item_id: preset_item0,
                    total_price: 1400,
                    pinned: Some(false),
                    header_rect: rect_preset0,
                    parts: vec![],
                }],
                crafts: vec![],
                offers: vec![],
                aug_pinned: None,
                first_aug_rect: None,
                life_offer: Some((1000, false, rect_life)),
                reroll: None,
                unread: 0,
                unread_elapsed_ms: 0,
            },
            MidwaySectionMode::Custom,
            MidwaySectionMode::Kit,
        );
        assert!(
            !scene_empty_custom.boxes.iter().any(|b| b.rect == rect_preset0),
            "Empty Custom mode must NEVER silently fall back to preset Kit #1: {:?}",
            scene_empty_custom.boxes
        );
        assert!(
            scene_empty_custom.boxes.iter().any(|b| b.rect == rect_life && b.kind == HighlightKind::PrimaryBuy),
            "0-life survival buy must stay active even with empty Custom build: {:?}",
            scene_empty_custom.boxes
        );
    }

    #[test]
    fn v070_674_mars_excess_tier_scaling_overpriced_parts_and_support_adjacent_picker() {
        use crate::core::midway::augment::{
            affix_tier_rel_scale, evaluate_augment_gold_value, AugmentCtx,
        };
        use crate::core::midway::data::SkillAffinity;
        use crate::core::midway::mom_place::{PixelRect, Place};
        use crate::core::midway::pregame::{
            resolve_socket_picker_overlay_full, socket_picker_gear_rect, ScannedSocketGear,
            SocketPickerKind, SocketSlotVisual,
        };
        use crate::core::midway::{MidwaySession, OwnAug};

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway_data.json");
        let hero = "npc_dota_hero_mars";
        let arch = "mars_mars_gods_rebuke";
        let mut sess = MidwaySession::new(&db, std::collections::BTreeMap::new(), false);
        sess.select_hero(&db, hero);
        assert_eq!(sess.selected_archetype_id, arch);

        // 1. Signature skill guarantee: `mars_gods_rebuke_dc` MUST be CoreSkill in `mars_mars_gods_rebuke`
        let prof = db.classify_arch_skills(hero, arch);
        let (rebuke_aff, _) =
            db.classify_affix_affinity(hero, arch, &prof, "mars_gods_rebuke_dc_crit_mult");
        assert_eq!(
            rebuke_aff,
            SkillAffinity::CoreSkill,
            "Signature skill mars_gods_rebuke_dc must be guaranteed CoreSkill: {:?}",
            prof
        );

        // 2. Baseline centering + real T1..T4 tier scaling:
        //    - Negative-excess CoreSkill (`mars_arena_of_blood_dc_health_regen`) gets NO positive snowball.
        //    - T4 scales strictly higher than T1 on linear affixes (`item_stat_bonus`).
        //    - Standalone right-column scrolls only buy genuine high-excess affixes (arena_level,
        //      rebuke_crit_mult T3/T4, item_stat_bonus T3/T4), NOT mediocre T1/T2 spear/bulwark spam!
        let kit_items: Vec<String> = sess.board.kits[0].kit.items.to_vec();
        let bag = vec!["item_ristuls_devotion".to_string(), "item_wind_waker".to_string()];
        let ctx = AugmentCtx {
            hero_npc: hero,
            archetype_id: arch,
            round: 6,
            bag: &bag,
            item_slots: None,
            starred_targets: &kit_items,
            ..Default::default()
        };
        let gv_arena_regen = evaluate_augment_gold_value(
            &db,
            &ctx,
            &prof,
            "mars_arena_of_blood_dc_health_regen",
            3,
            false,
            800,
        );
        assert!(
            gv_arena_regen.snowball_gold <= 0.0,
            "Negative-excess CoreSkill must NEVER receive positive snowball_gold: {gv_arena_regen:?}"
        );
        assert!(
            gv_arena_regen.is_overpriced_offbuild,
            "+800g mars_arena_of_blood_dc_health_regen attached to a part must trigger OverpricedPartWarn: {gv_arena_regen:?}"
        );
        let gv_spear_stun = evaluate_augment_gold_value(
            &db,
            &ctx,
            &prof,
            "mars_spear_dc_stun_duration",
            4,
            false,
            1200,
        );
        assert!(
            gv_spear_stun.is_overpriced_offbuild,
            "+1200g mars_spear_dc_stun_duration attached to a part must trigger OverpricedPartWarn: {gv_spear_stun:?}"
        );
        assert!(
            affix_tier_rel_scale("item_stat_bonus", 4) > affix_tier_rel_scale("item_stat_bonus", 1) * 2.5,
            "T4 item_stat_bonus must scale dramatically higher than T1"
        );

        let targets = derive_active_targets(&sess.board, &db, 6);
        let rect_offer = |idx: usize| NormRect {
            x: 0.72,
            y: 0.20 + idx as f32 * 0.12,
            w: 0.142,
            h: 0.11,
        };
        let shop_offers = vec![
            ShopPlanOffer {
                item_id: "item_dark_carnival_affix_mars_arena_of_blood_dc_level".into(),
                price: 1600,
                was_price: 1600,
                lto: false,
                tier: 3,
                has_penalty: false,
                rect: rect_offer(0),
            },
            ShopPlanOffer {
                item_id: "item_dark_carnival_affix_mars_bulwark_dc_redirect_speed_penatly".into(),
                price: 500,
                was_price: 500,
                lto: false,
                tier: 1,
                has_penalty: false,
                rect: rect_offer(1),
            },
            ShopPlanOffer {
                item_id: "item_dark_carnival_affix_mars_spear_dc_damage".into(),
                price: 500,
                was_price: 500,
                lto: false,
                tier: 1,
                has_penalty: false,
                rect: rect_offer(2),
            },
            ShopPlanOffer {
                item_id: "item_dark_carnival_affix_item_stat_bonus".into(),
                price: 1600,
                was_price: 1600,
                lto: false,
                tier: 3,
                has_penalty: false,
                rect: rect_offer(3),
            },
            ShopPlanOffer {
                item_id: "item_dark_carnival_affix_support_all".into(),
                price: 1600,
                was_price: 1600,
                lto: false,
                tier: 3,
                has_penalty: false,
                rect: rect_offer(4),
            },
        ];
        // Owned Ristul's Devotion only holds 1 T1 Spear -> 1600g support_all MUST NOT be bought!
        let weak_owned = vec![OwnAug {
            id: "item_dark_carnival_affix_mars_spear_dc_stun_duration".into(),
            tier: 1,
            on: Some("item_ristuls_devotion".into()),
        }];
        let rect_part_bad = NormRect { x: 0.14, y: 0.36, w: 0.136, h: 0.056 };
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &kit_items,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 10000,
            round: 6,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[("item_ristuls_devotion".into(), 2)],
            owned_skill_stacks: &[],
            owned_augs: &weak_owned,
            columns: vec![],
            crafts: vec![],
            offers: shop_offers,
            aug_pinned: Some(false),
            first_aug_rect: Some(rect_offer(0)),
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene.boxes.iter().any(|b| b.rect == rect_offer(0) && b.kind == HighlightKind::PrimaryBuy),
            "True god-tier T3 arena_level must BUY: {:?}",
            scene.boxes
        );
        assert!(
            !scene.boxes.iter().any(|b| b.rect == rect_offer(1) && b.kind == HighlightKind::PrimaryBuy),
            "Mediocre T1 bulwark_speed_penatly must NOT buy: {:?}",
            scene.boxes
        );
        assert!(
            !scene.boxes.iter().any(|b| b.rect == rect_offer(2) && b.kind == HighlightKind::PrimaryBuy),
            "Mediocre T1 spear_damage must NOT buy after baseline centering + tier scaling + 500g occ: {:?}",
            scene.boxes
        );
        assert!(
            scene.boxes.iter().any(|b| b.rect == rect_offer(3) && b.kind == HighlightKind::PrimaryBuy),
            "High-excess T3 item_stat_bonus must BUY: {:?}",
            scene.boxes
        );
        assert!(
            !scene.boxes.iter().any(|b| b.rect == rect_offer(4) && b.kind == HighlightKind::PrimaryBuy),
            "T3 support_all (1600g) must NOT buy when Ristul's only holds T1 spear_stun: {:?}",
            scene.boxes
        );

        // 2b. Left-column overpriced part avoidance (even for CoreSkill negative-excess affixes!)
        //     + preserves reroll hint when no other clean buyable part exists and gold allows reroll.
        let rect_reroll = NormRect { x: 0.72, y: 0.85, w: 0.14, h: 0.05 };
        let scene_part = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &kit_items,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 4100,
            round: 6,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[("item_ristuls_devotion".into(), 2)],
            owned_skill_stacks: &[],
            owned_augs: &weak_owned,
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_bloodstone".into(),
                    total_price: 4400,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![ShopPlanPart {
                        item_id: "item_point_booster".into(),
                        price: 2000, // 1200 base + 800 T3 markup
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: rect_part_bad,
                        aug_rect: None,
                        aug: Some(ShopPlanAug {
                            affix_id: "item_dark_carnival_affix_mars_arena_of_blood_dc_health_regen".into(),
                            tier: 3,
                            has_penalty: false,
                        }),
                    }],
                },
                ShopPlanColumn {
                    item_id: "item_butterfly".into(),
                    total_price: 5450,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.30, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_monkey_king_bar".into(),
                    total_price: 4700,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.46, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![],
                },
            ],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((200, 0, rect_reroll)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_part.boxes.iter().any(|b| b.rect == rect_part_bad && b.kind == HighlightKind::OverpricedPartWarn),
            "CoreSkill negative-excess +800g part (`arena_health_regen`) must emit OverpricedPartWarn: {:?}",
            scene_part.boxes
        );
        assert!(
            !scene_part.boxes.iter().any(|b| b.rect == rect_part_bad && b.kind == HighlightKind::PrimaryBuy),
            "Overpriced bad-affix part must NOT be marked green PrimaryBuy: {:?}",
            scene_part.boxes
        );
        assert!(
            scene_part.show_reroll_hint,
            "When only an overpriced bad-affix part sits on shelf and surplus gold covers reroll, reroll hint must remain active"
        );

        // 3. `support_adjacent` in 3×3 Apply modal:
        //    Ristul's Devotion (6 sockets, slot 0):
        //      k=0 filled T4 `mars_gods_rebuke_dc_crit_mult`,
        //      k=1 EMPTY (sandwiched between k=0 and k=2!),
        //      k=2 filled T4 `item_stat_bonus`,
        //      k=3..5 EMPTY (k=3 only touches k=2 on left; k=5 is edge slot!).
        //    Must highlight EXACT single circular socket `k = 1` via `socket_picker_gear_rect`!
        let place = Place::of(PixelRect::new(0, 0, 3840, 2160));
        let mut slots: [Option<String>; 9] = Default::default();
        slots[0] = Some("item_ristuls_devotion".into());
        let mut vis = [SocketSlotVisual::default(); 9];
        vis[0] = SocketSlotVisual { filled: 2, empty: 4 };
        let mut det: [Vec<ScannedSocketGear>; 9] = Default::default();
        let rebuke_icon = db
            .aug_icon_id("item_dark_carnival_affix_mars_gods_rebuke_dc_crit_mult", "mars_gods_rebuke_dc")
            .or_else(|| db.aug_icon_id("mars_gods_rebuke_dc_crit_mult", ""));
        let stat_icon = db
            .aug_icon_id("item_dark_carnival_affix_item_stat_bonus", "")
            .or_else(|| db.aug_icon_id("item_stat_bonus", ""));
        det[0] = vec![
            ScannedSocketGear {
                socket_k: 0,
                tier: 4,
                is_pure_eldritch: false,
                is_cursed: false,
                matched_icon_id: rebuke_icon,
            },
            ScannedSocketGear {
                socket_k: 2,
                tier: 4,
                is_pure_eldritch: false,
                is_cursed: false,
                matched_icon_id: stat_icon,
            },
        ];
        let tracked = vec![
            OwnAug {
                id: "item_dark_carnival_affix_mars_gods_rebuke_dc_crit_mult".into(),
                tier: 4,
                on: Some("item_ristuls_devotion".into()),
            },
            OwnAug {
                id: "item_dark_carnival_affix_item_stat_bonus".into(),
                tier: 4,
                on: Some("item_ristuls_devotion".into()),
            },
        ];
        let adj_ov = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &sess.board,
            hero,
            10,
            &slots,
            &bag,
            false,
            false,
            &[],
            &[],
            Some(&vis),
            Some(&det),
            &tracked,
            "item_dark_carnival_affix_support_adjacent",
            4,
            "相邻增幅",
            &[],
            &[],
            0.0,
        );
        assert_eq!(adj_ov.kind, SocketPickerKind::BestItem);
        assert_eq!(adj_ov.target_slot, Some(0));
        assert_eq!(
            adj_ov.target_socket_k,
            Some(1),
            "support_adjacent must pick interior empty socket k=1 flanking k=0 & k=2: {adj_ov:?}"
        );
        let exp_k1 = socket_picker_gear_rect(&place, 0, 1);
        assert!(
            (adj_ov.rect.x - exp_k1.x).abs() < 1e-4 && (adj_ov.rect.y - exp_k1.y).abs() < 1e-4,
            "support_adjacent rect must match exact single-socket gear rect k=1: got {:?}, exp {:?}",
            adj_ov.rect,
            exp_k1
        );
    }

    #[test]
    fn v074_fix1_sniper_headshot_vs_grenade_lto_null_talisman_shop_plan() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let hero = "npc_dota_hero_sniper";
        let r2_bag = vec!["item_boots".to_string(), "item_blight_stone".to_string()];
        let lto_rect = NormRect { x: 0.76, y: 0.20, w: 0.08, h: 0.08 };

        let run_lto = |arch_id: &str, lto_item_id: &str| -> OverlayScene {
            let mut sess = crate::core::midway::MidwaySession::new_with_prefs(
                &db,
                crate::core::model::MidwayPrefs::default(),
                false,
            );
            sess.select_hero(&db, hero);
            sess.select_archetype_id(&db, arch_id);
            sess.set_round_manual(&db, 2, 1000);
            let mut shop_avail = HashSet::new();
            shop_avail.insert(lto_item_id.to_string());
            let targets = derive_active_targets_for_shop(&sess.board, &db, &r2_bag, &shop_avail, 2);
            plan_shop_overlay(ShopPlanInput {
                db: &db,
                board: &sess.board,
                targets: &targets,
                bag: &r2_bag,
                item_slots: None,
                starred_targets: &[],
                pinned_extra_items: &[],
                starred_augments: &[],
                gold: 600,
                round: 2,
                diff: 5,
                shop_factor: 1.0,
                lives: 3,
                has_shard: false,
                has_scepter: false,
                souvenirs: &[],
                used_sockets: &[],
                owned_skill_stacks: &[],
                owned_augs: &[],
                columns: vec![],
                crafts: vec![],
                offers: vec![ShopPlanOffer {
                    item_id: lto_item_id.to_string(),
                    price: 404,
                    was_price: 505,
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
            })
        };

        // 1. Sniper Headshot R2 + LTO Null Talisman 404g -> MUST NOT highlight Buy 1!
        let sc_hs_null = run_lto("sniper_sniper_headshot_damage", "item_null_talisman");
        assert!(
            !sc_hs_null.boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy),
            "Sniper Headshot R2 must NOT buy off-build LTO Null Talisman 404g: {:?}",
            sc_hs_null.boxes
        );

        // 2. Sniper Headshot R2 + LTO Wraith Band 404g -> MUST highlight Buy 1!
        let sc_hs_wb = run_lto("sniper_sniper_headshot_damage", "item_wraith_band");
        assert!(
            sc_hs_wb
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::PrimaryBuy && b.tag == OverlayTag::Buy(1)),
            "Sniper Headshot R2 MUST buy LTO Wraith Band 404g: {:?}",
            sc_hs_wb.boxes
        );

        // 3. Sniper Concussive Grenade R2 + LTO Null Talisman 404g -> MUST highlight Buy 1!
        let sc_gr_null = run_lto("sniper_sniper_concussive_grenade", "item_null_talisman");
        assert!(
            sc_gr_null
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::PrimaryBuy && b.tag == OverlayTag::Buy(1)),
            "Sniper Concussive Grenade R2 (+12.0 null_talisman) MUST buy LTO Null Talisman 404g: {:?}",
            sc_gr_null.boxes
        );
    }

    #[test]
    fn v074_fix2_step3d_pin_uses_intermediate_own_p50_for_lesser_crit() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let hero = "npc_dota_hero_sniper";
        let mut sess = crate::core::midway::MidwaySession::new_with_prefs(
            &db,
            crate::core::model::MidwayPrefs::default(),
            false,
        );
        sess.select_hero(&db, hero);
        sess.select_archetype_id(&db, "sniper_sniper_headshot_damage");
        sess.set_round_manual(&db, 3, 1000);

        // Reproduce screenshot 2: R3, gold=12, holding boots + blight_stone + broadsword,
        // shop column offers item_lesser_crit (560g remaining, unpinned, 0 pinned slots).
        let bag = vec![
            "item_boots".to_string(),
            "item_blight_stone".to_string(),
            "item_broadsword".to_string(),
        ];
        let mut shop_avail = HashSet::new();
        shop_avail.insert("item_lesser_crit".to_string());
        let targets = derive_active_targets_for_shop(&sess.board, &db, &bag, &shop_avail, 3);
        let col_rect = NormRect { x: 0.24, y: 0.22, w: 0.14, h: 0.08 };

        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &[],
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 12,
            round: 3,
            diff: 5,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![ShopPlanColumn {
                item_id: "item_lesser_crit".to_string(),
                total_price: 560,
                pinned: Some(false),
                header_rect: col_rect,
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
            scene.boxes.iter().any(|b| {
                b.kind == HighlightKind::SuggestPin
                    && b.tag == OverlayTag::Pin
                    && (b.rect.x - col_rect.x).abs() < 1e-4
            }),
            "R3 gold=12 with Broadsword & 560g Crystalys column MUST emit Pin suggestion (p50=6, t_wait=1.0): {:?}",
            scene.boxes
        );
    }

    #[test]
    fn v074_fix4_r8_backpack_parts_pinned_reserve_stash_separation_and_souvenir_high_ev_guard() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let hero = "npc_dota_hero_sniper";
        let mut sess = crate::core::midway::MidwaySession::new_with_prefs(
            &db,
            crate::core::model::MidwayPrefs::default(),
            false,
        );
        sess.select_hero(&db, hero);
        sess.set_round_manual(&db, 8, 1000);

        // Build custom targets containing both Hydra's Breath (pinned core) and Satanic (needs Morbid Mask 900g).
        let starred = vec![
            "item_hydras_breath".to_string(),
            "item_satanic".to_string(),
        ];
        let main6_slots: [Option<String>; 9] = [
            Some("item_boots".into()),
            Some("item_gloves".into()),
            Some("item_belt_of_strength".into()),
            Some("item_robe".into()),
            Some("item_boots_of_elves".into()),
            Some("item_circlet".into()),
            None,
            None,
            None,
        ];
        let bag6: Vec<String> = main6_slots.iter().flatten().cloned().collect();
        let targets = derive_custom_targets_for_shop(
            &sess.board,
            &db,
            &starred,
            &bag6,
            &HashSet::new(),
            8,
        );

        let rect_hydra = NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 };
        let rect_mask = NormRect { x: 0.46, y: 0.34, w: 0.136, h: 0.056 };
        let mk_cols = |hydra_pinned: bool, hydra_total: i32| {
            vec![
                ShopPlanColumn {
                    item_id: "item_hydras_breath".into(),
                    total_price: hydra_total,
                    pinned: Some(hydra_pinned),
                    header_rect: rect_hydra,
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_dummy_col2".into(),
                    total_price: 9999,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.30, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_dummy_col3".into(),
                    total_price: 9999,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.46, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![ShopPlanPart {
                        item_id: "item_lifesteal".into(),
                        price: 900,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: rect_mask,
                        aug_rect: None,
                        aug: None,
                    }],
                },
            ]
        };

        // Scenario A: R8, gold=1235, 6 main slots full, col 0 Hydra's Breath pinned at 1850g remaining
        // (reachable next round: 1235 + round(500*1.35) = 1910 >= 1850) -> MUST reserve gold and NOT buy Morbid Mask 900g!
        let scene_a = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &bag6,
            item_slots: Some(&main6_slots),
            starred_targets: &starred,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1235,
            round: 8,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: mk_cols(true, 1850),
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
            !scene_a
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::PrimaryBuy && (b.rect.x - rect_mask.x).abs() < 1e-4),
            "Scenario A: pinned Hydra's Breath (1850g, reachable next round at R8 gold=1235) MUST block Morbid Mask 900g: {:?}",
            scene_a.boxes
        );

        // Scenario B1: Hydra's Breath unpinned -> MUST buy Morbid Mask 900g into slot 7!
        let scene_b1 = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &bag6,
            item_slots: Some(&main6_slots),
            starred_targets: &starred,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1235,
            round: 8,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: mk_cols(false, 1850),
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
            scene_b1
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::PrimaryBuy && (b.rect.x - rect_mask.x).abs() < 1e-4),
            "Scenario B1: unpinned Hydra's Breath MUST allow buying Morbid Mask 900g into slot 7: {:?}",
            scene_b1.boxes
        );

        // Scenario B2: Hydra's Breath pinned at 3950g (far beyond next-round reach) -> MUST buy Morbid Mask 900g!
        let scene_b2 = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &bag6,
            item_slots: Some(&main6_slots),
            starred_targets: &starred,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1235,
            round: 8,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: mk_cols(true, 3950),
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
            scene_b2
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::PrimaryBuy && (b.rect.x - rect_mask.x).abs() < 1e-4),
            "Scenario B2: pinned Hydra's Breath at 3950g (unreachable next round) MUST allow buying Morbid Mask 900g: {:?}",
            scene_b2.boxes
        );

        // Scenario B3: Stash separation — `bag` has 9 items (6 in `item_slots` + 3 in stash),
        // carry slots used is still 6 < 9 -> MUST allow buying Morbid Mask 900g into slot 7!
        let mut bag_with_stash = bag6.clone();
        bag_with_stash.push("item_branches".into());
        bag_with_stash.push("item_branches".into());
        bag_with_stash.push("item_branches".into());
        let scene_b3 = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &bag_with_stash,
            item_slots: Some(&main6_slots),
            starred_targets: &starred,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1235,
            round: 8,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: mk_cols(false, 1850),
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
            scene_b3
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::PrimaryBuy && (b.rect.x - rect_mask.x).abs() < 1e-4),
            "Scenario B3: 3 stash items must NOT count toward 9 carry slots: {:?}",
            scene_b3.boxes
        );

        // Scenario C: `souvenir_high_ev` negative `net_ev_gold` guard —
        // Legendary 2400g `item_dark_carnival_affix_relic_moon_glaive_bounces` with 5500g surplus
        // must NOT be auto-bought when its own `net_ev_gold <= 0.0`!
        let souv_rect = NormRect { x: 0.78, y: 0.30, w: 0.14, h: 0.12 };
        let souvs = vec!["item_dark_carnival_relic_moon_glaive".to_string()];
        let scene_souv = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &[],
            item_slots: None,
            starred_targets: &starred,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 5500,
            round: 10,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &souvs,
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: vec![],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: "item_dark_carnival_affix_relic_moon_glaive_bounces".into(),
                price: 2400,
                was_price: 2400,
                lto: false,
                tier: 4,
                has_penalty: false,
                rect: souv_rect,
            }],
            aug_pinned: Some(false),
            first_aug_rect: Some(souv_rect),
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene_souv
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::PrimaryBuy && (b.rect.x - souv_rect.x).abs() < 1e-4),
            "Scenario C: negative net_ev_gold souvenir scroll (2400g) must NOT be auto-bought even with 5500g surplus: {:?}",
            scene_souv.boxes
        );
    }

    #[test]
    fn v075_lina_god_roll_subitem_pin_buy_unpin_and_next_round_reserve() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let hero = "npc_dota_hero_lina";
        let arch = "neutral:deploy_turrets";
        let bag = vec![
            "item_boots".to_string(),
            "item_staff_of_wizardry".to_string(),
            "item_fluffy_hat".to_string(),
        ];
        let souvenirs = vec!["item_dark_carnival_relic_deploy_turrets".to_string()];
        let lina_kits = db.arch_kits(hero, arch);
        assert!(
            !lina_kits.is_empty(),
            "Lina neutral:deploy_turrets must have baked kits"
        );
        let lina_kit1 = &lina_kits[0].items;
        let star_set: HashSet<String> = lina_kit1.iter().cloned().collect();
        let board = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Magic,
            arch,
            &bag,
            &star_set,
            &HashSet::new(),
            &HashMap::new(),
        );

        let col1_rect = NormRect { x: 0.10, y: 0.20, w: 0.18, h: 0.08 };
        let col2_rect = NormRect { x: 0.32, y: 0.20, w: 0.18, h: 0.08 };
        let col3_rect = NormRect { x: 0.54, y: 0.20, w: 0.18, h: 0.08 };
        let pt_booster_rect = NormRect { x: 0.12, y: 0.36, w: 0.06, h: 0.06 };
        let alacrity_rect = NormRect { x: 0.34, y: 0.36, w: 0.06, h: 0.06 };
        let elves_rect = NormRect { x: 0.42, y: 0.36, w: 0.06, h: 0.06 };
        let robe_rect = NormRect { x: 0.56, y: 0.36, w: 0.06, h: 0.06 };
        let force_craft_rect = NormRect { x: 0.20, y: 0.72, w: 0.10, h: 0.06 };
        let reroll_rect = NormRect { x: 0.48, y: 0.80, w: 0.10, h: 0.04 };

        let mk_cols = |col1_item: &str, col3_pinned: bool| {
            vec![
                ShopPlanColumn {
                    item_id: col1_item.to_string(),
                    total_price: 2850,
                    pinned: Some(false),
                    header_rect: col1_rect,
                    parts: vec![ShopPlanPart {
                        item_id: "item_point_booster".to_string(),
                        price: 1200,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: pt_booster_rect,
                        aug_rect: None,
                        aug: None,
                    }],
                },
                ShopPlanColumn {
                    item_id: "item_yasha".to_string(),
                    total_price: 2250,
                    pinned: Some(false),
                    header_rect: col2_rect,
                    parts: vec![
                        ShopPlanPart {
                            item_id: "item_blade_of_alacrity".to_string(),
                            price: 1250,
                            owned: false,
                            cursed: false,
                            eldritch_text: None,
                            rect: alacrity_rect,
                            aug_rect: None,
                            aug: Some(ShopPlanAug {
                                affix_id: "item_dark_carnival_affix_lina_dragon_slave_damage"
                                    .to_string(),
                                tier: 1,
                                has_penalty: false,
                            }),
                        },
                        ShopPlanPart {
                            item_id: "item_boots_of_elves".to_string(),
                            price: 450,
                            owned: false,
                            cursed: false,
                            eldritch_text: None,
                            rect: elves_rect,
                            aug_rect: None,
                            aug: None,
                        },
                    ],
                },
                ShopPlanColumn {
                    item_id: "item_veil_of_discord".to_string(),
                    total_price: 1725,
                    pinned: Some(col3_pinned),
                    header_rect: col3_rect,
                    parts: vec![ShopPlanPart {
                        item_id: "item_robe".to_string(),
                        price: 1250,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: robe_rect,
                        aug_rect: Some(robe_rect),
                        aug: Some(ShopPlanAug {
                            affix_id: "item_dark_carnival_affix_relic_deploy_turrets_damage"
                                .to_string(),
                            tier: 3,
                            has_penalty: false,
                        }),
                    }],
                },
            ]
        };

        let mut shop_avail: HashSet<String> = [
            "item_dagon",
            "item_point_booster",
            "item_yasha",
            "item_blade_of_alacrity",
            "item_boots_of_elves",
            "item_veil_of_discord",
            "item_robe",
            "item_force_staff",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let targets = derive_active_targets_for_shop(&board, &db, &bag, &shop_avail, 3);

        // Scenario 1a: Lina R3 423g (unpinned) -> Col 3 (Veil w/ god-roll Robe 1250g) MUST emit Pin,
        // while Col 2 (Yasha 2250g) MUST NOT be mis-pinned.
        let scene_r3_unpinned = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: lina_kit1,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 423,
            round: 3,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &souvenirs,
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: mk_cols("item_dagon", false),
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_r3_unpinned.boxes.iter().any(|b| {
                b.kind == HighlightKind::SuggestPin
                    && b.tag == OverlayTag::Pin
                    && (b.rect.x - col3_rect.x).abs() < 1e-4
            }),
            "Scenario 1a: R3 423g MUST recommend Pin on Col 3 for god-roll Robe (1250g): {:?}",
            scene_r3_unpinned.boxes
        );
        assert!(
            !scene_r3_unpinned.boxes.iter().any(|b| {
                b.kind == HighlightKind::SuggestPin && (b.rect.x - col2_rect.x).abs() < 1e-4
            }),
            "Scenario 1a: R3 423g MUST NOT mis-pin Col 2 Yasha (2250g): {:?}",
            scene_r3_unpinned.boxes
        );

        // Scenario 1b: Once Col 3 is pinned at R3 423g -> stays pinned (no Unpin) and
        // `save_for_item_id == Some("item_robe")` (saving for 1250g Robe, NOT Veil of Discord).
        let scene_r3_pinned = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: lina_kit1,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 423,
            round: 3,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &souvenirs,
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: mk_cols("item_dagon", true),
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene_r3_pinned.boxes.iter().any(|b| {
                b.kind == HighlightKind::SuggestUnpin && (b.rect.x - col3_rect.x).abs() < 1e-4
            }),
            "Scenario 1b: pinned Col 3 with god-roll Robe MUST stay pinned at R3 423g: {:?}",
            scene_r3_pinned.boxes
        );
        assert_eq!(
            scene_r3_pinned.save_for_item_id.as_deref(),
            Some("item_robe"),
            "Scenario 1b: save_for_item_id MUST target item_robe (1250g), not Veil of Discord"
        );

        // Scenario 2: Gold = 1250g with Col 3 pinned AND Col 1 offering Scepter's plain Point Booster (1200g):
        // Step 3A MUST prioritize cross-parent god-roll Robe (1250g) over plain Point Booster, and emit Unpin on Col 3!
        shop_avail.insert("item_ultimate_scepter".to_string());
        let targets_scepter = derive_active_targets_for_shop(&board, &db, &bag, &shop_avail, 4);
        let scene_buy_and_unpin = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets_scepter,
            bag: &bag,
            item_slots: None,
            starred_targets: lina_kit1,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1250,
            round: 4,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &souvenirs,
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: mk_cols("item_ultimate_scepter", true),
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_buy_and_unpin.boxes.iter().any(|b| {
                b.kind == HighlightKind::PrimaryBuy && (b.rect.x - robe_rect.x).abs() < 1e-4
            }),
            "Scenario 2: 1250g MUST prioritize buying god-roll Robe (1250g) over plain Point Booster (1200g): {:?}",
            scene_buy_and_unpin.boxes
        );
        assert!(
            !scene_buy_and_unpin.boxes.iter().any(|b| {
                b.kind == HighlightKind::PrimaryBuy && (b.rect.x - pt_booster_rect.x).abs() < 1e-4
            }),
            "Scenario 2: 1250g MUST NOT spend gold on plain Point Booster instead of god-roll Robe: {:?}",
            scene_buy_and_unpin.boxes
        );
        assert!(
            scene_buy_and_unpin.boxes.iter().any(|b| {
                b.kind == HighlightKind::SuggestUnpin
                    && b.tag == OverlayTag::Unpin
                    && (b.rect.x - col3_rect.x).abs() < 1e-4
            }),
            "Scenario 2: after simulating purchase of god-roll Robe, Col 3 MUST emit Unpin: {:?}",
            scene_buy_and_unpin.boxes
        );

        // Scenario 3: Next-round reserve guard — Col 3 pinned, gold = 960g (enough for bottom Force Staff craft 950g,
        // short of god-roll Robe 1250g which is reachable next round): MUST protect gold, NOT buy Force Staff,
        // and keep Col 3 pinned! Also verify positive control: when Col 3 is NOT pinned, Force Staff craft IS bought.
        let mut kit_with_force = lina_kit1.to_vec();
        if !kit_with_force.iter().any(|id| id == "item_force_staff" || id == "item_hurricane_pike") {
            kit_with_force.push("item_force_staff".to_string());
        }
        let star_set_force: HashSet<String> = kit_with_force.iter().cloned().collect();
        let board_force = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Magic,
            arch,
            &bag,
            &star_set_force,
            &HashSet::new(),
            &HashMap::new(),
        );
        let targets_force = derive_active_targets_for_shop(&board_force, &db, &bag, &shop_avail, 3);
        let scene_reserve_control = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_force,
            targets: &targets_force,
            bag: &bag,
            item_slots: None,
            starred_targets: &kit_with_force,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 960,
            round: 3,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &souvenirs,
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: mk_cols("item_dagon", false),
            crafts: vec![ShopPlanCraft {
                item_id: "item_force_staff".to_string(),
                price: 950,
                rect: force_craft_rect,
            }],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_reserve_control.boxes.iter().any(|b| {
                b.kind == HighlightKind::PrimaryBuy && (b.rect.x - force_craft_rect.x).abs() < 1e-4
            }),
            "Scenario 3 positive control: unpinned Col 3 at 960g MUST allow buying Force Staff craft (950g): {:?}",
            scene_reserve_control.boxes
        );

        let scene_reserve = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_force,
            targets: &targets_force,
            bag: &bag,
            item_slots: None,
            starred_targets: &kit_with_force,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 960,
            round: 3,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &souvenirs,
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            columns: mk_cols("item_dagon", true),
            crafts: vec![ShopPlanCraft {
                item_id: "item_force_staff".to_string(),
                price: 950,
                rect: force_craft_rect,
            }],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((125, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene_reserve.boxes.iter().any(|b| {
                b.kind == HighlightKind::PrimaryBuy && (b.rect.x - force_craft_rect.x).abs() < 1e-4
            }),
            "Scenario 3: pinned god-roll Robe (1250g) reserve MUST block spending 950g on Force Staff craft: {:?}",
            scene_reserve.boxes
        );
        assert!(
            !scene_reserve.boxes.iter().any(|b| {
                b.kind == HighlightKind::SuggestUnpin && (b.rect.x - col3_rect.x).abs() < 1e-4
            }),
            "Scenario 3: Col 3 MUST remain pinned while saving for god-roll Robe: {:?}",
            scene_reserve.boxes
        );

        // Fix 1 direct check: intermediate item inherits parent value_target_id miss_drop & star while keeping own timing.
        let sniper_stars = vec!["item_greater_crit".to_string()];
        let (b_inherited, t_inherited) = compute_pin_benefit_and_wait(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &sniper_stars,
            "item_lesser_crit",
            "item_greater_crit",
            3,
            5,
            1.0,
            560,
            12,
            6,
            true,
            false,
        );
        let (b_self, t_self) = compute_pin_benefit_and_wait(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &sniper_stars,
            "item_lesser_crit",
            "item_lesser_crit",
            3,
            5,
            1.0,
            560,
            12,
            6,
            true,
            false,
        );
        assert_eq!(t_inherited, t_self, "Intermediate timing t_wait must remain identical");
        assert!(
            b_inherited > b_self,
            "Intermediate pin benefit ({b_inherited:.3}) must inherit parent target value over self ({b_self:.3})"
        );
    }
}
