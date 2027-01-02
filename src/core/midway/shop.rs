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
    collect_recipe_components, eldritch_curse_gold_cost, evaluate_augment,
    evaluate_augment_gold_value, is_augment_starred, shop_max_item_cost, AugmentCtx,
    AugmentPlacement, ITEM_AFFIX_GOLD_COST, TIER_POINTS,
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

/// Non-stacking team aura items whose duplicate value collapses when a teammate already owns one.
/// Unified with `assets/midway_data.json` `team_auras` (8 groups, 11 items).
pub const NON_STACKING_TEAM_AURA_ITEMS: &[&str] = &[
    "item_vladmir",
    "item_ristuls_devotion",
    "item_assault",
    "item_shivas_guard",
    "item_mekansm",
    "item_guardian_greaves",
    "item_pipe",
    "item_crimson_guard",
    "item_ancient_janggo",
    "item_boots_of_bearing",
    "item_dc_boots_of_bearing",
    "item_radiance",
];

/// Win-rate deduction (percentage points) applied when evaluating a duplicate non-stacking team aura.
pub const DUPLICATE_AURA_PENALTY_PP: f32 = 4.5;

/// True when `item_id` is a non-stacking team aura already covered by `teammate_auras`
/// (matched via unified `db.aura_group_of` group key / member IDs, with canonical fallback).
pub fn is_duplicate_teammate_aura(
    db: &MidwayDb,
    teammate_auras: Option<&HashSet<String>>,
    item_id: &str,
) -> bool {
    let Some(auras) = teammate_auras else {
        return false;
    };
    if auras.is_empty() {
        return false;
    }
    let canon = db.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);
    if let Some(g) = db.aura_group_of(canon) {
        return auras.contains(&g.key)
            || auras.contains(canon)
            || g.ids.iter().any(|id| auras.contains(id));
    }
    NON_STACKING_TEAM_AURA_ITEMS.contains(&canon) && auras.contains(canon)
}

