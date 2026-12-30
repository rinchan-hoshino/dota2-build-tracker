use crate::core::midway::augment::{
    evaluate_augment, evaluate_augment_gold_value, shop_max_item_cost, AugmentCtx,
    AugmentPlacement, ITEM_AFFIX_GOLD_COST,
};
use crate::core::midway::data::{ItemCategory, KitTier, MidwayDb};
use crate::core::midway::mom::tune;
use crate::core::midway::mom_engine::{RewardOverlayState, SkillUpHint};
use crate::core::midway::pregame::{HeroPickGridOverlay, PerkTreeOverlay, SocketPickerOverlay};
use crate::core::midway::recommend::{HeroPickRec, RecommendationBoard};
use std::collections::{HashMap, HashSet};

/// Single-source-of-truth reroll prompt gate.
/// Strictly enforces:
/// 1. Clean read (`unread == 0` / `StabilityState::Locked`), `!any_hit`, and `!no_starred_targets`
///    (0 starred targets NEVER prompts reroll — avoids burning gold without a target list).
/// 2. Free reroll (`free > 0`): `eff_gold >= 250` (final shop R14/R15) or `eff_gold >= tune::FREE_REROLL_KEEP` (`450`).
/// 3. Paid reroll (`cost > 0`) accounts for next-round automatic free shop refresh:
///    - Final shop (`is_final_shop`, R14/R15, no next-round auto refresh):
///      `eff_gold - cost >= 300 && (cost <= 2 * REROLL_SHARE * eff_gold || eff_gold - cost >= REROLL_KEEP)`.
///    - Boss key rounds (`round == 5 || round == 10 || round >= 13`):
///      `eff_gold >= 1200 && eff_gold - cost >= REROLL_KEEP && cost <= REROLL_SHARE * (if round >= 13 { 2.0 } else { 1.0 }) * eff_gold`.
///    - Normal non-final rounds: conservative idle-gold overflow only
///      (`eff_gold >= 2000 && eff_gold - cost >= 1200 && cost <= 0.10 * eff_gold`).
pub fn should_prompt_reroll(
    is_clean_read: bool,
    any_hit: bool,
    no_starred_targets: bool,
    is_final_shop: bool,
    round: i32,
    eff_gold: i32,
    reroll: Option<(i32, i32)>,
) -> bool {
    if !is_clean_read || any_hit || no_starred_targets {
        return false;
    }
    let Some((cost, free)) = reroll else {
        return false;
    };
    if free > 0 {
        eff_gold >= if is_final_shop {
            250
        } else {
            tune::FREE_REROLL_KEEP
        }
    } else if is_final_shop {
        eff_gold - cost >= 300
            && ((cost as f64) <= tune::REROLL_SHARE * 2.0 * (eff_gold as f64)
                || eff_gold - cost >= tune::REROLL_KEEP)
    } else if round == 5 || round == 10 || round >= 13 {
        let share_mult = if round >= 13 { 2.0 } else { 1.0 };
        eff_gold >= 1200
            && eff_gold - cost >= tune::REROLL_KEEP
            && (cost as f64) <= tune::REROLL_SHARE * share_mult * (eff_gold as f64)
    } else {
        eff_gold >= 2000
            && eff_gold - cost >= 1200
            && (cost as f64) <= 0.10 * (eff_gold as f64)
    }
}

/// Round-cap reroll gate (`m_nShopMaxItemCost[round]`):
/// Returns `true` iff at least one uncompleted starred target, its unowned intermediate,
/// or one of its missing components has base cost `<= shop_max_item_cost(round)`.
/// Prevents pointless R1..=R6 rerolling when waiting solely for a 6500g endgame antique
/// whose shop drop chance is strictly 0% until R7 (`max_cost = 10,000g`).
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

#[derive(Debug, Clone, PartialEq)]
pub struct ObservedPart {
    pub item_id: String,
    pub price: i32,
    pub owned: bool,
    pub rect: NormRect,
    /// True if `<0.2ms` color pre-filter detected an augment strip beneath this part card.
    pub augment_strip_detected: bool,
    /// Optional attached augment detected below this part card.
    pub augment: Option<ObservedAugment>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObservedAugment {
    pub affix_id: String,
    pub tier: u8,
    pub has_penalty: bool,
    pub price: i32,
    pub rect: NormRect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObservedColumn {
    pub slot_index: usize,
    /// Recognized finished item ID (`None` if unreadable/occluded this frame).
    pub item_id: Option<String>,
    pub total_price: i32,
    pub pinned: bool,
    pub header_rect: NormRect,
    pub parts: Vec<ObservedPart>,
}

/// Raw single-frame shop observation from the vision pipeline.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawShopFrame {
    pub shop_open: bool,
    pub expected_columns: usize, // 3 or 4
    pub columns: Vec<ObservedColumn>,
    pub standalone_augments: Vec<ObservedAugment>,
    pub pending_standalone_ocr: bool,
    pub reroll_cost: Option<i32>,
    pub reroll_free_left: i32,
    pub reroll_rect: Option<NormRect>,
    pub timestamp_ms: u64,
}

/// V2b 4-category visual frame language for Window 1 in-game shop overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightKind {
    /// L1 Primary Buy: solid bright gold `#F3C35A` 2.6px + warm outer glow.
    PrimaryBuy,
    /// L1 Core Augment / high-WR Souvenir: solid crystal violet `#D977F8` 2.4px + violet glow.
    CoreAugment,
    /// L1 Pin management (unaffordable target / late antique): forged bronze dashed `#D49B4B` 2.2px.
    SuggestPin,
    /// L1 Unpin management (stale / owned pinned slot): coral bronze dashed `#E06C5A` 2.0px.
    SuggestUnpin,
    /// L2 Kit Option (budget-deferred, leave-1-slot guarded, or overpriced off-build starred part):
    /// complete 4-sided solid mist-teal `#68CCD4` 1.8px, strictly zero outer glow.
    KitOption,
}

/// Strongly typed overlay corner tag — zero raw natural-language strings in core logic.
/// Formatted exclusively by `i18n::format_overlay_tag` across all 10 supported languages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayTag {
    /// Column header or bottom craft strip completion (`合成 N` / `FINISH N`).
    Finish(u8),
    /// Direct purchase of finished item, intermediate, primary part, shard, or LTO (`购买 N` / `BUY N`).
    Buy(u8),
    /// Primary part boosted by a 50%-discount CoreSkill augment (`购买 N·核心强化` / `BUY N · CORE AUG`).
    BuyCoreAug(u8),
    /// Urgent extra life purchase (`必买命` / `BUY LIFE`).
    BuyLife,
    /// Core augment targeting an owned item or recursive component (`核心强化→{item}` / `CORE AUG → {item}`).
    CoreAugTo { item_id: String },
    /// Core augment bought now to reserve for an unowned starred item (`暂存→{item}` / `HOLD → {item}`).
    HoldAugFor { item_id: String },
    /// General / hero-skill core augment (`核心强化` / `CORE AUG`).
    CoreAug,
    /// High-winrate souvenir offer (`纪念品` / `SOUVENIR`).
    Souvenir,
    /// Unaffordable target column or core augment -> pin (`锁定` / `PIN`).
    Pin,
    /// Late-scaling antique appeared early and unpinned (`锁定·留后期` / `PIN · LATE`).
    PinLate,
    /// Late-scaling antique already pinned -> hold for later (`留后期` / `HOLD · LATE`).
    HoldLate,
    /// Unaffordable target column or core augment already pinned (`已锁` / `PINNED`).
    Pinned,
    /// Stale or already-owned pinned column/augment -> unpin (`解锁` / `UNPIN`).
    Unpin,
    /// L2 starred part outside serial budget (`备选` / `ALT`).
    Alt,
    /// L2 starred part deferred by Leave-1-Slot Guard (`留格` / `SAVE SLOT`).
    SaveSlot,
    /// L2 starred part carrying overpriced off-build affix (`溢价·慎买` / `OVERPRICED`).
    Overpriced,
    /// R4~R6 pre-staged tier-2 intermediate for a high-`miss_drop` `T1` antique (`◆底材 A→B(-XX%)`).
    BaitIntermediate {
        item_id: String,
        parent_id: String,
        miss_drop_pct: i32,
    },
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
    /// True when this is an already-pinned unaffordable column/augment (`1.4px` muted bronze dash).
    pub pinned_settled: bool,
    /// Metadata flag: true when this shop column or part carries an Eldritch curse.
    pub cursed: bool,
    /// True when this offer matches a user-starred augment (`★收藏`) or souvenir (`★收藏首选`).
    pub is_starred: bool,
    /// Anti-blind-pick verdict when comparing a shop augment against starred augments (`>= 3.0pp` dual badge).
    pub aug_verdict: Option<crate::core::midway::augment::StarredAugmentVerdict>,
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
    /// True ONLY when ALL visible columns are clean/Locked AND 0 mandatory hits AND rollable target exists.
    pub show_reroll_hint: bool,
    pub reroll_rect: Option<NormRect>,
    pub reroll_tag: RerollTag,
    /// True if any column remained occluded for >1.5s.
    pub occluded_hint: bool,
    /// True when shop is cleanly read (`unread == 0`), user has starred targets,
    /// yet 0 boxes & 0 reroll hint apply -> subtle save-gold pill.
    pub save_gold_hint: bool,
    pub boxes: Vec<OverlayBox>,
    /// Hero selection Top 3 floating badges (empty outside hero pick).
    pub hero_pick_recs: Vec<HeroPickRec>,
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
    /// Item ID currently held by a 2-round visitor (e.g. Ditto), formatted by `i18n` at render time.
    pub held_visitor_item_id: Option<String>,
}

/// Active highlight targets derived strictly from the player's starred targets (`starred_targets`).
/// Keys and parent references are canonical `item_id`s (zero localized strings).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ActiveTargets {
    /// Target finished item IDs -> `is_antique`.
    pub finished: HashMap<String, bool>,
    /// Unowned intermediate recipe items -> list of parent starred `item_id`s they build into.
    pub intermediate_finished: HashMap<String, Vec<String>>,
    /// Missing component IDs -> list of parent starred `item_id`s (or R4~R6 bait intermediate IDs) needing them.
    pub missing_parts: HashMap<String, Vec<String>>,
    /// Antique `item_id`s whose components are all owned (waiting for shop roll).
    pub antique_ready_to_roll: Vec<String>,
    /// Computed economic priority tier (`T0..=T3`) per starred target `item_id`.
    pub item_tiers: HashMap<String, KitTier>,
    /// Active target `item_id`s sorted descending by `GoalPriority(I, r)`.
    /// In R4~R6, craftable tier-2 bait intermediates for high-`miss_drop` `T1` antiques are staged at the top.
    pub goal_order: Vec<String>,
    /// Continuous `GoalPriority(I, r)` score per active target / bait intermediate `item_id`.
    pub goal_priority: HashMap<String, f32>,
    /// R4~R6 pre-staged tier-2 craftable intermediates activating the `9.25×` antique roll bait multiplier at R7+.
    pub bait_intermediates: HashSet<String>,
    /// Top-priority starred target item IDs (Top 1 primary target + any target >=65% complete + R4~R6 bait).
    pub primary_targets: HashSet<String>,
    /// Target item IDs that are >=65% complete (or antique ready to roll).
    pub almost_done_ids: HashSet<String>,
    /// Remaining gold needed per starred target `item_id` (from resolved craft tree).
    pub remaining_gold: HashMap<String, i32>,
}

