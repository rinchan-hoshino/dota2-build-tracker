use crate::core::midway::data::{ArchSkillProfile, Archetype, MidwayDb, SkillAffinity};

/// Valve `.vdata` (`dark_carnival_game_mode.vdata`) exact constants:
/// Per-stack weight bonus for rolling future augments of the same skill (`+0.25` per stack).
pub const WEIGHT_BONUS_PER_AFFIX: f32 = 0.25;
/// Per-round cap on single-skill weight bonus (1-indexed: R1..=R14; index 0 unused).
pub const MAX_WEIGHT_BONUS: [f32; 15] = [
    0.0, 0.0, 0.0, 0.0, 0.25, 0.25, 0.50, 0.50, 0.75, 0.75, 1.00, 1.00, 1.50, 1.50, 2.00,
];
/// Official item-attached augment gold markup by rarity tier (T1..=T4).
pub const ITEM_AFFIX_GOLD_COST: [i32; 5] = [0, 250, 500, 800, 1200];
/// Backward-compatible alias for `ITEM_AFFIX_GOLD_COST`.
pub const AUG_PREMIUM: [i32; 5] = ITEM_AFFIX_GOLD_COST;
/// Right-column standalone augment scroll price multiplier (`2.0×` item-attached markup).
pub const SCROLL_COST_MULT: f32 = 2.0;
/// Official `m_nShopMaxItemCost` cap per round (1-indexed: R1..=R14; index 0 unused).
/// Items with base cost strictly above `SHOP_MAX_ITEM_COST[round]` have 0% shop roll chance.
pub const SHOP_MAX_ITEM_COST: [i32; 15] = [
    0, 1000, 2000, 3000, 3000, 4000, 6000, 10000, 12000, 15000, 20000, 25000, 30000, 30000, 30000,
];

/// Return the official `m_nShopMaxItemCost` cap for `round` (clamped to R1..=R14).
#[inline]
pub fn shop_max_item_cost(round: i32) -> i32 {
    if round <= 0 {
        return SHOP_MAX_ITEM_COST[14];
    }
    SHOP_MAX_ITEM_COST[(round as usize).clamp(1, 14)]
}

/// Count future shop rounds where adding one stack of a skill (from `stacks` to `stacks + 1`)
/// actively increases roll weight under Valve's `MAX_WEIGHT_BONUS[u]` cap.
/// Returns `0` for `round >= 13` (endgame liquidation — snowball & pollution terms vanish).
pub fn effective_snowball_rounds(stacks: u32, round: i32) -> u32 {
    if round >= 13 {
        return 0;
    }
    let next_bonus = (stacks.saturating_add(1) as f32) * WEIGHT_BONUS_PER_AFFIX;
    let start_r = (round.max(1) + 1) as usize;
    let mut count = 0u32;
    for &cap in &MAX_WEIGHT_BONUS[start_r..=13] {
        if next_bonus <= cap + 1e-4 {
            count += 1;
        }
    }
    count
}

/// Extra win points by augment rarity tier against common.
pub const TIER_POINTS: [f32; 5] = [0.0, 0.0, 0.9, 1.4, 1.8];
pub const AUGMENT_BASE_POINTS: f32 = 1.3;
/// Mild 1-socket opportunity cost when an Eldritch curse occupies an extra socket slot.
pub const ELDRITCH_SOCKET_OPPORTUNITY_PTS: f32 = -0.15;
pub const GOLD_BAR_NORMAL: f32 = 1.7;
pub const GOLD_BAR_LATE: f32 = 0.3;

/// Gold-equivalent valuation breakdown of an augment under Valve's weight-snowball curve.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AugmentGoldValue {
    pub skill_affinity: SkillAffinity,
    pub direct_gold: f32,
    pub snowball_gold: f32,
    pub total_gold: f32,
    pub effective_rounds: u32,
    /// `actual_premium - total_gold`; when `>= 500.0` for non-core attached affixes before R13,
    /// triggers L2 `Overpriced` downgrade (subject to the 3 anti-overcorrection exemptions).
    pub net_loss_gold: f32,
    /// True when this attached affix on a starred part represents a high-value 50%-discount
    /// CoreSkill snowball pickup (`P_eff < P_base`).
    pub is_core_part_boost: bool,
    /// True when this attached affix on a part causes `>= 500g` net loss before R13.
    pub is_overpriced_offbuild: bool,
}

/// Evaluate gold-equivalent value `V_aug(A, r) = V_direct(A) + V_snowball(A, S, k_S, r)`
/// per V2b §3.2 (`1% WR ≈ 500g`, CoreSkill `+45g * M_eff * rank_w`, OffBuildSkill `-35g * M_eff - 150g`).
pub fn evaluate_augment_gold_value(
    db: &MidwayDb,
    ctx: &AugmentCtx<'_>,
    profile: &ArchSkillProfile,
    affix_id: &str,
    tier: u8,
    has_penalty: bool,
    actual_premium: i32,
) -> AugmentGoldValue {
    let affix = db.affix(affix_id);
    let short = affix
        .map(|a| a.short.as_str())
        .unwrap_or_else(|| affix_id.trim_start_matches("item_dark_carnival_affix_"));
    let target_skill = affix.map(|a| a.target.as_str()).unwrap_or("");
    let (skill_affinity, core_rank_w) =
        db.classify_affix_affinity(ctx.hero_npc, ctx.archetype_id, profile, affix_id);

    let arch_delta = db.arch_aug_utility(ctx.hero_npc, ctx.archetype_id, short);
    let t_idx = (tier as usize).min(4);
    let tier_gold = TIER_POINTS[t_idx] * 180.0;
    // Mild 1-socket opportunity cost when an Eldritch curse occupies an extra socket (never a blanket -400g kill).
    let penalty_gold = if has_penalty { -75.0 } else { 0.0 };

    // Apply empirical multi-copy stacking decay when the player already owns >= 1 copy of this exact affix.
    let owned_exact_copies: u32 = ctx
        .owned_skill_stacks
        .iter()
        .filter(|(k, _)| k == short || k == affix_id)
        .map(|(_, c)| *c)
        .sum();
    let stack_mult = if owned_exact_copies > 0 {
        let max_stacks = db.affix_max_effective_stacks(short) as u32;
        if owned_exact_copies >= max_stacks {
            0.0
        } else {
            db.affix_stack_decay(short)
        }
    } else {
        1.0
    };
    let direct_gold = (arch_delta * 500.0 + tier_gold) * stack_mult + penalty_gold;

    let owned_stacks = if target_skill.is_empty() {
        0
    } else {
        ctx.owned_skill_stacks
            .iter()
            .filter(|(s, _)| s == target_skill)
            .map(|(_, c)| *c)
            .sum()
    };
    let effective_rounds = effective_snowball_rounds(owned_stacks, ctx.round);

    let snowball_gold = if ctx.round >= 13 {
        0.0
    } else {
        match skill_affinity {
            SkillAffinity::CoreSkill => 45.0 * (effective_rounds as f32) * core_rank_w.max(0.5),
            SkillAffinity::SupportSkill => {
                // Non-positive support skill affixes still pollute Valve's +0.25/affix ability roll pool
                // (e.g. Kez's Raptor Dance AoE diluting Echo Slash / Shodo Sai rolls across R4..R13).
                if arch_delta <= 0.0 {
                    -22.0 * (effective_rounds as f32) - 80.0
                } else {
                    0.0
                }
            }
            SkillAffinity::OffBuildSkill => -35.0 * (effective_rounds as f32) - 150.0,
        }
    };

    let total_gold = direct_gold + snowball_gold;
    let net_loss_gold = (actual_premium.max(0) as f32) - total_gold;
    let is_core_part_boost = skill_affinity == SkillAffinity::CoreSkill
        && arch_delta > 0.0
        && total_gold > (actual_premium.max(0) as f32);
    let is_overpriced_offbuild = ctx.round < 13
        && actual_premium > 0
        && (skill_affinity == SkillAffinity::OffBuildSkill
            || (skill_affinity == SkillAffinity::SupportSkill && arch_delta <= 0.0))
        && net_loss_gold >= 500.0;

    AugmentGoldValue {
        skill_affinity,
        direct_gold,
        snowball_gold,
        total_gold,
        effective_rounds,
        net_loss_gold,
        is_core_part_boost,
        is_overpriced_offbuild,
    }
}