/// Effective LTO delta for an item, applying EB-shrunk `arch_lto_delta` and deducting
/// `DUPLICATE_AURA_PENALTY_PP` when a teammate already holds the same non-stacking team aura.
pub fn lto_item_effective_delta(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    teammate_auras: Option<&HashSet<String>>,
    item_id: &str,
) -> Option<f32> {
    let base = db.arch_lto_delta(hero_npc, arch_id, item_id)?;
    if is_duplicate_teammate_aura(db, teammate_auras, item_id) {
        Some(base - DUPLICATE_AURA_PENALTY_PP)
    } else {
        Some(base)
    }
}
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
    should_prompt_reroll_with_pins_and_min_keep(
        is_clean_read,
        any_buy,
        no_starred_targets,
        is_final_shop,
        false,
        round,
        sim_gold,
        keep_gold,
        total_cols,
        pinned_cols,
        reroll,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn should_prompt_reroll_with_pins_and_min_keep(
    is_clean_read: bool,
    any_buy: bool,
    no_starred_targets: bool,
    is_final_shop: bool,
    kit_all_completed: bool,
    round: i32,
    sim_gold: i32,
    keep_gold: i32,
    total_cols: usize,
    pinned_cols: usize,
    reroll: Option<(i32, i32)>,
    min_after_override: Option<i32>,
    total_rem_kit_gold: Option<i32>,
) -> bool {
    if !is_clean_read || any_buy || no_starred_targets {
        return false;
    }
    let Some((cost, free)) = reroll else {
        return false;
    };
    let k = total_cols.max(3);
    let free_cols = k.saturating_sub(pinned_cols);
    if free_cols == 0 && !kit_all_completed {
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
    if !kit_all_completed && round <= 12 && free_cols <= 1 {
        return false;
    }
    let g_free = (sim_gold - keep_gold).max(0);
    let min_after = if is_final_shop {
        300
    } else if kit_all_completed {
        500
    } else {
        min_after_override.unwrap_or(tune::REROLL_KEEP)
    };
    if g_free - cost < min_after {
        return false;
    }
    let denom = if kit_all_completed {
        k as f64
    } else {
        free_cols.max(1) as f64
    };
    let c_eff = (cost as f64) * (k as f64) / denom;
    let share = if round <= 12 && !kit_all_completed {
        if let Some(rem_kit) = total_rem_kit_gold {
            let post_gold = g_free - cost;
            let kit_coverage = if rem_kit <= 0 {
                2.0f32
            } else {
                (post_gold as f32) / (rem_kit as f32)
            };
            let cov_t = ((kit_coverage - 0.50) / 0.50).clamp(0.0, 1.0);
            tune::REROLL_SHARE + (0.32 - tune::REROLL_SHARE) * (cov_t as f64)
        } else {
            tune::REROLL_SHARE
        }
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
    /// True when Dota 2 renders a native top-right discount ribbon (`-20%` / LTO card)
    /// occupying the top-right ~28% of the card, shifting the action badge leftward.
    pub has_top_right_ribbon: bool,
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
    /// Active 2-round visitor-custody item (Shifty) shown as a quiet shop reminder banner.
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
    /// Backstage special-visitor `CHOOSE AN ITEM` 3×3 item-picker sub-modal overlay
    /// (Ditto / Smitty / Recycleseus / Rubick).
    pub visitor_item_picker:
        Option<crate::core::midway::visitor_item_picker::VisitorItemPickerOverlay>,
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
    /// 0-based build-order rank among currently unfinished kit items (`0, 1, 2, ...`)
    /// strictly preserving the active kit's `#1..#6` build order.
    pub unfinished_rank: HashMap<String, usize>,
    /// Top-priority starred target item IDs.
    pub primary_targets: HashSet<String>,
    /// Target item IDs that are >=65% complete (or antique ready to roll).
    pub almost_done_ids: HashSet<String>,
    /// Remaining gold needed per starred target `item_id` (from exclusive `SharedBagLedger`).
    pub remaining_gold: HashMap<String, i32>,
    /// Claimed sunk-cost ratio (`owned_cost / total_cost`) in `[0.0, 1.0]` per target `item_id`.
    pub sunk_ratio: HashMap<String, f32>,
    /// Targets whose remaining missing components are all present on the current shop shelf.
    pub can_complete_on_shelf: HashSet<String>,
    /// Estimated completion `p25_round` per starred target `item_id`.
    pub item_p25_round: HashMap<String, i32>,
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
    let best_overall = parent_ids.iter().max_by(|a, b| {
        let pa = targets.goal_priority.get(a.as_str()).copied().unwrap_or(0.0);
        let pb = targets.goal_priority.get(b.as_str()).copied().unwrap_or(0.0);
        pa.total_cmp(&pb).then_with(|| b.cmp(a))
    });
    let max_prio = best_overall
        .and_then(|id| targets.goal_priority.get(id.as_str()).copied())
        .unwrap_or(0.0);
    // Column-header `preferred_parents` breaks near-ties (within 200.0 priority) without ever
    // hijacking a `#1` active-kit component (e.g. Gloves for Power Treads) into a `#3+` column!
    if let Some(pref) = parent_ids
        .iter()
        .filter(|p| {
            preferred_parents.contains(&p.as_str())
                && targets.goal_priority.get(p.as_str()).copied().unwrap_or(0.0)
                    >= max_prio - 200.0
        })
        .max_by(|a, b| {
            let pa = targets.goal_priority.get(a.as_str()).copied().unwrap_or(0.0);
            let pb = targets.goal_priority.get(b.as_str()).copied().unwrap_or(0.0);
            pa.total_cmp(&pb).then_with(|| b.cmp(a))
        })
    {
        return pref.clone();
    }
    best_overall.cloned().unwrap_or_default()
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
pub(crate) struct SharedBagLedger {
    counts: HashMap<String, usize>,
}

impl SharedBagLedger {
    pub(crate) fn from_bag(bag: &[String]) -> Self {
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

    pub(crate) fn to_bag_vec(&self) -> Vec<String> {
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
    pub(crate) fn claim_for_item(&mut self, db: &MidwayDb, item_id: &str) {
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

/// Returns `true` iff every unowned non-scroll node in `node`'s craft tree can be satisfied
/// directly from `shop_avail` on the current shelf.
fn craft_node_completable_on_shelf(
    node: &crate::core::midway::recipe::CraftNode,
    shop_avail: &HashSet<String>,
) -> bool {
    if node.owned || node.is_recipe_scroll {
        return true;
    }
    if shop_avail.contains(&node.item_id) {
        return true;
    }
    if !node.children.is_empty() {
        return node
            .children
            .iter()
            .all(|c| craft_node_completable_on_shelf(c, shop_avail));
    }
    false
}

/// Sum the gold cost of owned components inside `node` that are NOT shared with any other
/// unfinished target in the active kit.
fn non_shared_owned_cost(
    node: &crate::core::midway::recipe::CraftNode,
    shared_components: &HashSet<String>,
) -> i32 {
    if node.owned {
        if shared_components.contains(&node.item_id) {
            return 0;
        }
        return node.cost.max(0);
    }
    node.children
        .iter()
        .map(|c| non_shared_owned_cost(c, shared_components))
        .sum()
}

/// Sort unfinished targets by completion claim readiness DESC before running exclusive
/// `SharedBagLedger::claim_for_item` so a closer/on-shelf target (e.g. `#4 Bloodstone` with
/// `Veil of Discord` on shelf) claims shared bag components (e.g. `Soul Booster`) before an
/// unstarted later target (`#5 Octarine Core`).
pub(crate) fn order_unfinished_by_claim_readiness(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    bag: &[String],
    shop_avail: Option<&HashSet<String>>,
    items: &[(usize, String)],
) -> Vec<usize> {
    if items.len() <= 1 {
        return (0..items.len()).collect();
    }
    let mut comp_counts: HashMap<String, usize> = HashMap::new();
    for (_, id) in items {
        let mut comps = HashSet::new();
        comps.insert(id.clone());
        collect_recipe_components(db, id, &mut comps);
        for c in comps {
            *comp_counts.entry(c).or_insert(0) += 1;
        }
    }
    let shared_components: HashSet<String> = comp_counts
        .into_iter()
        .filter(|(_, cnt)| *cnt >= 2)
        .map(|(k, _)| k)
        .collect();

    let mut readiness: Vec<(usize, f64, usize)> = Vec::with_capacity(items.len());
    for (pos, (sel_idx, id)) in items.iter().enumerate() {
        let craft_opt = if let Some(av) = shop_avail {
            crate::core::midway::recipe::resolve_craft_tree_for_shop_with_pref(
                db,
                id,
                bag,
                None,
                av,
                crate::core::midway::recipe::BranchPreference { hero_npc, arch_id },
            )
        } else {
            crate::core::midway::recipe::resolve_craft_tree(db, id, bag, None)
        };
        let score = if let Some(craft) = craft_opt {
            let can_complete = shop_avail.is_some_and(|av| {
                av.contains(id) || craft_node_completable_on_shelf(&craft.root, av)
            });
            let has_on_shelf = shop_avail.is_some_and(|av| {
                av.contains(id)
                    || craft.intermediate_ids.iter().any(|x| av.contains(x))
                    || craft.missing_any_ids.iter().any(|x| av.contains(x))
            });
            let non_shared_ratio = (non_shared_owned_cost(&craft.root, &shared_components) as f64
                / craft.total_cost.max(1) as f64)
                .clamp(0.0, 1.0);
            (1000.0 - (*sel_idx as f64) * 120.0)
                + if can_complete {
                    1500.0
                } else if has_on_shelf {
                    600.0
                } else {
                    0.0
                }
                + 800.0 * non_shared_ratio
        } else {
            1000.0 - (*sel_idx as f64) * 120.0
        };
        readiness.push((pos, score, *sel_idx));
    }
    readiness.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.2.cmp(&b.2)));
    readiness.into_iter().map(|(pos, _, _)| pos).collect()
}

/// Core shared target derivation from an explicit list of unfinished `(item_id, category)` targets.
/// Used identically by both `Kit` mode (`board.active_kit()`) and `Custom` mode (`pinned_extra_items`),
/// ensuring continuous orthogonal `U_item(I, r)` utility, readiness-ordered exclusive `SharedBagLedger`
/// part allocation, and complete Step 0–4 planning for both modes.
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

        // 1. Pre-compute `p50_round` & `p25_round` for each target
        for (id, _) in &raw_ids {
            let p50 = item_p50_round(db, &board.hero_npc, &board.archetype_id, id);
            out.item_p50_round.insert(id.clone(), p50);
            let p25 = db
                .arch_item_timing(&board.hero_npc, &board.archetype_id, id)
                .map(|t| t.p25_round as i32)
                .filter(|&p| p > 0)
                .unwrap_or_else(|| (p50 - 2).max(2));
            out.item_p25_round.insert(id.clone(), p25);
        }

        // 2. Claim already-completed items first and record original 0-based `unfinished_rank`
        //    strictly preserving the active kit's `#1..#6` slot order.
        let mut unfinished_entries: Vec<(usize, String, ItemCategory)> = Vec::new();
        for (item_id, cat) in raw_ids {
            let cur_bag = ledger.to_bag_vec();
            let probe = crate::core::midway::recipe::resolve_craft_tree(db, &item_id, &cur_bag, None);
            let Some(craft) = probe else {
                continue;
            };
            if craft.completed {
                ledger.claim_for_item(db, &item_id);
                continue;
            }
            let rank = unfinished_entries.len();
            out.unfinished_rank.insert(item_id.clone(), rank);
            unfinished_entries.push((rank, item_id, cat));
        }

        // 3. Exclusive `SharedBagLedger` ordered by `claim_readiness` DESC so an on-shelf /
        //    nearly-finished item (e.g. `#4 Bloodstone` with `Veil` on shelf) claims shared bag
        //    parts (`Soul Booster`) before an unstarted later item (`#5 Octarine Core`).
        let readiness_pairs: Vec<(usize, String)> = unfinished_entries
            .iter()
            .map(|(rank, id, _)| (*rank, id.clone()))
            .collect();
        let bag_after_completed = ledger.to_bag_vec();
        let claim_order = order_unfinished_by_claim_readiness(
            db,
            &board.hero_npc,
            &board.archetype_id,
            &bag_after_completed,
            shop_available,
            &readiness_pairs,
        );

        for pos in claim_order {
            let (rank, ref item_id, cat) = unfinished_entries[pos];
            let cur_bag = ledger.to_bag_vec();
            let resolved = if let Some(shop_avail) = shop_available {
                crate::core::midway::recipe::resolve_craft_tree_for_shop_with_pref(
                    db,
                    item_id,
                    &cur_bag,
                    None,
                    shop_avail,
                    crate::core::midway::recipe::BranchPreference {
                        hero_npc: &board.hero_npc,
                        arch_id: &board.archetype_id,
                    },
                )
            } else {
                crate::core::midway::recipe::resolve_craft_tree(db, item_id, &cur_bag, None)
            };
            let Some(craft) = resolved else {
                continue;
            };
            if craft.completed {
                ledger.claim_for_item(db, item_id);
                continue;
            }
            // Claim shared parts exclusively for this target
            ledger.claim_for_item(db, item_id);

            let is_antique = cat == ItemCategory::Antique;
            out.finished.insert(item_id.clone(), is_antique);
            if craft.antique_wait_shop_roll {
                out.antique_ready_to_roll.push(item_id.clone());
            }
            let total = craft.total_cost.max(1);
            let rem = craft.remaining_gold_needed.max(0);
            out.remaining_gold.insert(item_id.clone(), rem);
            let sunk_ratio = if craft.antique_wait_shop_roll {
                1.0f64
            } else {
                ((total - rem) as f64 / total as f64).clamp(0.0, 1.0)
            };
            out.sunk_ratio.insert(item_id.clone(), sunk_ratio as f32);
            let can_complete_now = shop_available.is_some_and(|av| {
                av.contains(item_id) || craft_node_completable_on_shelf(&craft.root, av)
            });
            if can_complete_now {
                out.can_complete_on_shelf.insert(item_id.clone());
            }
            if sunk_ratio >= 0.65 || craft.antique_wait_shop_roll {
                out.almost_done_ids.insert(item_id.clone());
                out.primary_targets.insert(item_id.clone());
            }

            // Continuous orthogonal item utility `U_item(I, r)`:
            // Build-order base + bounded `miss_drop` × quadratic sunk-progress closure multiplier
            // + `+750.0` one-shot shelf completion bonus.
            let is_boots = db.item(item_id).is_some_and(|i| i.is_boots && i.cost <= 1600);
            let miss_drop = db
                .item_miss_drop(&board.hero_npc, &board.archetype_id, &all_ids, item_id)
                .clamp(-0.05, 0.20) as f64;
            let order_base = match rank {
                0 => {
                    if is_boots && eff_round <= 3 {
                        4200.0
                    } else {
                        3600.0
                    }
                }
                1 => 2700.0,
                2 => 1950.0,
                3 => 1250.0,
                4 => 850.0,
                _ => 600.0,
            } + 250.0 * miss_drop;
            let completion_mult = 1.0 + 1.35 * sunk_ratio * sunk_ratio;
            let closure_bonus = if can_complete_now || craft.antique_wait_shop_roll {
                750.0
            } else {
                0.0
            };
            let final_u = (order_base * completion_mult + closure_bonus) as f32;
            out.goal_priority.insert(item_id.clone(), final_u);
            scored.push((item_id.clone(), final_u));

            for inter_id in &craft.intermediate_ids {
                let entry = out.intermediate_finished.entry(inter_id.clone()).or_default();
                if !entry.iter().any(|p| p == item_id) {
                    entry.push(item_id.clone());
                }
            }
            for part_id in &craft.missing_any_ids {
                let entry = out.missing_parts.entry(part_id.clone()).or_default();
                if !entry.iter().any(|p| p == item_id) {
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
                if out.finished.contains_key(cand_id)
                    || bag_set_local.contains(cand_id.as_str())
                    || board.is_teammate_aura_covered(cand_id)
                {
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
            if !slot.craft.completed
                && !slot.aura_suppressed
                && seen.insert(slot.item_id.clone())
            {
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
            .filter(|r| r.starred && !r.craft.completed && r.teammate_aura_note.is_none())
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
    pub was_price: i32,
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
    /// Detected/active teammate aura keys or item IDs for non-stacking team-aura deduplication.
    pub teammate_auras: Option<&'a HashSet<String>>,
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
pub(crate) fn expected_round_income(round: i32, _diff: i32, shop_factor: f64) -> i32 {
    let r = round.clamp(1, 13);
    let eff_diff = 6;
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

/// First-principles `offers.json` (`mom.chance`) probability-driven expected net EV (gold) of
/// paying `reroll_cost` to refresh `free_cols` of `total_cols` shop columns.
///
/// Returns `EV(Reroll) - effective_reroll_cost`; positive iff refreshing has positive net expected value.
#[allow(clippy::too_many_arguments)]
pub fn expected_reroll_net_ev_gold(
    db: &MidwayDb,
    board: &RecommendationBoard,
    targets: &ActiveTargets,
    eff_round: i32,
    eff_factor: f64,
    sim_gold: i32,
    keep_gold: i32,
    reroll: Option<(i32, i32)>,
    total_cols: usize,
    pinned_cols: usize,
    kit_all_completed: bool,
    is_final_shop: bool,
    has_open_perm_socket: bool,
    min_after_override: Option<i32>,
) -> f64 {
    let Some((cost, free)) = reroll else {
        return -1.0;
    };
    let k = total_cols.max(3);
    let free_cols = k.saturating_sub(pinned_cols);
    if free_cols == 0 && !kit_all_completed {
        return -1.0;
    }
    if free > 0 || cost == 0 {
        return if is_final_shop {
            if sim_gold >= 250 { 1.0 } else { -1.0 }
        } else {
            1.0
        };
    }
    if !kit_all_completed && eff_round <= 12 && free_cols <= 1 {
        return -1.0;
    }
    let g_free = (sim_gold - keep_gold).max(0);
    let min_after = if is_final_shop {
        300
    } else if kit_all_completed {
        500
    } else {
        min_after_override.unwrap_or(tune::REROLL_KEEP)
    };
    let g_after = g_free - cost;
    if g_after < min_after {
        return -1.0;
    }

    let mom = embedded_mom_data_zh();
    let col_frac = if kit_all_completed {
        1.0
    } else {
        (free_cols as f64 / k as f64).clamp(0.0, 1.0)
    };
    let all_ids: Vec<String> = targets.goal_order.clone();

    // 1. Expected value of rolling an affordable unfinished kit target or its missing component,
    //    using exact `offers.json` `mom.chance(hero, item, round, has_part)`.
    let mut item_ev_gold = 0.0f64;
    let mut p_miss_all = 1.0f64;
    let max_cost = shop_max_item_cost(eff_round);
    for tid in &targets.goal_order {
        if !targets.finished.contains_key(tid) {
            continue;
        }
        let Some(it) = db.item(tid) else {
            continue;
        };
        if it.category != ItemCategory::Antique && it.cost > max_cost {
            continue;
        }
        let rem_gold = targets.remaining_gold.get(tid).copied().unwrap_or(it.cost);
        let scaled_rem = (rem_gold as f64 * eff_factor).round() as i32;
        let cheapest_part = targets
            .missing_parts
            .iter()
            .filter(|(_, parents)| parents.iter().any(|p| p == tid))
            .filter_map(|(pid, _)| db.item(pid).map(|pi| (pi.cost as f64 * eff_factor).round() as i32))
            .filter(|&c| c > 0)
            .min()
            .unwrap_or(scaled_rem);
        let can_finish = scaled_rem > 0 && scaled_rem <= g_after;
        let can_buy_part = cheapest_part > 0 && cheapest_part <= g_after;
        let can_pin_soon = !is_final_shop
            && scaled_rem > 0
            && (g_after as f64) >= (scaled_rem as f64) * 0.50;
        if !can_finish && !can_buy_part && !can_pin_soon {
            continue;
        }

        let has_part = targets.sunk_ratio.get(tid).copied().unwrap_or(0.0) > 0.01;
        let raw_chance = mom.chance(&board.hero_npc, tid, eff_round, has_part);
        let p_offer = if raw_chance > 0.0 {
            (raw_chance * col_frac).clamp(0.0, 0.97)
        } else {
            // Fallback for Antiques or items absent from `offers.json` rate table.
            (0.12 * col_frac).clamp(0.0, 0.5)
        };
        let miss_pp = (db.item_miss_drop(&board.hero_npc, &board.archetype_id, &all_ids, tid) * 100.0)
            .clamp(0.5, 20.0) as f64;
        let wm_pp = crate::core::midway::win_model_item_eb(&board.hero_npc, tid)
            .unwrap_or(0.0)
            .clamp(0.0, 12.0) as f64;
        let item_pp = miss_pp.max(wm_pp * 0.5).max(2.0);
        // Value of hitting the target on this roll at unified `500g / pp`:
        // finishing immediately captures full `500g/pp`; pinning a near-ready target locks in
        // availability; buying a component advances the recipe tree (and shared components can
        // also appear inside other columns).
        let eff_p = if !can_finish && can_buy_part {
            (p_offer * 1.45).min(0.97)
        } else {
            p_offer
        };
        let hit_gain = if can_finish {
            item_pp * 500.0
        } else if can_pin_soon {
            item_pp * 350.0
        } else {
            item_pp * 280.0
        };
        item_ev_gold += p_miss_all * eff_p * hit_gain;
        p_miss_all *= 1.0 - eff_p;
    }

    // 2. Expected value of rolling a positive-EV augment / LTO socket tool when sockets are open
    //    or when the 6-slot kit is completed (`eff_round >= 13`) with surplus cash.
    //    Each refresh rolls 2 standalone augment slots + 1 LTO offer slot.
    let mut aug_ev_gold = 0.0f64;
    if g_after >= 500 && (has_open_perm_socket || kit_all_completed || is_final_shop) {
        let exp_core_pp = db
            .arch_expected_core_excess_lift(&board.hero_npc, &board.archetype_id)
            .max(0.0) as f64;
        let avg_scroll_cost = 750.0 * eff_factor;
        let scroll_net = (exp_core_pp * 1.45 * 500.0 - avg_scroll_cost).max(0.0);
        // Two independent augment scroll slots per refresh: `1 - (1 - p)^2`.
        let hit_rate = if kit_all_completed && eff_round >= 13 {
            0.48
        } else if has_open_perm_socket {
            0.44
        } else {
            0.20
        };
        aug_ev_gold = hit_rate * scroll_net;
        // Late-game (`eff_round >= 12`) with completed kit or open sockets: LTO Upgrade Tool
        // (`ScrollDealer["buy"]`) is a high-value sink when `g_after >= 1000`.
        if (kit_all_completed && eff_round >= 13 || (eff_round >= 12 && has_open_perm_socket))
            && g_after >= 1000
        {
            let sd = &mom.rewards["ScrollDealer"]["buy"];
            let upg_pp = sd["h"][board.hero_npc.as_str()]
                .as_f64()
                .or_else(|| sd["v"].as_f64())
                .unwrap_or(0.0);
            let upg_net = (upg_pp * 500.0 * 0.85 - 1200.0).max(0.0);
            aug_ev_gold = aug_ev_gold.max(0.35 * upg_net);
        }
    }

    let total_ev = item_ev_gold + aug_ev_gold;
    let remaining_kit_targets = targets.finished.len();
    let eff_cost = if kit_all_completed && eff_round >= 13 {
        cost as f64 * 0.55
    } else if eff_round >= 12 && remaining_kit_targets <= 1 && g_after >= 1500 {
        cost as f64 * 0.65
    } else {
        cost as f64
    };
    total_ev - eff_cost
}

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
            let mut best_ev_gold = 0.0f32;
            let mut tracked_perm_count: i32 = 0;
            let bag_has_perm_socketed = bag_canon.iter().any(|&canon| {
                is_permanent_kit(canon) && db.item(canon).is_some_and(|it| it.sockets > 0)
            });

            for aug in owned_augs {
                if is_eldritch_curse_affix_id(&aug.id) {
                    continue;
                }
                if let Some(host) = aug.on.as_deref() {
                    let canon = db.item(host).map(|i| i.id.as_str()).unwrap_or(host);
                    if bag_canon.contains(canon)
                        && is_permanent_kit(canon)
                        && db.item(canon).is_some_and(|it| it.cost >= 2200)
                    {
                        tracked_perm_count += 1;
                    }
                }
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

            // Smooth partial-tracking combination (eliminates 0/1 cliff when >=1 augment is
            // tracked while other occupied non-curse permanent sockets remain unidentified):
            // compute untracked occupied non-curse sockets on permanent items (`cost >= 2200`)
            // and take max with conservative `rewards.json["ScrollDealer"]["buy"]` single-upgrade EV.
            if eff_round >= 9 {
                let total_perm_non_curse: i32 = bag_canon
                    .iter()
                    .filter(|&&canon| {
                        is_permanent_kit(canon)
                            && db.item(canon).is_some_and(|it| it.cost >= 2200)
                    })
                    .map(|&canon| {
                        let pure_curses = owned_augs
                            .iter()
                            .filter(|a| {
                                is_eldritch_curse_affix_id(&a.id)
                                    && a.id != "item_dark_carnival_affix_eldritch_attached"
                                    && a.on
                                        .as_deref()
                                        .map(|o| {
                                            db.item(o).map(|i| i.id.as_str()).unwrap_or(o)
                                        })
                                        == Some(canon)
                            })
                            .count() as i32;
                        (used_on(canon) - pure_curses).max(0)
                    })
                    .sum();
                let untracked_perm_sockets =
                    (total_perm_non_curse - tracked_perm_count).max(0);
                if total_perm_non_curse >= 3 && untracked_perm_sockets >= 1 {
                    let sd = &mom.rewards["ScrollDealer"]["buy"];
                    let wr_delta = sd["h"][board.hero_npc.as_str()]
                        .as_f64()
                        .or_else(|| sd["v"].as_f64())
                        .unwrap_or(0.0) as f32;
                    if wr_delta > 0.0 {
                        let stage_scale = if eff_round >= 14 {
                            0.85
                        } else {
                            ((16 - eff_round).clamp(2, 14) as f32 / 14.0).clamp(0.45, 1.0)
                        };
                        let avail_scale =
                            (untracked_perm_sockets as f32 / 3.0).clamp(0.55, 1.0);
                        let untracked_ev = wr_delta * 500.0 * stage_scale * avail_scale;
                        best_ev_gold = best_ev_gold.max(untracked_ev);
                    }
                }
            }
            best_ev_gold
        }
        SOCKET_TOOL_CLEANSE => {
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
                let is_pure_eldritch = aug.id != "item_dark_carnival_affix_eldritch_attached";
                let host_full = db
                    .item(canon)
                    .is_some_and(|it| it.sockets > 0 && used_on(canon) >= it.sockets);
                let recovery_gold = eldritch_curse_gold_cost(
                    db,
                    Some(&aug.id),
                    is_pure_eldritch,
                    host_full,
                    1.0,
                );
                best_ev_gold = best_ev_gold.max(recovery_gold);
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
        diff: _,
        shop_factor,
        lives,
        has_shard,
        has_scepter,
        souvenirs,
        used_sockets,
        owned_skill_stacks,
        owned_augs,
        teammate_auras,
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
    let eff_diff = 6;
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

    let lto_total_rem_kit_gold: i32 = if is_final_shop {
        let mut shelf_avail_init: HashSet<String> = HashSet::new();
        for col in &columns {
            shelf_avail_init.insert(col.item_id.clone());
            for part in &col.parts {
                if !part.owned {
                    shelf_avail_init.insert(part.item_id.clone());
                }
            }
        }
        let active_unfinished: Vec<(usize, String)> = targets
            .goal_order
            .iter()
            .filter(|id| targets.finished.contains_key(*id))
            .map(|id| {
                let sel_idx = targets.unfinished_rank.get(id).copied().unwrap_or(5);
                (sel_idx, id.clone())
            })
            .collect();
        let mut lto_ledger = SharedBagLedger::from_counts(&bag_counts);
        let pre_bag_vec = lto_ledger.to_bag_vec();
        let claim_order = order_unfinished_by_claim_readiness(
            db,
            &board.hero_npc,
            &board.archetype_id,
            &pre_bag_vec,
            Some(&shelf_avail_init),
            &active_unfinished,
        );
        let mut rem_sum = 0i32;
        for pos in claim_order {
            let id = &active_unfinished[pos].1;
            let cur_bag = lto_ledger.to_bag_vec();
            if let Some(craft) = crate::core::midway::recipe::resolve_craft_tree_for_shop_with_pref(
                db,
                id,
                &cur_bag,
                None,
                &shelf_avail_init,
                crate::core::midway::recipe::BranchPreference {
                    hero_npc: &board.hero_npc,
                    arch_id: &board.archetype_id,
                },
            ) {
                if !craft.completed {
                    rem_sum += (craft.remaining_gold_needed.max(0) as f64 * eff_factor).round() as i32;
                }
            }
            lto_ledger.claim_for_item(db, id);
        }
        rem_sum
    } else {
        0
    };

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
            let lto_spendable_extra = (sim_gold - lto_total_rem_kit_gold).max(0);
            let positive_ev = if is_final_shop && lto_spendable_extra >= offer.price.max(0) {
                let hurdle = if lto_total_rem_kit_gold == 0 {
                    price_f * 0.25
                } else {
                    price_f * 0.50
                };
                ev_gold > hurdle.max(1.0)
            } else if offer.item_id == SOCKET_TOOL_CLEANSE {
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
                        has_top_right_ribbon: offer.lto || offer.was_price > offer.price,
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
                        has_top_right_ribbon: offer.lto || offer.was_price > offer.price,
                        tag: OverlayTag::Buy(step_seq),
                    });
                }
            }
        } else {
            match match_shop_item_target(targets, db, &offer.item_id, &bag_set, &[], true) {
                Some(ShopTargetMatch::Finished { item_id, is_antique }) => {
                    let manually_pinned = pinned_extra_items.iter().any(|p| p == &item_id);
                    if !manually_pinned && is_duplicate_teammate_aura(db, teammate_auras, &item_id) {
                        handled_offers.insert(oi);
                        continue;
                    }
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
                            has_top_right_ribbon: offer.lto || offer.was_price > offer.price,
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
                            has_top_right_ribbon: offer.lto || offer.was_price > offer.price,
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
    let has_legal_active_charge_carrier = bag
        .iter()
        .chain(starred_targets.iter())
        .filter_map(|id| db.item(id))
        .any(|it| it.is_legal_for_affix("item_extra_charge"));

    #[derive(Clone, Copy, Default)]
    struct PartAffixEval {
        tie_pts: f32,
        surcharge_gold: f64,
        positive_affix_gold: f64,
        dead_socket_drag: f64,
        wasted_surcharge_gold: f64,
        net_effective_cost: f64,
        net_ev_gold: f32,
        is_god_roll_part: bool,
    }

    let eval_part_affix = |part: &ShopPlanPart| -> PartAffixEval {
        let base_cost = db.item(&part.item_id).map(|i| i.cost).unwrap_or(0);
        if let Some(aug) = &part.aug {
            let t_idx = (aug.tier as usize).clamp(1, 4);
            let actual_premium = if part.price > 0 && base_cost > 0 {
                (part.price - base_cost).max(0)
            } else {
                ITEM_AFFIX_GOLD_COST[t_idx]
            };
            let surcharge_gold = actual_premium as f64;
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
            let unmatched_extra_charge =
                short == "item_extra_charge" && !has_legal_active_charge_carrier;
            // `gv.direct_gold` already includes symmetric Eldritch curse drag (`penalty_gold`)
            // when `aug.has_penalty == true` — do NOT double-count it in `dead_socket_drag`.
            let positive_affix_gold = if unmatched_extra_charge {
                0.0
            } else {
                gv.direct_gold.max(0.0) as f64 + gv.snowball_gold.max(0.0) as f64
            };
            let curse_net_drag = if aug.has_penalty && gv.direct_gold < 0.0 {
                (-gv.direct_gold) as f64
            } else {
                0.0
            };
            let dead_socket_drag = if (gv.direct_gold <= 0.0 || unmatched_extra_charge)
                && surcharge_gold >= 350.0
            {
                250.0
            } else {
                0.0
            };
            let wasted_surcharge_gold =
                (surcharge_gold - positive_affix_gold + dead_socket_drag).max(0.0);
            let net_effective_cost =
                part.price.max(0) as f64 - positive_affix_gold + dead_socket_drag + curse_net_drag;
            let net_ev_gold = -gv.net_loss_gold;
            // Cross-parent god-roll snatch strictly requires Rare/Legendary (`tier >= 3`) + `net_ev_gold >= 1200g`.
            let is_god_roll_part = augments_mode.is_kit()
                && aug.tier >= 3
                && !unmatched_extra_charge
                && wasted_surcharge_gold <= 0.0
                && gv.is_core_part_boost
                && net_ev_gold >= 1200.0;
            PartAffixEval {
                tie_pts: (positive_affix_gold - surcharge_gold - dead_socket_drag) as f32 / 500.0,
                surcharge_gold,
                positive_affix_gold,
                dead_socket_drag,
                wasted_surcharge_gold,
                net_effective_cost,
                net_ev_gold,
                is_god_roll_part,
            }
        } else {
            PartAffixEval {
                tie_pts: 0.0,
                surcharge_gold: 0.0,
                positive_affix_gold: 0.0,
                dead_socket_drag: 0.0,
                wasted_surcharge_gold: 0.0,
                net_effective_cost: part.price.max(0) as f64,
                net_ev_gold: 0.0,
                is_god_roll_part: false,
            }
        }
    };

    // Empirical gold value of advancing `parent_id` by one component/intermediate step, derived
    // from EB-shrunk `item_miss_drop` and `win_model.json` item effect (`1% WR = 500g`) plus a
    // strictly bounded `< 50g` rank tie-breaker (zero dimensionless `order_base * 0.15` added to gold).
    let target_progress_gold = |parent_id: &str| -> f64 {
        let miss_pp = (db.item_miss_drop(
            &board.hero_npc,
            &board.archetype_id,
            &targets.goal_order,
            parent_id,
        ) * 100.0)
            .clamp(0.0, 25.0) as f64;
        let wm_pp = crate::core::midway::win_model_item_eb(&board.hero_npc, parent_id)
            .unwrap_or(0.0)
            .clamp(0.0, 12.0) as f64;
        let emp_pp = miss_pp.max(wm_pp * 0.5);
        let sunk = targets.sunk_ratio.get(parent_id).copied().unwrap_or(0.0) as f64;
        let rank = targets.unfinished_rank.get(parent_id).copied().unwrap_or(5).min(5);
        let tie_breaker = (5 - rank) as f64 * 8.0; // strictly < 50g
        280.0 + emp_pp * 75.0 * (1.0 + 0.5 * sunk) + tie_breaker
    };

    // Continuous orthogonal "early-thread drag cost" (`early_thread_drag_gold`) replacing hard
    // `unfinished_rank >= 3` boolean walls:
    // Opening a brand-new loose component thread for a later unfinished kit item (`rank >= 2`,
    // `sunk_ratio < 0.25`, not completing the parent now) incurs continuous slot-drag proportional
    // to `rank_gap` and `premature_rounds`. Ordinary late parts have negative net value and are
    // naturally skipped, while genuine god-roll affixes (`+2200g`) naturally overcome the drag!
    let early_thread_drag_gold = |parent_id: &str,
                                  col_parent_id: Option<&str>,
                                  bag_vec: &[String],
                                  completes_parent_now: bool|
     -> f64 {
        if items_mode.is_custom() || completes_parent_now {
            return 0.0;
        }
        let Some(&rank) = targets.unfinished_rank.get(parent_id) else {
            return 0.0;
        };
        let sunk = targets.sunk_ratio.get(parent_id).copied().unwrap_or(0.0);
        if rank < 2 || sunk >= 0.25 {
            return 0.0;
        }
        // Early/mid-game craftable transition intermediate (e.g. `Boots -> Phase Boots -> Sabatons`):
        // if the shop column itself is a real craftable intermediate (has components, not a raw
        // late basic component like Reaver) whose own natural timing is `<= eff_round + 1`,
        // evaluate early-thread readiness against the intermediate rather than locking it behind
        // its late endgame parent (`Sabatons`, p25=R7).
        if let Some(col_p) = col_parent_id.filter(|&cp| cp != parent_id) {
            if let Some(inter_item) = db.item(col_p) {
                if !inter_item.recipes.is_empty() && inter_item.cost > 0 {
                    let inter_p25 = db
                        .arch_item_timing(&board.hero_npc, &board.archetype_id, col_p)
                        .and_then(|t| (t.p25_round > 0).then_some(t.p25_round as i32))
                        .unwrap_or_else(|| {
                            item_p50_round(db, &board.hero_npc, &board.archetype_id, col_p)
                                .saturating_sub(1)
                                .max(2)
                        });
                    if inter_p25 <= eff_round + 1 && eff_round <= inter_p25 + 1 {
                        let inter_sunk = crate::core::midway::recipe::resolve_craft_tree(
                            db, col_p, bag_vec, None,
                        )
                        .map(|c| {
                            let owned_cost =
                                (inter_item.cost - c.remaining_gold_needed).max(0) as f32;
                            owned_cost / inter_item.cost.max(1) as f32
                        })
                        .unwrap_or(0.0);
                        if inter_sunk >= 0.25 {
                            return 0.0;
                        }
                    }
                }
            }
        }
        let rank_gap = (rank - 1) as f64;
        let p25 = targets
            .item_p25_round
            .get(parent_id)
            .copied()
            .unwrap_or_else(|| {
                targets
                    .item_p50_round
                    .get(parent_id)
                    .copied()
                    .unwrap_or(8)
                    .saturating_sub(2)
                    .max(2)
            });
        let premature_rounds = (p25 as f64 - eff_round as f64).max(0.0);
        220.0 * rank_gap + 95.0 * rank_gap * premature_rounds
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

    // Sub-item / intermediate priority scaled strictly from its parent's orthogonal `U_item(I, r)`
    // and its own sunk progress in bag — never allows an unstarted `#5` intermediate to leapfrog `#1..#3`.
    let subitem_continuous_prio =
        |sub_id: &str, parent_id: &str, parent_prio: f32, bag_snap: &HashMap<String, usize>| -> f32 {
            if sub_id == parent_id {
                return parent_prio;
            }
            let bag_vec = SharedBagLedger::from_counts(bag_snap).to_bag_vec();
            let sub_sunk = crate::core::midway::recipe::resolve_craft_tree(db, sub_id, &bag_vec, None)
                .map(|c| {
                    let t = c.total_cost.max(1) as f32;
                    ((c.total_cost - c.remaining_gold_needed) as f32 / t).clamp(0.0, 1.0)
                })
                .unwrap_or(0.0);
            parent_prio * (0.92 + 0.12 * sub_sunk)
        };

    let mut step1_cands: Vec<Step1Cand> = Vec::new();
    for (ci, col) in columns.iter().enumerate() {
        match match_shop_item_target(targets, db, &col.item_id, &bag_set, &[], false) {
            Some(ShopTargetMatch::Finished { item_id, is_antique }) => {
                let manually_pinned = pinned_extra_items.iter().any(|p| p == &item_id);
                if !manually_pinned && is_duplicate_teammate_aura(db, teammate_auras, &item_id) {
                    continue;
                }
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
                let completes_parent = targets.can_complete_on_shelf.contains(&parent_id);
                let drag = early_thread_drag_gold(&parent_id, None, &[], completes_parent);
                let base_progress = target_progress_gold(&parent_id);
                if drag > base_progress {
                    continue;
                }
                let prio = subitem_continuous_prio(&item_id, &parent_id, parent_prio, &bag_counts);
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
                let manually_pinned = pinned_extra_items.iter().any(|p| p == &item_id);
                if !manually_pinned && is_duplicate_teammate_aura(db, teammate_auras, &item_id) {
                    continue;
                }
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

    // Stage 2C: Unified Difficulty 6 `EV / Gold` for extra life (replaces dead `lp > 1400` cutoff
    // and `lives == 2` R14-only rule).
    let eff_life_ev_per_gold = life_offer
        .filter(|&(lp, lmax, _)| !lmax && lp > 0)
        .map(|(lp, _, _)| {
            crate::core::midway::shop_d6_ev::diff6_life_ev_per_gold(
                lives as i32,
                eff_round,
                is_pre_boss_round(eff_round),
                lp,
            )
        })
        .unwrap_or(0.0);

    // Cross-column cheaper / waste-affix-avoiding split-buy overrides recorded by Step 1 for Step 3A:
    // maps `(col_idx, part_idx)` -> target `item_id` being assembled across columns.
    let mut split_buy_overrides: HashMap<(usize, usize), String> = HashMap::new();

    for cand in &step1_cands {
        if bought_items.contains(&cand.item_id) {
            continue;
        }
        // Smooth early-buy opportunity cost is already encoded in `goal_priority` (`phi * early_opportunity_discount`),
        // so earlier transitions naturally outrank late items when competing for gold without hard-banning
        // high-discount closures or `B_pin` locking.
        // When `lives == 1`, non-top-core transition intermediates yield to Difficulty 6 1-life EV
        if lives == 1 && !life_bought && eff_life_ev_per_gold >= 1.15 {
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
                        has_top_right_ribbon: false,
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

        // Step 1 split-buy check (Dimension 2A):
        // Compare whole-column `col_net_effective_cost` against the best cross-column combination
        // across all recipe variants of `cand.item_id` using `net_effective_cost = actual_price -
        // positive_affix_gold + dead_socket_drag`. If assembling across columns fits in `sim_gold`
        // and saves `>= 200.0g` net effective cost, skip whole-column Finish and delegate the chosen
        // cross-column parts to Step 3A (`Buy 1` + `Buy 2`)!
        if let Step1Source::Column(ci) = cand.source {
            let col = &columns[ci];
            let (col_pos_ev, col_dead_drag, col_curse_drag): (f64, f64, f64) = col
                .parts
                .iter()
                .filter(|p| !p.owned)
                .map(|p| {
                    let ev = eval_part_affix(p);
                    let curse = (ev.net_effective_cost
                        - (p.price.max(0) as f64 - ev.positive_affix_gold + ev.dead_socket_drag))
                        .max(0.0);
                    (ev.positive_affix_gold, ev.dead_socket_drag, curse)
                })
                .fold((0.0, 0.0, 0.0), |(pa, da, ca), (p, d, c)| {
                    (pa + p, da + d, ca + c)
                });
            let col_net_effective_cost =
                cand.price.max(0) as f64 - col_pos_ev + col_dead_drag + col_curse_drag;
            if let Some(it) = db.item(&cand.item_id) {
                let recipe_scroll_price = if it.recipe_cost > 0 {
                    (it.recipe_cost as f64 * eff_factor).round() as i32
                } else {
                    0
                };
                // Find the lowest `net_effective_cost` cross-column combination for any recipe variant
                type AltCombo = (f64, i32, Vec<(usize, usize)>);
                let mut best_alt: Option<AltCombo> = None;
                for variant in &it.recipes {
                    if variant.is_empty() {
                        continue;
                    }
                    let mut rem_bag = bag_counts.clone();
                    let mut need_parts: Vec<&str> = Vec::new();
                    for req in variant {
                        if let Some(cnt) = rem_bag.get_mut(req.as_str()) {
                            if *cnt > 0 {
                                *cnt -= 1;
                                continue;
                            }
                        }
                        need_parts.push(req.as_str());
                    }
                    if need_parts.is_empty() {
                        continue;
                    }
                    let mut used_slots: HashSet<(usize, usize)> = HashSet::new();
                    let mut picked: Vec<(usize, usize)> = Vec::new();
                    let mut alt_actual_price = recipe_scroll_price;
                    let mut alt_net_eff = recipe_scroll_price as f64;
                    let mut all_found = true;
                    for req in need_parts {
                        let mut best_part: Option<(usize, usize, i32, f64)> = None;
                        for (cj, ccol) in columns.iter().enumerate() {
                            if col_bought[cj] {
                                continue;
                            }
                            for (pj, part) in ccol.parts.iter().enumerate() {
                                if part.owned
                                    || part.item_id != req
                                    || used_slots.contains(&(cj, pj))
                                {
                                    continue;
                                }
                                let ev = eval_part_affix(part);
                                let p_price = part.price.max(0);
                                if best_part.is_none_or(|(_, _, bp, b_eff)| {
                                    ev.net_effective_cost < b_eff - 1e-6
                                        || ((ev.net_effective_cost - b_eff).abs() <= 1e-6
                                            && p_price < bp)
                                }) {
                                    best_part = Some((cj, pj, p_price, ev.net_effective_cost));
                                }
                            }
                        }
                        if let Some((cj, pj, p_price, p_eff)) = best_part {
                            used_slots.insert((cj, pj));
                            picked.push((cj, pj));
                            alt_actual_price += p_price;
                            alt_net_eff += p_eff;
                        } else {
                            all_found = false;
                            break;
                        }
                    }
                    if all_found
                        && alt_actual_price <= sim_gold
                        && best_alt.as_ref().is_none_or(|(b_eff, b_price, _)| {
                            alt_net_eff < *b_eff - 1e-6
                                || ((alt_net_eff - *b_eff).abs() <= 1e-6
                                    && alt_actual_price < *b_price)
                        })
                    {
                        best_alt = Some((alt_net_eff, alt_actual_price, picked));
                    }
                }
                if let Some((alt_net_eff, _alt_actual_price, picked)) = best_alt {
                    let net_savings = col_net_effective_cost - alt_net_eff;
                    let uses_different_combo = picked.iter().any(|&(cj, _)| cj != ci);
                    if uses_different_combo && net_savings >= 200.0 {
                        for (cj, pj) in picked {
                            split_buy_overrides.insert((cj, pj), cand.item_id.clone());
                        }
                        continue;
                    }
                }
            }
        }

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
                has_top_right_ribbon: false,
                tag: if is_finish {
                    OverlayTag::Finish(step_seq)
                } else {
                    OverlayTag::Buy(step_seq)
                },
            });
        }
    }

    // Buy extra life via unified Difficulty 6 `EV / Gold` right after top core finishes
    // (1-life always buys if affordable, never silently dropped at `lp > 1400`;
    //  2-life buys pre-boss / late when `eff_life_ev_per_gold >= 1.35`).
    if !life_bought && (lives == 1 || (lives == 2 && eff_life_ev_per_gold >= 1.35)) {
        if let Some((lp, lmax, lrect)) = life_offer {
            if !lmax && lp > 0 && sim_gold >= lp && eff_life_ev_per_gold > 0.0 {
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
                    has_top_right_ribbon: false,
                    tag: OverlayTag::Buy(step_seq),
                });
            }
        }
    }

    // Stage 2C Waterfall Fix: Allow top-tier core right-column T3/T4 / passive-charge augments with
    // superior `EV / Gold` to compete BEFORE ordinary secondary equipment parts starve them out.
    if !augments_mode.is_custom() {
        let mut high_ev_augs: Vec<(usize, f32, i32, NormRect, bool, bool)> = Vec::new();
        let socket_occ_cost = crate::core::midway::augment::permanent_socket_occ_cost(db, &aug_ctx);
        for (oi, offer) in offers.iter().enumerate() {
            if handled_offers.contains(&oi)
                || offer.item_id == "item_aghanims_shard"
                || offer.item_id == "souvenir_augment"
                || offer.item_id == "augment"
                || db.souvenir(&offer.item_id).is_some()
            {
                continue;
            }
            if db.affix(&offer.item_id).is_some_and(|af| af.pool == "Souvenir") {
                continue;
            }
            let tier = offer.tier.clamp(1, 4);
            let eval = evaluate_augment(
                db,
                &aug_ctx,
                &offer.item_id,
                tier,
                offer.has_penalty,
                offer.price.max(0),
                false,
                false,
            );
            if matches!(
                eval.placement,
                AugmentPlacement::Unusable(_) | AugmentPlacement::HoldAvoidPollution
            ) {
                continue;
            }
            let price_f = offer.price.max(250) as f32;
            let net_ev_gold = eval.gold_value.total_gold - (price_f + socket_occ_cost);
            let ev_per_gold = crate::core::midway::shop_d6_ev::diff6_augment_ev_per_gold(
                net_ev_gold,
                offer.price,
                tier,
                eval.placement.is_passive_charge(),
            );
            let is_discounted = offer.lto || offer.was_price > offer.price;
            let is_top_core_aug = is_discounted
                && (tier >= 3 || eval.placement.is_passive_charge())
                && net_ev_gold > 0.0
                && eval.gold_value.direct_gold > 0.0
                && ev_per_gold >= 0.85;
            if is_top_core_aug {
                high_ev_augs.push((
                    oi,
                    ev_per_gold,
                    offer.price.max(0),
                    offer.rect,
                    is_augment_starred(db, &offer.item_id, starred_augments),
                    offer.lto || offer.was_price > offer.price,
                ));
            }
        }
        high_ev_augs.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (oi, _ev, price, rect, is_starred, has_ribbon) in high_ev_augs {
            if price == 0 || sim_gold >= price {
                sim_gold = (sim_gold - price).max(0);
                step_seq = step_seq.saturating_add(1);
                handled_offers.insert(oi);
                boxes.push(OverlayBox {
                    rect,
                    kind: HighlightKind::PrimaryBuy,
                    is_antique: false,
                    cursed: false,
                    risk_warning: false,
                    is_starred,
                    has_top_right_ribbon: has_ribbon,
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
                has_top_right_ribbon: offer.lto || offer.was_price > offer.price,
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
        wasted_surcharge_gold: f64,
        early_thread_blocked: bool,
        /// True when even a clean (zero-affix) part for this parent is blocked by `early_thread_drag_gold`
        /// (suppresses spurious `PART · OFF-BUILD` warnings on columns too early to open at all).
        early_thread_base_blocked: bool,
        is_god_roll_part: bool,
        is_split_override: bool,
        has_top_right_ribbon: bool,
        source_col: Option<usize>,
        source_part_idx: Option<usize>,
        rect: NormRect,
    }

    let live_reroll_gold: f64 = match reroll {
        Some((_, free, _)) if free > 0 => 25.0,
        Some((0, _, _)) => 25.0,
        Some((cost, _, _)) => cost.max(50) as f64,
        None => 50.0,
    };
    let search_cost_gold: f64 = live_reroll_gold * 2.2;

    let mut part_cands: Vec<PartCand> = Vec::new();
    let mut shelf_missing_part_parents: HashSet<String> = HashSet::new();
    let mut bought_col_parts: HashSet<(usize, usize)> = HashSet::new();
    let split_buy_targets: HashSet<&str> =
        split_buy_overrides.values().map(|s| s.as_str()).collect();
    let bag_vec_pre_3a = SharedBagLedger::from_counts(&bag_counts).to_bag_vec();

    for (ci, col) in columns.iter().enumerate() {
        if col_bought[ci] {
            continue;
        }
        let pref_refs: Vec<&str> = col_preferred_parents[ci].iter().map(|s| s.as_str()).collect();
        for (pi, part) in col.parts.iter().enumerate() {
            if part.owned {
                continue;
            }
            let override_parent = split_buy_overrides.get(&(ci, pi)).cloned();
            let matched_parent = if let Some(ov_p) = override_parent.clone() {
                Some(ov_p)
            } else {
                match match_shop_item_target(targets, db, &part.item_id, &bag_set, &pref_refs, true)
                {
                    Some(ShopTargetMatch::MissingPart { parent_id })
                    | Some(ShopTargetMatch::Intermediate { parent_id, .. }) => Some(parent_id),
                    _ => None,
                }
            };

            if let Some(parent_id) = matched_parent {
                if bought_items.contains(&parent_id) {
                    continue;
                }
                // If Step 1 already selected an exact cross-column split-buy combination for `parent_id`,
                // only include the chosen `(ci, pi)` parts for `parent_id`.
                if override_parent.is_none() && split_buy_targets.contains(parent_id.as_str()) {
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
                // Check if buying this part immediately completes `parent_id` (leaf or intermediate)
                let completes_parent_now = override_parent.is_some() || {
                    let mut bag_plus = bag_vec_pre_3a.clone();
                    bag_plus.push(part.item_id.clone());
                    db.item(&parent_id).is_some_and(|i| i.recipe_cost == 0)
                        && crate::core::midway::recipe::resolve_craft_tree(
                            db,
                            &parent_id,
                            &bag_plus,
                            None,
                        )
                        .is_some_and(|c| c.completed || c.missing_parts.is_empty())
                };
                let drag_gold = early_thread_drag_gold(
                    &parent_id,
                    Some(col.item_id.as_str()),
                    &bag_vec_pre_3a,
                    completes_parent_now,
                );
                let base_part_progress_gold = target_progress_gold(&parent_id);
                let affix_net_ev_gold = affix_eval.positive_affix_gold
                    - affix_eval.surcharge_gold
                    - affix_eval.dead_socket_drag;
                let early_thread_base_blocked = override_parent.is_none()
                    && drag_gold > 0.0
                    && base_part_progress_gold - drag_gold <= 0.0;
                let early_thread_blocked = override_parent.is_none()
                    && drag_gold > 0.0
                    && base_part_progress_gold + affix_net_ev_gold - drag_gold <= 0.0;
                let parent_prio =
                    subitem_continuous_prio(&part.item_id, &parent_id, raw_parent_prio, &bag_counts);
                part_cands.push(PartCand {
                    item_id: part.item_id.clone(),
                    parent_id,
                    parent_prio,
                    price: part.price,
                    tie_pts: affix_eval.tie_pts,
                    net_ev_gold: affix_eval.net_ev_gold,
                    wasted_surcharge_gold: affix_eval.wasted_surcharge_gold,
                    early_thread_blocked,
                    early_thread_base_blocked,
                    is_god_roll_part: affix_eval.is_god_roll_part,
                    is_split_override: override_parent.is_some(),
                    has_top_right_ribbon: part.was_price > part.price,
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
        let completes_parent_now = crate::core::midway::recipe::resolve_craft_tree(
            db,
            &parent_id,
            &bag_vec_pre_3a,
            None,
        )
        .is_some_and(|c| {
            !c.completed
                && db.item(&parent_id).is_some_and(|i| i.recipe_cost == 0)
                && c.missing_parts.len() == 1
                && c.missing_parts.get(&offer.item_id) == Some(&1)
        });
        let drag_gold = early_thread_drag_gold(&parent_id, None, &[], completes_parent_now);
        let base_part_progress_gold = target_progress_gold(&parent_id);
        if base_part_progress_gold - drag_gold <= 0.0 {
            continue;
        }
        part_cands.push(PartCand {
            item_id: offer.item_id.clone(),
            parent_id,
            parent_prio,
            price: offer.price,
            tie_pts: 0.0,
            net_ev_gold: 0.0,
            wasted_surcharge_gold: 0.0,
            early_thread_blocked: false,
            early_thread_base_blocked: false,
            is_god_roll_part: false,
            is_split_override: false,
            has_top_right_ribbon: offer.lto || offer.was_price > offer.price,
            source_col: None,
            source_part_idx: None,
            rect: offer.rect,
        });
    }

    // Focus order: god-roll core-affix parts strictly before plain/minor parts (ranked by net_ev_gold DESC,
    // then parent_prio DESC, tie_pts DESC), followed by ordinary parts sorted by urgency target DESC,
    // lowest wasted_surcharge_gold first, better-affix/cleaner copy first.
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
            .then_with(|| a.wasted_surcharge_gold.total_cmp(&b.wasted_surcharge_gold))
            .then_with(|| b.tie_pts.total_cmp(&a.tie_pts))
            .then_with(|| a.price.cmp(&b.price))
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
    // - Continuous wasted-surcharge vs `(search_cost_gold + completion_delay_gold)` tradeoff replaces
    //   hard `is_overpriced_offbuild -> continue`.
    let mut focused_part_parent: Option<String> = None;
    for cand in part_cands {
        if !cand.is_god_roll_part
            && !cand.is_split_override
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
        // Continuous wasted-surcharge vs search_cost + completion_delay tradeoff (Dimension 2B):
        // Adding `cand.item_id` (whether a leaf or intermediate like Veil -> Bloodstone) leaves zero
        // missing parts for `cand.parent_id` => it is the sole remaining closing component!
        let is_sole_remaining_part_of_parent = merge_info
            .as_ref()
            .is_some_and(|(mid, _)| mid == &cand.parent_id)
            || {
                let mut bag_plus = SharedBagLedger::from_counts(&bag_counts).to_bag_vec();
                bag_plus.push(cand.item_id.clone());
                crate::core::midway::recipe::resolve_craft_tree(
                    db,
                    &cand.parent_id,
                    &bag_plus,
                    None,
                )
                .is_some_and(|c| c.completed || c.missing_parts.is_empty())
            };
        let parent_total_cost = db
            .item(&cand.parent_id)
            .map(|i| i.cost)
            .unwrap_or(0) as f64;
        let completion_delay_gold = if is_sole_remaining_part_of_parent || cand.is_split_override {
            220.0 + 0.12 * parent_total_cost
        } else {
            match targets.unfinished_rank.get(&cand.parent_id).copied().unwrap_or(2) {
                0 => 160.0,
                1 => 90.0,
                _ => 50.0,
            }
        };
        // If even a clean part for this thread is too early (`early_thread_base_blocked`),
        // skip silently without popping a misleading `PART · OFF-BUILD` warning.
        if cand.early_thread_base_blocked && cand.early_thread_blocked {
            continue;
        }
        let overpriced_skip = augments_mode.is_kit()
            && !cand.is_split_override
            && cand.wasted_surcharge_gold > search_cost_gold + completion_delay_gold;
        if overpriced_skip {
            // Distinct amber warning badge (`配件·废词条溢价`) when wasted surcharge genuinely
            // exceeds the expected reroll search cost + completion delay cost.
            boxes.push(OverlayBox {
                rect: cand.rect,
                kind: HighlightKind::OverpricedPartWarn,
                is_antique: false,
                cursed: false,
                risk_warning: true,
                is_starred: false,
                has_top_right_ribbon: cand.has_top_right_ribbon,
                tag: OverlayTag::PartOverpricedOffbuild,
            });
            continue;
        }
        if cand.early_thread_blocked {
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
            has_top_right_ribbon: cand.has_top_right_ribbon,
            tag: if net_delta <= 0 {
                OverlayTag::Finish(step_seq)
            } else {
                OverlayTag::Buy(step_seq)
            },
        });
    }

    // ------------------------------------------------------------------------
    // Step 3B: `keep` Next-Round Craft Reserve (Aligned with `plan.rs:73-99`)
    // Uses `order_unfinished_by_claim_readiness` before `SharedBagLedger::claim_for_item`
    // so an on-shelf / nearly-finished item (e.g. `#4 Bloodstone` with `Veil` pinned) claims
    // shared bag parts (`Soul Booster`) before an off-shelf later item (`#5 Octarine Core`).
    // ------------------------------------------------------------------------
    let compute_shelf_later_and_keep =
        |kept_pins_filter: Option<&HashSet<usize>>, cur_gold: i32| -> (Option<String>, i32, i32) {
            if is_final_shop {
                return (None, 0, 0);
            }
            let mut shelf_avail_local: HashSet<String> = HashSet::new();
            for (ci, col) in columns.iter().enumerate() {
                if col_bought[ci] {
                    continue;
                }
                if let Some(kept) = kept_pins_filter {
                    if !kept.contains(&ci) {
                        continue;
                    }
                }
                shelf_avail_local.insert(col.item_id.clone());
                for (pi, part) in col.parts.iter().enumerate() {
                    if !part.owned && !bought_col_parts.contains(&(ci, pi)) {
                        shelf_avail_local.insert(part.item_id.clone());
                    }
                }
            }
            let active_unfinished: Vec<(usize, String)> = targets
                .goal_order
                .iter()
                .filter(|id| !bought_items.contains(*id) && targets.finished.contains_key(*id))
                .map(|id| {
                    let sel_idx = targets.unfinished_rank.get(id).copied().unwrap_or(5);
                    (sel_idx, id.clone())
                })
                .collect();
            let mut post_ledger = SharedBagLedger::from_counts(&bag_counts);
            let pre_bag_vec = post_ledger.to_bag_vec();
            let claim_order = order_unfinished_by_claim_readiness(
                db,
                &board.hero_npc,
                &board.archetype_id,
                &pre_bag_vec,
                Some(&shelf_avail_local),
                &active_unfinished,
            );
            let mut claimed_rem: HashMap<String, (bool, i32)> = HashMap::new();
            for pos in claim_order {
                let id = &active_unfinished[pos].1;
                let cur_bag = post_ledger.to_bag_vec();
                let craft_opt = crate::core::midway::recipe::resolve_craft_tree_for_shop_with_pref(
                    db,
                    id,
                    &cur_bag,
                    None,
                    &shelf_avail_local,
                    crate::core::midway::recipe::BranchPreference {
                        hero_npc: &board.hero_npc,
                        arch_id: &board.archetype_id,
                    },
                );
                post_ledger.claim_for_item(db, id);
                if let Some(craft) = craft_opt {
                    claimed_rem.insert(id.clone(), (craft.completed, craft.remaining_gold_needed));
                }
            }

            let total_rem_kit_gold: i32 = claimed_rem
                .values()
                .filter(|(completed, _)| !*completed)
                .map(|(_, rem_raw)| ((*rem_raw).max(0) as f64 * eff_factor).round() as i32)
                .sum();

            for id in &targets.goal_order {
                let Some(&(completed, rem_raw)) = claimed_rem.get(id) else {
                    continue;
                };
                if completed {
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
                let need = (rem_raw.max(0) as f64 * eff_factor).round() as i32;
                if need > 0 && cur_gold < need {
                    let keep = (need - next_income).clamp(0, cur_gold);
                    return (Some(id.clone()), keep, total_rem_kit_gold);
                }
                // Target is on shelf and already affordable (`cur_gold >= need`) -> keep = 0
                return (None, 0, total_rem_kit_gold);
            }
            (None, 0, total_rem_kit_gold)
        };
    let (_pre_later_target, keep_gold, pre_total_rem_kit_gold) =
        compute_shelf_later_and_keep(None, sim_gold);
    let mut spendable_extra = (sim_gold - keep_gold).max(0);

    // ------------------------------------------------------------------------
    // Step 3C: Standalone Right-Column Augments & Non-LTO Souvenirs
    // 100% kit & archetype-driven smart recommendation (NEVER disabled by `pinned_extra_augments`!).
    // Dynamically evaluates souvenir augments via `db.owned_souvenir_augment_ev` based on `souvenirs`.
    // ------------------------------------------------------------------------
    let mut any_aug_offer_needed = false;
    let mut committed_aug_pin_gold: i32 = 0;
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
                    has_top_right_ribbon: offer.lto || offer.was_price > offer.price,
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
            let Some(souv_pts) =
                db.owned_souvenir_augment_pts(&board.hero_npc, &board.archetype_id, souvenirs)
            else {
                continue;
            };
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
                        has_top_right_ribbon: offer.lto || offer.was_price > offer.price,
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
        let endgame_reserve = if is_final_shop {
            if pre_total_rem_kit_gold == 0 { 0 } else { 600 }
        } else {
            800
        };
        let endgame_surplus_fallback = eff_round >= 13
            && eval.gold_value.direct_gold > 0.0
            && offer.price > 0
            && spendable_extra >= offer.price + endgame_reserve;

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
                has_top_right_ribbon: offer.lto || offer.was_price > offer.price,
                tag: OverlayTag::Buy(step_seq),
            });
        } else if !is_final_shop && offer.price > sim_gold {
            let worth_pinning =
                eval.placement.is_passive_charge() || net_ev_gold >= price_f * 0.5;
            if aug_pinned == Some(true) {
                committed_aug_pin_gold = committed_aug_pin_gold.saturating_add(offer.price);
            } else if worth_pinning {
                committed_aug_pin_gold = committed_aug_pin_gold.saturating_add(offer.price);
                boxes.push(OverlayBox {
                    rect: offer.rect,
                    kind: HighlightKind::SuggestPin,
                    is_antique: false,
                    cursed: false,
                    risk_warning: false,
                    is_starred: is_extra_pinned,
                    has_top_right_ribbon: false,
                    tag: OverlayTag::Pin,
                });
            }
        }
    }

    // Buy remaining extra life via unified Difficulty 6 `EV / Gold` if surplus gold remains
    if !life_bought && eff_life_ev_per_gold >= 1.25 {
        if let Some((lp, lmax, lrect)) = life_offer {
            if !lmax && lp > 0 && sim_gold >= lp {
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
                    has_top_right_ribbon: false,
                    tag: OverlayTag::Buy(step_seq),
                });
            }
        }
    }

    // ------------------------------------------------------------------------
    // Step 3D: First-Principles Markov `B_pin > C_slot` Pin / Unpin + Committed Pin Budget
    // ------------------------------------------------------------------------
    struct PinEval {
        col_idx: usize,
        is_antique: bool,
        currently_pinned: bool,
        prio: f32,
        b_pin: f32,
        t_wait: f32,
        time_wait: f32,
        need_gold: i32,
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
                            let (raw_b_pin, t_wait) = compute_pin_benefit_and_wait(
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
                            let completes_parent = col.item_id == target_id
                                || targets.can_complete_on_shelf.contains(&target_id);
                            let drag_pts =
                                (early_thread_drag_gold(&target_id, None, &[], completes_parent) * 0.55 / 500.0)
                                    as f32;
                            let target_sunk =
                                targets.sunk_ratio.get(&target_id).copied().unwrap_or(0.0);
                            let order_pin_scale = if !items_mode.is_custom()
                                && !completes_parent
                                && target_sunk < 0.25
                            {
                                match targets.unfinished_rank.get(&target_id).copied().unwrap_or(0)
                                {
                                    0 => 1.0,
                                    1 => 0.85,
                                    2 => 0.65,
                                    3 => 0.45,
                                    4 => 0.32,
                                    _ => 0.25,
                                }
                            } else {
                                1.0
                            };
                            // Sole closing intermediate (e.g. Veil of Discord completing Bloodstone
                            // with Soul Booster already in bag) earns closure pin bonus.
                            let closure_pin_bonus = if col.item_id != target_id
                                && targets.can_complete_on_shelf.contains(&target_id)
                                && target_sunk >= 0.50
                            {
                                1.5
                            } else {
                                0.0
                            };
                            let b_pin = raw_b_pin * order_pin_scale + closure_pin_bonus - drag_pts;
                            let time_wait = (p50 - 2 - eff_round).max(0) as f32;
                            pin_cands.push(PinEval {
                                col_idx: ci,
                                is_antique,
                                currently_pinned: col.pinned == Some(true),
                                prio,
                                b_pin,
                                t_wait,
                                time_wait,
                                need_gold,
                                rect: col.header_rect,
                                god_roll_part: None,
                            });
                        }
                    }
                }
            }

            // Scan column sub-parts for:
            // (a) unaffordable high-EV core-affix parts (`is_god_roll_part`, reachable within 1-2 rounds), OR
            // (b) sole remaining unowned closing component of a `sunk_ratio >= 0.50` active-kit item
            //     that is unaffordable now (`price > sim_gold`) but buyable next round (`price <= sim_gold + next_income`).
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
                let Some(craft) =
                    crate::core::midway::recipe::resolve_craft_tree(db, &parent_id, &post_bag_vec, None)
                else {
                    continue;
                };
                if craft.completed || !craft.missing_any_ids.contains(&part.item_id) {
                    continue;
                }
                let affix_eval = eval_part_affix(part);
                let parent_sunk = targets.sunk_ratio.get(&parent_id).copied().unwrap_or(0.0);
                let is_sole_closing_part = parent_sunk >= 0.50
                    && part.price <= sim_gold + next_income
                    && ((craft.missing_parts.len() == 1
                        && craft.missing_parts.get(&part.item_id) == Some(&1))
                        || (craft.missing_any_ids.len() == 1
                            && craft.missing_any_ids.contains(&part.item_id)));
                if !affix_eval.is_god_roll_part && !is_sole_closing_part {
                    continue;
                }
                let gold_wait = ((part.price - sim_gold) as f64 / pin_income).ceil().max(1.0) as f32;
                if gold_wait > 2.0 {
                    continue;
                }
                let prio = targets
                    .goal_priority
                    .get(&parent_id)
                    .copied()
                    .unwrap_or(1000.0);
                let b_pin = if is_sole_closing_part {
                    ((750.0 + 0.15 * prio as f64) / 500.0) as f32
                } else {
                    let drag_pts =
                        (early_thread_drag_gold(&parent_id, None, &[], false) * 0.55 / 500.0) as f32;
                    (affix_eval.net_ev_gold / 500.0) * 0.85 - drag_pts
                };
                if best_part_pin.as_ref().is_none_or(|cur| b_pin > cur.b_pin) {
                    best_part_pin = Some(PinEval {
                        col_idx: ci,
                        is_antique: false,
                        currently_pinned: col.pinned == Some(true),
                        prio,
                        b_pin,
                        t_wait: gold_wait,
                        time_wait: 0.0,
                        need_gold: part.price,
                        rect: col.header_rect,
                        god_roll_part: Some((part.item_id.clone(), part.price)),
                    });
                }
            }
            if let Some(part_cand) = best_part_pin {
                pin_cands.push(part_cand);
            }
        }

        // Committed Pin Budget (Dimension 4.2): include pinned right-column augment bill + each
        // accepted left-column pin bill when computing real `gold_wait` for additional pin slots!
        let mut committed_pin_gold: i32 = committed_aug_pin_gold;
        let mut remaining = pin_cands;
        while !remaining.is_empty() && active_m < total_cols.saturating_sub(1) {
            let eff_wait_for = |c: &PinEval| -> f32 {
                let real_gold_wait = ((committed_pin_gold + c.need_gold - sim_gold).max(0) as f64
                    / pin_income)
                    .ceil()
                    .max(1.0) as f32;
                real_gold_wait.max(c.time_wait).max(1.0)
            };
            let best_pos = remaining
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| {
                    let net_a = a.b_pin
                        - compute_slot_cost(eff_wait_for(a), active_m, total_cols, n_open_targets);
                    let net_b = b.b_pin
                        - compute_slot_cost(eff_wait_for(b), active_m, total_cols, n_open_targets);
                    net_a.total_cmp(&net_b)
                })
                .map(|(i, _)| i);
            let Some(pos) = best_pos else { break };
            let mut cand = remaining.remove(pos);
            if keep_pinned_cols.contains(&cand.col_idx) {
                continue;
            }
            let eff_t_wait = eff_wait_for(&cand);
            cand.t_wait = eff_t_wait;
            let c_slot = compute_slot_cost(eff_t_wait, active_m, total_cols, n_open_targets);
            if cand.b_pin > c_slot {
                keep_pinned_cols.insert(cand.col_idx);
                committed_pin_gold = committed_pin_gold.saturating_add(cand.need_gold);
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
                        has_top_right_ribbon: false,
                        tag: OverlayTag::Pin,
                    });
                }
            } else {
                unpinned_leftover.push(cand);
                for mut rem_c in remaining {
                    rem_c.t_wait = eff_wait_for(&rem_c);
                    unpinned_leftover.push(rem_c);
                }
                break;
            }
        }
    }

    // Dynamic post-reroll minimum gold floor (Dimension 5): anchor to the cheapest unowned base
    // component among the top-2 unfinished targets (`unfinished_rank <= 1`), clamped to `[400, 600]`.
    let dynamic_reroll_keep: i32 = targets
        .missing_parts
        .iter()
        .filter(|(_, parents)| {
            parents.iter().any(|p| {
                !bought_items.contains(p)
                    && targets
                        .unfinished_rank
                        .get(p)
                        .copied()
                        .unwrap_or(usize::MAX)
                        <= 1
            })
        })
        .filter_map(|(part_id, _)| db.item(part_id).map(|i| i.cost))
        .filter(|&c| c > 0)
        .min()
        .map(|c| c.clamp(400, 600))
        .unwrap_or(tune::REROLL_KEEP);

    // Idle-Shelf Pin Invariant:
    // Whenever this turn has 0 buy actions and will NOT reroll, if any active-kit target,
    // prerequisite intermediate, or sunk-cost half-built closure target sits on the shelf with
    // positive net pin value (`b_pin > 0.0`) and `t_wait <= 2.0`, ALWAYS emit `Pin` for the
    // highest-priority one (keeping >= 1 free rolling slot)!
    let kit_all_completed = !no_starred_targets
        && targets.finished.is_empty()
        && targets.intermediate_finished.is_empty()
        && targets.missing_parts.is_empty();
    let has_open_perm_socket = bag.iter().any(|id| {
        let canon = db.item(id).map(|i| i.id.as_str()).unwrap_or(id.as_str());
        let is_perm = starred_targets.iter().any(|t| t == canon)
            || db.item(canon).is_some_and(|i| i.cost >= 2200);
        if !is_perm {
            return false;
        }
        let used: i32 = used_sockets
            .iter()
            .filter(|(k, _)| db.item(k).map(|i| i.id.as_str()).unwrap_or(k.as_str()) == canon)
            .map(|(_, c)| *c)
            .sum();
        db.item(canon).is_some_and(|it| it.sockets > 0 && it.sockets > used)
    });
    if !is_final_shop && active_m < total_cols.saturating_sub(1) && !unpinned_leftover.is_empty() {
        let has_buy_now = boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy);
        let has_rollable_pre =
            kit_all_completed || has_rollable_target_for_round(db, targets, eff_round);
        let reroll_tuple_pre = reroll.map(|(c, f, _)| (c, f));
        let would_reroll = unread == 0
            && !has_buy_now
            && !(no_starred_targets || !has_rollable_pre)
            && expected_reroll_net_ev_gold(
                db,
                board,
                targets,
                eff_round,
                eff_factor,
                sim_gold,
                keep_gold,
                reroll_tuple_pre,
                total_cols,
                keep_pinned_cols.len(),
                kit_all_completed,
                is_final_shop,
                has_open_perm_socket,
                Some(dynamic_reroll_keep),
            ) > 0.0;
        if !has_buy_now && !would_reroll {
            if let Some(best_idle) = unpinned_leftover
                .into_iter()
                .filter(|c| {
                    c.god_roll_part.is_none()
                        && c.b_pin > 0.0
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
                        has_top_right_ribbon: false,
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
                has_top_right_ribbon: false,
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
                has_top_right_ribbon: false,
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
    if let Some((lp, lrect)) = zero_life_reserved {
        if !has_other_buy && reroll_is_free && gold >= lp && free_cols >= 1 {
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
                    has_top_right_ribbon: false,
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
    let (mut later_target_id, mut final_keep_gold, _final_total_rem_kit_gold) =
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
    // Stage 2C Anti-Bankruptcy Pin & Life Reserve:
    // 1. Fold `committed_aug_pin_gold` (already-pinned or newly SuggestPin'd right-column augments)
    //    into `final_keep_gold` so rerolling NEVER bankrupts a locked god-roll augment!
    if !is_final_shop && committed_aug_pin_gold > 0 {
        let aug_keep = (committed_aug_pin_gold - (next_income * 3 / 4)).clamp(0, sim_gold);
        final_keep_gold = final_keep_gold.max(aug_keep);
    }
    // 2. Enforce survival reroll floor >= `eff_life_price` when `lives <= 1` (unbought) or
    //    `is_pre_boss_round && lives <= 2` (unbought).
    let eff_reroll_keep = crate::core::midway::shop_d6_ev::diff6_survival_reroll_floor(
        dynamic_reroll_keep,
        lives as i32,
        life_bought || zero_life_reserved.is_some(),
        life_offer.is_some_and(|(_, lmax, _)| lmax),
        life_offer.map(|(lp, _, _)| lp),
        is_pre_boss_round(eff_round),
    );
    let has_any_buy = boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy);
    let has_any_action = boxes
        .iter()
        .any(|b| matches!(b.kind, HighlightKind::PrimaryBuy | HighlightKind::SuggestPin));
    let has_rollable = kit_all_completed || has_rollable_target_for_round(db, targets, eff_round);
    let reroll_tuple = reroll.map(|(c, f, _)| (c, f));
    let show_reroll_hint = if zero_life_free_reroll_first {
        unread == 0
    } else {
        unread == 0
            && !has_any_buy
            && !(no_starred_targets || !has_rollable)
            && expected_reroll_net_ev_gold(
                db,
                board,
                targets,
                eff_round,
                eff_factor,
                sim_gold,
                final_keep_gold,
                reroll_tuple,
                total_cols,
                effective_pinned_cols,
                kit_all_completed,
                is_final_shop,
                has_open_perm_socket,
                Some(eff_reroll_keep),
            ) > 0.0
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

    // Anti-nonsense `攒钱合 XXX` gate (Dimension 4.3):
    // Only warn the player to save gold when `sim_gold` can actually trigger a misclick spend
    // on the current screen (paid reroll OR any unbought column/part/offer/craft/life `<= sim_gold`).
    let has_spending_temptation =
        reroll.is_some_and(|(cost, free, _)| free == 0 && cost > 0 && sim_gold >= cost)
            || columns.iter().enumerate().any(|(ci, col)| {
                !col_bought[ci]
                    && ((col.total_price > 0 && col.total_price <= sim_gold)
                        || col.parts.iter().enumerate().any(|(pi, p)| {
                            !p.owned
                                && !bought_col_parts.contains(&(ci, pi))
                                && p.price > 0
                                && p.price <= sim_gold
                        }))
            })
            || offers.iter().enumerate().any(|(oi, o)| {
                !handled_offers.contains(&oi) && o.price > 0 && o.price <= sim_gold
            })
            || crafts
                .iter()
                .any(|c| !bought_items.contains(&c.item_id) && c.price > 0 && c.price <= sim_gold)
            || life_offer
                .is_some_and(|(lp, lmax, _)| !lmax && !life_bought && lp > 0 && sim_gold >= lp);

    let save_for_item_id = if unread == 0
        && !no_starred_targets
        && !has_any_action
        && !show_reroll_hint
        && !is_final_shop
        && final_keep_gold > 0
        && has_spending_temptation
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
                    has_top_right_ribbon: false,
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
        visitor_item_picker: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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

        // Pick Troll Warlord's highest-excess hero skill affix dynamically from empirical data.
        let top_hero_affix = db
            .raw
            .affixes
            .iter()
            .filter(|a| a.hero == hero && a.pool != "Eldritch" && a.pool != "EventNPC")
            .max_by(|a, b| {
                db.arch_aug_excess_utility(hero, &arch, &a.short)
                    .total_cmp(&db.arch_aug_excess_utility(hero, &arch, &b.short))
            })
            .map(|a| a.id.clone())
            .expect("troll warlord hero affix");

        // Track A (manual stars non-empty): pinning another extra augment MUST NEVER shut off
        // smart auto-recommendation of a high-value core skill augment!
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
                teammate_auras: None,
            columns: vec![],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: top_hero_affix.clone(),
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
        // of high-value core skill augment!
        assert!(
            scene_other_starred
                .boxes
                .iter()
                .any(|b| b.rect == aug_rect && b.kind == HighlightKind::PrimaryBuy),
            "Extra pinned augments must NEVER turn off smart auto-recommendation: {:?}",
            scene_other_starred.boxes
        );

        // Track B (0-star default auto mode): high-value core skill augment auto-triggers!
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
                teammate_auras: None,
            columns: vec![],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: top_hero_affix,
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

        // Starred `item_extra_charge` on passive-CD Ballista -> clean green `Buy(1)`!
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                        was_price: 0,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                        was_price: 0,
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
                tooltip_occluded_slots: [false; 9],
                snapped_gear_rects: None,
            }),
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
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
            ..RewardDecisionCtx::default()
        };
        apply_archetype_reward_deltas_full(&db, hero, arch, &rew_ctx, &mut ditto_rew);
        assert!(
            ditto_rew.cards[0].win_delta.is_finite() && ditto_rew.cards[0].win_delta.abs() <= 4.0,
            "Ditto must stay causally anchored to rewards.json prior: {:?}",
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
        assert!(
            tuner_rew.cards[0].win_delta.is_finite()
                && tuner_rew.cards[0].win_delta.abs() <= 10.0,
            "AugmentTuner must be causally anchored to rewards.json prior + bounded EB residual: {:?}",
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
            "3,269g with off-shelf targets MUST highlight Reroll Shop! boxes={:?}, ev={:.1}, starred={:?}, save={:?}",
            scene_off_shelf.boxes,
            expected_reroll_net_ev_gold(
                &db,
                &board_r11,
                &targets_off_shelf,
                11,
                1.0,
                3269,
                0,
                Some((125, 0)),
                3,
                0,
                false,
                false,
                false,
                Some(450),
            ),
            mirana_kit1,
            scene_off_shelf.save_for_item_id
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
                teammate_auras: None,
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
                teammate_auras: None,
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
            .iter()
            .filter_map(|(pid, parents)| {
                if targets.intermediate_finished.contains_key(pid)
                    || targets.finished.contains_key(pid)
                {
                    return None;
                }
                let in_early_active = parents
                    .iter()
                    .any(|p| targets.unfinished_rank.get(p).copied().unwrap_or(9) <= 1);
                if !in_early_active {
                    return None;
                }
                let it = db.item(pid)?;
                (it.cost >= 450 && it.cost <= 2000).then_some((pid.clone(), it.cost))
            })
            .next()
            .expect("kit must have an affordable leaf missing component in active top-2 slots");

        let profile = db.classify_arch_skills(hero, arch);
        let offbuild_affix = db
            .raw
            .affixes
            .iter()
            .find(|a| {
                a.hero == hero
                    && matches!(a.pool.as_str(), "Ability" | "Shard" | "Scepter")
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
                        was_price: 0,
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
                        was_price: 0,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
                columns: vec![
                    ShopPlanColumn {
                        item_id: "item_dummy_col_custom".into(),
                        total_price: 9999,
                        pinned: Some(false),
                        header_rect: NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 },
                        parts: vec![ShopPlanPart {
                            item_id: custom_missing_part,
                            price: 1000,
                        was_price: 0,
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
                teammate_auras: None,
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
                        was_price: 0,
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
                        was_price: 0,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_dummy_f1".into(),
                    total_price: 9999,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![ShopPlanPart {
                        item_id: distinct_parent_parts[0].1.clone(),
                        price: distinct_parent_parts[0].2,
                        was_price: 0,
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
                        was_price: 0,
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
        use crate::core::midway::augment::{evaluate_placement, PlacementReason};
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
        let expected_pts = eval_scroll.gold_value.total_gold / 500.0;
        assert!(
            (eval_scroll.points - expected_pts).abs() < 1e-3,
            "item_extra_charge on Wind Waker must have ZERO item_synergy_bonus and unified gold-value points: got {}, expected {}",
            eval_scroll.points,
            expected_pts
        );
        assert!(!eval_scroll.is_passive_charge_synergy);
        assert!(!eval_scroll.is_high_value, "Mars 2400g extra_charge scroll must NOT be high value");
        let eval_part = evaluate_augment(&db, &ctx_mars, "item_extra_charge", 4, false, 3800, true, true);
        assert!(!eval_part.is_high_value, "Mars +1200g extra_charge part must NOT be high value");

        // 2. Under unified orthogonal gold-EV, `item_extra_charge` never artificially boosts
        //    sellable non-kit transitional items (`item_force_staff`) over permanent kit hosts
        //    (`item_wind_waker`).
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
                    if item_id == "item_wind_waker"
            ),
            "Free item_extra_charge must prefer permanent kit Wind Waker over non-kit Force Staff: {place_disp:?}"
        );

        // 3. Shop: Mars does NOT buy 2400g standalone `item_extra_charge` scroll AND does NOT
        //    buy `+1200g` charge-attached `item_cyclone` (emits OverpricedPartWarn instead of PrimaryBuy).
        let rect_scroll = NormRect { x: 0.72, y: 0.30, w: 0.142, h: 0.124 };
        let rect_cyclone = NormRect { x: 0.14, y: 0.36, w: 0.136, h: 0.056 };
        let mut targets = derive_active_targets(&sess.board, &db, 8);
        targets.unfinished_rank.insert("item_wind_waker".into(), 0);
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
                teammate_auras: None,
            columns: vec![ShopPlanColumn {
                item_id: "item_wind_waker".into(),
                total_price: 6800,
                pinned: Some(false),
                header_rect: NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 },
                parts: vec![ShopPlanPart {
                    item_id: "item_cyclone".into(),
                    price: 3800, // 2600 base + 1200 T4 markup
                    was_price: 0,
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

        // 5. Echo Sabre holder: `item_extra_charge` gets PassiveCharge high-value recommendation!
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
                teammate_auras: None,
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
                teammate_auras: None,
                columns: vec![
                    ShopPlanColumn {
                        item_id: "item_moon_shard".into(),
                        total_price: 4000,
                        pinned: Some(false),
                        header_rect: rect_moon_shard,
                        parts: vec![ShopPlanPart {
                            item_id: "item_point_booster".into(),
                            price: 1200,
                        was_price: 0,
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
                        was_price: 0,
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

        // 2. Right panel in Custom mode: Ballista IS a passive charge synergy carrier (#37998 / #38302);
        //    `item_extra_charge` surfaces Ballista's carrier badge.
        let vms = build_midway_section_vms(&db, &sess, &sess.board, Language::ZhCn);
        let charge_row = vms
            .augments
            .iter()
            .find(|r| r.affix_id == "item_extra_charge")
            .expect("item_extra_charge row");
        assert!(
            charge_row.carrier_badge.contains("弩炮"),
            "Ballista must be tagged as item_extra_charge passive-charge carrier: {}",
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_bloodstone".into(),
                    total_price: 4400,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.14, y: 0.19, w: 0.136, h: 0.102 },
                    parts: vec![ShopPlanPart {
                        item_id: "item_point_booster".into(),
                        price: 2000, // 1200 base + 800 T3 markup
                        was_price: 0,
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
                teammate_auras: None,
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

        // 1. Sniper Headshot R2 + LTO Null Talisman 404g -> MUST highlight Buy 1 because
        //    Vambrace / Treads of Ermacor freely toggles STR/AGI/INT once crafted (v0.7.7)!
        let sc_hs_null = run_lto("sniper_sniper_headshot_damage", "item_null_talisman");
        assert!(
            sc_hs_null
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::PrimaryBuy && b.tag == OverlayTag::Buy(1)),
            "Sniper Headshot R2 MUST buy discounted LTO Null Talisman 404g for free-toggle Vambrace: {:?}",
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
                teammate_auras: None,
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
                        was_price: 0,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                        was_price: 0,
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
                            was_price: 0,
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
                        was_price: 0,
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
                        was_price: 0,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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
                teammate_auras: None,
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

    #[test]
    fn v076_muerta_screenshots_2_to_5_build_order_split_buy_and_lto_gates() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway_data.json");
        let hero = "npc_dota_hero_muerta";
        let arch = "muerta_muerta_the_calling";
        let kit: Vec<String> = db
            .build_archetype(hero, arch)
            .expect("muerta_muerta_the_calling")
            .kits[0]
            .items
            .to_vec();
        // Verify kit order: #1 Treads, #2 Daedalus, #3 Mjollnir, #4 Devastator, #5 Ballista, #6 Wind Waker
        assert_eq!(kit[0], "item_power_treads");
        assert_eq!(kit[1], "item_greater_crit");
        assert_eq!(kit[2], "item_mjollnir");
        assert_eq!(kit[3], "item_devastator");
        assert_eq!(kit[4], "item_dc_ballista");
        assert_eq!(kit[5], "item_wind_waker");

        let mk_rect = |x: f32, y: f32| NormRect { x, y, w: 0.14, h: 0.08 };
        let reroll_rect = mk_rect(0.80, 0.85);
        let c1_rect = mk_rect(0.10, 0.10);
        let c2_rect = mk_rect(0.35, 0.10);
        let c3_rect = mk_rect(0.60, 0.10);
        let p_rect = |col: usize, idx: usize| mk_rect(0.10 + col as f32 * 0.25, 0.30 + idx as f32 * 0.12);
        let star_set: HashSet<String> = kit.iter().cloned().collect();
        let empty_set: HashSet<String> = HashSet::new();
        let empty_map: HashMap<String, usize> = HashMap::new();

        // --- Screenshot 2: Muerta R2, 1271g, bag = [item_boots] ---
        // Col 1: Maelstrom (Mithril Hammer 1600, Gloves 700 [Dead Shot CD T1 + cursed])
        // Col 2: Null Talisman
        // Col 3: Perseverance (Ring of Health 700, Void Stone 560 [cursed eldritch])
        let bag_s2 = vec!["item_boots".to_string()];
        let board_s2 = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Physical,
            arch,
            &bag_s2,
            &star_set,
            &empty_set,
            &empty_map,
        );
        let avail_s2: HashSet<String> = [
            "item_maelstrom",
            "item_mithril_hammer",
            "item_gloves",
            "item_null_talisman",
            "item_pers",
            "item_ring_of_health",
            "item_void_stone",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let targets_s2 = derive_active_targets_for_shop(&board_s2, &db, &bag_s2, &avail_s2, 2);
        let gloves_s2_rect = p_rect(0, 1);
        let void_s2_rect = p_rect(2, 1);
        let scene_s2 = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_s2,
            targets: &targets_s2,
            bag: &bag_s2,
            item_slots: None,
            starred_targets: &kit,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1271,
            round: 2,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
                teammate_auras: None,
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_maelstrom".into(),
                    total_price: 2300,
                    pinned: Some(false),
                    header_rect: c1_rect,
                    parts: vec![
                        ShopPlanPart {
                            item_id: "item_mithril_hammer".into(),
                            price: 1600,
                            was_price: 0,
                            owned: false,
                            cursed: false,
                            eldritch_text: None,
                            rect: p_rect(0, 0),
                            aug_rect: None,
                            aug: None,
                        },
                        ShopPlanPart {
                            item_id: "item_gloves".into(),
                            price: 700,
                            was_price: 0,
                            owned: false,
                            cursed: true,
                            eldritch_text: Some("-5 Attack Speed".into()),
                            rect: gloves_s2_rect,
                            aug_rect: Some(gloves_s2_rect),
                            aug: Some(ShopPlanAug {
                                affix_id: "item_dark_carnival_affix_muerta_dead_shot_AbilityCooldown_AbilityManaCost".into(),
                                tier: 1,
                                has_penalty: true,
                            }),
                        },
                    ],
                },
                ShopPlanColumn {
                    item_id: "item_null_talisman".into(),
                    total_price: 505,
                    pinned: Some(false),
                    header_rect: c2_rect,
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_pers".into(),
                    total_price: 1260,
                    pinned: Some(false),
                    header_rect: c3_rect,
                    parts: vec![
                        ShopPlanPart {
                            item_id: "item_ring_of_health".into(),
                            price: 700,
                            was_price: 0,
                            owned: false,
                            cursed: false,
                            eldritch_text: None,
                            rect: p_rect(2, 0),
                            aug_rect: None,
                            aug: None,
                        },
                        ShopPlanPart {
                            item_id: "item_void_stone".into(),
                            price: 560,
                            was_price: 700,
                            owned: false,
                            cursed: true,
                            eldritch_text: Some("+1% Shop Prices".into()),
                            rect: void_s2_rect,
                            aug_rect: None,
                            aug: None,
                        },
                    ],
                },
            ],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((50, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_s2.boxes.iter().any(|b| {
                b.kind == HighlightKind::PrimaryBuy
                    && (b.rect.x - gloves_s2_rect.x).abs() < 1e-4
                    && (b.rect.y - gloves_s2_rect.y).abs() < 1e-4
            }),
            "Screenshot 2: must buy Gloves of Haste 700g (own-hero Dead Shot T1 + curse must NOT block): {:?}",
            scene_s2.boxes
        );
        assert!(
            !scene_s2.boxes.iter().any(|b| b.kind == HighlightKind::OverpricedPartWarn),
            "Screenshot 2: must NOT emit OverpricedPartWarn on Gloves or Void Stone: {:?}",
            scene_s2.boxes
        );
        assert!(
            !scene_s2.boxes.iter().any(|b| {
                b.kind == HighlightKind::PrimaryBuy && (b.rect.x - void_s2_rect.x).abs() < 1e-4
            }),
            "Screenshot 2: must NEVER buy #6 Wind Waker's Void Stone 560g in R2: {:?}",
            scene_s2.boxes
        );

        // Screenshot 2 variant: without Gloves in Col 1 -> must NOT buy Void Stone, must suggest Reroll!
        let scene_s2_no_gloves = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_s2,
            targets: &targets_s2,
            bag: &bag_s2,
            item_slots: None,
            starred_targets: &kit,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1271,
            round: 2,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
                teammate_auras: None,
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_null_talisman".into(),
                    total_price: 505,
                    pinned: Some(false),
                    header_rect: c2_rect,
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_pers".into(),
                    total_price: 1260,
                    pinned: Some(false),
                    header_rect: c3_rect,
                    parts: vec![
                        ShopPlanPart {
                            item_id: "item_ring_of_health".into(),
                            price: 700,
                            was_price: 0,
                            owned: false,
                            cursed: false,
                            eldritch_text: None,
                            rect: p_rect(2, 0),
                            aug_rect: None,
                            aug: None,
                        },
                        ShopPlanPart {
                            item_id: "item_void_stone".into(),
                            price: 560,
                            was_price: 700,
                            owned: false,
                            cursed: true,
                            eldritch_text: Some("+1% Shop Prices".into()),
                            rect: void_s2_rect,
                            aug_rect: None,
                            aug: None,
                        },
                    ],
                },
            ],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((50, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene_s2_no_gloves.boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy),
            "Screenshot 2 (no Gloves): must not buy #6 Void Stone: {:?}",
            scene_s2_no_gloves.boxes
        );
        assert!(
            scene_s2_no_gloves.show_reroll_hint,
            "Screenshot 2 (no Gloves): must recommend Reroll 50g: {:?}",
            scene_s2_no_gloves.boxes
        );

        // --- Screenshot 3: Muerta R3, 1969g, bag = [item_boots, item_void_stone] ---
        // Col 1: Aghanim's Shard
        // Col 2: Power Treads 1920g (Gloves 960 [Pierce the Veil T2 + cursed], Robe 960 [Spectral Blast Shard T2])
        // Col 3: Dragon Lance (Band of Elvenskin 810, Belt of Strength 455)
        let bag_s3 = vec!["item_boots".to_string(), "item_void_stone".to_string()];
        let board_s3 = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Physical,
            arch,
            &bag_s3,
            &star_set,
            &empty_set,
            &empty_map,
        );
        let avail_s3: HashSet<String> = [
            "item_aghanims_shard",
            "item_power_treads",
            "item_gloves",
            "item_robe",
            "item_dragon_lance",
            "item_boots_of_elves",
            "item_belt_of_strength",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let targets_s3 = derive_active_targets_for_shop(&board_s3, &db, &bag_s3, &avail_s3, 3);
        let gloves_s3_rect = p_rect(1, 0);
        let robe_s3_rect = p_rect(1, 1);
        let belt_s3_rect = p_rect(2, 1);
        let scene_s3 = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_s3,
            targets: &targets_s3,
            bag: &bag_s3,
            item_slots: None,
            starred_targets: &kit,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1969,
            round: 3,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
                teammate_auras: None,
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_aghanims_shard".into(),
                    total_price: 1400,
                    pinned: Some(false),
                    header_rect: c1_rect,
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_power_treads".into(),
                    total_price: 1920,
                    pinned: Some(false),
                    header_rect: c2_rect,
                    parts: vec![
                        ShopPlanPart {
                            item_id: "item_gloves".into(),
                            price: 960,
                            was_price: 0,
                            owned: false,
                            cursed: true,
                            eldritch_text: Some("-6 Intelligence".into()),
                            rect: gloves_s3_rect,
                            aug_rect: Some(gloves_s3_rect),
                            aug: Some(ShopPlanAug {
                                affix_id: "item_dark_carnival_affix_muerta_pierce_the_veil_AbilityCooldown_AbilityManaCost".into(),
                                tier: 2,
                                has_penalty: true,
                            }),
                        },
                        ShopPlanPart {
                            item_id: "item_robe".into(),
                            price: 960,
                            was_price: 0,
                            owned: false,
                            cursed: false,
                            eldritch_text: None,
                            rect: robe_s3_rect,
                            aug_rect: Some(robe_s3_rect),
                            aug: Some(ShopPlanAug {
                                affix_id: "item_dark_carnival_affix_muerta_spectral_blast_AbilityCooldown_AbilityManaCost".into(),
                                tier: 2,
                                has_penalty: false,
                            }),
                        },
                    ],
                },
                ShopPlanColumn {
                    item_id: "item_dragon_lance".into(),
                    total_price: 1265,
                    pinned: Some(false),
                    header_rect: c3_rect,
                    parts: vec![
                        ShopPlanPart {
                            item_id: "item_boots_of_elves".into(),
                            price: 810,
                            was_price: 0,
                            owned: false,
                            cursed: false,
                            eldritch_text: None,
                            rect: p_rect(2, 0),
                            aug_rect: None,
                            aug: None,
                        },
                        ShopPlanPart {
                            item_id: "item_belt_of_strength".into(),
                            price: 455,
                            was_price: 0,
                            owned: false,
                            cursed: false,
                            eldritch_text: None,
                            rect: belt_s3_rect,
                            aug_rect: None,
                            aug: None,
                        },
                    ],
                },
            ],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((50, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene_s3.boxes.iter().any(|b| {
                b.kind == HighlightKind::PrimaryBuy
                    && (b.rect.x - c2_rect.x).abs() < 1e-4
                    && (b.rect.y - c2_rect.y).abs() < 1e-4
            }),
            "Screenshot 3: must NOT whole-column Finish Power Treads for 1920g: {:?}",
            scene_s3.boxes
        );
        let s3_buys: Vec<_> = scene_s3
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::PrimaryBuy)
            .collect();
        assert_eq!(
            s3_buys.len(),
            2,
            "Screenshot 3: must cross-column split-buy Gloves (960g) + Belt (455g): {:?}",
            scene_s3.boxes
        );
        assert!(
            s3_buys.iter().any(|b| {
                (b.rect.x - gloves_s3_rect.x).abs() < 1e-4 && (b.rect.y - gloves_s3_rect.y).abs() < 1e-4
            }),
            "Screenshot 3: must include Gloves 960g: {:?}",
            s3_buys
        );
        assert!(
            s3_buys.iter().any(|b| {
                (b.rect.x - belt_s3_rect.x).abs() < 1e-4 && (b.rect.y - belt_s3_rect.y).abs() < 1e-4
            }),
            "Screenshot 3: must include Belt of Strength 455g (saving 505g): {:?}",
            s3_buys
        );

        // --- Screenshots 4 & 5: Muerta R4, 1347g and 547g, bag = [item_boots, item_lesser_crit, item_void_stone] ---
        // Col 1: Enchanted Quiver 3032 (Broadsword 1515 [Dead Shot T2 + cursed], Staff of Wizardry 810)
        // Col 2: Phase Boots 1465 (Chainmail 505 [cursed], Blades of Attack 960 [Spectral Blast T2])
        // Col 3: Aether Lens 1414
        // LTO: Augment Upgrade Tool 1215g (discounted -20%)
        let bag_s4 = vec![
            "item_boots".to_string(),
            "item_lesser_crit".to_string(),
            "item_void_stone".to_string(),
        ];
        let board_s4 = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Physical,
            arch,
            &bag_s4,
            &star_set,
            &empty_set,
            &empty_map,
        );
        let avail_s4: HashSet<String> = [
            "item_dc_enchanted_quiver",
            "item_broadsword",
            "item_staff_of_wizardry",
            "item_phase_boots",
            "item_chainmail",
            "item_blades_of_attack",
            "item_aether_lens",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let targets_s4 = derive_active_targets_for_shop(&board_s4, &db, &bag_s4, &avail_s4, 4);
        let lto_rect = mk_rect(0.80, 0.20);
        let slots_s4: [Option<String>; 9] = [
            Some("item_boots".into()),
            Some("item_lesser_crit".into()),
            Some("item_void_stone".into()),
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        for gold_s4 in [1347i32, 547i32] {
            let scene_s4 = plan_shop_overlay(ShopPlanInput {
                db: &db,
                board: &board_s4,
                targets: &targets_s4,
                bag: &bag_s4,
                item_slots: Some(&slots_s4),
                starred_targets: &kit,
                pinned_extra_items: &[],
                starred_augments: &[],
                gold: gold_s4,
                round: 4,
                diff: 7,
                shop_factor: 1.0,
                lives: 3,
                has_shard: false,
                has_scepter: false,
                souvenirs: &[],
                used_sockets: &[("item_lesser_crit".to_string(), 1)],
                owned_skill_stacks: &[],
                owned_augs: &[],
                teammate_auras: None,
                columns: vec![
                    ShopPlanColumn {
                        item_id: "item_dc_enchanted_quiver".into(),
                        total_price: 3032,
                        pinned: Some(false),
                        header_rect: c1_rect,
                        parts: vec![
                            ShopPlanPart {
                                item_id: "item_broadsword".into(),
                                price: 1515,
                                was_price: 0,
                                owned: false,
                                cursed: true,
                                eldritch_text: Some("-6 Strength".into()),
                                rect: p_rect(0, 0),
                                aug_rect: Some(p_rect(0, 0)),
                                aug: Some(ShopPlanAug {
                                    affix_id: "item_dark_carnival_affix_muerta_dead_shot_AbilityCooldown_AbilityManaCost".into(),
                                    tier: 2,
                                    has_penalty: true,
                                }),
                            },
                            ShopPlanPart {
                                item_id: "item_staff_of_wizardry".into(),
                                price: 810,
                                was_price: 1000,
                                owned: false,
                                cursed: false,
                                eldritch_text: None,
                                rect: p_rect(0, 1),
                                aug_rect: None,
                                aug: None,
                            },
                        ],
                    },
                    ShopPlanColumn {
                        item_id: "item_phase_boots".into(),
                        total_price: 1465,
                        pinned: Some(false),
                        header_rect: c2_rect,
                        parts: vec![
                            ShopPlanPart {
                                item_id: "item_chainmail".into(),
                                price: 505,
                                was_price: 0,
                                owned: false,
                                cursed: true,
                                eldritch_text: Some("-30 Mana".into()),
                                rect: p_rect(1, 0),
                                aug_rect: None,
                                aug: None,
                            },
                            ShopPlanPart {
                                item_id: "item_blades_of_attack".into(),
                                price: 960,
                                was_price: 0,
                                owned: false,
                                cursed: false,
                                eldritch_text: None,
                                rect: p_rect(1, 1),
                                aug_rect: Some(p_rect(1, 1)),
                                aug: Some(ShopPlanAug {
                                    affix_id: "item_dark_carnival_affix_muerta_spectral_blast_AbilityCooldown_AbilityManaCost".into(),
                                    tier: 2,
                                    has_penalty: false,
                                }),
                            },
                        ],
                    },
                    ShopPlanColumn {
                        item_id: "item_aether_lens".into(),
                        total_price: 1414,
                        pinned: Some(false),
                        header_rect: c3_rect,
                        parts: vec![],
                    },
                ],
                crafts: vec![],
                offers: vec![ShopPlanOffer {
                    item_id: "socket_tool_upgrade".into(),
                    price: 1215,
                    was_price: 1500,
                    lto: true,
                    tier: 0,
                    has_penalty: false,
                    rect: lto_rect,
                }],
                aug_pinned: Some(false),
                first_aug_rect: None,
                life_offer: None,
                reroll: Some((50, 0, reroll_rect)),
                unread: 0,
                unread_elapsed_ms: 0,
            });
            assert!(
                !scene_s4.boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy),
                "Screenshots 4/5 ({gold_s4}g): must NOT buy LTO Upgrade Tool 1215g or #4 Chainmail 505g: {:?}",
                scene_s4.boxes
            );
            assert!(
                !scene_s4.boxes.iter().any(|b| b.kind == HighlightKind::SuggestPin),
                "Screenshots 4/5 ({gold_s4}g): must NOT pin #5 Ballista's Enchanted Quiver: {:?}",
                scene_s4.boxes
            );
            assert!(
                scene_s4.show_reroll_hint,
                "Screenshots 4/5 ({gold_s4}g): must recommend Reroll 50g: {:?}",
                scene_s4.boxes
            );
        }

        // Verify discounted part sets has_top_right_ribbon = true and straddle badge clears top-right 28%
        let disc_gloves_rect = p_rect(0, 1);
        let scene_disc = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board_s2,
            targets: &targets_s2,
            bag: &bag_s2,
            item_slots: None,
            starred_targets: &kit,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1271,
            round: 2,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
                teammate_auras: None,
            columns: vec![ShopPlanColumn {
                item_id: "item_maelstrom".into(),
                total_price: 2300,
                pinned: Some(false),
                header_rect: c1_rect,
                parts: vec![ShopPlanPart {
                    item_id: "item_gloves".into(),
                    price: 360,
                    was_price: 450,
                    owned: false,
                    cursed: false,
                    eldritch_text: None,
                    rect: disc_gloves_rect,
                    aug_rect: None,
                    aug: None,
                }],
            }],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((50, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        let disc_box = scene_disc
            .boxes
            .iter()
            .find(|b| b.kind == HighlightKind::PrimaryBuy)
            .expect("discounted Gloves must be bought");
        assert!(
            disc_box.has_top_right_ribbon,
            "Discounted part (was_price > price) must set has_top_right_ribbon = true"
        );
        let card = crate::core::midway::pregame::OverlayDipRect {
            left: 100.0,
            top: 200.0,
            right: 340.0,
            bottom: 270.0,
        };
        let badge_ribbon = crate::core::midway::pregame::shop_card_straddle_badge_rect(
            card, 60.0, 1920.0, true,
        );
        let top_right_ribbon = crate::core::midway::pregame::OverlayDipRect {
            left: card.right - (card.right - card.left) * 0.30,
            top: card.top,
            right: card.right,
            bottom: card.top + 20.0,
        };
        assert_eq!(
            badge_ribbon.intersection_area(top_right_ribbon),
            0.0,
            "Ribbon-aware badge ({badge_ribbon:?}) must have 0.0 px² overlap with top-right `-20% OFF` ribbon ({top_right_ribbon:?})"
        );
    }

    #[test]
    fn v076_timbersaw_r6_shared_bag_claim_committed_pin_and_anti_nonsense_save() {
        use crate::core::midway::data::SkillAffinity;
        use crate::core::midway::recommend::build_recommendation_board_for_archetype_with_kit;

        let db = real_db();
        let hero = "npc_dota_hero_shredder";
        let arch = "shredder_shredder_chakram_damage";
        let bag = vec![
            "item_arcane_boots".to_string(),
            "item_soul_booster".to_string(),
            "item_fluffy_hat".to_string(),
            "item_robe".to_string(),
            "item_wind_lace".to_string(),
        ];
        let board = build_recommendation_board_for_archetype_with_kit(
            &db,
            hero,
            Archetype::Magic,
            arch,
            &bag,
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
            0,
        );
        let kit: Vec<String> = board
            .active_kit()
            .expect("shredder chakram kit")
            .slots
            .iter()
            .map(|s| s.item_id.clone())
            .collect();
        assert_eq!(kit[0], "item_ultimate_scepter");
        assert_eq!(kit[3], "item_bloodstone");
        assert_eq!(kit[4], "item_octarine_core");

        // 1. Positive-excess own-hero secondary ability (`shredder_whirling_death_level`, share=4.8%, delta=+3.24)
        //    must remain `SupportSkill` (NEVER demoted to `OffBuildSkill`).
        let profile = db.classify_arch_skills(hero, arch);
        let (wd_aff, _) =
            db.classify_affix_affinity(hero, arch, &profile, "shredder_whirling_death_level");
        assert_eq!(
            wd_aff,
            SkillAffinity::SupportSkill,
            "shredder_whirling_death_level (+3.24pp) must remain SupportSkill, not OffBuildSkill"
        );

        let avail: HashSet<String> = [
            "item_veil_of_discord",
            "item_helm_of_iron_will",
            "item_force_staff",
            "item_ultimate_scepter",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let targets = derive_active_targets_for_shop(&board, &db, &bag, &avail, 6);

        // 2. SharedBagLedger claim readiness: `#4 Bloodstone` (with Veil on shelf) MUST claim
        //    `Soul Booster (3000g)` before off-shelf `#5 Octarine Core`!
        let bloodstone_rem = targets
            .remaining_gold
            .get("item_bloodstone")
            .copied()
            .unwrap_or(9999);
        let octarine_rem = targets
            .remaining_gold
            .get("item_octarine_core")
            .copied()
            .unwrap_or(0);
        assert!(
            bloodstone_rem <= 1800,
            "Bloodstone must claim Soul Booster (rem <= 1800g), got {bloodstone_rem}"
        );
        assert!(
            octarine_rem >= 3500,
            "Octarine Core must NOT steal Soul Booster from on-shelf Bloodstone (rem >= 3500g), got {octarine_rem}"
        );

        // 3. Screenshot 6 scene: 24g, reroll 137g, pinned Veil (1031g) + pinned Chakram Rare (1600g),
        //    unpinned Col 3 Scepter (5877g).
        let mk_rect = |x: f32, y: f32| NormRect { x, y, w: 0.14, h: 0.08 };
        let col1_rect = mk_rect(0.10, 0.10);
        let col2_rect = mk_rect(0.35, 0.10);
        let col3_rect = mk_rect(0.60, 0.10);
        let aug_rect = mk_rect(0.80, 0.35);
        let reroll_rect = mk_rect(0.80, 0.85);
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &kit,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 24,
            round: 6,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
                teammate_auras: None,
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_veil_of_discord".into(),
                    total_price: 1031,
                    pinned: Some(true),
                    header_rect: col1_rect,
                    parts: vec![ShopPlanPart {
                        item_id: "item_helm_of_iron_will".into(),
                        price: 975,
                        was_price: 0,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: mk_rect(0.10, 0.30),
                        aug_rect: None,
                        aug: None,
                    }],
                },
                ShopPlanColumn {
                    item_id: "item_force_staff".into(),
                    total_price: 2200,
                    pinned: Some(false),
                    header_rect: col2_rect,
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_ultimate_scepter".into(),
                    total_price: 5877,
                    pinned: Some(false),
                    header_rect: col3_rect,
                    parts: vec![],
                },
            ],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: "item_dark_carnival_affix_shredder_chakram_damage".into(),
                price: 1600,
                was_price: 1600,
                lto: false,
                tier: 3,
                has_penalty: false,
                rect: aug_rect,
            }],
            aug_pinned: Some(true),
            first_aug_rect: Some(aug_rect),
            life_offer: None,
            reroll: Some((137, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });

        assert!(
            !scene.boxes.iter().any(|b| b.kind == HighlightKind::SuggestUnpin),
            "Screenshot 6: must keep pinned Veil & pinned Chakram Rare (zero Unpin): {:?}",
            scene.boxes
        );
        assert!(
            !scene.boxes.iter().any(|b| {
                b.kind == HighlightKind::SuggestPin && (b.rect.x - col3_rect.x).abs() < 1e-4
            }),
            "Screenshot 6: committed pin budget (1600 + 1031 = 2631g) must prevent pinning 5877g Scepter: {:?}",
            scene.boxes
        );
        assert!(
            !scene.show_reroll_hint,
            "Screenshot 6: 24g < 137g reroll must NOT suggest reroll"
        );
        assert_eq!(
            scene.save_for_item_id, None,
            "Screenshot 6: at 24g with zero affordable temptations on screen, save_for_item_id must be None!"
        );
    }

    #[test]
    fn v076_continuous_surcharge_vs_high_reroll_closure_tradeoff() {
        use crate::core::midway::recommend::build_recommendation_board_for_archetype_with_kit;

        let db = real_db();
        let hero = "npc_dota_hero_shredder";
        let arch = "shredder_shredder_chakram_damage";
        // Player holds Soul Booster + Helm of Iron Will + Ring of Protection (or Soul Booster + Helm):
        // only 1 component away from closing Bloodstone (4700g)!
        // Check Bloodstone's exact missing single part by putting Soul Booster + Ring of Regen / etc.
        let bag = vec![
            "item_ultimate_scepter".to_string(),
            "item_guardian_greaves".to_string(),
            "item_kaya_and_sange".to_string(),
            "item_soul_booster".to_string(),
        ];
        let board = build_recommendation_board_for_archetype_with_kit(
            &db,
            hero,
            Archetype::Magic,
            arch,
            &bag,
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
            0,
        );
        let kit: Vec<String> = board
            .active_kit()
            .expect("shredder kit")
            .slots
            .iter()
            .map(|s| s.item_id.clone())
            .collect();
        let avail: HashSet<String> = ["item_veil_of_discord", "item_bloodstone"]
            .into_iter()
            .map(String::from)
            .collect();
        let targets = derive_active_targets_for_shop(&board, &db, &bag, &avail, 6);
        let veil_base = db.item("item_veil_of_discord").expect("veil").cost;

        let mk_rect = |x: f32, y: f32| NormRect { x, y, w: 0.14, h: 0.08 };
        let part_rect = mk_rect(0.10, 0.30);
        // Veil of Discord is the SOLE remaining component of 4700g Bloodstone (`completion_delay = 220 + 0.12*4700 = 784g`),
        // high reroll = 137g (`search_cost = 301.4g`), total threshold = 1085.4g.
        // Carrying +500g trash off-build affix (`dead_socket_drag = 250g`, `wasted = 750g <= 1085.4g`)
        // with no substitute on shelf -> continuous model MUST buy to close instead of blindly rejecting!
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &kit,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 2800,
            round: 6,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: true,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
                teammate_auras: None,
            columns: vec![ShopPlanColumn {
                item_id: "item_dummy_col".into(),
                total_price: 9999,
                pinned: Some(false),
                header_rect: mk_rect(0.10, 0.10),
                parts: vec![ShopPlanPart {
                    item_id: "item_veil_of_discord".into(),
                    price: veil_base + 500,
                    was_price: 0,
                    owned: false,
                    cursed: false,
                    eldritch_text: None,
                    rect: part_rect,
                    aug_rect: Some(part_rect),
                    aug: Some(ShopPlanAug {
                        affix_id: "item_dark_carnival_affix_item_extra_charge".into(),
                        tier: 2,
                        has_penalty: false,
                    }),
                }],
            }],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((137, 0, mk_rect(0.80, 0.85))),
            unread: 0,
            unread_elapsed_ms: 0,
        });

        assert!(
            scene.boxes.iter().any(|b| {
                b.kind == HighlightKind::PrimaryBuy && (b.rect.x - part_rect.x).abs() < 1e-4
            }),
            "High reroll (137g) + sole closing part of 4700g Bloodstone must overcome +500g wasted surcharge and BUY to close: {:?}",
            scene.boxes
        );
    }

    #[test]
    fn v076_timbersaw_r13_kit_all_completed_prompts_reroll_and_skips_neg_shard() {
        use crate::core::midway::recommend::build_recommendation_board_for_archetype_with_kit;

        let db = real_db();
        let hero = "npc_dota_hero_shredder";
        let arch = "shredder_shredder_chakram_damage";
        let full_kit_bag = vec![
            "item_ultimate_scepter".to_string(),
            "item_guardian_greaves".to_string(),
            "item_kaya_and_sange".to_string(),
            "item_bloodstone".to_string(),
            "item_octarine_core".to_string(),
            "item_dc_spell_prism".to_string(),
        ];
        let board = build_recommendation_board_for_archetype_with_kit(
            &db,
            hero,
            Archetype::Magic,
            arch,
            &full_kit_bag,
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
            0,
        );
        let kit: Vec<String> = board
            .active_kit()
            .expect("shredder kit")
            .slots
            .iter()
            .map(|s| s.item_id.clone())
            .collect();
        let avail: HashSet<String> = [
            "item_aghanims_shard",
            "item_pipe",
            "item_butterfly",
            "item_assault",
            "item_shivas_guard",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let targets = derive_active_targets_for_shop(&board, &db, &full_kit_bag, &avail, 13);
        assert!(
            targets.finished.is_empty(),
            "All 6 kit items are completed so targets.finished must be empty"
        );

        let mk_rect = |x: f32, y: f32| NormRect { x, y, w: 0.14, h: 0.08 };
        let shard_rect = mk_rect(0.80, 0.18);
        let pipe_rect = mk_rect(0.80, 0.30);
        let reroll_rect = mk_rect(0.80, 0.85);
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &full_kit_bag,
            item_slots: None,
            starred_targets: &kit,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 1804,
            round: 13,
            diff: 7,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: true,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
                teammate_auras: None,
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_butterfly".into(),
                    total_price: 5450,
                    pinned: Some(false),
                    header_rect: mk_rect(0.10, 0.10),
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_assault".into(),
                    total_price: 5125,
                    pinned: Some(false),
                    header_rect: mk_rect(0.35, 0.10),
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_shivas_guard".into(),
                    total_price: 5175,
                    pinned: Some(false),
                    header_rect: mk_rect(0.60, 0.10),
                    parts: vec![],
                },
            ],
            crafts: vec![],
            offers: vec![
                ShopPlanOffer {
                    item_id: "item_aghanims_shard".into(),
                    price: 1176,
                    was_price: 1400,
                    lto: true,
                    tier: 0,
                    has_penalty: false,
                    rect: shard_rect,
                },
                ShopPlanOffer {
                    item_id: "item_pipe".into(),
                    price: 3129,
                    was_price: 3725,
                    lto: true,
                    tier: 0,
                    has_penalty: false,
                    rect: pipe_rect,
                },
            ],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((275, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });

        assert!(
            !scene.boxes.iter().any(|b| {
                b.kind == HighlightKind::PrimaryBuy && (b.rect.x - shard_rect.x).abs() < 1e-4
            }),
            "Screenshot 7: must NOT buy negative-WR Aghanim's Shard 1176g for Chakram Timbersaw: {:?}",
            scene.boxes
        );
        assert!(
            scene.show_reroll_hint,
            "Screenshot 7: 6/6 completed kit at R13 with 1804g & 275g reroll must light up Reroll to hunt augments & socket tools: {:?}",
            scene.boxes
        );
    }

    #[test]
    fn v077_post_reroll_kit_coverage_scales_reroll_share_without_relaxing_early_game() {
        // Early game (R3, 1200g, remaining kit 15000g -> kit_coverage < 0.10 -> share stays 0.16):
        // 250g reroll > 1200 * 0.16 = 192g -> MUST stay false.
        assert!(
            !should_prompt_reroll_with_pins_and_min_keep(
                true,
                false,
                false,
                false,
                false,
                3,
                1200,
                0,
                3,
                0,
                Some((250, 0)),
                None,
                Some(15_000),
            ),
            "Early game R3 with 15,000g remaining kit must preserve 0.16 reroll share"
        );

        // Late surplus (R12, 3224g, reroll 608g, remaining kit 1500g):
        // post_gold = 2616g >= 1500g -> kit_coverage >= 1.0 -> effective_share = 0.32
        // 608g <= 3224 * 0.32 = 1031.68g -> MUST unlock reroll!
        assert!(
            should_prompt_reroll_with_pins_and_min_keep(
                true,
                false,
                false,
                false,
                false,
                12,
                3224,
                0,
                3,
                0,
                Some((608, 0)),
                None,
                Some(1500),
            ),
            "R12 with 3224g cash and only 1500g remaining kit must unlock 0.32 reroll share for 608g reroll"
        );

        // Same R12 3224g / 608g reroll when remaining kit is still huge (12,000g):
        // post_gold = 2616g -> kit_coverage = 0.218 <= 0.50 -> share stays 0.16 (515.8g < 608g) -> false!
        assert!(
            !should_prompt_reroll_with_pins_and_min_keep(
                true,
                false,
                false,
                false,
                false,
                12,
                3224,
                0,
                3,
                0,
                Some((608, 0)),
                None,
                Some(12_000),
            ),
            "R12 with 12,000g remaining kit must keep 0.16 cap and block 608g reroll"
        );

        // Full end-to-end plan_shop_overlay check for Ursa R12 3224g / 608g reroll on neutral:side_gunner
        // with 5/6 kit owned + Power Treads + Circlet in bag (only Vambrace remaining).
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let mut sess = crate::core::midway::MidwaySession::new_with_prefs(
            &db,
            crate::core::model::MidwayPrefs::default(),
            false,
        );
        sess.select_hero(&db, "npc_dota_hero_ursa");
        sess.souvenirs = vec!["item_dark_carnival_relic_side_gunner".to_string()];
        sess.recompute(&db, 900);
        sess.select_archetype_id(&db, "neutral:side_gunner");
        sess.set_round_manual(&db, 12, 1000);
        let kit_items: Vec<String> = sess
            .board
            .active_kit()
            .expect("Ursa neutral:side_gunner must have an active kit")
            .slots
            .iter()
            .map(|s| s.item_id.clone())
            .collect();
        let mut bag: Vec<String> = kit_items
            .iter()
            .filter(|id| id.as_str() != "item_treads_of_ermacor")
            .cloned()
            .collect();
        bag.push("item_power_treads".to_string());
        bag.push("item_circlet".to_string());
        let targets =
            derive_active_targets_for_shop(&sess.board, &db, &bag, &HashSet::new(), 12);
        let reroll_rect = NormRect {
            x: 0.45,
            y: 0.85,
            w: 0.10,
            h: 0.05,
        };
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &[],
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 3224,
            round: 12,
            diff: 5,
            shop_factor: 1.01,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &["side_gunner".to_string()],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
                teammate_auras: None,
            columns: vec![
                ShopPlanColumn {
                    item_id: "item_aghanims_shard".into(),
                    total_price: 1414,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.15, y: 0.12, w: 0.18, h: 0.10 },
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_dragon_lance".into(),
                    total_price: 2126,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.35, y: 0.12, w: 0.18, h: 0.10 },
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_butterfly".into(),
                    total_price: 5303,
                    pinned: Some(false),
                    header_rect: NormRect { x: 0.55, y: 0.12, w: 0.18, h: 0.10 },
                    parts: vec![],
                },
            ],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((608, 0, reroll_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene.show_reroll_hint,
            "Ursa R12 3224g with only Treads of Ermacor remaining must light up 608g reroll on empty shelf; arch={}, kit={:?}, rem={:?}, boxes={:?}",
            sess.board.archetype_id,
            kit_items,
            targets.remaining_gold,
            scene.boxes
        );
    }

    #[test]
    fn v077_r14_terminal_surplus_gold_relaxes_dead_gold_hurdle_without_buying_zero_ev() {
        use crate::core::midway::MidwaySession;
        use std::collections::BTreeMap;

        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.select_hero(&db, "npc_dota_hero_ursa");
        sess.recompute(&db, 0);

        let kit_items: Vec<String> = sess
            .board
            .active_kit()
            .expect("ursa active kit")
            .slots
            .iter()
            .map(|s| s.item_id.clone())
            .collect();
        // Full 6-item kit already completed (`total_rem_kit_gold == 0`)
        sess.bag = kit_items.clone();
        sess.recompute(&db, 0);
        let targets = derive_active_targets(&sess.board, &db, 0);

        // Find a socketed host item in the completed kit
        let host_item = kit_items
            .iter()
            .find(|id| db.item(id).is_some_and(|it| it.sockets > 0))
            .cloned()
            .expect("completed kit must include a socketed item");
        let used_sockets = vec![(host_item.clone(), 3)];
        let owned_augs = vec![crate::core::midway::mom::build::OwnAug {
            id: "item_dark_carnival_affix_item_stat_bonus".to_string(),
            tier: 1,
            on: Some(host_item),
        }];

        // Verify upgrade EV is positive but below a steep normal-round price hurdle
        let upgrade_ev_r14 = evaluate_lto_socket_tool_ev_gold(
            SOCKET_TOOL_UPGRADE,
            &db,
            &sess.board,
            &targets,
            &kit_items,
            &[],
            &used_sockets,
            &owned_augs,
            14,
        );
        assert!(
            upgrade_ev_r14 > 0.0,
            "expected positive upgrade tool EV on tier-1 stat bonus, got {upgrade_ev_r14}"
        );
        // Set LTO price strictly above `upgrade_ev_r14` (rejected at R12) yet below `upgrade_ev_r14 / 0.25` (accepted at R14)
        let lto_price = ((upgrade_ev_r14 * 1.6).round() as i32).max(200);
        assert!(
            upgrade_ev_r14 < lto_price as f32 && upgrade_ev_r14 > (lto_price as f32 * 0.25).max(1.0),
            "price {lto_price} should sit between R14 hurdle and full price for ev={upgrade_ev_r14}"
        );

        let upgrade_rect = NormRect { x: 0.72, y: 0.20, w: 0.14, h: 0.09 };
        let cleanse_rect = NormRect { x: 0.72, y: 0.32, w: 0.14, h: 0.09 };
        let mk_scene = |round: i32| {
            plan_shop_overlay(ShopPlanInput {
                db: &db,
                board: &sess.board,
                targets: &targets,
                bag: &kit_items,
                item_slots: None,
                starred_targets: &[],
                pinned_extra_items: &[],
                starred_augments: &[],
                gold: 5000,
                round,
                diff: 6,
                shop_factor: 1.0,
                lives: 3,
                has_shard: true,
                has_scepter: true,
                souvenirs: &[],
                used_sockets: &used_sockets,
                owned_skill_stacks: &[],
                owned_augs: &owned_augs,
                teammate_auras: None,
                columns: vec![],
                crafts: vec![],
                offers: vec![
                    ShopPlanOffer {
                        item_id: SOCKET_TOOL_UPGRADE.to_string(),
                        price: lto_price,
                        was_price: lto_price + 200,
                        lto: true,
                        tier: 1,
                        has_penalty: false,
                        rect: upgrade_rect,
                    },
                    // Zero-EV cleanse tool (0 curses owned): must NEVER be bought even at R14 with 5000g!
                    ShopPlanOffer {
                        item_id: SOCKET_TOOL_CLEANSE.to_string(),
                        price: 400,
                        was_price: 600,
                        lto: true,
                        tier: 1,
                        has_penalty: false,
                        rect: cleanse_rect,
                    },
                ],
                aug_pinned: Some(false),
                first_aug_rect: None,
                life_offer: None,
                reroll: None,
                unread: 0,
                unread_elapsed_ms: 0,
            })
        };

        let scene_r12 = mk_scene(12);
        assert!(
            !scene_r12.boxes.iter().any(|b| b.rect == upgrade_rect),
            "R12 must keep strict price hurdle for LTO upgrade tool"
        );
        assert!(
            !scene_r12.boxes.iter().any(|b| b.rect == cleanse_rect),
            "R12 must reject zero-EV cleanse tool"
        );

        let scene_r14 = mk_scene(14);
        assert!(
            scene_r14.boxes.iter().any(|b| b.rect == upgrade_rect),
            "R14 terminal surplus gold must relax hurdle for positive-EV LTO upgrade tool (ev={upgrade_ev_r14}, price={lto_price})"
        );
        assert!(
            !scene_r14.boxes.iter().any(|b| b.rect == cleanse_rect),
            "R14 must STILL strictly reject zero-EV cleanse tool even with 5000g surplus"
        );
    }

    #[test]
    fn commit2_first_principles_invariants_doozy_asmodeal_upgrader_curse_aura_and_reroll() {
        use crate::core::midway::augment::{
            eldritch_curse_gold_cost, evaluate_augment_gold_value, evaluate_placement, AugmentCtx,
            AugmentPlacement,
        };
        use crate::core::midway::mom::build::OwnAug;
        use crate::core::midway::mom_engine::{
            apply_archetype_reward_deltas_full, RewardCardOverlay, RewardDecisionCtx,
            RewardOverlayState, RewardReasonTag,
        };
        use crate::core::midway::pregame::{ScannedSocketGear, SocketSlotVisual};
        use crate::core::midway::socket_ev::{
            best_lifetime_placement_ev_gold, evaluate_best_cleanse_target,
        };
        use crate::core::midway::MidwaySession;
        use std::collections::BTreeMap;

        let db = real_db();

        // --------------------------------------------------------------------
        // 1. Passive-CD Echo Sabre full-socket ReplaceSocket net-EV + Doozy PassiveChargeFor
        // --------------------------------------------------------------------
        let marci = "npc_dota_hero_marci";
        let marci_arch = db.default_build_archetype(marci).unwrap().id.clone();
        let marci_bag: Vec<String> = vec![
            "item_echo_sabre".into(),
            "item_satanic".into(),
            "item_ultimate_scepter".into(),
            "item_greater_crit".into(),
            "item_sange_and_yasha".into(),
            "item_abyssal_blade".into(),
        ];
        let marci_used: Vec<(String, i32)> = marci_bag
            .iter()
            .map(|id| (id.clone(), db.item(id).map(|i| i.sockets).unwrap_or(2)))
            .collect();
        let marci_slots: [Option<String>; 9] = [
            Some("item_echo_sabre".into()),
            Some("item_satanic".into()),
            Some("item_ultimate_scepter".into()),
            Some("item_greater_crit".into()),
            Some("item_sange_and_yasha".into()),
            Some("item_abyssal_blade".into()),
            None,
            None,
            None,
        ];
        let marci_vis: [SocketSlotVisual; 9] = std::array::from_fn(|i| SocketSlotVisual {
            filled: if i < 6 { 2 } else { 0 },
            empty: 0,
        });
        let mut echo_gears: [Vec<ScannedSocketGear>; 9] = std::array::from_fn(|_| Vec::new());
        echo_gears[0].push(ScannedSocketGear {
            socket_k: 0,
            tier: 1,
            is_cursed: false,
            is_pure_eldritch: false,
            matched_icon_id: None,
        });
        echo_gears[0].push(ScannedSocketGear {
            socket_k: 1,
            tier: 3,
            is_cursed: false,
            is_pure_eldritch: false,
            matched_icon_id: None,
        });
        let marci_ctx = AugmentCtx {
            hero_npc: marci,
            archetype_id: &marci_arch,
            round: 14,
            bag: &marci_bag,
            item_slots: Some(&marci_slots),
            slot_visuals: Some(&marci_vis),
            detailed_gears: Some(&echo_gears),
            starred_targets: &marci_bag,
            used_sockets: &marci_used,
            ..Default::default()
        };
        let replace_charge_ev = best_lifetime_placement_ev_gold(
            &db,
            &marci_ctx,
            "item_dark_carnival_affix_item_extra_charge",
            4,
            2500,
            6,
            1.0,
        );
        assert!(
            replace_charge_ev > 1000.0,
            "Full-socket Echo Sabre with replaceable T1 socket must yield positive net ReplaceSocket EV for +1 Item Charge, got {replace_charge_ev}"
        );
        let marci_bag_set: HashSet<String> = marci_bag.iter().cloned().collect();
        let mut doozy = RewardOverlayState {
            npc_en: "Doozy".into(),
            npc_zh: "Doozy".into(),
            pick_idx: Some(0),
            skip: false,
            banner: None,
            cards: vec![
                RewardCardOverlay {
                    id: "charge".into(),
                    name_zh: "+1 Item Charge".into(),
                    x: 0.3,
                    y: 0.4,
                    card_w: 0.145,
                    win_delta: 0.0,
                    raw_win_delta: 0.0,
                    reason: RewardReasonTag::None,
                },
                RewardCardOverlay {
                    id: "amplifier".into(),
                    name_zh: "Amplifier".into(),
                    x: 0.5,
                    y: 0.4,
                    card_w: 0.145,
                    win_delta: 0.0,
                    raw_win_delta: 0.0,
                    reason: RewardReasonTag::None,
                },
            ],
        };
        let doozy_ctx = RewardDecisionCtx {
            bag: &marci_bag,
            bag_known: true,
            starred_items: &marci_bag_set,
            used_sockets: &marci_used,
            round: 14,
            round_known: true,
            lives: Some(2),
            ..Default::default()
        };
        apply_archetype_reward_deltas_full(&db, marci, &marci_arch, &doozy_ctx, &mut doozy);
        assert!(
            matches!(
                &doozy.cards[0].reason,
                RewardReasonTag::PassiveChargeFor { item_id } if item_id == "item_echo_sabre"
            ),
            "Doozy charge card must tag PassiveChargeFor(item_echo_sabre): {:?}",
            doozy.cards[0]
        );

        // --------------------------------------------------------------------
        // 2. Asmodeal (`LifeBroker`) Unwavering Condition -> LEAVE + never TEMP · SELL CLEAR
        // --------------------------------------------------------------------
        let mut asmodeal = RewardOverlayState {
            npc_en: "LifeBroker".into(),
            npc_zh: "Asmodeal".into(),
            pick_idx: Some(0),
            skip: false,
            banner: None,
            cards: vec![RewardCardOverlay {
                id: "trade_unwavering_condition".into(),
                name_zh: "Unwavering Condition".into(),
                x: 0.4,
                y: 0.4,
                card_w: 0.145,
                win_delta: 0.0,
                raw_win_delta: 0.0,
                reason: RewardReasonTag::None,
            }],
        };
        let asmo_ctx = RewardDecisionCtx {
            bag: &marci_bag[..2],
            bag_known: true,
            starred_items: &marci_bag_set,
            round: 6,
            round_known: true,
            lives: Some(2),
            ..Default::default()
        };
        apply_archetype_reward_deltas_full(&db, marci, &marci_arch, &asmo_ctx, &mut asmodeal);
        assert!(
            asmodeal.skip && asmodeal.pick_idx.is_none() && asmodeal.cards[0].win_delta < -2.0,
            "Asmodeal Unwavering Condition must be strongly negative and recommend LEAVE: {:?}",
            asmodeal
        );
        let uc_bag = vec!["item_dark_carnival_unwavering_condition".to_string()];
        let uc_ctx = AugmentCtx {
            hero_npc: marci,
            archetype_id: &marci_arch,
            round: 6,
            bag: &uc_bag,
            starred_targets: &marci_bag,
            ..Default::default()
        };
        let uc_place = evaluate_placement(&db, &uc_ctx, "item_stat_bonus");
        assert!(
            !matches!(uc_place, AugmentPlacement::DisposableTransition { .. }),
            "Special 0g contract item Unwavering Condition must NEVER be classified as DisposableTransition: {:?}",
            uc_place
        );

        // --------------------------------------------------------------------
        // 3. R14 6-slotted Marci: 1,200g LTO AUGMENT UPGRADER -> BUY beats 522g REROLL
        // --------------------------------------------------------------------
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.select_hero(&db, marci);
        sess.bag = marci_bag.clone();
        sess.recompute(&db, 14);
        let targets_r14 = derive_active_targets(&sess.board, &db, 14);
        // Track only 1 maxed T4 augment while the other 11 permanent sockets remain untracked!
        let partial_owned_augs = vec![OwnAug {
            id: "item_dark_carnival_affix_item_stat_bonus".into(),
            tier: 4,
            on: Some("item_satanic".into()),
        }];
        let upg_rect = NormRect { x: 0.72, y: 0.14, w: 0.16, h: 0.10 };
        let rr_rect = NormRect { x: 0.50, y: 0.85, w: 0.14, h: 0.06 };
        let scene_upg = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &sess.board,
            targets: &targets_r14,
            bag: &marci_bag,
            item_slots: Some(&marci_slots),
            starred_targets: &marci_bag,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 2200,
            round: 14,
            diff: 6,
            shop_factor: 1.0,
            lives: 2,
            has_shard: true,
            has_scepter: true,
            souvenirs: &[],
            used_sockets: &marci_used,
            owned_skill_stacks: &[],
            owned_augs: &partial_owned_augs,
            teammate_auras: None,
            columns: vec![],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: SOCKET_TOOL_UPGRADE.to_string(),
                price: 1200,
                was_price: 1500,
                lto: true,
                tier: 1,
                has_penalty: false,
                rect: upg_rect,
            }],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((522, 0, rr_rect)),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_upg
                .boxes
                .iter()
                .any(|b| b.rect == upg_rect && b.kind == HighlightKind::PrimaryBuy),
            "R14 6-slotted Marci must BUY 1,200g LTO Augment Upgrader despite partial tracking: {:?}",
            scene_upg.boxes
        );
        assert!(
            !scene_upg.show_reroll_hint,
            "Buying 1,200g Augment Upgrader must take precedence over 522g Reroll"
        );

        // --------------------------------------------------------------------
        // 4. Eldritch curse: zero buy-side penalty + unified Cleanse Tool valuation
        // --------------------------------------------------------------------
        let pure_prof = db.classify_arch_skills(marci, &marci_arch);
        let clean_gv = evaluate_augment_gold_value(
            &db,
            &uc_ctx,
            &pure_prof,
            "item_dark_carnival_affix_item_stat_bonus",
            2,
            false,
            500,
        );
        let cursed_gv = evaluate_augment_gold_value(
            &db,
            &uc_ctx,
            &pure_prof,
            "item_dark_carnival_affix_item_stat_bonus",
            2,
            true,
            500,
        );
        assert!(
            (clean_gv.direct_gold - cursed_gv.direct_gold).abs() < 1e-3,
            "Red Eldritch curses must have 0 buy-side penalty (never block part purchases): clean={}, cursed={}",
            clean_gv.direct_gold,
            cursed_gv.direct_gold
        );
        let _ = eldritch_curse_gold_cost(&db, None, false, false, 1.0);
        let cursed_owned = vec![OwnAug {
            id: "item_dark_carnival_affix_eldritch_attached".into(),
            tier: 1,
            on: Some("item_satanic".into()),
        }];
        let lto_cleanse_ev = evaluate_lto_socket_tool_ev_gold(
            SOCKET_TOOL_CLEANSE,
            &db,
            &sess.board,
            &targets_r14,
            &marci_bag,
            &marci_bag,
            &marci_used,
            &cursed_owned,
            10,
        );
        let kit_set: HashSet<&str> = marci_bag.iter().map(|s| s.as_str()).collect();
        let empty_comps: HashSet<String> = HashSet::new();
        let mut detailed_gears: [Vec<ScannedSocketGear>; 9] = std::array::from_fn(|_| Vec::new());
        detailed_gears[1].push(ScannedSocketGear {
            socket_k: 0,
            tier: 1,
            is_cursed: true,
            is_pure_eldritch: false,
            matched_icon_id: None,
        });
        let cleanse_pick = evaluate_best_cleanse_target(
            &db,
            marci,
            &marci_arch,
            10,
            &marci_slots,
            &kit_set,
            &empty_comps,
            &detailed_gears,
            &cursed_owned,
            false,
        );
        let socket_cleanse_ev = cleanse_pick.map(|c| c.recovery_gold).unwrap_or(0.0);
        assert!(
            (lto_cleanse_ev - socket_cleanse_ev).abs() < 150.0,
            "Shop LTO Cleanse EV ({lto_cleanse_ev:.1}) and socket_ev Cleanse EV ({socket_cleanse_ev:.1}) must agree on unified eldritch_curse_gold_cost"
        );

        // --------------------------------------------------------------------
        // 5. Teammate aura deduplication (`item_vladmir`) & `offers.json` reroll
        // --------------------------------------------------------------------
        let ally_auras: HashSet<String> = ["item_vladmir".to_string()].into_iter().collect();
        let raw_vlad = db.arch_lto_delta(marci, &marci_arch, "item_vladmir");
        let dedup_vlad =
            lto_item_effective_delta(&db, marci, &marci_arch, Some(&ally_auras), "item_vladmir");
        if let (Some(r), Some(d)) = (raw_vlad, dedup_vlad) {
            assert!(
                (r - d - DUPLICATE_AURA_PENALTY_PP).abs() < 1e-3,
                "Duplicate teammate Vladmir must deduct {DUPLICATE_AURA_PENALTY_PP}pp: raw={r}, dedup={d}"
            );
        }
        let vlad_stars: HashSet<String> = ["item_vladmir".to_string()].into_iter().collect();
        let vlad_board = build_recommendation_board_for_archetype(
            &db,
            marci,
            Archetype::Physical,
            &marci_arch,
            &[],
            &vlad_stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let mut vlad_targets = derive_active_targets(&vlad_board, &db, 6);
        vlad_targets.finished.insert("item_vladmir".to_string(), false);
        vlad_targets.goal_order.insert(0, "item_vladmir".to_string());
        vlad_targets.goal_priority.insert("item_vladmir".to_string(), 3600.0);
        vlad_targets.remaining_gold.insert("item_vladmir".to_string(), 2000);
        let vlad_rect = NormRect { x: 0.72, y: 0.14, w: 0.16, h: 0.10 };
        let vlad_vec = vec!["item_vladmir".to_string()];
        let scene_no_ally = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &vlad_board,
            targets: &vlad_targets,
            bag: &[],
            item_slots: None,
            starred_targets: &vlad_vec,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 2500,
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
            teammate_auras: None,
            columns: vec![],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: "item_vladmir".into(),
                price: 2000,
                was_price: 2200,
                lto: true,
                tier: 0,
                has_penalty: false,
                rect: vlad_rect,
            }],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        let scene_with_ally = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &vlad_board,
            targets: &vlad_targets,
            bag: &[],
            item_slots: None,
            starred_targets: &vlad_vec,
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 2500,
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
            teammate_auras: Some(&ally_auras),
            columns: vec![],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: "item_vladmir".into(),
                price: 2000,
                was_price: 2200,
                lto: true,
                tier: 0,
                has_penalty: false,
                rect: vlad_rect,
            }],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_no_ally.boxes.iter().any(|b| b.rect == vlad_rect),
            "Without ally Vladmir, kit Vladmir LTO should buy"
        );
        assert!(
            !scene_with_ally.boxes.iter().any(|b| b.rect == vlad_rect),
            "When teammate already holds Vladmir aura, duplicate LTO Vladmir must be suppressed"
        );

        // `offers.json` probability-driven reroll: positive EV on cheap roll, negative on overpriced roll
        let ev_cheap = expected_reroll_net_ev_gold(
            &db,
            &vlad_board,
            &vlad_targets,
            6,
            1.0,
            2600,
            0,
            Some((100, 0)),
            3,
            0,
            false,
            false,
            false,
            Some(450),
        );
        let ev_expensive = expected_reroll_net_ev_gold(
            &db,
            &vlad_board,
            &vlad_targets,
            6,
            1.0,
            2600,
            0,
            Some((1900, 0)),
            3,
            0,
            false,
            false,
            false,
            Some(450),
        );
        assert!(
            ev_cheap > 0.0 && ev_expensive < 0.0,
            "offers.json reroll EV must be positive on cheap roll ({ev_cheap:.1}) and negative on expensive roll ({ev_expensive:.1})"
        );
    }

    #[test]
    fn v079_early_intermediate_phase_boots_unblocked_and_early_thread_suppresses_offbuild_warn() {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("midway_data.json");
        let hero = "npc_dota_hero_legion_commander";
        let arch = db
            .hero_build_archetypes(hero)
            .first()
            .expect("LC archetype")
            .id
            .clone();
        let board = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Physical,
            &arch,
            &[],
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
        );
        let bag = vec!["item_boots".to_string()];
        let mut targets = derive_active_targets(&board, &db, 2);
        // Set up exact R2 scenario: `#1` kit has `item_berserkers_sabatons` at unfinished rank 3
        // (`p25=7`, low sunk ratio `500/5950 = 8.4%`) and `item_satanic` at rank 4 (`p25=9`, 0% sunk).
        targets.goal_order = vec![
            "item_blade_mail".into(),
            "item_desolator".into(),
            "item_black_king_bar".into(),
            "item_berserkers_sabatons".into(),
            "item_satanic".into(),
        ];
        targets.unfinished_rank.clear();
        for (idx, id) in targets.goal_order.iter().enumerate() {
            targets.unfinished_rank.insert(id.clone(), idx);
            targets.finished.insert(id.clone(), false);
            targets.goal_priority.insert(id.clone(), 4000.0 - idx as f32 * 400.0);
        }
        targets.sunk_ratio.insert("item_berserkers_sabatons".into(), 500.0 / 5950.0);
        targets.item_p25_round.insert("item_berserkers_sabatons".into(), 7);
        targets.sunk_ratio.insert("item_satanic".into(), 0.0);
        targets.item_p25_round.insert("item_satanic".into(), 9);

        let offbuild_aug = ShopPlanAug {
            affix_id: "affix_mana_regen".into(),
            tier: 1,
            has_penalty: false,
        };
        let cols = vec![
            // Column 0: `PHASE BOOTS` (early transition intermediate for `item_berserkers_sabatons`)
            // with clean Chainmail 500g + overpriced off-build Blades of Attack 700g (+250g surcharge).
            ShopPlanColumn {
                item_id: "item_phase_boots".into(),
                total_price: 950,
                pinned: Some(false),
                header_rect: NormRect { x: 0.12, y: 0.25, w: 0.14, h: 0.10 },
                parts: vec![
                    ShopPlanPart {
                        item_id: "item_chainmail".into(),
                        price: 500,
                        was_price: 500,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: NormRect { x: 0.12, y: 0.40, w: 0.14, h: 0.06 },
                        aug_rect: None,
                        aug: None,
                    },
                    ShopPlanPart {
                        item_id: "item_blades_of_attack".into(),
                        price: 700,
                        was_price: 700,
                        owned: false,
                        cursed: false,
                        eldritch_text: None,
                        rect: NormRect { x: 0.12, y: 0.47, w: 0.14, h: 0.06 },
                        aug_rect: None,
                        aug: Some(offbuild_aug.clone()),
                    },
                ],
            },
            // Column 1: `SATANIC` (late endgame item, rank 4, 0% sunk) with overpriced off-build
            // Reaver 3150g (+350g surcharge) — MUST be silently `early_thread_blocked`, NEVER pop `PartOverpricedOffbuild`!
            ShopPlanColumn {
                item_id: "item_satanic".into(),
                total_price: 5050,
                pinned: Some(false),
                header_rect: NormRect { x: 0.30, y: 0.25, w: 0.14, h: 0.10 },
                parts: vec![ShopPlanPart {
                    item_id: "item_reaver".into(),
                    price: 3150,
                    was_price: 3150,
                    owned: false,
                    cursed: false,
                    eldritch_text: None,
                    rect: NormRect { x: 0.30, y: 0.40, w: 0.14, h: 0.06 },
                    aug_rect: None,
                    aug: Some(offbuild_aug),
                }],
            },
        ];

        let plan = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            item_slots: None,
            starred_targets: &[],
            pinned_extra_items: &[],
            starred_augments: &[],
            gold: 3500,
            round: 2,
            diff: 6,
            shop_factor: 1.0,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            owned_augs: &[],
            teammate_auras: None,
            columns: cols,
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });

        let chainmail_bought = plan.boxes.iter().any(|b| {
            (b.rect.y - 0.40).abs() < 1e-4
                && (b.rect.x - 0.12).abs() < 1e-4
                && b.kind == HighlightKind::PrimaryBuy
        });
        assert!(
            chainmail_bought,
            "R2 clean Chainmail (500g) for Phase Boots intermediate must be recommended; boxes={:?}",
            plan.boxes
        );

        let reaver_offbuild_warn = plan.boxes.iter().any(|b| {
            (b.rect.x - 0.30).abs() < 1e-4
                && b.kind == HighlightKind::OverpricedPartWarn
        });
        assert!(
            !reaver_offbuild_warn,
            "Early-thread-blocked late Satanic Reaver must NEVER emit PartOverpricedOffbuild"
        );
    }

    #[test]
    fn v0710_unified_team_auras_suppress_parts_auto_swap_flex_and_undo() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway_data.json");

        // 1. All 8 team aura groups & all 11 items are unified between MidwayDb and shop.rs
        let all_pairs = [
            ("lifesteal", "item_vladmir"),
            ("lifesteal", "item_ristuls_devotion"),
            ("armor", "item_assault"),
            ("shiva", "item_shivas_guard"),
            ("heal", "item_mekansm"),
            ("heal", "item_guardian_greaves"),
            ("pipe", "item_pipe"),
            ("crimson", "item_crimson_guard"),
            ("endurance", "item_ancient_janggo"),
            ("endurance", "item_boots_of_bearing"),
            ("burn", "item_radiance"),
        ];
        for (group_key, item_id) in all_pairs {
            assert!(
                NON_STACKING_TEAM_AURA_ITEMS.contains(&item_id),
                "NON_STACKING_TEAM_AURA_ITEMS missing {item_id}"
            );
            let g = db
                .aura_group_of(item_id)
                .unwrap_or_else(|| panic!("db.aura_group_of({item_id}) returned None"));
            assert_eq!(g.key, group_key, "wrong aura group for {item_id}");
            let mut auras = HashSet::new();
            auras.insert(group_key.to_string());
            assert!(
                is_duplicate_teammate_aura(&db, Some(&auras), item_id),
                "is_duplicate_teammate_aura must match ({group_key}, {item_id})"
            );
        }

        // 2. Active kit auto-swap + complete component suppression + undo restores original & blocks re-lock
        let mut sess = crate::core::midway::MidwaySession::new(&db, Default::default(), false);
        sess.select_hero(&db, "npc_dota_hero_keeper_of_the_light");
        sess.round = 10;
        let orig_kit = sess.board.active_kit().expect("KOTL has active kit").clone();
        let ristul_idx = orig_kit
            .slots
            .iter()
            .position(|s| s.item_id == "item_ristuls_devotion")
            .expect("KOTL #1 kit contains item_ristuls_devotion");
        assert_eq!(
            orig_kit.slots[ristul_idx].aura_group_key.as_deref(),
            Some("lifesteal")
        );
        assert!(orig_kit.slots[ristul_idx].swapped_from_aura.is_none());

        // Toggle teammate aura `lifesteal` ON -> Ristul's Devotion is swapped out for #1 flex replacement
        sess.toggle_teammate_aura(&db, "lifesteal");
        let swapped_kit = sess.board.active_kit().expect("swapped kit").clone();
        let swapped_slot = &swapped_kit.slots[ristul_idx];
        assert_ne!(
            swapped_slot.item_id, "item_ristuls_devotion",
            "Colliding aura slot must be auto-swapped to a replacement item"
        );
        assert_eq!(
            swapped_slot.swapped_from_aura.as_ref().map(|x| x.0.as_str()),
            Some("item_ristuls_devotion")
        );
        assert_eq!(swapped_slot.aura_group_key.as_deref(), Some("lifesteal"));

        // Shop target derivation must NOT include item_ristuls_devotion or its exclusive components,
        // and MUST include the swapped-in replacement item!
        let shop_avail: HashSet<String> = [
            "item_ristuls_devotion",
            "item_vladmir",
            "item_buckler",
            "item_lifesteal",
            "item_ring_of_basilius",
            swapped_slot.item_id.as_str(),
        ]
        .into_iter()
        .map(String::from)
        .collect();
        let targets =
            derive_active_targets_for_shop(&sess.board, &db, &[], &shop_avail, 10);
        assert!(
            !targets.finished.contains_key("item_ristuls_devotion"),
            "Duplicate teammate aura finished item must be excluded from ActiveTargets"
        );
        assert!(
            !targets.intermediate_finished.contains_key("item_vladmir"),
            "Duplicate teammate aura exclusive intermediate (Vladmir) must be excluded from ActiveTargets"
        );
        assert!(
            !targets.missing_parts.contains_key("item_lifesteal"),
            "Duplicate teammate aura exclusive part (Morbid Mask) must be excluded from ActiveTargets"
        );
        assert!(
            targets.finished.contains_key(&swapped_slot.item_id),
            "Auto-swapped replacement item {} must enter ActiveTargets",
            swapped_slot.item_id
        );

        // Toggle `lifesteal` OFF (Undo) -> restores original Ristul's Devotion & adds manual exclusion
        sess.toggle_teammate_aura(&db, "lifesteal");
        let restored_kit = sess.board.active_kit().expect("restored kit");
        assert_eq!(restored_kit.slots[ristul_idx].item_id, "item_ristuls_devotion");
        assert!(restored_kit.slots[ristul_idx].swapped_from_aura.is_none());
        assert!(sess.manually_excluded_auras.contains("lifesteal"));

        // Auto-scanner must NOT re-lock a manually excluded aura
        sess.apply_detected_teammate_auras(&db, &["lifesteal".to_string()], 2000);
        assert!(!sess.teammate_auras.contains("lifesteal"));
        assert_eq!(
            sess.board.active_kit().unwrap().slots[ristul_idx].item_id,
            "item_ristuls_devotion"
        );
    }
}