/// True if the active recommendation board has zero starred items across all buckets.
#[inline]
pub fn board_has_no_stars(board: &RecommendationBoard) -> bool {
    let any_kit_star = board
        .kits
        .iter()
        .any(|k| k.slots.iter().any(|s| s.starred) || k.flex_items.iter().any(|f| f.starred));
    !any_kit_star
        && board
            .core
            .iter()
            .chain(board.utility.iter())
            .chain(board.other.iter())
            .all(|r| !r.starred)
}

/// Unified target match result across ALL shop zones (main columns, bottom craft strip, LTO).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShopTargetMatch {
    /// Top-level starred finished item (`targets.finished`).
    Finished { item_id: String, is_antique: bool },
    /// Unowned intermediate recipe item building into a starred target (`targets.intermediate_finished`).
    Intermediate { item_id: String, parent_id: String },
    /// Missing component for a starred target (`targets.missing_parts`).
    MissingPart { parent_id: String },
}

/// Pick the highest-priority parent ID from `parent_ids`, honoring `preferred_parents` when ties/containment hold.
fn choose_best_parent(
    targets: &ActiveTargets,
    parent_ids: &[String],
    preferred_parents: &[&str],
) -> String {
    // R4~R6 bait intermediates ALWAYS win parent attribution when present.
    if let Some(bait) = parent_ids
        .iter()
        .find(|p| targets.bait_intermediates.contains(p.as_str()))
    {
        return bait.clone();
    }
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
/// Priority order: `finished` -> `intermediate_finished` -> (if `allow_missing_part`) `missing_parts`.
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

/// Priority candidate metadata:
/// `(item_id, is_antique, antique_wait, total_cost, rem_gold, intermediate_ids)`.
struct PriorityCandidate {
    item_id: String,
    is_antique: bool,
    antique_wait: bool,
    total_cost: i32,
    rem_gold: i32,
    intermediate_ids: Vec<String>,
}

/// Compute counterfactual `miss_drop`-driven `GoalPriority(I, r)` and gated R4~R6 `T1` antique bait pre-staging.
/// Zero single-item hardcoding: bait pre-staging triggers strictly on empirical `D_miss >= 0.065`.
fn finalize_target_priorities(
    out: &mut ActiveTargets,
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    round: i32,
    bag: &[String],
    candidates: &[PriorityCandidate],
) {
    let all_ids: Vec<String> = candidates.iter().map(|c| c.item_id.clone()).collect();
    out.item_tiers = db.compute_kit_tiers(hero_npc, arch_id, &all_ids);

    let eff_round = round.clamp(1, 15);
    let round_cap = shop_max_item_cost(eff_round);
    let bag_set: HashSet<&str> = bag.iter().map(|s| s.as_str()).collect();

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

    let mut scored: Vec<(String, f32)> = Vec::with_capacity(candidates.len() + 4);

    for c in candidates {
        let total = c.total_cost.max(1);
        let rem = c.rem_gold.max(0);
        out.remaining_gold.insert(c.item_id.clone(), rem);
        let ratio = if c.antique_wait {
            1.0f32
        } else {
            ((total - rem) as f32 / total as f32).clamp(0.0, 1.0)
        };

        let tier = out.item_tiers.get(&c.item_id).copied().unwrap_or(KitTier::T2);
        if ratio >= 0.65 || c.antique_wait {
            out.almost_done_ids.insert(c.item_id.clone());
            out.primary_targets.insert(c.item_id.clone());
        }

        let d = db
            .item_miss_drop(hero_npc, arch_id, &all_ids, &c.item_id)
            .clamp(-0.05, 0.35);
        let rem_k = rem.max(450) as f32 / 1000.0;
        let efficiency_bonus = ((100.0 * d + 2.0) * 180.0) / rem_k;
        let linear_sunk_bonus = ratio * 280.0;
        let wait_bonus = if c.antique_wait { 150.0 } else { 0.0 };

        let prio = tier_base(tier, eff_round)
            + d * 2400.0
            + efficiency_bonus
            + linear_sunk_bonus
            + wait_bonus;
        out.goal_priority.insert(c.item_id.clone(), prio);
        scored.push((c.item_id.clone(), prio));

        // R4~R6 data-gated T1 core antique bait pre-staging:
        // Strictly gated on `tier == KitTier::T1 && D_miss >= 0.065` (true core whose absence drops
        // win rate >= 6.5pp) and `total_cost > round_cap`, pre-staging craftable `1400..=round_cap`
        // tier-2 intermediates to condense slots and activate the 9.25x R7+ roll bait multiplier.
        if (4..=6).contains(&eff_round)
            && c.is_antique
            && c.total_cost > round_cap
            && tier == KitTier::T1
            && d >= 0.065
        {
            for inter_id in &c.intermediate_ids {
                if bag_set.contains(inter_id.as_str()) {
                    continue;
                }
                let Some(inter_it) = db.item(inter_id) else {
                    continue;
                };
                if inter_it.recipes.is_empty()
                    || inter_it.cost < 1400
                    || inter_it.cost > round_cap
                {
                    continue;
                }
                if out.bait_intermediates.insert(inter_id.clone()) {
                    let inter_craft =
                        crate::core::midway::recipe::resolve_craft_tree(db, inter_id, bag, None);
                    let inter_rem = inter_craft
                        .as_ref()
                        .map(|t| t.remaining_gold_needed)
                        .unwrap_or(inter_it.cost);
                    let inter_sunk = ((inter_it.cost - inter_rem).max(0) as f32
                        / inter_it.cost.max(1) as f32)
                        * 200.0;
                    let rem_term = 100_000.0 / inter_rem.max(400) as f32;
                    let bait_prio = (3350.0 + d * 2200.0 + rem_term + inter_sunk)
                        .max(prio + 1.0 + rem_term);
                    out.goal_priority.insert(inter_id.clone(), bait_prio);
                    out.primary_targets.insert(inter_id.clone());
                    out.remaining_gold.insert(inter_id.clone(), inter_rem);
                    scored.push((inter_id.clone(), bait_prio));
                    if let Some(ref ic) = inter_craft {
                        for p in &ic.missing_any_ids {
                            let entry = out.missing_parts.entry(p.clone()).or_default();
                            if !entry.iter().any(|x| x == inter_id) {
                                entry.insert(0, inter_id.clone());
                            }
                        }
                    }
                }
            }
        }
    }

    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    if let Some((top_id, _)) = scored.first() {
        out.primary_targets.insert(top_id.clone());
    }
    out.goal_order = scored.into_iter().map(|(id, _)| id).collect();
}

/// Derive active targets without shop availability (uses board craft trees, defaults to round 7).
pub fn derive_active_targets(board: &RecommendationBoard, db: &MidwayDb, round: i32) -> ActiveTargets {
    let mut out = ActiveTargets::default();
    let mut seen = HashSet::new();
    let mut candidates: Vec<PriorityCandidate> = Vec::new();

    let mut add_target = |item_id: &str,
                          category: ItemCategory,
                          craft: &crate::core::midway::recipe::CraftTree| {
        if craft.completed || !seen.insert(item_id.to_string()) {
            return;
        }
        let is_antique = category == ItemCategory::Antique;
        out.finished.insert(item_id.to_string(), is_antique);
        if craft.antique_wait_shop_roll {
            out.antique_ready_to_roll.push(item_id.to_string());
        }
        let mut inter_vec: Vec<String> = craft.intermediate_ids.iter().cloned().collect();
        inter_vec.sort();
        candidates.push(PriorityCandidate {
            item_id: item_id.to_string(),
            is_antique,
            antique_wait: craft.antique_wait_shop_roll,
            total_cost: craft.total_cost,
            rem_gold: craft.remaining_gold_needed,
            intermediate_ids: inter_vec,
        });
        for inter_id in &craft.intermediate_ids {
            let entry = out.intermediate_finished.entry(inter_id.clone()).or_default();
            if !entry.iter().any(|p| p == item_id) {
                entry.push(item_id.to_string());
            }
        }
        for part_id in &craft.missing_any_ids {
            let entry = out.missing_parts.entry(part_id.clone()).or_default();
            if !entry.iter().any(|p| p == item_id) {
                entry.push(item_id.to_string());
            }
        }
    };

    for kit in &board.kits {
        for slot in &kit.slots {
            if slot.starred {
                add_target(&slot.item_id, slot.category, &slot.craft);
            }
        }
    }
    for item in board
        .core
        .iter()
        .chain(board.utility.iter())
        .chain(board.other.iter())
        .filter(|r| r.starred)
    {
        add_target(&item.item_id, item.category, &item.craft);
    }

    finalize_target_priorities(
        &mut out,
        db,
        &board.hero_npc,
        &board.archetype_id,
        round,
        &[],
        &candidates,
    );
    out
}

/// Shop-aware and round-aware active target derivation:
/// Re-resolves every starred target against `bag` and `shop_available` via `resolve_craft_tree_for_shop`,
/// computes four-tier `GoalPriority(I, r)`, and activates R4~R6 antique bait pre-staging.
pub fn derive_active_targets_for_shop(
    board: &RecommendationBoard,
    db: &MidwayDb,
    bag: &[String],
    shop_available: &HashSet<String>,
    round: i32,
) -> ActiveTargets {
    let mut out = ActiveTargets::default();
    let mut seen = HashSet::new();
    let mut candidates: Vec<PriorityCandidate> = Vec::new();

    let mut add_target = |item_id: &str,
                          category: ItemCategory,
                          fallback_craft: &crate::core::midway::recipe::CraftTree| {
        if fallback_craft.completed || !seen.insert(item_id.to_string()) {
            return;
        }
        let resolved = crate::core::midway::recipe::resolve_craft_tree_for_shop(
            db,
            item_id,
            bag,
            None,
            shop_available,
        );
        let craft = resolved.as_ref().unwrap_or(fallback_craft);
        if craft.completed {
            return;
        }
        let is_antique = category == ItemCategory::Antique;
        out.finished.insert(item_id.to_string(), is_antique);
        if craft.antique_wait_shop_roll {
            out.antique_ready_to_roll.push(item_id.to_string());
        }
        let mut inter_vec: Vec<String> = craft.intermediate_ids.iter().cloned().collect();
        inter_vec.sort();
        candidates.push(PriorityCandidate {
            item_id: item_id.to_string(),
            is_antique,
            antique_wait: craft.antique_wait_shop_roll,
            total_cost: craft.total_cost,
            rem_gold: craft.remaining_gold_needed,
            intermediate_ids: inter_vec,
        });
        for inter_id in &craft.intermediate_ids {
            let entry = out.intermediate_finished.entry(inter_id.clone()).or_default();
            if !entry.iter().any(|p| p == item_id) {
                entry.push(item_id.to_string());
            }
        }
        for part_id in &craft.missing_any_ids {
            let entry = out.missing_parts.entry(part_id.clone()).or_default();
            if !entry.iter().any(|p| p == item_id) {
                entry.push(item_id.to_string());
            }
        }
    };

    for kit in &board.kits {
        for slot in &kit.slots {
            if slot.starred {
                add_target(&slot.item_id, slot.category, &slot.craft);
            }
        }
    }
    for item in board
        .core
        .iter()
        .chain(board.utility.iter())
        .chain(board.other.iter())
        .filter(|r| r.starred)
    {
        add_target(&item.item_id, item.category, &item.craft);
    }

    finalize_target_priorities(
        &mut out,
        db,
        &board.hero_npc,
        &board.archetype_id,
        round,
        bag,
        &candidates,
    );
    out
}

// ============================================================================
// Pure 5-Step Serial Budget & Leave-1-Slot Guard Shop Planner (V2b §2.3 & §3.2)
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
    /// User-starred augments (`affix_id` or `"skill:<id>"`) for the active bucket (`§2.2 ②`).
    pub starred_augments: &'a [String],
    /// Combined archetype `*` and global `#` starred souvenir short IDs (`§2.2 ④`).
    pub starred_souvenirs: &'a [String],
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

/// Expected baseline next-round gold income used to size `keep_gold` for pinned T1 items.
#[inline]
fn expected_round_income(round: i32) -> i32 {
    match round {
        ..=2 => 900,
        3..=5 => 1400,
        6..=9 => 2000,
        _ => 2600,
    }
}

/// Compute net inventory slot change (`+1` consumes a slot, `<= 0` frees/reuses slots by merging owned parts)
/// when crafting/buying a finished or intermediate item `item_id` given current simulated `bag_counts`.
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

/// Check if buying a raw part `part_id` immediately completes a non-antique starred target or intermediate
/// using items already in `bag_counts` (meaning Dota 2 auto-combines and consumes >=1 owned slot -> `net_slot_delta <= 0`).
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
    // Check both active bait intermediates and non-antique finished targets
    let check_ids = targets
        .bait_intermediates
        .iter()
        .chain(targets.intermediate_finished.keys())
        .chain(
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
        let Some(craft) = crate::core::midway::recipe::resolve_craft_tree(db, candidate_id, &bag_vec, None) else {
            continue;
        };
        if craft.missing_any_ids.len() == 1 && craft.missing_any_ids.contains(part_id) {
            let (delta, consumed) = finish_net_slot_delta(db, bag_counts, candidate_id);
            if !consumed.is_empty() {
                // Buying part_id + consuming existing parts -> 1 finished item: net delta = 1 - consumed.len() <= 0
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

/// Pure, deterministic 5-step V2b shop overlay decision engine.
pub fn plan_shop_overlay(input: ShopPlanInput<'_>) -> OverlayScene {
    let ShopPlanInput {
        db,
        board,
        targets,
        bag,
        starred_targets,
        starred_augments,
        starred_souvenirs,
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
        unread_elapsed_ms,
    } = input;

    let eff_round = round.clamp(1, 15);
    let is_final_shop = eff_round >= 14;
    let no_starred_targets = board_has_no_stars(board);
    let bag_set: HashSet<&str> = bag.iter().map(|s| s.as_str()).collect();
    let mut bag_counts: HashMap<String, usize> = HashMap::new();
    for id in bag {
        *bag_counts.entry(id.clone()).or_insert(0) += 1;
    }

    let mut sim_gold = gold.max(0);
    let mut sim_free_slots: i32 = (9usize.saturating_sub(bag.len())).min(9) as i32;
    let mut step_seq: u8 = 0;
    let mut keep_gold: i32 = 0;
    let mut has_mandatory_buy = false;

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

    let mut boxes: Vec<OverlayBox> = Vec::new();
    let mut col_has_active_need = vec![false; columns.len()];
    let mut col_skip_parts = vec![false; columns.len()];
    let mut col_preferred_parents: Vec<Vec<String>> = vec![Vec::new(); columns.len()];

    // Pre-collect column preferred parents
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
        if targets.bait_intermediates.contains(&col.item_id)
            && !col_preferred_parents[ci].contains(&col.item_id)
        {
            col_preferred_parents[ci].insert(0, col.item_id.clone());
        }
    }

    // ------------------------------------------------------------------------
    // Step 1: Finish / Whole-Column / Bottom Craft Strip (recovers slots first!)
    // ------------------------------------------------------------------------
    #[derive(Clone)]
    enum Step1Source {
        Column(usize),
        Craft,
    }
    struct Step1Cand {
        source: Step1Source,
        item_id: String,
        parent_id: String,
        is_antique: bool,
        price: i32,
        pinned: Option<bool>,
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
                    parent_id: item_id.clone(),
                    item_id,
                    is_antique,
                    price: col.total_price,
                    pinned: col.pinned,
                    cursed: col_cursed,
                    rect: col.header_rect,
                    prio,
                    is_craft_bar: false,
                });
            }
            Some(ShopTargetMatch::Intermediate { item_id, parent_id }) => {
                let prio = targets
                    .goal_priority
                    .get(&item_id)
                    .copied()
                    .or_else(|| targets.goal_priority.get(&parent_id).copied())
                    .unwrap_or(1000.0);
                step1_cands.push(Step1Cand {
                    source: Step1Source::Column(ci),
                    item_id,
                    parent_id,
                    is_antique: false,
                    price: col.total_price,
                    pinned: col.pinned,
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
                    parent_id: item_id.clone(),
                    item_id,
                    is_antique,
                    price: craft.price,
                    pinned: None,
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
                    .get(&item_id)
                    .copied()
                    .or_else(|| targets.goal_priority.get(&parent_id).copied())
                    .unwrap_or(1000.0)
                    + 50.0;
                step1_cands.push(Step1Cand {
                    source: Step1Source::Craft,
                    item_id,
                    parent_id,
                    is_antique: false,
                    price: craft.price,
                    pinned: None,
                    cursed: false,
                    rect: craft.rect,
                    prio,
                    is_craft_bar: true,
                });
            }
            _ => {}
        }
    }

    // Sort Step 1 candidates by GoalPriority DESC (bait intermediates and closing crafts lead!)
    step1_cands.sort_by(|a, b| {
        b.prio
            .total_cmp(&a.prio)
            .then_with(|| b.is_craft_bar.cmp(&a.is_craft_bar))
            .then_with(|| a.item_id.cmp(&b.item_id))
    });

    let mut bought_step1_items: HashSet<String> = HashSet::new();
    for cand in &step1_cands {
        if bought_step1_items.contains(&cand.item_id) {
            continue;
        }
        let col_idx = match cand.source {
            Step1Source::Column(ci) => Some(ci),
            Step1Source::Craft => None,
        };

        // Late-scaling antique early gate: move out of spend queue -> PinLate / HoldLate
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
            if let Some(ci) = col_idx {
                col_has_active_need[ci] = true;
                col_skip_parts[ci] = true;
            }
            let settled = cand.pinned == Some(true);
            boxes.push(OverlayBox {
                rect: cand.rect,
                kind: HighlightKind::SuggestPin,
                is_antique: true,
                pinned_settled: settled,
                cursed: cand.cursed,
                is_starred: false,
                aug_verdict: None,
                tag: if settled {
                    OverlayTag::HoldLate
                } else {
                    OverlayTag::PinLate
                },
            });
            continue;
        }

        let (net_delta, consumed) = finish_net_slot_delta(db, &bag_counts, &cand.item_id);
        let can_afford = cand.price <= 0 || cand.price <= sim_gold;
        let slot_ok = sim_free_slots - net_delta >= 0;

        if can_afford && slot_ok {
            if let Some(ci) = col_idx {
                col_has_active_need[ci] = true;
                col_skip_parts[ci] = true;
            }
            bought_step1_items.insert(cand.item_id.clone());
            sim_gold = (sim_gold - cand.price.max(0)).max(0);
            sim_free_slots -= net_delta;
            apply_consumed_to_bag(&mut bag_counts, &consumed, &cand.item_id);
            step_seq = step_seq.saturating_add(1);
            has_mandatory_buy = true;

            let is_finish = cand.is_craft_bar || net_delta <= 0;
            let tag = if targets.bait_intermediates.contains(&cand.item_id) {
                let parent_id = targets
                    .intermediate_finished
                    .get(&cand.item_id)
                    .and_then(|v| v.first())
                    .cloned()
                    .unwrap_or_else(|| cand.parent_id.clone());
                let miss_drop_pct = (db.item_miss_drop(
                    &board.hero_npc,
                    &board.archetype_id,
                    starred_targets,
                    &parent_id,
                ) * 100.0)
                    .round() as i32;
                OverlayTag::BaitIntermediate {
                    item_id: cand.item_id.clone(),
                    parent_id,
                    miss_drop_pct,
                }
            } else if is_finish {
                OverlayTag::Finish(step_seq)
            } else {
                OverlayTag::Buy(step_seq)
            };
            boxes.push(OverlayBox {
                rect: cand.rect,
                kind: HighlightKind::PrimaryBuy,
                is_antique: cand.is_antique,
                pinned_settled: false,
                cursed: cand.cursed,
                is_starred: false,
                aug_verdict: None,
                tag,
            });
        } else if !can_afford && !is_final_shop && col_idx.is_some() {
            let ci = col_idx.unwrap();
            col_has_active_need[ci] = true;
            let settled = cand.pinned == Some(true);
            boxes.push(OverlayBox {
                rect: cand.rect,
                kind: HighlightKind::SuggestPin,
                is_antique: cand.is_antique,
                pinned_settled: settled,
                cursed: cand.cursed,
                is_starred: false,
                aug_verdict: None,
                tag: if settled {
                    OverlayTag::Pinned
                } else {
                    OverlayTag::Pin
                },
            });
            // Reserve keep_gold when pinning a T1 target or R4~R6 bait intermediate
            let is_t1 = targets
                .item_tiers
                .get(&cand.parent_id)
                .is_some_and(|&t| t == KitTier::T1)
                || targets.bait_intermediates.contains(&cand.item_id);
            if is_t1 {
                let need = (cand.price - expected_round_income(eff_round)).clamp(0, sim_gold);
                keep_gold = keep_gold.max(need);
            }
        }
    }

    // ------------------------------------------------------------------------
    // Step 2: Urgent Extra Life / High-EV Shard / Right-Column 2.0x Core Augment / Souvenir / LTO
    // ------------------------------------------------------------------------
    if let Some((life_price, life_max, life_rect)) = life_offer {
        let should_buy_life = !life_max
            && sim_gold >= life_price
            && (lives <= 1 || (is_final_shop && lives < 3));
        if should_buy_life {
            sim_gold = (sim_gold - life_price.max(0)).max(0);
            has_mandatory_buy = true;
            boxes.push(OverlayBox {
                rect: life_rect,
                kind: HighlightKind::PrimaryBuy,
                is_antique: false,
                pinned_settled: false,
                cursed: false,
                is_starred: false,
                aug_verdict: None,
                tag: OverlayTag::BuyLife,
            });
        }
    }

    // Compute active T1 ROI baseline for right-column 2.0x scroll gate (V2b §3.2 Rule 3)
    let active_t1_roi: f32 = targets
        .goal_order
        .iter()
        .find(|id| {
            targets.item_tiers.get(*id).copied() == Some(KitTier::T1)
                && !bought_step1_items.contains(*id)
        })
        .map(|id| {
            let dwr = db
                .arch_item_stat(&board.hero_npc, &board.archetype_id, id)
                .map(|s| s.eq_delta.max(1.0))
                .unwrap_or(2.0);
            let rem = targets
                .remaining_gold
                .get(id)
                .copied()
                .unwrap_or(3000)
                .max(800) as f32;
            (dwr * 500.0) / rem
        })
        .unwrap_or(0.6);

    let mut any_aug_offer_needed = false;
    let mut lto_missing_parts: Vec<(usize, String)> = Vec::new();

    for (oi, offer) in offers.iter().enumerate() {
        let is_shard = offer.item_id == "item_aghanims_shard";
        let souv_opt = db.souvenir(&offer.item_id);

        if is_shard {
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
                has_mandatory_buy = true;
                boxes.push(OverlayBox {
                    rect: offer.rect,
                    kind: HighlightKind::PrimaryBuy,
                    is_antique: false,
                    pinned_settled: false,
                    cursed: false,
                    is_starred: false,
                    aug_verdict: None,
                    tag: OverlayTag::Buy(step_seq),
                });
            }
        } else if let Some(souv) = souv_opt {
            let pts = db
                .arch_lto_delta(&board.hero_npc, &board.archetype_id, &offer.item_id)
                .unwrap_or_else(|| {
                    db.arch_souv_win_points(&board.hero_npc, &board.archetype_id, &souv.short)
                });
            let is_souv_starred = starred_souvenirs.iter().any(|s| {
                let sh = s.trim_start_matches("item_dark_carnival_relic_");
                sh == souv.short || s == &offer.item_id
            });
            let threshold = if is_souv_starred {
                -1.5
            } else if is_final_shop {
                0.5
            } else {
                1.5
            };
            let free_budget = (sim_gold - keep_gold).max(0);
            if pts >= threshold && (offer.price <= 0 || free_budget >= offer.price) {
                sim_gold = (sim_gold - offer.price.max(0)).max(0);
                boxes.push(OverlayBox {
                    rect: offer.rect,
                    kind: HighlightKind::CoreAugment,
                    is_antique: false,
                    pinned_settled: false,
                    cursed: false,
                    is_starred: is_souv_starred,
                    aug_verdict: None,
                    tag: OverlayTag::Souvenir,
                });
            }
        } else if offer.lto {
            match match_shop_item_target(targets, db, &offer.item_id, &bag_set, &[], true) {
                Some(ShopTargetMatch::Finished { item_id, is_antique }) => {
                    if !bought_step1_items.contains(&item_id)
                        && (offer.price <= 0 || sim_gold >= offer.price)
                    {
                        let (net_delta, consumed) =
                            finish_net_slot_delta(db, &bag_counts, &item_id);
                        if sim_free_slots - net_delta >= 0 {
                            bought_step1_items.insert(item_id.clone());
                            sim_gold = (sim_gold - offer.price.max(0)).max(0);
                            sim_free_slots -= net_delta;
                            apply_consumed_to_bag(&mut bag_counts, &consumed, &item_id);
                            step_seq = step_seq.saturating_add(1);
                            has_mandatory_buy = true;
                            boxes.push(OverlayBox {
                                rect: offer.rect,
                                kind: HighlightKind::PrimaryBuy,
                                is_antique,
                                pinned_settled: false,
                                cursed: false,
                                is_starred: false,
                                aug_verdict: None,
                                tag: if net_delta <= 0 {
                                    OverlayTag::Finish(step_seq)
                                } else {
                                    OverlayTag::Buy(step_seq)
                                },
                            });
                        }
                    }
                }
                Some(ShopTargetMatch::Intermediate { item_id, .. }) => {
                    if !bought_step1_items.contains(&item_id)
                        && (offer.price <= 0 || sim_gold >= offer.price)
                    {
                        let (net_delta, consumed) =
                            finish_net_slot_delta(db, &bag_counts, &item_id);
                        if sim_free_slots - net_delta >= 0 {
                            bought_step1_items.insert(item_id.clone());
                            sim_gold = (sim_gold - offer.price.max(0)).max(0);
                            sim_free_slots -= net_delta;
                            apply_consumed_to_bag(&mut bag_counts, &consumed, &item_id);
                            step_seq = step_seq.saturating_add(1);
                            has_mandatory_buy = true;
                            boxes.push(OverlayBox {
                                rect: offer.rect,
                                kind: HighlightKind::PrimaryBuy,
                                is_antique: false,
                                pinned_settled: false,
                                cursed: false,
                                is_starred: false,
                                aug_verdict: None,
                                tag: if net_delta <= 0 {
                                    OverlayTag::Finish(step_seq)
                                } else {
                                    OverlayTag::Buy(step_seq)
                                },
                            });
                        }
                    }
                }
                Some(ShopTargetMatch::MissingPart { parent_id }) => {
                    lto_missing_parts.push((oi, parent_id));
                }
                None => {}
            }
        } else {
            // Standalone right-column augment scroll (`2.0x` ROI gate)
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
            let scroll_roi = eval.gold_value.total_gold / (offer.price.max(250) as f32);
            let scroll_gate = (active_t1_roi * 1.30).max(1.20);
            let is_usable_aug = !matches!(eval.placement, AugmentPlacement::Unusable(_));
            let passes_scroll_roi = (eval.is_high_value
                && (eval.is_passive_charge_synergy
                    || scroll_roi >= scroll_gate
                    || eval.points >= 4.0))
                || (eval.is_starred && is_usable_aug && !offer.has_penalty);
            let aug_verdict = crate::core::midway::augment::evaluate_starred_augment_comparison(
                db,
                &board.hero_npc,
                &board.archetype_id,
                &offer.item_id,
                starred_augments,
            );

            if passes_scroll_roi && (offer.price <= 0 || gold >= offer.price || !is_final_shop) {
                any_aug_offer_needed = true;
            }
            if passes_scroll_roi {
                let avail_gold = if eval.is_passive_charge_synergy {
                    sim_gold
                } else {
                    (sim_gold - keep_gold).max(0)
                };
                if offer.price <= 0 || avail_gold >= offer.price {
                    sim_gold = (sim_gold - offer.price.max(0)).max(0);
                    if eval.is_passive_charge_synergy {
                        has_mandatory_buy = true;
                    }
                    let tag = match &eval.placement {
                        AugmentPlacement::BestItem { item_id, .. } => OverlayTag::CoreAugTo {
                            item_id: item_id.clone(),
                        },
                        AugmentPlacement::BestComponent { final_item_id, .. } => {
                            OverlayTag::CoreAugTo {
                                item_id: final_item_id.clone(),
                            }
                        }
                        AugmentPlacement::ReserveForStarred { item_id, .. } => {
                            OverlayTag::HoldAugFor {
                                item_id: item_id.clone(),
                            }
                        }
                        _ => OverlayTag::CoreAug,
                    };
                    boxes.push(OverlayBox {
                        rect: offer.rect,
                        kind: HighlightKind::CoreAugment,
                        is_antique: false,
                        pinned_settled: false,
                        cursed: false,
                        is_starred: eval.is_starred,
                        aug_verdict,
                        tag,
                    });
                } else if !is_final_shop && offer.price > gold {
                    let is_usable = !matches!(eval.placement, AugmentPlacement::Unusable(_));
                    let arch_pts = db.arch_aug_win_points(
                        &board.hero_npc,
                        &board.archetype_id,
                        &offer.item_id,
                    );
                    let worthy_pin = is_usable
                        && (eval.is_starred
                            || eval.is_passive_charge_synergy
                            || offer.tier >= 4
                            || (offer.tier >= 3 && !offer.has_penalty && arch_pts >= 2.0)
                            || (offer.tier == 2
                                && !offer.has_penalty
                                && arch_pts >= 5.0
                                && eval.pts_per_1000g >= 5.0));
                    if worthy_pin {
                        let settled = aug_pinned == Some(true);
                        boxes.push(OverlayBox {
                            rect: offer.rect,
                            kind: HighlightKind::SuggestPin,
                            is_antique: false,
                            pinned_settled: settled,
                            cursed: false,
                            is_starred: eval.is_starred,
                            aug_verdict,
                            tag: if settled {
                                OverlayTag::Pinned
                            } else {
                                OverlayTag::Pin
                            },
                        });
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------------
    // Step 3 & Step 4: Single-Target Focused Parts + Leave-1-Slot Guard +
    // CoreSkill Boost + OffBuildSkill Overpriced Downgrade + 100% L2 KitOption
    // ------------------------------------------------------------------------
    struct PartCand {
        col_idx: Option<usize>,
        item_id: String,
        parent_id: String,
        parent_prio: f32,
        price: i32,
        actual_premium: i32,
        cursed: bool,
        rect: NormRect,
        is_core_aug_boost: bool,
        is_overpriced_raw: bool,
        is_starred: bool,
        aug_verdict: Option<crate::core::midway::augment::StarredAugmentVerdict>,
    }

    let mut part_cands: Vec<PartCand> = Vec::new();
    let profile = &board.core_skill_profile;

    for (ci, col) in columns.iter().enumerate() {
        let pref_refs: Vec<&str> = col_preferred_parents[ci].iter().map(|s| s.as_str()).collect();
        for part in &col.parts {
            if part.owned {
                continue;
            }
            let matched_parent = if !col_skip_parts[ci] {
                match match_shop_item_target(targets, db, &part.item_id, &bag_set, &pref_refs, true)
                {
                    Some(ShopTargetMatch::MissingPart { parent_id }) => Some(parent_id),
                    _ => None,
                }
            } else {
                None
            };

            if let Some(parent_id) = matched_parent {
                if bought_step1_items.contains(&parent_id) {
                    continue;
                }
                let base_cost = db.item(&part.item_id).map(|i| i.cost).unwrap_or(0);
                let mut is_core_aug_boost = false;
                let mut is_overpriced_raw = false;
                let mut is_starred = false;
                let mut aug_verdict = None;
                let mut actual_premium = 0i32;

                if let Some(aug) = &part.aug {
                    let t_idx = (aug.tier as usize).clamp(1, 4);
                    actual_premium = if part.price > base_cost && base_cost > 0 {
                        part.price - base_cost
                    } else {
                        ITEM_AFFIX_GOLD_COST[t_idx]
                    };
                    // Preserve `AugmentGoldValue` truth unmodified; apply starred-augment
                    // shop-layer exemption & priority boost cleanly on top.
                    let gv = evaluate_augment_gold_value(
                        db,
                        &aug_ctx,
                        profile,
                        &aug.affix_id,
                        aug.tier,
                        aug.has_penalty,
                        actual_premium,
                    );
                    is_core_aug_boost = gv.is_core_part_boost;
                    is_overpriced_raw = gv.is_overpriced_offbuild;

                    let eval = evaluate_augment(
                        db,
                        &aug_ctx,
                        &aug.affix_id,
                        aug.tier,
                        aug.has_penalty,
                        part.price.max(0),
                        true,
                        true,
                    );
                    is_starred = eval.is_starred;
                    aug_verdict =
                        crate::core::midway::augment::evaluate_starred_augment_comparison(
                            db,
                            &board.hero_npc,
                            &board.archetype_id,
                            &aug.affix_id,
                            starred_augments,
                        );
                    if eval.is_passive_charge_synergy || (eval.is_starred && !aug.has_penalty) {
                        is_core_aug_boost = true;
                        is_overpriced_raw = false;
                    }
                }

                // Only individually buyable parts (`part.price <= gold || part.price <= 0`) enter L1/L2 framing;
                // unaffordable parts still mark column as active so pinned columns aren't prematurely unpinned.
                if part.price > 0 && part.price > gold {
                    if !is_final_shop {
                        col_has_active_need[ci] = true;
                    }
                    continue;
                }

                let parent_prio = targets
                    .goal_priority
                    .get(&parent_id)
                    .copied()
                    .unwrap_or(1000.0);
                part_cands.push(PartCand {
                    col_idx: Some(ci),
                    item_id: part.item_id.clone(),
                    parent_id,
                    parent_prio,
                    price: part.price,
                    actual_premium,
                    cursed: part.cursed,
                    rect: part.rect,
                    is_core_aug_boost,
                    is_overpriced_raw,
                    is_starred,
                    aug_verdict,
                });
            } else if part.price > 0 && part.price <= sim_gold {
                // Non-target part: V2b §3.2 Rule 1 prohibits boosting non-starred random parts,
                // EXCEPT passive-charge synergy (`item_extra_charge` for passive-cooldown items)
                // or explicitly starred attached augments (`eval.is_starred`) when usable & affordable.
                if let Some(aug) = &part.aug {
                    let eval = evaluate_augment(
                        db,
                        &aug_ctx,
                        &aug.affix_id,
                        aug.tier,
                        aug.has_penalty,
                        part.price.max(0),
                        true,
                        false,
                    );
                    let is_usable = !matches!(eval.placement, AugmentPlacement::Unusable(_));
                    if eval.is_passive_charge_synergy
                        || (eval.is_starred && is_usable && !aug.has_penalty)
                    {
                        col_has_active_need[ci] = true;
                        if eval.is_passive_charge_synergy {
                            has_mandatory_buy = true;
                        }
                        let aug_verdict =
                            crate::core::midway::augment::evaluate_starred_augment_comparison(
                                db,
                                &board.hero_npc,
                                &board.archetype_id,
                                &aug.affix_id,
                                starred_augments,
                            );
                        let tag = match &eval.placement {
                            AugmentPlacement::BestItem { item_id, .. } => OverlayTag::CoreAugTo {
                                item_id: item_id.clone(),
                            },
                            AugmentPlacement::BestComponent { final_item_id, .. } => {
                                OverlayTag::CoreAugTo {
                                    item_id: final_item_id.clone(),
                                }
                            }
                            AugmentPlacement::ReserveForStarred { item_id, .. } => {
                                OverlayTag::HoldAugFor {
                                    item_id: item_id.clone(),
                                }
                            }
                            _ => OverlayTag::CoreAug,
                        };
                        boxes.push(OverlayBox {
                            rect: part.aug_rect.unwrap_or(part.rect),
                            kind: HighlightKind::CoreAugment,
                            is_antique: false,
                            pinned_settled: false,
                            cursed: false,
                            is_starred: eval.is_starred,
                            aug_verdict,
                            tag,
                        });
                    }
                }
            }
        }
    }

    // Include individually buyable LTO missing parts in Step 3/4 serial planner
    for (oi, parent_id) in lto_missing_parts {
        let offer = &offers[oi];
        if offer.price > 0 && offer.price > gold {
            continue;
        }
        let parent_prio = targets
            .goal_priority
            .get(&parent_id)
            .copied()
            .unwrap_or(1000.0);
        part_cands.push(PartCand {
            col_idx: None,
            item_id: offer.item_id.clone(),
            parent_id,
            parent_prio,
            price: offer.price,
            actual_premium: 0,
            cursed: false,
            rect: offer.rect,
            is_core_aug_boost: false,
            is_overpriced_raw: false,
            is_starred: false,
            aug_verdict: None,
        });
    }

    // Sort all buyable starred parts by:
    // 1. Target GoalPriority DESC (single-target focus: T0/Bait -> T1 -> T2 -> T3)
    // 2. Within same target: non-overpriced first, starred augment first, CoreSkill boost first, cheaper first
    part_cands.sort_by(|a, b| {
        b.parent_prio
            .total_cmp(&a.parent_prio)
            .then_with(|| a.parent_id.cmp(&b.parent_id))
            .then_with(|| a.is_overpriced_raw.cmp(&b.is_overpriced_raw))
            .then_with(|| b.is_starred.cmp(&a.is_starred))
            .then_with(|| b.is_core_aug_boost.cmp(&a.is_core_aug_boost))
            .then_with(|| a.price.cmp(&b.price))
            .then_with(|| a.item_id.cmp(&b.item_id))
    });

    // Track single-target focus halt: once a higher-priority target has a clean unblocked part
    // that runs out of `sim_gold`, lower-priority targets are halted from L1 and move to L2 `Alt`.
    let mut halted_by_target: Option<String> = None;

    for cand in part_cands {
        let (net_delta, merge_info) =
            part_closing_merge_delta(db, &bag_counts, targets, &cand.item_id);

        // Rule 2 Exemption ③: +250g T1 slight markup on the sole closing merge with ample gold
        let exempt_cheap_close = cand.actual_premium <= 250
            && net_delta <= 0
            && sim_gold >= cand.price.saturating_add(500);
        let is_overpriced = cand.is_overpriced_raw && !exempt_cheap_close;

        if is_overpriced {
            boxes.push(OverlayBox {
                rect: cand.rect,
                kind: HighlightKind::KitOption,
                is_antique: false,
                pinned_settled: false,
                cursed: cand.cursed,
                is_starred: cand.is_starred,
                aug_verdict: cand.aug_verdict.clone(),
                tag: OverlayTag::Overpriced,
            });
            continue;
        }

        // Leave-1-Slot Guard (V2b §2.3):
        // - Closing merge (`net_delta <= 0`): unconditionally passes!
        // - Pure slot consumer (`net_delta > 0`): requires `sim_free_slots >= 2`
        //   (exception: top-1 target needs only 2 parts left and last part is a zero-slot recipe).
        let slot_guarded = if net_delta <= 0 {
            false
        } else {
            sim_free_slots < 2
        };

        if slot_guarded {
            boxes.push(OverlayBox {
                rect: cand.rect,
                kind: HighlightKind::KitOption,
                is_antique: false,
                pinned_settled: false,
                cursed: cand.cursed,
                is_starred: cand.is_starred,
                aug_verdict: cand.aug_verdict.clone(),
                tag: OverlayTag::SaveSlot,
            });
            continue;
        }

        let focus_blocked = halted_by_target
            .as_deref()
            .is_some_and(|halted| halted != cand.parent_id);

        let affordable_in_sim = cand.price <= 0 || cand.price <= sim_gold;
        if !focus_blocked && affordable_in_sim {
            if let Some(ci) = cand.col_idx {
                col_has_active_need[ci] = true;
            }
            sim_gold = (sim_gold - cand.price.max(0)).max(0);
            sim_free_slots -= net_delta;
            if let Some((merged_id, consumed)) = merge_info {
                apply_consumed_to_bag(&mut bag_counts, &consumed, &merged_id);
            } else {
                *bag_counts.entry(cand.item_id.clone()).or_insert(0) += 1;
            }
            step_seq = step_seq.saturating_add(1);
            has_mandatory_buy = true;

            let tag = if cand.is_core_aug_boost {
                OverlayTag::BuyCoreAug(step_seq)
            } else if net_delta <= 0 {
                OverlayTag::Finish(step_seq)
            } else {
                OverlayTag::Buy(step_seq)
            };
            boxes.push(OverlayBox {
                rect: cand.rect,
                kind: HighlightKind::PrimaryBuy,
                is_antique: false,
                pinned_settled: false,
                cursed: cand.cursed,
                is_starred: cand.is_starred,
                aug_verdict: cand.aug_verdict.clone(),
                tag,
            });
        } else {
            if !affordable_in_sim && halted_by_target.is_none() {
                halted_by_target = Some(cand.parent_id.clone());
            }
            boxes.push(OverlayBox {
                rect: cand.rect,
                kind: HighlightKind::KitOption,
                is_antique: false,
                pinned_settled: false,
                cursed: cand.cursed,
                is_starred: cand.is_starred,
                aug_verdict: cand.aug_verdict.clone(),
                tag: OverlayTag::Alt,
            });
        }
    }

    // ------------------------------------------------------------------------
    // Stale Pin Cleanup: SuggestUnpin for columns & right-column augment slot
    // ------------------------------------------------------------------------
    for (ci, col) in columns.iter().enumerate() {
        if col.pinned == Some(true) && !col_has_active_need[ci] {
            boxes.push(OverlayBox {
                rect: col.header_rect,
                kind: HighlightKind::SuggestUnpin,
                is_antique: false,
                pinned_settled: false,
                cursed: false,
                is_starred: false,
                aug_verdict: None,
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
                pinned_settled: false,
                cursed: false,
                is_starred: false,
                aug_verdict: None,
                tag: OverlayTag::Unpin,
            });
        }
    }

    // ------------------------------------------------------------------------
    // Step 5: Round Cost Cap Reroll Gate (`m_nShopMaxItemCost[round]`)
    // ------------------------------------------------------------------------
    let occluded_hint = unread > 0 && unread_elapsed_ms >= 1500;
    let has_rollable = has_rollable_target_for_round(db, targets, eff_round);
    let reroll_tuple = reroll.map(|(c, f, _)| (c, f));
    let show_reroll_hint = should_prompt_reroll(
        unread == 0,
        has_mandatory_buy,
        no_starred_targets || !has_rollable,
        is_final_shop,
        eff_round,
        gold,
        reroll_tuple,
    );
    let reroll_rect = reroll.map(|(_, _, r)| r);
    let reroll_tag = match reroll {
        Some((_, free, _)) if free > 0 => RerollTag::FreeReroll {
            free_left: free.clamp(0, u8::MAX as i32) as u8,
        },
        Some((cost, _, _)) => RerollTag::PaidReroll {
            cost,
            is_final_shop,
        },
        None => RerollTag::None,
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
        occluded_hint,
        save_gold_hint: unread == 0
            && !no_starred_targets
            && boxes.is_empty()
            && !show_reroll_hint,
        boxes,
        hero_pick_recs: Vec::new(),
        hero_pick_grid: None,
        perk_tree: None,
        reward: None,
        socket_picker: None,
        skill_hint: None,
        hud_plus_buttons: Vec::new(),
        held_visitor_item_id: None,
    }
}

// ============================================================================
// 2-Frame Steady-State Anti-Jitter Shop Tracker
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
struct PartSig {
    item_id: String,
    aug: Option<(String, u8, bool)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ColSig {
    item_id: Option<String>,
    parts: Vec<PartSig>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FrameSignature {
    expected_columns: usize,
    columns: Vec<ColSig>,
    standalone_augments: Vec<(String, u8, bool)>,
}

impl FrameSignature {
    fn from_frame(frame: &RawShopFrame) -> Self {
        let columns = frame
            .columns
            .iter()
            .map(|c| ColSig {
                item_id: c.item_id.clone(),
                parts: c
                    .parts
                    .iter()
                    .map(|p| PartSig {
                        item_id: p.item_id.clone(),
                        aug: p
                            .augment
                            .as_ref()
                            .map(|a| (a.affix_id.clone(), a.tier, a.has_penalty)),
                    })
                    .collect(),
            })
            .collect();
        let standalone_augments = frame
            .standalone_augments
            .iter()
            .map(|a| (a.affix_id.clone(), a.tier, a.has_penalty))
            .collect();
        Self {
            expected_columns: frame.expected_columns.max(3),
            columns,
            standalone_augments,
        }
    }
}

/// Strict 2-frame steady-state anti-jitter shop tracker.
#[derive(Debug, Clone)]
pub struct ShopStabilizer {
    pub state: StabilityState,
    prev_signature: Option<FrameSignature>,
    locked_frame: Option<RawShopFrame>,
    unstable_since_ms: Option<u64>,
    hover_grace_frames: u8,
}

impl Default for ShopStabilizer {
    fn default() -> Self {
        Self {
            state: StabilityState::Idle,
            prev_signature: None,
            locked_frame: None,
            unstable_since_ms: None,
            hover_grace_frames: 0,
        }
    }
}

impl ShopStabilizer {
    pub fn reset(&mut self) {
        self.state = StabilityState::Idle;
        self.prev_signature = None;
        self.locked_frame = None;
        self.unstable_since_ms = None;
        self.hover_grace_frames = 0;
    }

    pub fn ingest(&mut self, frame: RawShopFrame) -> StabilityState {
        if !frame.shop_open {
            self.reset();
            return self.state;
        }

        let expected = frame.expected_columns.max(3);
        let sig = FrameSignature::from_frame(&frame);
        let unreadable_cols = frame.columns.iter().filter(|c| c.item_id.is_none()).count();
        let any_pending_part_ocr = frame
            .columns
            .iter()
            .flat_map(|c| c.parts.iter())
            .any(|p| p.augment_strip_detected && p.augment.is_none());
        let all_cols_read = frame.columns.len() >= expected
            && unreadable_cols == 0
            && !any_pending_part_ocr
            && !frame.pending_standalone_ocr;

        if !all_cols_read {
            let keep_hover_grace = if let Some(ref locked) = self.locked_frame {
                unreadable_cols == 1
                    && !any_pending_part_ocr
                    && !frame.pending_standalone_ocr
                    && frame.columns.len() == locked.columns.len()
                    && self.hover_grace_frames < 2
                    && frame
                        .columns
                        .iter()
                        .zip(locked.columns.iter())
                        .all(|(cur, prev)| cur.item_id.is_none() || cur.item_id == prev.item_id)
            } else {
                false
            };

            self.state = StabilityState::Unstable;
            self.prev_signature = Some(sig);
            if keep_hover_grace {
                self.hover_grace_frames = self.hover_grace_frames.saturating_add(1);
            } else {
                self.locked_frame = None;
                self.hover_grace_frames = 0;
            }
            if self.unstable_since_ms.is_none() {
                self.unstable_since_ms = Some(frame.timestamp_ms);
            }
            return self.state;
        }

        match &self.prev_signature {
            Some(prev) if prev == &sig => {
                self.state = StabilityState::Locked;
                self.locked_frame = Some(frame);
                self.unstable_since_ms = None;
                self.hover_grace_frames = 0;
            }
            _ => {
                self.state = StabilityState::Scanning;
                self.prev_signature = Some(sig);
                self.locked_frame = None;
                self.hover_grace_frames = 0;
                self.unstable_since_ms = Some(frame.timestamp_ms);
            }
        }
        self.state
    }

    pub fn is_occluded_long(&self, now_ms: u64) -> bool {
        self.state == StabilityState::Unstable
            && self
                .unstable_since_ms
                .is_some_and(|t0| now_ms.saturating_sub(t0) >= 1_500)
    }

    pub fn visible_shop_item_ids(&self) -> HashSet<String> {
        let mut ids = HashSet::new();
        if let Some(frame) = &self.locked_frame {
            for col in &frame.columns {
                if let Some(ref cid) = col.item_id {
                    ids.insert(cid.clone());
                }
                for p in &col.parts {
                    if !p.owned {
                        ids.insert(p.item_id.clone());
                    }
                }
            }
        }
        ids
    }

    /// Delegate stabilized `RawShopFrame` directly into the single canonical `plan_shop_overlay`.
    #[allow(clippy::too_many_arguments)]
    pub fn plan_overlay(
        &self,
        db: &MidwayDb,
        board: &RecommendationBoard,
        bag: &[String],
        starred_targets: &[String],
        starred_augments: &[String],
        starred_souvenirs: &[String],
        gold: i32,
        round: i32,
        lives: Option<i32>,
        has_shard: bool,
        has_scepter: bool,
        souvenirs: &[String],
        used_sockets: &[(String, i32)],
        now_ms: u64,
    ) -> OverlayScene {
        let occluded_hint = self.is_occluded_long(now_ms);
        if self.state == StabilityState::Idle {
            return OverlayScene {
                shop_open: false,
                stability: Some(StabilityState::Idle),
                ..OverlayScene::default()
            };
        }
        let Some(frame) = &self.locked_frame else {
            return OverlayScene {
                shop_open: true,
                is_final_shop: round >= 14,
                no_starred_targets: board_has_no_stars(board),
                stability: Some(self.state),
                show_scanning_dot: true,
                show_reroll_hint: false,
                occluded_hint,
                ..OverlayScene::default()
            };
        };

        let visible_ids = self.visible_shop_item_ids();
        let targets = derive_active_targets_for_shop(board, db, bag, &visible_ids, round);
        let columns: Vec<ShopPlanColumn> = frame
            .columns
            .iter()
            .filter_map(|col| {
                let item_id = col.item_id.as_ref()?.clone();
                let parts = col
                    .parts
                    .iter()
                    .map(|p| ShopPlanPart {
                        item_id: p.item_id.clone(),
                        price: p.price,
                        owned: p.owned,
                        cursed: p.augment.as_ref().is_some_and(|a| a.has_penalty),
                        rect: p.rect,
                        aug_rect: p.augment.as_ref().map(|a| a.rect),
                        aug: p.augment.as_ref().map(|a| ShopPlanAug {
                            affix_id: a.affix_id.clone(),
                            tier: a.tier,
                            has_penalty: a.has_penalty,
                        }),
                    })
                    .collect();
                Some(ShopPlanColumn {
                    item_id,
                    total_price: col.total_price,
                    pinned: Some(col.pinned),
                    header_rect: col.header_rect,
                    parts,
                })
            })
            .collect();
        let offers: Vec<ShopPlanOffer> = frame
            .standalone_augments
            .iter()
            .map(|a| ShopPlanOffer {
                item_id: a.affix_id.clone(),
                price: a.price,
                was_price: a.price,
                lto: false,
                tier: a.tier,
                has_penalty: a.has_penalty,
                rect: a.rect,
            })
            .collect();
        let first_aug_rect = offers.first().map(|o| o.rect);
        let reroll = frame
            .reroll_cost
            .map(|cost| (cost, frame.reroll_free_left, frame.reroll_rect.unwrap_or_default()));
        let unread = if self.state == StabilityState::Locked { 0 } else { 1 };
        let unread_elapsed_ms = self
            .unstable_since_ms
            .map(|t0| now_ms.saturating_sub(t0))
            .unwrap_or(0);
        let mut scene = plan_shop_overlay(ShopPlanInput {
            db,
            board,
            targets: &targets,
            bag,
            starred_targets,
            starred_augments,
            starred_souvenirs,
            gold,
            round,
            lives: lives.unwrap_or(3).max(0) as usize,
            has_shard,
            has_scepter,
            souvenirs,
            used_sockets,
            owned_skill_stacks: &[],
            columns,
            crafts: Vec::new(),
            offers,
            aug_pinned: Some(false),
            first_aug_rect,
            life_offer: None,
            reroll,
            unread,
            unread_elapsed_ms,
        });
        scene.stability = Some(self.state);
        scene.show_scanning_dot = self.state != StabilityState::Locked;
        scene.occluded_hint = occluded_hint;
        scene
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::data::{Archetype, SkillAffinity};
    use crate::core::midway::recommend::build_recommendation_board_for_archetype;

    fn real_db() -> MidwayDb {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse")
    }

    fn rect_at(col: usize, row: usize) -> NormRect {
        NormRect {
            x: 0.12 + col as f32 * 0.14,
            y: 0.20 + row as f32 * 0.10,
            w: 0.11,
            h: 0.08,
        }
    }

    #[test]
    fn v2_four_state_overlay_classification_and_stale_unpin() {
        let db = real_db();
        let hero = "npc_dota_hero_shredder";
        let arch = "shredder_shredder_chakram_damage";
        let stars: HashSet<String> = [
            "item_bloodstone".to_string(),
            "item_kaya_and_sange".to_string(),
        ]
        .into_iter()
        .collect();
        let board = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Magic,
            arch,
            &[],
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let targets = derive_active_targets(&board, &db, 7);

        // Find a real high-value CoreSkill affix for Shredder Chakram build
        let core_affix = db
            .raw
            .affixes
            .iter()
            .filter(|a| {
                a.hero == hero
                    && a.pool != "cursed"
                    && !a.target.is_empty()
                    && board.core_skill_profile.classify_skill(&a.target).0
                        == SkillAffinity::CoreSkill
            })
            .max_by(|a, b| {
                db.arch_aug_win_points(hero, arch, &a.id)
                    .total_cmp(&db.arch_aug_win_points(hero, arch, &b.id))
            })
            .expect("shredder chakram archetype must have at least one CoreSkill affix");

        // Column 0: unaffordable starred finished item -> SuggestPin (Pin)
        // Column 1: stale pinned non-target item -> SuggestUnpin (Unpin)
        // Column 2: non-target column containing two starred missing parts:
        //   first affordable within 1100g -> PrimaryBuy (Buy(1)),
        //   second exceeding remaining serial gold -> KitOption (Alt)
        // Standalone offer: CoreSkill T4 augment affordable at 300g -> CoreAugment
        let missing_a = targets
            .missing_parts
            .iter()
            .find_map(|(pid, parents)| {
                if parents.iter().any(|p| p == "item_bloodstone") {
                    db.item(pid).filter(|it| it.cost >= 600 && it.cost <= 1100).map(|it| (pid.clone(), it.cost))
                } else {
                    None
                }
            })
            .expect("bloodstone must have a mid-price missing part");
        let missing_b = targets
            .missing_parts
            .iter()
            .find_map(|(pid, parents)| {
                if pid != &missing_a.0 && parents.iter().any(|p| p == "item_kaya_and_sange") {
                    db.item(pid).filter(|it| it.cost >= 600 && it.cost <= 1100).map(|it| (pid.clone(), it.cost))
                } else {
                    None
                }
            })
            .expect("kaya_and_sange must have a distinct mid-price missing part");

        // Give enough gold to buy one part + one standalone core aug, but NOT both parts nor full Bloodstone
        let budget = missing_a.1.max(missing_b.1) + 350;
        let bag = vec!["item_kaya".to_string()];
        let starred_vec: Vec<String> = stars.iter().cloned().collect();

        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            starred_targets: &starred_vec,
            starred_augments: &[],
            starred_souvenirs: &[],
            gold: budget,
            round: 8,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![
                ShopPlanColumn {
                    // Priced at 2300g vs expected R8 income 2000g -> keep_gold = 300g,
                    // leaving free budget for the 300g T4 CoreSkill scroll + 1 part (not both).
                    item_id: "item_bloodstone".to_string(),
                    total_price: 2300,
                    pinned: Some(false),
                    header_rect: rect_at(0, 0),
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_desolator".to_string(),
                    total_price: 3500,
                    pinned: Some(true),
                    header_rect: rect_at(1, 0),
                    parts: vec![],
                },
                ShopPlanColumn {
                    item_id: "item_manta".to_string(),
                    total_price: 4600,
                    pinned: Some(false),
                    header_rect: rect_at(2, 0),
                    parts: vec![
                        ShopPlanPart {
                            item_id: missing_a.0.clone(),
                            price: missing_a.1,
                            owned: false,
                            cursed: false,
                            rect: rect_at(2, 1),
                            aug_rect: None,
                            aug: None,
                        },
                        ShopPlanPart {
                            item_id: missing_b.0.clone(),
                            price: missing_b.1,
                            owned: false,
                            cursed: false,
                            rect: rect_at(2, 2),
                            aug_rect: None,
                            aug: None,
                        },
                    ],
                },
            ],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: core_affix.id.clone(),
                price: 300,
                was_price: 300,
                lto: false,
                tier: 4,
                has_penalty: false,
                rect: rect_at(4, 1),
            }],
            aug_pinned: Some(false),
            first_aug_rect: Some(rect_at(4, 1)),
            life_offer: None,
            reroll: Some((200, 0, rect_at(3, 5))),
            unread: 0,
            unread_elapsed_ms: 0,
        });

        assert!(
            scene.boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy
                && matches!(b.tag, OverlayTag::Buy(1) | OverlayTag::Finish(1))),
            "expected L1 PrimaryBuy step 1 in {:?}",
            scene.boxes
        );
        assert!(
            scene
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::CoreAugment),
            "expected L1 CoreAugment for affordable CoreSkill T4 offer in {:?}",
            scene.boxes
        );
        assert!(
            scene
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::SuggestPin && b.tag == OverlayTag::Pin),
            "expected L1 SuggestPin (Pin) for unaffordable Bloodstone column in {:?}",
            scene.boxes
        );
        assert!(
            scene
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::SuggestUnpin && b.tag == OverlayTag::Unpin),
            "expected L1 SuggestUnpin (Unpin) for stale pinned Desolator column in {:?}",
            scene.boxes
        );
        assert!(
            scene
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::KitOption && b.tag == OverlayTag::Alt),
            "expected L2 KitOption (Alt) for budget-deferred second starred part in {:?}",
            scene.boxes
        );
    }

    #[test]
    fn v2_r4_r6_ballista_bait_intermediates_pre_staged_before_t1() {
        let db = real_db();
        let hero = "npc_dota_hero_windrunner";
        let arch = "windrunner_windrunner_focusfire_dc";
        let stars: HashSet<String> = [
            "item_dc_ballista".to_string(),
            "item_greater_crit".to_string(),
            "item_mjollnir".to_string(),
        ]
        .into_iter()
        .collect();
        let board = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Physical,
            arch,
            &[],
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );

        // In R5 (max shop cost 4000 < Ballista 6500), both Dragon Lance (2000g) and
        // Enchanted Quiver (2700g) must be pre-staged as bait intermediates above normal T1.
        let targets_r5 = derive_active_targets(&board, &db, 5);
        assert_eq!(
            targets_r5.item_tiers.get("item_dc_ballista").copied(),
            Some(KitTier::T1),
            "Ballista must be T1 for Windrunner Focus Fire"
        );
        assert!(
            targets_r5.bait_intermediates.contains("item_dragon_lance"),
            "R5 must pre-stage item_dragon_lance as bait intermediate"
        );
        assert!(
            targets_r5
                .bait_intermediates
                .contains("item_dc_enchanted_quiver"),
            "R5 must pre-stage item_dc_enchanted_quiver as bait intermediate"
        );
        let lance_prio = targets_r5
            .goal_priority
            .get("item_dragon_lance")
            .copied()
            .unwrap_or(0.0);
        let quiver_prio = targets_r5
            .goal_priority
            .get("item_dc_enchanted_quiver")
            .copied()
            .unwrap_or(0.0);
        let ballista_prio = targets_r5
            .goal_priority
            .get("item_dc_ballista")
            .copied()
            .unwrap_or(0.0);
        assert!(
            lance_prio > quiver_prio && quiver_prio > ballista_prio,
            "expected Dragon Lance ({lance_prio}) > Enchanted Quiver ({quiver_prio}) > Ballista ({ballista_prio}) in R5"
        );
        assert!(
            targets_r5.missing_parts.contains_key("item_blade_of_alacrity"),
            "Dragon Lance missing part must be registered in R5 missing_parts"
        );

        // In R7 (max shop cost 10000 >= 6500), Ballista itself is rollable so bait pre-staging turns off.
        let targets_r7 = derive_active_targets(&board, &db, 7);
        assert!(
            targets_r7.bait_intermediates.is_empty(),
            "R7+ must not keep R4~R6 bait_intermediates active: {:?}",
            targets_r7.bait_intermediates
        );

        // Low-miss_drop antique (`D < 0.065`) must NOT trigger R4~R6 bait pre-staging even in R5.
        let low_hero = "npc_dota_hero_crystal_maiden";
        let low_arch = "crystal_maiden_crystal_maiden_freezing";
        let low_kit = &db.arch_kits(low_hero, low_arch)[0];
        let low_stars: HashSet<String> = low_kit.items.iter().cloned().collect();
        let low_board = build_recommendation_board_for_archetype(
            &db,
            low_hero,
            Archetype::Magic,
            low_arch,
            &[],
            &low_stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let low_targets_r5 = derive_active_targets(&low_board, &db, 5);
        assert!(
            low_targets_r5.bait_intermediates.is_empty(),
            "CM Freezing antiques with D < 0.065 must NOT pre-stage R4~R6 bait intermediates: {:?}",
            low_targets_r5.bait_intermediates
        );
    }

    #[test]
    fn v2_serial_budget_leave_one_slot_guard_emits_save_slot_and_allows_closing_merge() {
        let db = real_db();
        let hero = "npc_dota_hero_windrunner";
        let arch = "windrunner_windrunner_focusfire_dc";
        // Bag has item_lifesteal (half of Mask of Madness, recipe_cost = 0) + 7 other items = 8/9 slots.
        // Buying item_quarterstaff closes Mask of Madness (2->1, net_delta = 0 <= 0) -> bypasses guard, Finish(1),
        // and leaves bag at 8/9 (1 free slot).
        // Then buying item_broadsword (part of Enchanted Quiver) has net_delta = +1 with 1 free slot -> SaveSlot!
        let stars: HashSet<String> = [
            "item_mask_of_madness".to_string(),
            "item_dc_ballista".to_string(),
            "item_greater_crit".to_string(),
        ]
        .into_iter()
        .collect();
        let bag = vec![
            "item_lifesteal".to_string(),
            "item_power_treads".to_string(),
            "item_maelstrom".to_string(),
            "item_wraith_band".to_string(),
            "item_bracer".to_string(),
            "item_null_talisman".to_string(),
            "item_falcon_blade".to_string(),
            "item_blade_of_alacrity".to_string(),
        ];
        let board = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Physical,
            arch,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let targets = derive_active_targets(&board, &db, 5);
        let starred_vec: Vec<String> = stars.iter().cloned().collect();

        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &bag,
            starred_targets: &starred_vec,
            starred_augments: &[],
            starred_souvenirs: &[],
            gold: 3000,
            round: 5,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![ShopPlanColumn {
                item_id: "item_sange_and_yasha".to_string(),
                total_price: 4100,
                pinned: Some(false),
                header_rect: rect_at(0, 0),
                parts: vec![
                    ShopPlanPart {
                        item_id: "item_quarterstaff".to_string(),
                        price: 900,
                        owned: false,
                        cursed: false,
                        rect: rect_at(0, 1),
                        aug_rect: None,
                        aug: None,
                    },
                    ShopPlanPart {
                        item_id: "item_broadsword".to_string(),
                        price: 1000,
                        owned: false,
                        cursed: false,
                        rect: rect_at(0, 2),
                        aug_rect: None,
                        aug: None,
                    },
                ],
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

        let qstaff_box = scene
            .boxes
            .iter()
            .find(|b| b.rect == rect_at(0, 1))
            .expect("closing-merge Quarterstaff must be highlighted");
        assert_eq!(qstaff_box.kind, HighlightKind::PrimaryBuy);
        assert_eq!(
            qstaff_box.tag,
            OverlayTag::Finish(1),
            "closing merge must bypass Leave-1-Slot Guard and emit Finish(1)"
        );

        let broadsword_box = scene
            .boxes
            .iter()
            .find(|b| b.rect == rect_at(0, 2))
            .expect("slot-consuming Broadsword must remain visible as L2 KitOption");
        assert_eq!(broadsword_box.kind, HighlightKind::KitOption);
        assert_eq!(
            broadsword_box.tag,
            OverlayTag::SaveSlot,
            "pure slot consumer with only 1 free slot left must be SaveSlot"
        );
    }

    #[test]
    fn v2_offbuild_overpriced_downgrade_and_core_skill_part_boost() {
        let db = real_db();
        let hero = "npc_dota_hero_shredder";
        let arch = "shredder_shredder_chakram_damage";
        let stars: HashSet<String> = ["item_bloodstone".to_string()].into_iter().collect();
        let board = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Magic,
            arch,
            &[],
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let targets = derive_active_targets(&board, &db, 7);

        let core_affix = db
            .raw
            .affixes
            .iter()
            .find(|a| {
                a.hero == hero
                    && a.pool != "cursed"
                    && !a.target.is_empty()
                    && board.core_skill_profile.classify_skill(&a.target).0
                        == SkillAffinity::CoreSkill
            })
            .expect("CoreSkill affix required");
        let offbuild_affix = db
            .raw
            .affixes
            .iter()
            .find(|a| {
                a.hero == hero
                    && a.pool != "cursed"
                    && !a.target.is_empty()
                    && board.core_skill_profile.classify_skill(&a.target).0
                        == SkillAffinity::OffBuildSkill
            })
            .expect("OffBuildSkill affix required");

        let mut parts_iter = targets
            .missing_parts
            .keys()
            .filter_map(|pid| db.item(pid).filter(|it| it.cost >= 400 && it.cost <= 1200));
        let part_core = parts_iter.next().expect("first bloodstone part");
        let part_off = parts_iter.next().expect("second bloodstone part");
        let starred_vec: Vec<String> = stars.iter().cloned().collect();

        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: &[],
            starred_targets: &starred_vec,
            starred_augments: &[],
            starred_souvenirs: &[],
            gold: 6000,
            round: 7,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![ShopPlanColumn {
                item_id: "item_manta".to_string(),
                total_price: 4600,
                pinned: Some(false),
                header_rect: rect_at(0, 0),
                parts: vec![
                    ShopPlanPart {
                        item_id: part_core.id.clone(),
                        // Attached T3 affix adds 1000g (50% discount vs 2000g scroll)
                        price: part_core.cost + 1000,
                        owned: false,
                        cursed: false,
                        rect: rect_at(0, 1),
                        aug_rect: None,
                        aug: Some(ShopPlanAug {
                            affix_id: core_affix.id.clone(),
                            tier: 3,
                            has_penalty: false,
                        }),
                    },
                    ShopPlanPart {
                        item_id: part_off.id.clone(),
                        // High-tier off-build markup (+1000g on a T3 off-build affix)
                        price: part_off.cost + 1000,
                        owned: false,
                        cursed: false,
                        rect: rect_at(0, 2),
                        aug_rect: None,
                        aug: Some(ShopPlanAug {
                            affix_id: offbuild_affix.id.clone(),
                            tier: 3,
                            has_penalty: false,
                        }),
                    },
                ],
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

        let core_box = scene
            .boxes
            .iter()
            .find(|b| b.rect == rect_at(0, 1))
            .expect("CoreSkill part must be boxed");
        assert_eq!(core_box.kind, HighlightKind::PrimaryBuy);
        assert!(
            matches!(core_box.tag, OverlayTag::BuyCoreAug(_)),
            "CoreSkill 50%-discount part must emit BuyCoreAug, got {:?}",
            core_box.tag
        );

        let off_box = scene
            .boxes
            .iter()
            .find(|b| b.rect == rect_at(0, 2))
            .expect("OffBuild overpriced part must remain boxed as L2 KitOption");
        assert_eq!(off_box.kind, HighlightKind::KitOption);
        assert_eq!(
            off_box.tag,
            OverlayTag::Overpriced,
            "OffBuild high-markup part must downgrade to Overpriced"
        );
    }

    #[test]
    fn v2_round_cost_cap_reroll_gate_blocks_unrollable_antique_before_r7() {
        let db = real_db();
        let hero = "npc_dota_hero_windrunner";
        let arch = "windrunner_windrunner_focusfire_dc";
        let stars: HashSet<String> = ["item_dc_ballista".to_string()].into_iter().collect();
        // Player already owns BOTH intermediates (Dragon Lance + Enchanted Quiver);
        // the ONLY thing left to roll is Ballista itself (cost 6500g > R5 cap 4000g).
        let bag = vec![
            "item_dragon_lance".to_string(),
            "item_dc_enchanted_quiver".to_string(),
        ];
        let board = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Physical,
            arch,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let starred_vec = vec!["item_dc_ballista".to_string()];

        let targets_r5 = derive_active_targets(&board, &db, 5);
        assert!(
            !has_rollable_target_for_round(&db, &targets_r5, 5),
            "Ballista (6500g) cannot drop in R5 (max_cost 4000g) when all components are owned"
        );
        let scene_r5 = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets_r5,
            bag: &bag,
            starred_targets: &starred_vec,
            starred_augments: &[],
            starred_souvenirs: &[],
            gold: 5000,
            round: 5,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![ShopPlanColumn {
                item_id: "item_desolator".to_string(),
                total_price: 3500,
                pinned: Some(false),
                header_rect: rect_at(0, 0),
                parts: vec![],
            }],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((200, 1, rect_at(3, 5))),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            !scene_r5.show_reroll_hint,
            "R5 round cost cap must block reroll hint even with free reroll"
        );
        assert!(
            scene_r5.save_gold_hint,
            "R5 with 0 hits and blocked reroll must show save_gold_hint"
        );

        let targets_r7 = derive_active_targets(&board, &db, 7);
        assert!(
            has_rollable_target_for_round(&db, &targets_r7, 7),
            "Ballista (6500g) becomes rollable in R7 (max_cost 10000g)"
        );
        let scene_r7 = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets_r7,
            bag: &bag,
            starred_targets: &starred_vec,
            starred_augments: &[],
            starred_souvenirs: &[],
            gold: 5000,
            round: 7,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![ShopPlanColumn {
                item_id: "item_desolator".to_string(),
                total_price: 3500,
                pinned: Some(false),
                header_rect: rect_at(0, 0),
                parts: vec![],
            }],
            crafts: vec![],
            offers: vec![],
            aug_pinned: Some(false),
            first_aug_rect: None,
            life_offer: None,
            reroll: Some((200, 1, rect_at(3, 5))),
            unread: 0,
            unread_elapsed_ms: 0,
        });
        assert!(
            scene_r7.show_reroll_hint,
            "R7 with rollable Ballista and free reroll must prompt reroll"
        );
    }

    #[test]
    fn v05_review_p0_1_starred_attached_parts_and_stabilizer_preserve_gold_value_and_highlight() {
        let db = real_db();
        let hero = "npc_dota_hero_axe";
        let arch = "axe_counter_helix";
        let profile = db.classify_arch_skills(hero, arch);
        let off_skill = profile
            .off_build_skills
            .first()
            .expect("axe_counter_helix must have an off_build skill")
            .clone();
        // Find a real affix targeting `off_skill`
        let off_affix = db
            .raw
            .affixes
            .iter()
            .find(|a| a.target == off_skill)
            .expect("must have an affix targeting Axe off_build skill")
            .id
            .clone();

        // Pick a real starred 6-slot kit target and one of its active missing leaf parts
        let mut starred = HashSet::new();
        let kit0 = &db.arch_kits(hero, arch)[0].items;
        for id in kit0 {
            starred.insert(id.clone());
        }

        let board = build_recommendation_board_for_archetype(
            &db,
            hero,
            Archetype::Frontline,
            arch,
            &[],
            &starred,
            &HashSet::new(),
            &HashMap::new(),
        );
        let targets = derive_active_targets(&board, &db, 6);
        let mut missing_cands: Vec<(&String, &Vec<String>)> =
            targets.missing_parts.iter().collect();
        missing_cands.sort_by(|a, b| a.0.cmp(b.0));
        let (target_part, target_parent, target_parents) = missing_cands
            .into_iter()
            .find_map(|(part_id, parents)| {
                let cost = db.item(part_id).map(|i| i.cost).unwrap_or(9999);
                if cost <= 1500 && !targets.finished.contains_key(part_id) {
                    parents
                        .first()
                        .map(|p| (part_id.clone(), p.clone(), parents.clone()))
                } else {
                    None
                }
            })
            .expect("targets must contain an affordable missing leaf part");
        let part_base_cost = db.item(&target_part).map(|i| i.cost).unwrap_or(500);
        let starred_vec: Vec<String> = starred.iter().cloned().collect();
        let starred_augs = vec![format!("skill:{off_skill}")];

        // 1. AugmentGoldValue truth stays strictly unmodified (`is_overpriced_offbuild == true` for T4 premium)
        let aug_ctx = crate::core::midway::augment::AugmentCtx {
            hero_npc: hero,
            archetype_id: arch,
            bag: &[],
            starred_targets: &starred_vec,
            starred_augments: &starred_augs,
            round: 6,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            slot_filled_counts: None,
        };
        let gv = crate::core::midway::augment::evaluate_augment_gold_value(
            &db,
            &aug_ctx,
            &profile,
            &off_affix,
            4,
            false,
            1000,
        );
        assert!(
            gv.is_overpriced_offbuild,
            "AugmentGoldValue truth must NOT be falsified by starring an off_build skill"
        );

        // 2. Shop layer: target part with starred off_build affix is NOT marked Overpriced;
        //    non-target part with starred affix lights up CoreAugment; unaffordable right-col offer SuggestPin!
        let non_target_part = "item_branches".to_string();
        let owned_other = kit0
            .iter()
            .find(|id| !target_parents.contains(*id) && **id != target_part)
            .cloned()
            .unwrap_or_else(|| "item_blink".to_string());
        let scene = plan_shop_overlay(ShopPlanInput {
            db: &db,
            board: &board,
            targets: &targets,
            bag: std::slice::from_ref(&owned_other), // own a different kit item so augment has a valid socket without owning `target_parent`
            starred_targets: &starred_vec,
            starred_augments: &starred_augs,
            starred_souvenirs: &[],
            gold: 3000,
            round: 6,
            lives: 3,
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            owned_skill_stacks: &[],
            columns: vec![
                ShopPlanColumn {
                    item_id: target_parent.clone(),
                    total_price: 9000,
                    pinned: Some(false),
                    header_rect: rect_at(0, 0),
                    parts: vec![ShopPlanPart {
                        item_id: target_part.clone(),
                        price: part_base_cost + 1000,
                        owned: false,
                        cursed: false,
                        rect: rect_at(0, 1),
                        aug_rect: Some(rect_at(0, 2)),
                        aug: Some(ShopPlanAug {
                            affix_id: off_affix.clone(),
                            tier: 4,
                            has_penalty: false,
                        }),
                    }],
                },
                ShopPlanColumn {
                    item_id: "item_dagon".to_string(),
                    total_price: 9000,
                    pinned: Some(false),
                    header_rect: rect_at(1, 0),
                    parts: vec![ShopPlanPart {
                        item_id: non_target_part,
                        price: 800,
                        owned: false,
                        cursed: false,
                        rect: rect_at(1, 1),
                        aug_rect: Some(rect_at(1, 2)),
                        aug: Some(ShopPlanAug {
                            affix_id: off_affix.clone(),
                            tier: 3,
                            has_penalty: false,
                        }),
                    }],
                },
            ],
            crafts: vec![],
            offers: vec![ShopPlanOffer {
                item_id: off_affix.clone(),
                price: 5000, // unaffordable with 3000g -> must SuggestPin via worthy_pin!
                was_price: 5000,
                lto: false,
                tier: 2,
                has_penalty: false,
                rect: rect_at(3, 1),
            }],
            aug_pinned: Some(false),
            first_aug_rect: Some(rect_at(3, 1)),
            life_offer: None,
            reroll: None,
            unread: 0,
            unread_elapsed_ms: 0,
        });

        let target_box = scene
            .boxes
            .iter()
            .find(|b| b.rect == rect_at(0, 1))
            .expect("target part with starred off_build affix must be highlighted");
        assert_ne!(
            target_box.tag,
            OverlayTag::Overpriced,
            "starred off_build attached part must be exempt from Overpriced in shop layer"
        );
        assert_eq!(target_box.kind, HighlightKind::PrimaryBuy);
        assert!(target_box.is_starred, "target part box must carry is_starred=true");

        let non_target_box = scene
            .boxes
            .iter()
            .find(|b| b.rect == rect_at(1, 2))
            .expect("non-target part with starred affix must light up");
        assert_eq!(non_target_box.kind, HighlightKind::CoreAugment);
        assert!(non_target_box.is_starred);

        let pin_box = scene
            .boxes
            .iter()
            .find(|b| b.rect == rect_at(3, 1))
            .expect("unaffordable starred right-col offer must trigger worthy_pin");
        assert_eq!(pin_box.kind, HighlightKind::SuggestPin);
        assert!(pin_box.is_starred);

        // 3. ShopStabilizer::plan_overlay preserves starred_augments (never drops them to &[])
        let mut stab = ShopStabilizer::default();
        let make_col = |slot_index: usize| ObservedColumn {
            slot_index,
            item_id: Some("item_dagon".to_string()),
            total_price: 9000,
            pinned: false,
            header_rect: rect_at(slot_index, 0),
            parts: vec![],
        };
        let raw_frame = RawShopFrame {
            shop_open: true,
            expected_columns: 3,
            columns: vec![make_col(0), make_col(1), make_col(2)],
            standalone_augments: vec![ObservedAugment {
                affix_id: off_affix,
                tier: 2,
                price: 5000,
                has_penalty: false,
                rect: rect_at(3, 1),
            }],
            pending_standalone_ocr: false,
            reroll_cost: None,
            reroll_free_left: 0,
            reroll_rect: None,
            timestamp_ms: 100,
        };
        stab.ingest(raw_frame.clone());
        stab.ingest(RawShopFrame {
            timestamp_ms: 200,
            ..raw_frame
        });
        let stab_scene = stab.plan_overlay(
            &db,
            &board,
            &[target_parent],
            &starred_vec,
            &starred_augs,
            &[],
            3000,
            6,
            Some(3),
            false,
            false,
            &[],
            &[],
            200,
        );
        assert!(
            stab_scene
                .boxes
                .iter()
                .any(|b| b.rect == rect_at(3, 1) && b.is_starred),
            "ShopStabilizer::plan_overlay must forward starred_augments cleanly"
        );
    }
}