/// Current-patch Midway of Madness passive-cooldown items that remove their internal cooldown
/// completely when socketed with Legendary `item_extra_charge` (+1 Item Charge)
/// (ValveSoftware/Dota2-Gameplay #37998 / #38302). Kept as a single isolated constant table
/// so it can be cleanly removed in one line if Valve patches the mechanic later.
pub const PASSIVE_CHARGE_SYNERGY_ITEMS: &[&str] = &[
    "item_echo_sabre",
    "item_dc_ballista",
    "item_dc_enchanted_quiver",
    "item_dc_princes_knife",
];

#[inline]
pub fn is_passive_charge_synergy_item(item_id: &str) -> bool {
    PASSIVE_CHARGE_SYNERGY_ITEMS.contains(&item_id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacementReason {
    PassiveCharge,
    ExtraCharge,
    ActiveBonus,
    StatBonus,
    AmplifyExisting,
    MostSockets,
    Synergy,
    ReserveMajor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnusableReason {
    UnknownAffix,
    EldritchCurse,
    RequiresShard,
    RequiresScepter,
    MissingSouvenir,
    OtherHeroOnly,
    NoEmptySocket,
    NoCompatibleTarget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AugmentPlacement {
    AnySocket,
    /// Off-build / non-positive skill affix in R1..=R12 routed to a disposable non-core transition
    /// item so selling it later clears Valve's `CDOTA_DarkCarnival_AffixManager` `+0.25/stack` pool.
    DisposableTransition {
        item_id: String,
    },
    /// Off-build / non-positive skill affix in R1..=R12 when every open-socket bag item is a starred
    /// core item or core component: instruct player to close `[×]` and stash instead of polluting core.
    HoldAvoidPollution,
    /// Owned item in bag with free socket and genuine synergy.
    BestItem {
        item_id: String,
        reason: PlacementReason,
    },
    /// Optimal starred finished target `final_item_id` is not crafted yet, but bag holds an open-socket
    /// component/intermediate `component_id` from its recursive recipe tree (inherited on craft).
    BestComponent {
        component_id: String,
        final_item_id: String,
        reason: PlacementReason,
    },
    /// Bag has neither the optimal starred target nor any open-socket component for it.
    ReserveForStarred {
        item_id: String,
        reason: PlacementReason,
    },
    Unusable(UnusableReason),
}

impl AugmentPlacement {
    #[inline]
    pub fn is_passive_charge(&self) -> bool {
        matches!(
            self,
            AugmentPlacement::BestItem {
                reason: PlacementReason::PassiveCharge,
                ..
            } | AugmentPlacement::BestComponent {
                reason: PlacementReason::PassiveCharge,
                ..
            } | AugmentPlacement::ReserveForStarred {
                reason: PlacementReason::PassiveCharge,
                ..
            }
        )
    }

    #[inline]
    pub fn target_item_id(&self) -> Option<&str> {
        match self {
            AugmentPlacement::BestItem { item_id, .. }
            | AugmentPlacement::ReserveForStarred { item_id, .. }
            | AugmentPlacement::DisposableTransition { item_id } => Some(item_id.as_str()),
            AugmentPlacement::BestComponent { final_item_id, .. } => Some(final_item_id.as_str()),
            AugmentPlacement::AnySocket
            | AugmentPlacement::HoldAvoidPollution
            | AugmentPlacement::Unusable(_) => None,
        }
    }
}

/// Anti-blind-pick verdict comparing an offered augment against the user's starred augments.
/// `DualBadgeDataStronger` has been abolished: the shop strictly honors the user's starred augment pool.
#[derive(Debug, Clone, PartialEq)]
pub enum StarredAugmentVerdict {
    /// Offered augment itself matches a starred `affix_id` or `"skill:<id>"`.
    StarredMatch { affix_id: String, share_pct: f32 },
    /// Offered augment is compared against the best starred augment -> preserve starred preference.
    KeepStarred {
        starred_affix_id: String,
        starred_share_pct: f32,
        offered_share_pct: f32,
    },
}

/// Check whether `affix_id` matches any entry in `starred_augments` (either `affix_id`/`short`
/// or `"skill:<target_skill_id>"`).
pub fn is_augment_starred(
    db: &MidwayDb,
    affix_id: &str,
    starred_augments: &[String],
) -> bool {
    if starred_augments.is_empty() {
        return false;
    }
    let affix = db.affix(affix_id);
    let short = affix
        .map(|a| a.short.as_str())
        .unwrap_or_else(|| affix_id.trim_start_matches("item_dark_carnival_affix_"));
    let target = affix.map(|a| a.target.trim()).unwrap_or("");
    starred_augments.iter().any(|s| {
        if let Some(sk) = s.strip_prefix("skill:") {
            !target.is_empty() && sk == target
        } else {
            s == affix_id
                || s == short
                || s.trim_start_matches("item_dark_carnival_affix_") == short
        }
    })
}

/// Compare an offered augment against the user's starred augments by cleared-run share `S_aug`:
/// - Matched star -> `StarredMatch`
/// - `offered_share - best_starred_share < 10.0%` -> `KeepStarred`
/// - `offered_share - best_starred_share >= 25.0%` -> `DualBadgeDataStronger` (`数据推(71%) > ★收藏(18%)`)
pub fn evaluate_starred_augment_comparison(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    offered_affix_id: &str,
    starred_augments: &[String],
) -> Option<StarredAugmentVerdict> {
    if starred_augments.is_empty() {
        return None;
    }
    let offered_short = db
        .affix(offered_affix_id)
        .map(|a| a.short.as_str())
        .unwrap_or(offered_affix_id);
    let offered_share = db
        .arch_aug_clear_share(hero_npc, arch_id, offered_short)
        .unwrap_or(0.0);

    if is_augment_starred(db, offered_affix_id, starred_augments) {
        return Some(StarredAugmentVerdict::StarredMatch {
            affix_id: offered_short.to_string(),
            share_pct: offered_share,
        });
    }

    let mut best_starred: Option<(String, f32)> = None;
    for entry in starred_augments {
        if let Some(skill_id) = entry.strip_prefix("skill:") {
            let skill_id = skill_id.trim();
            for af in &db.raw.affixes {
                if (af.hero.is_empty() || af.hero == hero_npc) && af.target.trim() == skill_id {
                    let s = db
                        .arch_aug_clear_share(hero_npc, arch_id, &af.short)
                        .unwrap_or(0.0);
                    if best_starred.as_ref().is_none_or(|(_, bs)| s > *bs) {
                        best_starred = Some((af.short.clone(), s));
                    }
                }
            }
        } else {
            let sh = db
                .affix(entry)
                .map(|a| a.short.as_str())
                .unwrap_or(entry.trim_start_matches("item_dark_carnival_affix_"));
            let s = db
                .arch_aug_clear_share(hero_npc, arch_id, sh)
                .unwrap_or(0.0);
            if best_starred.as_ref().is_none_or(|(_, bs)| s > *bs) {
                best_starred = Some((sh.to_string(), s));
            }
        }
    }

    let (starred_affix_id, starred_share_pct) = best_starred?;
    let diff = offered_share - starred_share_pct;
    if diff < 10.0 {
        Some(StarredAugmentVerdict::KeepStarred {
            starred_affix_id,
            starred_share_pct,
            offered_share_pct: offered_share,
        })
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AugmentEval {
    pub affix_id: String,
    pub tier: u8,
    pub has_penalty: bool,
    pub points: f32,
    pub pts_per_1000g: f32,
    pub is_high_value: bool,
    pub is_passive_charge_synergy: bool,
    /// True when this augment matches a user-starred `affix_id` or `"skill:<id>"` (never mutates `gold_value`).
    pub is_starred: bool,
    pub placement: AugmentPlacement,
    pub gold_value: AugmentGoldValue,
}

#[derive(Debug, Clone, Default)]
pub struct AugmentCtx<'a> {
    pub hero_npc: &'a str,
    pub archetype_id: &'a str,
    pub round: i32,
    pub bag: &'a [String],
    /// Current starred finished target items (used to emit ReserveForStarred when bag holds only transitions).
    pub starred_targets: &'a [String],
    /// User-starred augments for the active bucket (`affix_id` or `"skill:<id>"`).
    pub starred_augments: &'a [String],
    pub has_shard: bool,
    pub has_scepter: bool,
    pub souvenirs: &'a [String],
    /// Number of augments already socketed on each item id (if known).
    pub used_sockets: &'a [(String, i32)],
    /// Visual socket-picker gear scan per owned slot: `(item_id, filled_count, empty_count)`.
    /// When `Some`, overrides `used_sockets` for exact full-slot filtering (`empty == 0`)
    /// and `support_all` / `support_adjacent` scoring.
    pub slot_filled_counts: Option<&'a [(String, u8, u8)]>,
    /// Owned augment stack counts per skill target ID `(skill_target, stack_count)`
    /// for Valve `m_flWeightBonusPerAffix` snowball modeling.
    pub owned_skill_stacks: &'a [(String, u32)],
}

/// Deterministic host stat/passive valuation for `item_stat_bonus` (`属性和被动加成 +50%`).
/// Uses real baked official panel stats & passive values (`MidwayItem::stat_passive_gold_value_for_role`)
/// from `mom_data/items.json` (stripping out non-scaling active premiums like Aghanim's Scepter upgrade,
/// Refresher Orb reset, BKB Avatar, etc.) weighted by the hero archetype's role.
fn stat_bonus_host_score(db: &MidwayDb, item_id: &str, role: Archetype) -> Option<f32> {
    let it = db.item(item_id)?;
    if it.sockets <= 0 || !it.is_legal_for_affix("item_stat_bonus") {
        return None;
    }
    let real_stat_val = it.stat_passive_gold_value_for_role(role);
    let base = if it.is_boots && it.cost < 2400 {
        // Cheap transition boots (e.g. Power Treads 1400g) — lowest priority host
        real_stat_val * 0.25
    } else if !it.is_boots && it.cost < 2200 {
        // In-progress components (Mithril Hammer 1600, Ogre Axe 1000, Blight Stone 300)
        real_stat_val * 0.55
    } else {
        real_stat_val
    };
    let emp_mult = db
        .augment_item_synergy("item_stat_bonus", item_id)
        .filter(|syn| syn.sample_n >= 5)
        .map(|syn| 1.0 + (syn.pick_pct.min(25.0) * 0.04))
        .unwrap_or(1.0);
    let score = (base * emp_mult).max(1.0);
    Some(score)
}

/// Rank legal carrier items for an already-owned `affix_short` using empirical cleared-run
/// placement frequency `P(item | aug)` strictly as a socket tie-breaker (NEVER as a win-rate bonus).
/// Rejects cheap transition boots (e.g. Arcane Boots) and illegal carriers.
fn empirical_item_synergy_score(
    db: &MidwayDb,
    affix_short: &str,
    item_id: &str,
) -> Option<f32> {
    let it = db.item(item_id)?;
    // Hard legality predicate FIRST: never recommend `item_active_bonus` on pure passive/toggle items
    // (e.g. Ballista, Armlet, Radiance, Power Treads) regardless of noisy public socket stats.
    if !it.is_legal_for_affix(affix_short) {
        return None;
    }
    let table = db.augment_item_synergies(affix_short);
    if !table.is_empty() {
        // Hard guard: never recommend socketing expensive Item-pool augments onto cheap transition boots
        // (such as Arcane Boots 1400g) unless it is an upgraded late boot (cost >= 2400).
        if it.is_boots && it.cost < 2400 {
            return None;
        }
        if it.cost < 2000 && affix_short == "item_active_bonus" {
            return None;
        }
        let syn = db.augment_item_synergy(affix_short, item_id)?;
        // Must have real cleared-run backing
        if syn.sample_n < 5 {
            return None;
        }
        let score = (syn.pick_pct.max(0.1) * 2.0 + (syn.sample_n as f32).ln_1p()).max(1.0);
        return Some(score);
    }

    // Fallback ONLY when running against a synthetic/minimal test DB without baked synergy table:
    // still enforce genuine late-item cost gate (never Arcane Boots / cheap transitions).
    if it.is_boots && it.cost < 2400 {
        return None;
    }
    if it.cost < 2200 {
        return None;
    }
    match affix_short {
        "item_active_bonus" => (it.active && it.cooldown > 0.0 && !it.is_toggle)
            .then_some(it.cost as f32),
        "item_stat_bonus" => Some(it.cost as f32 * if it.active { 0.7 } else { 1.0 }),
        "item_extra_charge" => {
            if is_passive_charge_synergy_item(&it.id) {
                Some(100_000.0 + it.cost as f32)
            } else {
                (it.active && it.cooldown > 0.0 && !it.is_toggle)
                    .then_some(it.cost as f32 * it.cooldown.min(60.0) / 30.0)
            }
        }
        _ => None,
    }
}

/// Collect all recursive recipe components (intermediates & base parts, excluding `item_id` itself).
pub fn collect_recipe_components(
    db: &MidwayDb,
    item_id: &str,
    out: &mut std::collections::HashSet<String>,
) {
    fn walk(
        db: &MidwayDb,
        id: &str,
        root: &str,
        visited: &mut std::collections::HashSet<String>,
        out: &mut std::collections::HashSet<String>,
    ) {
        if !visited.insert(id.to_string()) {
            return;
        }
        if id != root {
            out.insert(id.to_string());
        }
        if let Some(it) = db.item(id) {
            for recipe in &it.recipes {
                for ing in recipe {
                    walk(db, ing, root, visited, out);
                }
            }
        }
    }
    let mut visited = std::collections::HashSet::new();
    walk(db, item_id, item_id, &mut visited, out);
}

/// Resolve a globally chosen optimal target item `target_id` into the 3-tier bag placement:
/// - Tier 1: `target_id` is already in `socket_items` (free socket) -> `BestItem`.
/// - Tier 2: `target_id` not crafted yet, but `socket_items` contains an open-socket component/intermediate
///   from `target_id`'s recursive recipe tree -> `BestComponent` (prefers higher-cost intermediate / earlier bag slot).
/// - Tier 3: Neither in bag -> `ReserveForStarred` (never falls back to suboptimal/transition items).
fn resolve_target_placement(
    db: &MidwayDb,
    socket_items: &[&str],
    target_id: &str,
    reason: PlacementReason,
) -> AugmentPlacement {
    if socket_items.contains(&target_id) {
        return AugmentPlacement::BestItem {
            item_id: target_id.to_string(),
            reason,
        };
    }
    let mut comps = std::collections::HashSet::new();
    collect_recipe_components(db, target_id, &mut comps);
    let best_comp = socket_items
        .iter()
        .enumerate()
        .filter(|(_, &id)| comps.contains(id))
        .max_by(|(idx_a, &a), (idx_b, &b)| {
            let ca = db.item(a).map(|i| i.cost).unwrap_or(0);
            let cb = db.item(b).map(|i| i.cost).unwrap_or(0);
            ca.cmp(&cb).then_with(|| idx_b.cmp(idx_a))
        })
        .map(|(_, &id)| id);
    if let Some(comp_id) = best_comp {
        return AugmentPlacement::BestComponent {
            component_id: comp_id.to_string(),
            final_item_id: target_id.to_string(),
            reason,
        };
    }
    AugmentPlacement::ReserveForStarred {
        item_id: target_id.to_string(),
        reason,
    }
}

/// Score owned items with `empty > 0 && filled >= 1` for `support_adjacent` / `support_all`
/// augments so the augment amplifies existing socketed affixes rather than landing on empty
/// or full-socket slots.
/// Formula: `filled * 100 + starred_grad(45)/grad(20)/cheap(-40) + arch_core(25) + cost/1000 * 3 + empty * 2`.
fn pick_best_support_owned(db: &MidwayDb, ctx: &AugmentCtx<'_>) -> Option<String> {
    let starred_set: std::collections::HashSet<&str> =
        ctx.starred_targets.iter().map(|s| s.as_str()).collect();
    let is_arch_core = |item_id: &str| -> bool {
        if db
            .arch_kits(ctx.hero_npc, ctx.archetype_id)
            .iter()
            .any(|k| k.items.iter().any(|x| x == item_id))
        {
            return true;
        }
        db.arch_item_stat(ctx.hero_npc, ctx.archetype_id, item_id)
            .is_some_and(|st| st.sample_n >= 5 && st.pick_rate >= 0.15)
    };

    let mut candidates: Vec<(&str, i32, i32, i32, i32)> = Vec::new();
    if let Some(gears) = ctx.slot_filled_counts {
        for (id, filled_u8, empty_u8) in gears {
            let filled = *filled_u8 as i32;
            let empty = *empty_u8 as i32;
            if empty <= 0 || filled < 1 {
                continue;
            }
            let Some(it) = db.item(id) else {
                continue;
            };
            let tier_bonus = if it.cost < 2000 || (it.is_boots && it.cost < 2400) {
                -40
            } else if starred_set.contains(id.as_str()) {
                45
            } else {
                20
            };
            let arch_bonus = if is_arch_core(id) { 25 } else { 0 };
            let score = filled * 100 + tier_bonus + arch_bonus + (it.cost / 1000) * 3 + empty * 2;
            candidates.push((id.as_str(), score, filled, it.sockets, it.cost));
        }
    } else {
        let mut seen = std::collections::HashSet::new();
        for id in ctx.bag {
            if !seen.insert(id.as_str()) {
                continue;
            }
            let Some(it) = db.item(id) else {
                continue;
            };
            let filled = ctx
                .used_sockets
                .iter()
                .filter(|(k, _)| k == id)
                .map(|(_, c)| *c)
                .sum::<i32>()
                .max(0);
            let empty = (it.sockets - filled).max(0);
            if empty <= 0 || filled < 1 {
                continue;
            }
            let tier_bonus = if it.cost < 2000 || (it.is_boots && it.cost < 2400) {
                -40
            } else if starred_set.contains(id.as_str()) {
                45
            } else {
                20
            };
            let arch_bonus = if is_arch_core(id) { 25 } else { 0 };
            let score = filled * 100 + tier_bonus + arch_bonus + (it.cost / 1000) * 3 + empty * 2;
            candidates.push((id.as_str(), score, filled, it.sockets, it.cost));
        }
    }

    candidates
        .into_iter()
        .max_by(|a, b| {
            a.1.cmp(&b.1)
                .then_with(|| a.2.cmp(&b.2))
                .then_with(|| a.3.cmp(&b.3))
                .then_with(|| a.4.cmp(&b.4))
                .then_with(|| b.0.cmp(a.0))
        })
        .map(|(id, _, _, _, _)| id.to_string())
}

/// Evaluate whether and where an augment can be socketed.
pub fn evaluate_placement(db: &MidwayDb, ctx: &AugmentCtx<'_>, affix_id: &str) -> AugmentPlacement {
    let Some(a) = db.affix(affix_id) else {
        return AugmentPlacement::Unusable(UnusableReason::UnknownAffix);
    };

    if a.pool == "Eldritch" {
        return AugmentPlacement::Unusable(UnusableReason::EldritchCurse);
    }
    if a.pool == "Shard" && !ctx.has_shard {
        return AugmentPlacement::Unusable(UnusableReason::RequiresShard);
    }
    if a.pool == "Scepter" && !ctx.has_scepter {
        return AugmentPlacement::Unusable(UnusableReason::RequiresScepter);
    }
    if a.pool == "Souvenir" && !ctx.souvenirs.iter().any(|s| s == &a.target || s.ends_with(&a.target)) {
        return AugmentPlacement::Unusable(UnusableReason::MissingSouvenir);
    }
    if !a.hero.is_empty() && a.hero != ctx.hero_npc {
        return AugmentPlacement::Unusable(UnusableReason::OtherHeroOnly);
    }

    // Collect owned items with free sockets (preserving bag slot order) and owned items whose sockets are FULL.
    // When visual `slot_filled_counts` is provided (from 3×3 socket-picker gear scan), trust exact
    // visual `empty > 0` / `empty == 0` counts over `used_sockets`.
    let mut socket_items: Vec<&str> = Vec::new();
    let mut full_bag_items: std::collections::HashSet<&str> = std::collections::HashSet::new();
    if let Some(gears) = ctx.slot_filled_counts {
        let mut visual_has_empty: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut visual_seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for (id, _filled, empty) in gears {
            visual_seen.insert(id.as_str());
            if *empty > 0 {
                visual_has_empty.insert(id.as_str());
                if !socket_items.contains(&id.as_str()) {
                    socket_items.push(id.as_str());
                }
            }
        }
        for id in &visual_seen {
            if !visual_has_empty.contains(id) {
                full_bag_items.insert(id);
            }
        }
        // Fallback for any bag item not represented in visual gear scan
        for id in ctx.bag {
            if visual_seen.contains(id.as_str()) {
                continue;
            }
            if let Some(it) = db.item(id) {
                let used = ctx
                    .used_sockets
                    .iter()
                    .filter(|(k, _)| k == id)
                    .map(|(_, c)| *c)
                    .sum::<i32>();
                if it.sockets - used > 0 {
                    if !socket_items.contains(&id.as_str()) {
                        socket_items.push(id.as_str());
                    }
                } else if it.sockets > 0 {
                    full_bag_items.insert(id.as_str());
                }
            }
        }
    } else {
        for id in ctx.bag {
            if let Some(it) = db.item(id) {
                let used = ctx
                    .used_sockets
                    .iter()
                    .filter(|(k, _)| k == id)
                    .map(|(_, c)| *c)
                    .sum::<i32>();
                if it.sockets - used > 0 {
                    if !socket_items.contains(&id.as_str()) {
                        socket_items.push(id.as_str());
                    }
                } else if it.sockets > 0 {
                    full_bag_items.insert(id.as_str());
                }
            }
        }
    }

    if a.pool != "Item" {
        let profile = db.classify_arch_skills(ctx.hero_npc, ctx.archetype_id);
        let (affinity, _) =
            db.classify_affix_affinity(ctx.hero_npc, ctx.archetype_id, &profile, &a.short);
        let arch_delta = db.arch_aug_utility(ctx.hero_npc, ctx.archetype_id, &a.short);
        let is_starred = is_augment_starred(db, &a.short, ctx.starred_augments);

        // Tier B: Weight-pollution interception (R1..=R12, unstarred OffBuildSkill or non-positive SupportSkill)
        // Per Source 2 `CDOTA_DarkCarnival_AffixManager`: socketing a trash skill affix into a core kit item
        // or its recipe component permanently welds +0.25/stack roll pollution into R4..R13 shop pools!
        // Only activates when the archetype has a real skill profile and the bag actually has >= 1 open socket.
        let is_pollution_risk = !is_starred
            && ctx.round < 13
            && !socket_items.is_empty()
            && !profile.core_skills.is_empty()
            && (affinity == SkillAffinity::OffBuildSkill
                || (affinity == SkillAffinity::SupportSkill && arch_delta <= 0.0));

        if is_pollution_risk {
            let starred_ids: std::collections::HashSet<&str> =
                ctx.starred_targets.iter().map(|s| s.as_str()).collect();
            let mut starred_comp_ids: std::collections::HashSet<String> =
                std::collections::HashSet::new();
            for tid in ctx.starred_targets {
                collect_recipe_components(db, tid, &mut starred_comp_ids);
            }
            // Inverted candidate pool: ONLY non-core disposable transition items with empty sockets,
            // ranked by lowest cost (cheapest sell-loss) first so selling it clears the roll pool cleanly.
            let best_transition = socket_items
                .iter()
                .filter(|&&id| !starred_ids.contains(id) && !starred_comp_ids.contains(id))
                .filter_map(|&id| {
                    let it = db.item(id)?;
                    Some((id, it.cost))
                })
                .min_by(|x, y| x.1.cmp(&y.1).then_with(|| x.0.cmp(y.0)));

            return if let Some((item_id, _)) = best_transition {
                AugmentPlacement::DisposableTransition {
                    item_id: item_id.to_string(),
                }
            } else {
                // Zero disposable transition items with empty sockets -> close [×] and stash to avoid polluting core!
                AugmentPlacement::HoldAvoidPollution
            };
        }

        // Tier A (Positive Lock) & Tier C (Endgame R13+ liquidation)
        if socket_items.is_empty() {
            // Early game (no completed socketed item yet) still allows buying a great hero/souvenir augment.
            if ctx.round <= 4 && ctx.bag.iter().all(|b| db.item(b).is_none_or(|i| i.sockets == 0)) {
                return AugmentPlacement::AnySocket;
            }
            // Mid/late full-socket transition: if the player has an unowned/not-full starred graduation
            // item with sockets and this augment has positive archetype value, reserve it for that item
            // instead of discarding it as Unusable.
            if arch_delta > 0.0 {
                if let Some(best_starred) = ctx
                    .starred_targets
                    .iter()
                    .filter_map(|id| {
                        let it = db.item(id)?;
                        if it.sockets > 0 && !full_bag_items.contains(it.id.as_str()) {
                            Some((it, it.sockets, it.cost))
                        } else {
                            None
                        }
                    })
                    .max_by(|x, y| {
                        x.1.cmp(&y.1)
                            .then_with(|| x.2.cmp(&y.2))
                            .then_with(|| y.0.id.cmp(&x.0.id))
                    })
                    .map(|(it, _, _)| it)
                {
                    return AugmentPlacement::ReserveForStarred {
                        item_id: best_starred.id.clone(),
                        reason: PlacementReason::ReserveMajor,
                    };
                }
            }
            return AugmentPlacement::Unusable(UnusableReason::NoEmptySocket);
        }
        return AugmentPlacement::AnySocket;
    }

    // Build global eligible starred target pool: every starred item with `sockets > 0`
    // that is NOT already in bag with 0 free sockets.
    let mut starred_eligible: Vec<&str> = Vec::new();
    for id in ctx.starred_targets {
        if let Some(it) = db.item(id) {
            if it.sockets > 0
                && !full_bag_items.contains(it.id.as_str())
                && !starred_eligible.contains(&it.id.as_str())
            {
                starred_eligible.push(it.id.as_str());
            }
        }
    }

    let pick_best_id = |candidates: &[&str], affix_short: &str| -> Option<String> {
        let mut v: Vec<(&str, f32)> = candidates
            .iter()
            .filter_map(|&id| {
                let score = empirical_item_synergy_score(db, affix_short, id)?;
                Some((id, score))
            })
            .collect();
        if v.is_empty() {
            return None;
        }
        v.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(y.0)));
        // Original tool `NAMED_ITEM_LEAD = 1.25`: only single out one carrier when it clearly leads
        // the runner-up by >= 1.25x; otherwise return None so generic/tied carriers stay AnySocket.
        if v.len() >= 2 && v[0].1 < v[1].1 * 1.25 {
            return None;
        }
        Some(v[0].0.to_string())
    };

    // Global-best 3-tier resolution when the player has starred targets (`starred_targets` non-empty):
    // 1. Score the ENTIRE starred kit globally to pick optimal graduation target `T*`.
    // 2. Map `T*` to current bag: Tier 1 (`T*` in bag) -> Tier 2 (`T*` component in bag) -> Tier 3 (`ReserveForStarred`).
    // Never fall back to a suboptimal/transition bag item when `starred_targets` is non-empty.
    if !ctx.starred_targets.is_empty() {
        let best_legal_target = |pool: &[&str], short: &str, reason: PlacementReason| -> AugmentPlacement {
            let mut v: Vec<(&str, f32)> = pool
                .iter()
                .filter_map(|&id| {
                    let score = empirical_item_synergy_score(db, short, id)?;
                    Some((id, score))
                })
                .collect();
            if v.is_empty() {
                return AugmentPlacement::Unusable(UnusableReason::NoCompatibleTarget);
            }
            v.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(y.0)));
            // Prefer the highest-synergy legal candidate that already has an in-bag Tier-1 (owned)
            // or Tier-2 (open-socket recipe component) carrier; only reserve when none is in bag yet.
            for &(cand_id, _) in &v {
                let p = resolve_target_placement(db, &socket_items, cand_id, reason);
                if matches!(
                    p,
                    AugmentPlacement::BestItem { .. } | AugmentPlacement::BestComponent { .. }
                ) {
                    return p;
                }
            }
            resolve_target_placement(db, &socket_items, v[0].0, reason)
        };
        return match a.short.as_str() {
            "item_extra_charge" => {
                // 1) Passive-CD charge synergy items in starred_eligible -> highest priority (`PassiveCharge`)
                let mut passive: Vec<(&str, f32)> = starred_eligible
                    .iter()
                    .filter_map(|&id| {
                        if !is_passive_charge_synergy_item(id) {
                            return None;
                        }
                        let it = db.item(id)?;
                        Some((id, 100_000.0 + it.cost as f32))
                    })
                    .collect();
                if !passive.is_empty() {
                    passive.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(y.0)));
                    return resolve_target_placement(
                        db,
                        &socket_items,
                        passive[0].0,
                        PlacementReason::PassiveCharge,
                    );
                }
                // 2) Passive-CD charge synergy item already owned in bag with an open socket
                let mut passive_owned: Vec<(&str, f32)> = socket_items
                    .iter()
                    .filter_map(|&id| {
                        if !is_passive_charge_synergy_item(id) {
                            return None;
                        }
                        let it = db.item(id)?;
                        Some((id, 100_000.0 + it.cost as f32))
                    })
                    .collect();
                if !passive_owned.is_empty() {
                    passive_owned.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(y.0)));
                    return AugmentPlacement::BestItem {
                        item_id: passive_owned[0].0.to_string(),
                        reason: PlacementReason::PassiveCharge,
                    };
                }
                // 3) No passive-CD carrier: if an already-obtained free `item_extra_charge` must be
                //    socketed and the bag holds a disposable non-core active transition item, route it
                //    there first so it never consumes a scarce permanent core socket (e.g. Wind Waker)
                //    reserved for +5%..+9% core augments.
                let starred_ids: std::collections::HashSet<&str> =
                    ctx.starred_targets.iter().map(|s| s.as_str()).collect();
                let mut starred_comp_ids: std::collections::HashSet<String> =
                    std::collections::HashSet::new();
                for tid in ctx.starred_targets {
                    collect_recipe_components(db, tid, &mut starred_comp_ids);
                }
                if let Some((disp_id, _)) = socket_items
                    .iter()
                    .filter(|&&id| !starred_ids.contains(id) && !starred_comp_ids.contains(id))
                    .filter_map(|&id| {
                        let it = db.item(id)?;
                        it.is_legal_for_affix("item_extra_charge")
                            .then_some((id, it.cost))
                    })
                    .min_by(|x, y| x.1.cmp(&y.1).then_with(|| x.0.cmp(y.0)))
                {
                    return AugmentPlacement::BestItem {
                        item_id: disp_id.to_string(),
                        reason: PlacementReason::ExtraCharge,
                    };
                }
                best_legal_target(
                    &starred_eligible,
                    "item_extra_charge",
                    PlacementReason::ExtraCharge,
                )
            }
            "item_active_bonus" => {
                best_legal_target(
                    &starred_eligible,
                    "item_active_bonus",
                    PlacementReason::ActiveBonus,
                )
            }
            "item_stat_bonus" => {
                // Evaluate ALL eligible starred hosts + owned finished hosts by deterministic
                // stat/passive budget so `物品基础属性 +50%` never falls back to `[×]` or cheap boots.
                let mut pool: Vec<&str> = starred_eligible.clone();
                for &owned_id in &socket_items {
                    if !pool.contains(&owned_id) {
                        if let Some(it) = db.item(owned_id) {
                            if !it.is_boots && it.cost >= 2200 {
                                pool.push(owned_id);
                            }
                        }
                    }
                }
                let role = db.archetype_role(ctx.hero_npc, ctx.archetype_id);
                let mut scored: Vec<(&str, f32, bool)> = pool
                    .iter()
                    .filter_map(|&id| {
                        let s = stat_bonus_host_score(db, id, role)?;
                        let is_owned = socket_items.contains(&id);
                        Some((id, s, is_owned))
                    })
                    .collect();
                if scored.is_empty() {
                    // Fallback to best available open-socket item in bag
                    let mut owned_scored: Vec<(&str, f32)> = socket_items
                        .iter()
                        .filter_map(|&id| Some((id, stat_bonus_host_score(db, id, role)?)))
                        .collect();
                    owned_scored.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(y.0)));
                    if let Some((best_id, _)) = owned_scored.first() {
                        return AugmentPlacement::BestItem {
                            item_id: (*best_id).to_string(),
                            reason: PlacementReason::StatBonus,
                        };
                    }
                    return AugmentPlacement::Unusable(UnusableReason::NoCompatibleTarget);
                }
                scored.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| y.2.cmp(&x.2)).then_with(|| x.0.cmp(y.0)));
                // If an owned finished host (e.g. Satanic or Ballista already in bag) has an open socket,
                // socket the highest-scoring owned finished host directly for immediate combat stats!
                if let Some((owned_top, _, _)) = scored
                    .iter()
                    .find(|&&(id, _, is_owned)| {
                        is_owned && db.item(id).is_some_and(|it| !it.is_boots && it.cost >= 2200)
                    })
                {
                    return AugmentPlacement::BestItem {
                        item_id: (*owned_top).to_string(),
                        reason: PlacementReason::StatBonus,
                    };
                }
                resolve_target_placement(db, &socket_items, scored[0].0, PlacementReason::StatBonus)
            }
            "support_adjacent" | "support_all" => {
                if let Some(best_owned) = pick_best_support_owned(db, ctx) {
                    return AugmentPlacement::BestItem {
                        item_id: best_owned,
                        reason: PlacementReason::AmplifyExisting,
                    };
                }
                let best = starred_eligible
                    .iter()
                    .filter_map(|&id| {
                        let it = db.item(id)?;
                        Some((id, it.sockets, it.cost))
                    })
                    .max_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.cmp(&b.2)).then_with(|| b.0.cmp(a.0)));
                if let Some((best_id, _, _)) = best {
                    resolve_target_placement(
                        db,
                        &socket_items,
                        best_id,
                        PlacementReason::MostSockets,
                    )
                } else {
                    AugmentPlacement::Unusable(UnusableReason::NoCompatibleTarget)
                }
            }
            other => {
                if !db.augment_item_synergies(other).is_empty() {
                    if let Some(best_id) = pick_best_id(&starred_eligible, other) {
                        return resolve_target_placement(
                            db,
                            &socket_items,
                            &best_id,
                            PlacementReason::Synergy,
                        );
                    }
                    return AugmentPlacement::Unusable(UnusableReason::NoCompatibleTarget);
                }
                if socket_items.is_empty() {
                    if ctx.round <= 4 && ctx.bag.iter().all(|b| db.item(b).is_none_or(|i| i.sockets == 0)) {
                        return AugmentPlacement::AnySocket;
                    }
                    return AugmentPlacement::Unusable(UnusableReason::NoEmptySocket);
                }
                AugmentPlacement::AnySocket
            }
        };
    }

    // Fallback when `starred_targets` is empty (player hasn't starred any kit yet):
    // score owned `socket_items` directly (retaining cheap transition boots `< 2400g` guard).
    match a.short.as_str() {
        "item_extra_charge" => {
            let mut passive_owned: Vec<(&str, f32)> = socket_items
                .iter()
                .filter_map(|&id| {
                    if !is_passive_charge_synergy_item(id) {
                        return None;
                    }
                    let it = db.item(id)?;
                    Some((id, 100_000.0 + it.cost as f32))
                })
                .collect();
            if !passive_owned.is_empty() {
                passive_owned.sort_by(|x, y| y.1.total_cmp(&x.1));
                let (best_id, _) = passive_owned[0];
                return AugmentPlacement::BestItem {
                    item_id: best_id.to_string(),
                    reason: PlacementReason::PassiveCharge,
                };
            }
            if let Some(best_id) = pick_best_id(&socket_items, "item_extra_charge") {
                return AugmentPlacement::BestItem {
                    item_id: best_id.to_string(),
                    reason: PlacementReason::ExtraCharge,
                };
            }
            AugmentPlacement::Unusable(UnusableReason::NoCompatibleTarget)
        }
        "item_active_bonus" => {
            if let Some(best_id) = pick_best_id(&socket_items, "item_active_bonus") {
                AugmentPlacement::BestItem {
                    item_id: best_id.to_string(),
                    reason: PlacementReason::ActiveBonus,
                }
            } else {
                AugmentPlacement::Unusable(UnusableReason::NoCompatibleTarget)
            }
        }
        "item_stat_bonus" => {
            // 0-star mode: deterministically rank ALL owned open-socket items by real panel stat/passive
            // budget (e.g. Satanic >> Mithril Hammer > Ogre Axe > Power Treads > Blight Stone),
            // never rejecting valid hosts via a rigid 1.25x tie-to-Unusable cliff.
            let role = db.archetype_role(ctx.hero_npc, ctx.archetype_id);
            let mut scored: Vec<(&str, f32)> = socket_items
                .iter()
                .filter_map(|&id| Some((id, stat_bonus_host_score(db, id, role)?)))
                .collect();
            scored.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(y.0)));
            if let Some((best_id, _)) = scored.first() {
                AugmentPlacement::BestItem {
                    item_id: (*best_id).to_string(),
                    reason: PlacementReason::StatBonus,
                }
            } else {
                AugmentPlacement::Unusable(UnusableReason::NoCompatibleTarget)
            }
        }
        "support_adjacent" | "support_all" => {
            if let Some(best_owned) = pick_best_support_owned(db, ctx) {
                return AugmentPlacement::BestItem {
                    item_id: best_owned,
                    reason: PlacementReason::AmplifyExisting,
                };
            }
            let best = socket_items
                .iter()
                .filter_map(|&id| {
                    let it = db.item(id)?;
                    if it.is_boots && it.cost < 2400 {
                        return None;
                    }
                    Some((id, it.sockets, it.cost))
                })
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.cmp(&b.2)));
            if let Some((best_id, _, _)) = best {
                AugmentPlacement::BestItem {
                    item_id: best_id.to_string(),
                    reason: PlacementReason::MostSockets,
                }
            } else {
                AugmentPlacement::Unusable(UnusableReason::NoCompatibleTarget)
            }
        }
        other => {
            if !db.augment_item_synergies(other).is_empty() {
                if let Some(best_id) = pick_best_id(&socket_items, other) {
                    return AugmentPlacement::BestItem {
                        item_id: best_id.to_string(),
                        reason: PlacementReason::Synergy,
                    };
                }
                return AugmentPlacement::Unusable(UnusableReason::NoCompatibleTarget);
            }
            if socket_items.is_empty() {
                if ctx.round <= 4 && ctx.bag.iter().all(|b| db.item(b).is_none_or(|i| i.sockets == 0)) {
                    return AugmentPlacement::AnySocket;
                }
                return AugmentPlacement::Unusable(UnusableReason::NoEmptySocket);
            }
            AugmentPlacement::AnySocket
        }
    }
}

/// Score a standalone augment offer (right side of shop) or an augment attached to a shop part card.
/// - `is_target_part`: true when the part itself is already a needed component of the player's target build.
/// - `price`: actual shop price (for a part card, the full part+augment price; for standalone offer, the offer price).
#[allow(clippy::too_many_arguments)]
pub fn evaluate_augment(
    db: &MidwayDb,
    ctx: &AugmentCtx<'_>,
    affix_id: &str,
    tier: u8,
    has_penalty: bool,
    price: i32,
    is_part_attachment: bool,
    is_target_part: bool,
) -> AugmentEval {
    let affix = db.affix(affix_id);
    let short = affix
        .map(|a| a.short.as_str())
        .unwrap_or_else(|| affix_id.trim_start_matches("item_dark_carnival_affix_"));
    let t_idx = (tier as usize).min(4);
    let profile = db.classify_arch_skills(ctx.hero_npc, ctx.archetype_id);
    let actual_premium = if is_part_attachment {
        ITEM_AFFIX_GOLD_COST[t_idx]
    } else {
        price.max(250)
    };
    let gold_value = evaluate_augment_gold_value(
        db,
        ctx,
        &profile,
        affix_id,
        tier,
        has_penalty,
        actual_premium,
    );

    let is_starred = is_augment_starred(db, affix_id, ctx.starred_augments);

    let placement = evaluate_placement(db, ctx, affix_id);
    if matches!(placement, AugmentPlacement::Unusable(_)) {
        return AugmentEval {
            affix_id: affix_id.to_string(),
            tier,
            has_penalty,
            points: -9.0,
            pts_per_1000g: -9.0,
            is_high_value: false,
            is_passive_charge_synergy: false,
            is_starred,
            placement,
            gold_value,
        };
    }

    let is_passive_charge_synergy = short == "item_extra_charge"
        && placement
            .target_item_id()
            .is_some_and(is_passive_charge_synergy_item);

    // Note: `augment_item_synergy` (`P(item | aug)` placement share) is strictly a socket
    // tie-breaker among legal carriers for an already-held augment — NEVER a win-rate bonus
    // (`item_synergy_bonus` abolished so conditional placement frequency cannot inflate EV).
    let arch_aug_pts = db.arch_aug_utility(ctx.hero_npc, ctx.archetype_id, short);
    let effective_arch_pts = if is_passive_charge_synergy {
        arch_aug_pts.max(0.0)
    } else {
        arch_aug_pts
    };
    // Snowball contribution in win-point equivalents (`500g ≈ 1% WR`)
    let snowball_pts = gold_value.snowball_gold / 500.0;
    let points = AUGMENT_BASE_POINTS
        + effective_arch_pts
        + TIER_POINTS[t_idx]
        + snowball_pts
        + if has_penalty { ELDRITCH_SOCKET_OPPORTUNITY_PTS } else { 0.0 }
        + if is_passive_charge_synergy { 4.5 } else { 0.0 };

    // For a target part you already want to buy, the marginal cost of the augment is only ITEM_AFFIX_GOLD_COST[tier]!
    let eff_price = if is_part_attachment && is_target_part {
        ITEM_AFFIX_GOLD_COST[t_idx].max(250)
    } else {
        price.max(250)
    };
    let pts_per_1000g = 1000.0 * points / eff_price as f32;
    let bar = if ctx.round >= 13 {
        GOLD_BAR_LATE
    } else {
        GOLD_BAR_NORMAL
    };

    let is_high_value = if is_passive_charge_synergy {
        true
    } else if short == "item_extra_charge" {
        // Without a passive-CD charge synergy carrier (only ordinary active items such as Wind Waker /
        // Cyclone / Phase Boots / Pipe), strictly gate on pure `arch_aug_win_deltas` economic EV.
        gold_value.direct_gold > 0.0 && gold_value.total_gold > eff_price as f32
    } else if is_part_attachment {
        if arch_aug_pts <= 0.0 {
            false
        } else if tier >= 3 {
            if is_target_part {
                points >= 1.8 && pts_per_1000g >= bar
            } else {
                points >= 2.2 && pts_per_1000g >= bar
            }
        } else if is_target_part {
            arch_aug_pts >= 4.0 && pts_per_1000g >= 5.0
        } else {
            arch_aug_pts >= 4.0 && pts_per_1000g >= 4.0
        }
    } else {
        // Standalone right-column scroll: also respects 2.0x ROI / gold-value gate
        points > 0.0 && pts_per_1000g >= bar
    };

    AugmentEval {
        affix_id: affix_id.to_string(),
        tier,
        has_penalty,
        points,
        pts_per_1000g,
        is_high_value,
        is_passive_charge_synergy,
        is_starred,
        placement,
        gold_value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real_db() -> MidwayDb {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse")
    }

    #[test]
    fn item_extra_charge_targets_passive_cd_echo_sabre_and_ballista_without_active_items() {
        let db = real_db();

        // 1. Bag has ONLY Echo Sabre (passive CD, no active item!)
        let bag_echo = vec!["item_echo_sabre".to_string()];
        let ctx_echo = AugmentCtx {
            hero_npc: "npc_dota_hero_legion_commander",
            archetype_id: "",
            round: 8,
            bag: &bag_echo,
            starred_targets: &[],
            starred_augments: &[],
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            slot_filled_counts: None,
            owned_skill_stacks: &[],
        };
        let eval_echo = evaluate_augment(
            &db,
            &ctx_echo,
            "item_extra_charge",
            4,
            false,
            1800,
            false,
            false,
        );
        assert!(eval_echo.is_high_value, "Echo Sabre + item_extra_charge must be high value");
        assert!(eval_echo.points > 6.5, "expected boosted points, got {}", eval_echo.points);
        assert!(
            matches!(
                &eval_echo.placement,
                AugmentPlacement::BestItem { item_id, reason }
                    if item_id == "item_echo_sabre" && *reason == PlacementReason::PassiveCharge
            ),
            "expected BestItem(item_echo_sabre, PassiveCharge), got {:?}",
            eval_echo.placement
        );
        assert!(eval_echo.is_passive_charge_synergy);

        // 2. Bag has ONLY Ballista (passive CD, no active item!)
        let bag_ballista = vec!["item_dc_ballista".to_string()];
        let ctx_ballista = AugmentCtx {
            hero_npc: "npc_dota_hero_sniper",
            archetype_id: "",
            round: 10,
            bag: &bag_ballista,
            starred_targets: &[],
            starred_augments: &[],
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            slot_filled_counts: None,
            owned_skill_stacks: &[],
        };
        let eval_ballista = evaluate_augment(
            &db,
            &ctx_ballista,
            "item_extra_charge",
            4,
            false,
            1800,
            true,
            false,
        );
        assert!(eval_ballista.is_high_value, "Ballista + item_extra_charge must be high value");
        assert!(
            matches!(
                &eval_ballista.placement,
                AugmentPlacement::BestItem { item_id, .. } if item_id == "item_dc_ballista"
            ),
            "expected BestItem(item_dc_ballista), got {:?}",
            eval_ballista.placement
        );

        // 3. Legality check: Echo Sabre & Ballista are legal for item_extra_charge, NEVER item_active_bonus
        assert!(db.item("item_echo_sabre").unwrap().is_legal_for_affix("item_extra_charge"));
        assert!(!db.item("item_echo_sabre").unwrap().is_legal_for_affix("item_active_bonus"));
        assert!(db.item("item_dc_ballista").unwrap().is_legal_for_affix("item_extra_charge"));
        assert!(!db.item("item_dc_ballista").unwrap().is_legal_for_affix("item_active_bonus"));
    }

    #[test]
    fn v035_part_attachment_t1_t2_allows_core_archetype_augs_and_filters_low_value() {
        let db = real_db();
        let hero = "npc_dota_hero_shredder";
        let arch = "shredder_shredder_chakram_damage";
        let bag = vec!["item_kaya_and_sange".to_string()];
        let starred: Vec<String> = db
            .arch_kits(hero, arch)
            .first()
            .map(|k| k.items.to_vec())
            .unwrap_or_default();
        let ctx = AugmentCtx {
            hero_npc: hero,
            archetype_id: arch,
            round: 10,
            bag: &bag,
            starred_targets: &starred,
            ..Default::default()
        };

        // Core high-share Chakram augments at T1/T2 on target and affordable non-target parts must highlight
        for short in ["shredder_chakram_damage", "shredder_chakram_radius"] {
            for tier in [1u8, 2u8] {
                let tgt = evaluate_augment(&db, &ctx, short, tier, false, 1000 + AUG_PREMIUM[tier as usize], true, true);
                assert!(tgt.is_high_value, "{short} T{tier} on target part must be high value (pts={}, rate={})", tgt.points, tgt.pts_per_1000g);
                let non = evaluate_augment(&db, &ctx, short, tier, false, 1000 + AUG_PREMIUM[tier as usize], true, false);
                assert!(non.is_high_value, "{short} T{tier} on 1000g non-target part must be high value (pts={}, rate={})", non.points, non.pts_per_1000g);
            }
        }

        // Low-value / off-archetype T1/T2 part attachments must remain filtered out
        let low = evaluate_augment(
            &db,
            &ctx,
            "shredder_timber_chain_AbilityCooldown_AbilityManaCost",
            1,
            false,
            1250,
            true,
            false,
        );
        assert!(!low.is_high_value, "Low-value T1 timber_chain on non-target part must stay filtered: {low:?}");

        // Eldritch penalty applies only mild 1-socket opportunity cost (no blanket block)
        let clean = evaluate_augment(&db, &ctx, "shredder_chakram_damage", 2, false, 1500, true, true);
        let cursed = evaluate_augment(&db, &ctx, "shredder_chakram_damage", 2, true, 1500, true, true);
        assert!(
            cursed.points < clean.points && (clean.points - cursed.points) <= 0.3,
            "Eldritch curse must only apply mild socket opportunity cost: clean={} cursed={}",
            clean.points,
            cursed.points
        );
    }

    #[test]
    fn v035_full_sockets_round5_plus_non_item_aug_reserves_for_starred() {
        let db = real_db();
        let hero = "npc_dota_hero_shredder";
        let arch = "shredder_shredder_chakram_damage";
        let bag = vec!["item_kaya_and_sange".to_string()];
        let kns_sockets = db.item("item_kaya_and_sange").map(|i| i.sockets).unwrap_or(2);
        let used = vec![("item_kaya_and_sange".to_string(), kns_sockets)];
        let starred: Vec<String> = db
            .arch_kits(hero, arch)
            .first()
            .map(|k| k.items.to_vec())
            .unwrap_or_default();
        let ctx = AugmentCtx {
            hero_npc: hero,
            archetype_id: arch,
            round: 10,
            bag: &bag,
            starred_targets: &starred,
            used_sockets: &used,
            ..Default::default()
        };

        let placement = evaluate_placement(&db, &ctx, "shredder_chakram_damage");
        assert!(
            matches!(
                placement,
                AugmentPlacement::ReserveForStarred { ref item_id, reason }
                    if item_id != "item_kaya_and_sange" && reason == PlacementReason::ReserveMajor
            ),
            "Expected ReserveForStarred for an unowned starred item when bag sockets are full at R10, got {placement:?}"
        );

        // Without starred targets, full sockets at R10 still returns Unusable
        let ctx_no_stars = AugmentCtx { starred_targets: &[], ..ctx };
        assert!(
            matches!(evaluate_placement(&db, &ctx_no_stars, "shredder_chakram_damage"), AugmentPlacement::Unusable(_)),
            "Expected Unusable when sockets are full and no starred targets exist"
        );
    }

    #[test]
    fn v035_all_31_heroes_augment_trigger_rates_stay_selective_and_nonzero() {
        let db = real_db();
        let mut part_tgt_hits = [0usize; 5];
        let mut part_non_hits = [0usize; 5];
        let mut pin_hits = [0usize; 5];
        let mut total_pairs = 0usize;

        for h in &db.raw.heroes {
            for arch in db.hero_build_archetypes(&h.npc) {
                let starred: Vec<String> = arch
                    .kits
                    .first()
                    .map(|k| k.items.to_vec())
                    .unwrap_or_default();
                let bag: Vec<String> = starred.iter().take(2).cloned().collect();
                let ctx = AugmentCtx {
                    hero_npc: &h.npc,
                    archetype_id: &arch.id,
                    round: 10,
                    bag: &bag,
                    starred_targets: &starred,
                    starred_augments: &[],
                    has_shard: true,
                    has_scepter: true,
                    souvenirs: &[],
                    used_sockets: &[],
                    slot_filled_counts: None,
                    owned_skill_stacks: &[],
                };
                for a in db.raw.affixes.iter().filter(|a| {
                    a.pool != "EventNPC"
                        && a.pool != "Eldritch"
                        && a.pool != "Souvenir"
                        && (a.hero.is_empty() || a.hero == h.npc)
                }) {
                    total_pairs += 1;
                    let arch_pts = db.arch_aug_utility(&h.npc, &arch.id, &a.short);
                    for tier in 1..=4usize {
                        let t = tier as u8;
                        let pt = evaluate_augment(&db, &ctx, &a.short, t, false, 1000 + AUG_PREMIUM[tier], true, true);
                        if pt.is_high_value {
                            part_tgt_hits[tier] += 1;
                        }
                        let pn = evaluate_augment(&db, &ctx, &a.short, t, false, 1000 + AUG_PREMIUM[tier], true, false);
                        if pn.is_high_value {
                            part_non_hits[tier] += 1;
                        }
                        let st = evaluate_augment(&db, &ctx, &a.short, t, false, 2 * AUG_PREMIUM[tier], false, false);
                        let is_usable = !matches!(st.placement, AugmentPlacement::Unusable(_));
                        let is_passive_charge = st.placement.is_passive_charge();
                        let worthy_pin = st.is_high_value
                            && is_usable
                            && (is_passive_charge
                                || tier >= 4
                                || (tier >= 3 && arch_pts >= 2.0)
                                || (tier == 2 && arch_pts >= 5.0 && st.pts_per_1000g >= 5.0));
                        if worthy_pin {
                            pin_hits[tier] += 1;
                        }
                    }
                }
            }
        }

        assert!(total_pairs > 1000);
        // Selective: T1/T2 part highlights and T2/T3 pin triggers are non-zero yet well below 50% (no spam)
        for tier in [1usize, 2] {
            let pct_tgt = 100.0 * part_tgt_hits[tier] as f64 / total_pairs as f64;
            let pct_non = 100.0 * part_non_hits[tier] as f64 / total_pairs as f64;
            eprintln!("part T{tier}: target={}/{} ({pct_tgt:.1}%), non_target={}/{} ({pct_non:.1}%)",
                part_tgt_hits[tier], total_pairs, part_non_hits[tier], total_pairs);
            assert!(pct_tgt > 10.0 && pct_tgt < 45.0, "T{tier} target part rate out of healthy band: {pct_tgt:.1}%");
            assert!(pct_non > 5.0 && pct_non < 40.0, "T{tier} non-target part rate out of healthy band: {pct_non:.1}%");
        }
        for (tier, &hits) in pin_hits.iter().enumerate().skip(1) {
            let pct_pin = 100.0 * hits as f64 / total_pairs as f64;
            eprintln!("worthy_pin T{tier}: {hits}/{total_pairs} ({pct_pin:.1}%)");
        }
        assert!(
            pin_hits[1] < pin_hits[2] && pin_hits[2] < pin_hits[3] && pin_hits[3] < pin_hits[4],
            "worthy_pin trigger count must be strictly monotonic across T1 < T2 < T3 < T4: {:?}",
            pin_hits
        );
        assert!(pin_hits[2] > 0 && pin_hits[2] * 100 < total_pairs * 40, "T2 worthy_pin should be selective (<40%)");
        assert!(pin_hits[3] > 0 && pin_hits[3] * 100 < total_pairs * 65, "T3 worthy_pin should be selective (<65%)");
    }

    #[test]
    fn v05_starred_augments_keep_gold_value_truth_and_emit_dual_badge_at_25pct() {
        let db = real_db();
        let hero = "npc_dota_hero_shredder";
        let arch = "shredder_shredder_chakram_damage";

        // Pick two real augments for Shredder separated by >= 25.0% cleared share, plus a pair within < 10.0%.
        let mut hero_augs: Vec<(&str, f32)> = db
            .raw
            .affixes
            .iter()
            .filter(|a| a.hero == hero && a.pool != "Eldritch")
            .map(|a| (a.short.as_str(), db.arch_aug_clear_share(hero, arch, &a.short).unwrap_or(0.0)))
            .collect();
        hero_augs.sort_by(|a, b| b.1.total_cmp(&a.1));
        let (strong_aug, strong_s) = hero_augs[0];
        let (weak_aug, _weak_s) = hero_augs
            .iter()
            .copied()
            .find(|&(_, s)| strong_s - s >= 25.0)
            .expect("shredder must have augments >= 25% cleared share apart");
        let (near_a, near_b) = hero_augs
            .windows(2)
            .find(|w| (w[0].1 - w[1].1).abs() < 9.5)
            .map(|w| (w[0].0, w[1].0))
            .expect("shredder must have two augments within 9.5% cleared share");

        // 1. Starring an augment or `"skill:<id>"` NEVER mutates AugmentGoldValue ground truth
        let bag = vec!["item_kaya_and_sange".to_string()];
        let ctx_plain = AugmentCtx {
            hero_npc: hero,
            archetype_id: arch,
            round: 8,
            bag: &bag,
            ..Default::default()
        };
        let starred_list = vec![weak_aug.to_string(), "skill:shredder_timber_chain".to_string()];
        let ctx_starred = AugmentCtx {
            starred_augments: &starred_list,
            ..ctx_plain.clone()
        };
        let ev_plain = evaluate_augment(&db, &ctx_plain, weak_aug, 3, false, 1200, false, false);
        let ev_starred = evaluate_augment(&db, &ctx_starred, weak_aug, 3, false, 1200, false, false);
        assert_eq!(
            ev_plain.gold_value, ev_starred.gold_value,
            "starred augments must NEVER alter AugmentGoldValue ground truth"
        );
        assert!(!ev_plain.is_starred && ev_starred.is_starred);

        // 2. Pinned extra augments NEVER mutate archetype core_skills (orthogonal dual-track)
        let pure_prof = db.classify_arch_skills(hero, arch);
        assert_eq!(
            ev_plain.points, ev_starred.points,
            "pinned extra augments must NEVER pollute augment evaluation points"
        );
        assert!(
            !pure_prof.core_skills.is_empty(),
            "archetype skill profile comes strictly from real data"
        );

        // 3. DualBadgeDataStronger abolished: unstarred stronger augment returns None
        let verdict_25 = evaluate_starred_augment_comparison(
            &db,
            hero,
            arch,
            strong_aug,
            &[weak_aug.to_string()],
        );
        assert!(
            verdict_25.is_none(),
            "DualBadgeDataStronger abolished: unstarred stronger augment must return None, got {verdict_25:?}"
        );

        // 4. < 10.0% difference preserves starred preference (`KeepStarred`)
        let verdict_near = evaluate_starred_augment_comparison(
            &db,
            hero,
            arch,
            near_a,
            &[near_b.to_string()],
        );
        assert!(
            matches!(verdict_near, Some(StarredAugmentVerdict::KeepStarred { .. })),
            "expected KeepStarred when diff < 10%, got {verdict_near:?}"
        );
    }
}
