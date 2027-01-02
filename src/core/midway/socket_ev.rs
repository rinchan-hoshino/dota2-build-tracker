//! Unified cross-round lifetime gold-EV valuation for 3x3 socket actions (`Apply`, `Upgrade`,
//! `Cleanse`), shop augment valuation (Step 3C), and visitor bag-EV adjustments (`Pogo`, `Doozy`,
//! `Rubick`, `Recycleseus`).

use crate::core::midway::augment::{
    affix_tier_rel_scale, clean_socket_eviction_cost_gold, collect_recipe_components,
    eldritch_curse_gold_cost, find_lowest_clean_socket, is_passive_charge_synergy_item,
    scanned_gear_excess_value_pp, stat_bonus_host_score, support_affix_tier_pct, AugmentCtx,
};
use crate::core::midway::data::MidwayDb;
use crate::core::midway::pregame::{
    affix_marginal_tier_gain, host_remaining_survival_weight, ScannedSocketGear,
};
use crate::core::midway::recipe::resolve_craft_tree;
use crate::core::midway::shop::{expected_round_income, order_unfinished_by_claim_readiness};
use std::collections::{HashMap, HashSet};

/// Extractor scroll price (500g) plus shop search friction (250g).
const EXTRACT_AND_FRICTION_GOLD: f32 = 750.0;

/// Small clean-socket occupancy drag on a permanent item for item-scoped augments.
const PERMANENT_SOCKET_DRAG_GOLD: f32 = 100.0;

/// Stash drag per round of holding an augment in inventory before socketing it.
const STASH_DRAG_PER_ROUND_GOLD: f32 = 35.0;

/// Minimum net EV gain (in gold) required to overwrite an existing clean socket.
pub const MIN_REPLACE_NET_EV_GOLD: f32 = 250.0;

/// Margin by which `HoldFor(H_future)` must beat the best immediate owned/replace action.
pub const HOLD_OVER_OWNED_MARGIN_GOLD: f32 = 100.0;

#[derive(Debug, Clone)]
pub struct TargetWaitInfo {
    pub item_id: String,
    pub rem_cost: i32,
    pub t_wait: f32,
    pub w_now: f32,
    pub w_future: f32,
}

#[derive(Debug, Clone)]
pub struct StarredWaitPlan {
    pub r_rem: f32,
    /// For each slot `0..9`, `Some(target_id)` if that slot's item was exclusively claimed as a
    /// direct or recursive recipe component of unfinished `target_id`.
    pub claimed_component_owner: [Option<String>; 9],
    /// Unfinished starred targets in kit order (`#1 -> #6`) with wait time and time-share weights.
    pub unfinished: Vec<TargetWaitInfo>,
    /// Canonical IDs of all starred targets (owned or unfinished).
    pub starred_set: HashSet<String>,
    /// Canonical IDs of all recursive components of starred targets.
    pub starred_comp_set: HashSet<String>,
}

impl StarredWaitPlan {
    pub fn target_info(&self, item_id: &str) -> Option<&TargetWaitInfo> {
        self.unfinished.iter().find(|t| t.item_id == item_id)
    }
}

/// Recursively claim owned slot indices matching `item_id` (or its recipe ingredients) from
/// `slot_available`. Returns the list of claimed slot indices.
fn claim_slots_for_recipe(
    db: &MidwayDb,
    item_id: &str,
    eff_slots: &[Option<String>; 9],
    slot_available: &mut [bool; 9],
) -> Vec<usize> {
    let Some(it) = db.item(item_id) else {
        return Vec::new();
    };
    if it.recipes.is_empty() {
        return Vec::new();
    }

    fn rec_probe(
        db: &MidwayDb,
        id: &str,
        eff_slots: &[Option<String>; 9],
        avail: &mut [bool; 9],
        claimed: &mut Vec<usize>,
    ) {
        let canon = db.item(id).map(|i| i.id.as_str()).unwrap_or(id);
        // Prefer claiming a slot with an empty socket or backpack slot deterministically
        if let Some(idx) = eff_slots.iter().enumerate().find_map(|(i, s)| {
            if !avail[i] {
                return None;
            }
            let s_id = s.as_deref()?;
            let s_canon = db.item(s_id).map(|x| x.id.as_str()).unwrap_or(s_id);
            (s_canon == canon).then_some(i)
        }) {
            avail[idx] = false;
            claimed.push(idx);
            return;
        }
        if let Some(sub) = db.item(canon) {
            if let Some(r0) = sub.recipes.first() {
                for ing in r0 {
                    rec_probe(db, ing, eff_slots, avail, claimed);
                }
            }
        }
    }

    let mut best_claimed: Vec<usize> = Vec::new();
    for recipe in &it.recipes {
        let mut probe_avail = *slot_available;
        let mut claimed = Vec::new();
        for ing in recipe {
            rec_probe(db, ing, eff_slots, &mut probe_avail, &mut claimed);
        }
        if claimed.len() > best_claimed.len() {
            best_claimed = claimed;
        }
    }
    for &idx in &best_claimed {
        slot_available[idx] = false;
    }
    best_claimed
}

/// Compute unified cross-round remaining horizon, exclusive component ownership across `0..9`
/// inventory/backpack slots, and per-target `(t_wait, w_now, w_future)` weights.
#[allow(clippy::too_many_arguments)]
pub fn estimate_starred_wait_rounds(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    eff_slots: &[Option<String>; 9],
    starred_targets: &[String],
    round: i32,
    current_gold: i32,
    diff: i32,
    shop_factor: f64,
) -> StarredWaitPlan {
    let eff_round = round.clamp(1, 15);
    let r_rem = (15 - eff_round).max(1) as f32;

    let mut starred_set: HashSet<String> = HashSet::new();
    let mut starred_comp_set: HashSet<String> = HashSet::new();
    let mut canonical_targets: Vec<String> = Vec::new();
    for t in starred_targets {
        let canon = db.item(t).map(|i| i.id.clone()).unwrap_or_else(|| t.clone());
        if starred_set.insert(canon.clone()) {
            collect_recipe_components(db, &canon, &mut starred_comp_set);
            canonical_targets.push(canon);
        }
    }

    let mut slot_available = [false; 9];
    let mut canon_slots: [Option<String>; 9] = Default::default();
    let mut bag_vec: Vec<String> = Vec::new();
    for (i, s) in eff_slots.iter().enumerate() {
        if let Some(id) = s.as_deref() {
            let canon = db
                .item(id)
                .map(|it| it.id.clone())
                .unwrap_or_else(|| id.to_string());
            slot_available[i] = true;
            bag_vec.push(canon.clone());
            canon_slots[i] = Some(canon);
        }
    }

    // Separate already-owned finished starred targets (consuming one matching slot each)
    // from unfinished starred targets in original kit order.
    let mut unfinished_raw: Vec<(usize, String)> = Vec::new();
    for (sel_idx, tid) in canonical_targets.iter().enumerate() {
        if let Some(idx) = canon_slots
            .iter()
            .enumerate()
            .find_map(|(i, s)| (slot_available[i] && s.as_deref() == Some(tid.as_str())).then_some(i))
        {
            slot_available[idx] = false;
        } else {
            unfinished_raw.push((sel_idx, tid.clone()));
        }
    }

    // Claim remaining slots as recipe components in claim-readiness order (exact parity with shop.rs).
    let claim_order = order_unfinished_by_claim_readiness(
        db,
        hero_npc,
        arch_id,
        &bag_vec,
        None,
        &unfinished_raw,
    );
    let mut claimed_component_owner: [Option<String>; 9] = Default::default();
    let mut rem_cost_by_target: HashMap<String, i32> = HashMap::new();

    for pos in claim_order {
        let (_, ref tid) = unfinished_raw[pos];
        let rem_bag: Vec<String> = canon_slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| slot_available[i].then_some(s.as_ref()).flatten().cloned())
            .collect();
        let rem_cost = resolve_craft_tree(db, tid, &rem_bag, None)
            .map(|c| c.remaining_gold_needed.max(0))
            .unwrap_or_else(|| db.item(tid).map(|it| it.cost.max(0)).unwrap_or(3000));
        rem_cost_by_target.insert(tid.clone(), rem_cost);

        let claimed_idxs = claim_slots_for_recipe(db, tid, &canon_slots, &mut slot_available);
        for idx in claimed_idxs {
            claimed_component_owner[idx] = Some(tid.clone());
        }
    }

    // Compute cumulative gold wait & (w_now, w_future) in kit order (#1 -> #6).
    let delta_g = expected_round_income(eff_round, diff, shop_factor).max(550) as f32;
    let mut unfinished = Vec::with_capacity(unfinished_raw.len());
    let mut ahead_rem_cost: i32 = 0;

    for (_, tid) in &unfinished_raw {
        let rem_cost = rem_cost_by_target
            .get(tid)
            .copied()
            .unwrap_or_else(|| db.item(tid).map(|it| it.cost.max(0)).unwrap_or(3000));
        let cum_gold = (rem_cost as f32) + 0.65 * (ahead_rem_cost as f32);
        let gold_gap = (cum_gold - (current_gold.max(0) as f32)).max(0.0);
        let t_wait = (gold_gap / delta_g).ceil().max(1.0);
        let w_now = (t_wait / r_rem).clamp(0.0, 1.0);
        let w_future = ((r_rem - t_wait).max(0.0) / r_rem).clamp(0.0, 1.0);
        unfinished.push(TargetWaitInfo {
            item_id: tid.clone(),
            rem_cost,
            t_wait,
            w_now,
            w_future,
        });
        ahead_rem_cost = ahead_rem_cost.saturating_add(rem_cost);
    }

    StarredWaitPlan {
        r_rem,
        claimed_component_owner,
        unfinished,
        starred_set,
        starred_comp_set,
    }
}

/// Build an effective 9-slot array from `ctx.item_slots` (falling back to `ctx.bag[0..9]`).
pub fn effective_slots_from_ctx(ctx: &AugmentCtx<'_>) -> [Option<String>; 9] {
    if let Some(slots) = ctx.item_slots {
        if slots.iter().any(|s| s.is_some()) {
            return slots.clone();
        }
    }
    let mut out: [Option<String>; 9] = Default::default();
    for (i, id) in ctx.bag.iter().take(9).enumerate() {
        out[i] = Some(id.clone());
    }
    out
}

/// Compute `(total_sockets, empty_sockets)` for owned `slot_idx` holding `item_id`.
pub fn slot_socket_counts(
    db: &MidwayDb,
    ctx: &AugmentCtx<'_>,
    slot_idx: usize,
    item_id: &str,
) -> (i32, i32) {
    let base_cap = db.item(item_id).map(|it| it.sockets).unwrap_or(0);
    if let Some(vis) = ctx.slot_visuals {
        let v = vis[slot_idx];
        if v.total() > 0 {
            return ((v.total() as i32).max(base_cap), v.empty as i32);
        }
    }
    if let Some(dg) = ctx.detailed_gears {
        if !dg[slot_idx].is_empty() {
            let max_k = dg[slot_idx]
                .iter()
                .map(|g| g.socket_k as i32 + 1)
                .max()
                .unwrap_or(0);
            let tot = base_cap.max(max_k);
            return (tot, (tot - dg[slot_idx].len() as i32).max(0));
        }
    }
    if let Some(counts) = ctx.slot_filled_counts {
        if let Some((_, filled, empty)) = counts.iter().find(|(id, _, _)| id == item_id) {
            let tot = base_cap.max((*filled as i32) + (*empty as i32));
            return (tot, *empty as i32);
        }
    }
    let used: i32 = ctx
        .used_sockets
        .iter()
        .filter(|(k, _)| k == item_id)
        .map(|(_, c)| *c)
        .sum();
    (base_cap, (base_cap - used).max(0))
}

#[inline]
pub fn stat_bonus_tier_pct(tier: u8) -> f32 {
    match tier {
        1 => 0.25,
        2 => 0.50,
        3 => 0.75,
        _ => 1.00,
    }
}

#[inline]
fn tier_baseline_gold(tier: u8) -> f32 {
    match tier {
        1 => 350.0,
        2 => 650.0,
        3 => 1050.0,
        _ => 1650.0,
    }
}

/// Detect active `support_all` and `support_adjacent` amplifier percentages already socketed on
/// `slot_idx` (`item_id`), used both for amplifying general affixes on placement and for Upgrade EV.
pub fn active_slot_amplifier_pcts(
    db: &MidwayDb,
    ctx: &AugmentCtx<'_>,
    slot_idx: usize,
    item_id: &str,
) -> (f32, Vec<(u8, f32)>) {
    let mut all_pct = 0.0f32;
    let mut adj_sockets: Vec<(u8, f32)> = Vec::new();
    let canon = db.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);

    if let Some(dg) = ctx.detailed_gears {
        let sup_all_iid = db
            .aug_icon_id("item_dark_carnival_affix_support_all", "")
            .or_else(|| db.aug_icon_id("support_all", ""));
        let sup_adj_iid = db
            .aug_icon_id("item_dark_carnival_affix_support_adjacent", "")
            .or_else(|| db.aug_icon_id("support_adjacent", ""));
        for g in &dg[slot_idx] {
            if g.is_pure_eldritch || g.tier == 0 {
                continue;
            }
            if sup_all_iid.is_some() && g.matched_icon_id == sup_all_iid {
                all_pct += support_affix_tier_pct("support_all", g.tier.max(2));
            } else if sup_adj_iid.is_some() && g.matched_icon_id == sup_adj_iid {
                adj_sockets.push((g.socket_k, support_affix_tier_pct("support_adjacent", g.tier)));
            }
        }
    }
    if all_pct == 0.0 && adj_sockets.is_empty() {
        for aug in ctx.owned_augs {
            let on_match = aug
                .on
                .as_deref()
                .map(|o| db.item(o).map(|i| i.id.as_str()).unwrap_or(o))
                == Some(canon);
            if !on_match {
                continue;
            }
            let short = db
                .affix(&aug.id)
                .map(|a| a.short.as_str())
                .unwrap_or_else(|| aug.id.trim_start_matches("item_dark_carnival_affix_"));
            if short == "support_all" {
                all_pct += support_affix_tier_pct("support_all", (aug.tier as u8).max(2));
            }
        }
    }
    (all_pct, adj_sockets)
}

/// Evaluate gross host gold value `V_host_gross_gold(host_item_id, owned_slot_opt)` and optional
/// best exact circular socket `k` (for `support_adjacent`).
pub fn host_gross_gold(
    db: &MidwayDb,
    ctx: &AugmentCtx<'_>,
    affix_id: &str,
    tier: u8,
    host_item_id: &str,
    owned_slot_opt: Option<usize>,
) -> Option<(f32, Option<u8>)> {
    let it = db.item(host_item_id)?;
    if it.sockets <= 0 {
        return None;
    }
    let aff = db.affix(affix_id);
    let short = aff
        .map(|a| a.short.as_str())
        .unwrap_or_else(|| affix_id.trim_start_matches("item_dark_carnival_affix_"));
    let pool = aff.map(|a| a.pool.as_str()).unwrap_or("");
    let eff_tier = tier.clamp(1, 4);

    if pool == "Item" && !it.is_legal_for_affix(short) {
        return None;
    }

    match short {
        "item_stat_bonus" => {
            let role = db.effective_stat_bonus_role(ctx.hero_npc, ctx.archetype_id);
            let host_score = stat_bonus_host_score(db, &it.id, role)?;
            Some((host_score * stat_bonus_tier_pct(eff_tier), None))
        }
        "support_all" => {
            // In affixes.json, support_all tiers are 0 / 15 / 25 / 35 (T1 is non-existent -> clamp >= 2).
            let amp_pct = support_affix_tier_pct("support_all", eff_tier.max(2));
            if amp_pct <= 0.0 || it.sockets < 2 {
                return None;
            }
            let exp_core_gold =
                db.arch_expected_core_excess_lift(ctx.hero_npc, ctx.archetype_id).max(0.5) * 500.0;
            let rounds_left = (15 - ctx.round).clamp(0, 14) as f32;

            if let Some(slot_idx) = owned_slot_opt {
                let (total_s, empty_n) = slot_socket_counts(db, ctx, slot_idx, &it.id);
                if total_s < 2 {
                    return None;
                }
                let imm_gold: f32 = if let Some(dg) = ctx.detailed_gears {
                    dg[slot_idx]
                        .iter()
                        .map(|g| {
                            scanned_gear_excess_value_pp(
                                db,
                                ctx.hero_npc,
                                ctx.archetype_id,
                                ctx.has_shard,
                                ctx.has_scepter,
                                ctx.souvenirs,
                                &it.id,
                                g,
                                ctx.owned_augs,
                            ) * 500.0
                        })
                        .sum()
                } else {
                    let mut tracked_cnt = 0i32;
                    let mut sum_g = 0.0f32;
                    for aug in ctx.owned_augs {
                        if crate::core::midway::data::is_eldritch_curse_affix_id(&aug.id) {
                            continue;
                        }
                        if aug
                            .on
                            .as_deref()
                            .map(|o| db.item(o).map(|i| i.id.as_str()).unwrap_or(o))
                            == Some(it.id.as_str())
                        {
                            let s = db
                                .affix(&aug.id)
                                .map(|a| a.short.as_str())
                                .unwrap_or_else(|| {
                                    aug.id.trim_start_matches("item_dark_carnival_affix_")
                                });
                            if !matches!(s, "support_all" | "support_adjacent") {
                                tracked_cnt += 1;
                                sum_g += db
                                    .arch_aug_excess_utility(ctx.hero_npc, ctx.archetype_id, s)
                                    .max(0.0)
                                    * affix_tier_rel_scale(&aug.id, aug.tier as u8)
                                    * 500.0;
                            }
                        }
                    }
                    let filled_n = (total_s - empty_n).max(0);
                    if filled_n > tracked_cnt {
                        sum_g += (filled_n - tracked_cnt) as f32 * exp_core_gold * 0.45;
                    }
                    sum_g
                };
                let empty_after = (empty_n - 1).max(0) as f32;
                let exp_fills = empty_after.min(rounds_left * 0.35);
                let cap_scale = if total_s <= 2 {
                    0.0
                } else {
                    ((total_s - 1) as f32 / 4.0).clamp(0.0, 1.0)
                };
                let fut_gold = exp_fills * exp_core_gold * cap_scale;
                Some((amp_pct * (imm_gold + fut_gold), None))
            } else {
                // Unowned future host H_future: expected carrier value capped by remaining-round fills.
                let exp_fills = ((it.sockets - 1).min(5) as f32).min(rounds_left * 0.35);
                let cap_scale = if it.sockets <= 2 {
                    0.0
                } else {
                    ((it.sockets - 1) as f32 / 4.0).clamp(0.0, 1.0)
                };
                let val = exp_fills * exp_core_gold * amp_pct * cap_scale * 0.70;
                Some((val, None))
            }
        }
        "support_adjacent" => {
            let amp_pct = support_affix_tier_pct("support_adjacent", eff_tier);
            if amp_pct <= 0.0 || it.sockets < 2 {
                return None;
            }
            let exp_core_gold =
                db.arch_expected_core_excess_lift(ctx.hero_npc, ctx.archetype_id).max(0.5) * 500.0;
            let rounds_left = (15 - ctx.round).clamp(0, 14) as f32;

            if let Some(slot_idx) = owned_slot_opt {
                let (total_s, empty_n) = slot_socket_counts(db, ctx, slot_idx, &it.id);
                if total_s < 2 {
                    return None;
                }
                if let Some(dg) = ctx.detailed_gears {
                    let gears = &dg[slot_idx];
                    let occupied: HashMap<u8, f32> = gears
                        .iter()
                        .map(|g| {
                            (
                                g.socket_k,
                                scanned_gear_excess_value_pp(
                                    db,
                                    ctx.hero_npc,
                                    ctx.archetype_id,
                                    ctx.has_shard,
                                    ctx.has_scepter,
                                    ctx.souvenirs,
                                    &it.id,
                                    g,
                                    ctx.owned_augs,
                                ) * 500.0,
                            )
                        })
                        .collect();
                    let fut_fill_prob = (rounds_left * 0.18).clamp(0.0, 0.85);
                    let mut best_k: Option<u8> = None;
                    let mut best_val = -1.0f32;
                    for k in 0..(total_s as u8) {
                        if occupied.contains_key(&k) {
                            continue;
                        }
                        let mut nbr_val = 0.0f32;
                        if k > 0 {
                            let left = k - 1;
                            nbr_val += occupied
                                .get(&left)
                                .copied()
                                .unwrap_or(exp_core_gold * fut_fill_prob);
                        }
                        if (k as i32) + 1 < total_s {
                            let right = k + 1;
                            nbr_val += occupied
                                .get(&right)
                                .copied()
                                .unwrap_or(exp_core_gold * fut_fill_prob);
                        }
                        let v = amp_pct * nbr_val;
                        if v > best_val {
                            best_val = v;
                            best_k = Some(k);
                        }
                    }
                    if let Some(k) = best_k {
                        return Some((best_val.max(0.0), Some(k)));
                    }
                }
                let neighbors = if total_s >= 3 { 2.0 } else { 1.0 };
                let filled_ratio = ((total_s - empty_n).max(0) as f32 / total_s as f32).clamp(0.2, 1.0);
                let val = amp_pct * neighbors * exp_core_gold * (0.5 + 0.5 * filled_ratio);
                Some((val, None))
            } else {
                let neighbors = if it.sockets >= 3 { 2.0 } else { 1.0 };
                let val = amp_pct * neighbors * exp_core_gold * 0.85;
                Some((val, None))
            }
        }
        "item_active_bonus" => {
            if it.is_boots && it.cost < 2400 {
                return Some((120.0, None));
            }
            if it.cost < 1500 {
                return Some((150.0, None));
            }
            let emp_share = db
                .augment_item_synergy("item_active_bonus", &it.id)
                .filter(|s| s.sample_n >= 5)
                .map(|s| s.pick_pct / 100.0)
                .unwrap_or(0.0);
            let t_rel = affix_tier_rel_scale(affix_id, eff_tier);
            let base = (it.cost as f32 * 0.35) * (1.0 + (emp_share * 3.0).clamp(0.0, 1.2));
            Some((base * t_rel, None))
        }
        "item_extra_charge" => {
            if is_passive_charge_synergy_item(&it.id) {
                return Some((it.cost as f32 * 0.55 + 1400.0, None));
            }
            if !it.is_legal_for_affix("item_extra_charge") {
                return None;
            }
            let excess =
                db.arch_aug_excess_utility(ctx.hero_npc, ctx.archetype_id, "item_extra_charge");
            if excess <= 0.0 {
                return Some((0.0, None));
            }
            if it.is_boots && it.cost < 2400 {
                return Some(((excess * 150.0).min(150.0), None));
            }
            let emp_share = db
                .augment_item_synergy("item_extra_charge", &it.id)
                .filter(|s| s.sample_n >= 5)
                .map(|s| s.pick_pct / 100.0)
                .unwrap_or(0.0);
            let t_rel = affix_tier_rel_scale(affix_id, eff_tier);
            let base = (excess * 500.0 * t_rel) * (1.0 + (emp_share * 1.5).clamp(0.0, 0.75));
            Some((base, None))
        }
        _ => {
            let excess = db.arch_aug_excess_utility(ctx.hero_npc, ctx.archetype_id, short);
            let t_rel = affix_tier_rel_scale(affix_id, eff_tier);
            let raw_v = excess * 500.0 * t_rel;
            let base_v = if pool == "EventNPC" || tier >= 5 {
                // Voluntary EventNPC / Ancient general hero trade augment: slots eagerly into
                // empty permanent core sockets or claimed kit components, and in a full-socket bag
                // can replace a weak T1 (500g) green socket without evicting T3 (1,900g) or T4 (3,500g).
                1550.0
            } else if raw_v > 0.0 {
                raw_v.max(tier_baseline_gold(eff_tier) * 0.75)
            } else if excess.abs() < 1e-4 {
                // Unknown / neutral affix: small tier baseline so positive sockets still fill cleanly
                tier_baseline_gold(eff_tier) * 0.60
            } else {
                0.0
            };
            let local_amp = if let Some(slot_idx) = owned_slot_opt {
                let (all_pct, adj) = active_slot_amplifier_pcts(db, ctx, slot_idx, &it.id);
                let max_adj = adj.iter().map(|(_, p)| *p).fold(0.0f32, f32::max);
                all_pct + max_adj * 0.5
            } else {
                0.0
            };
            Some((base_v * (1.0 + local_amp), None))
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SocketActionKind {
    ApplyComponent {
        slot_idx: usize,
        item_id: String,
        target_item_id: String,
        target_socket_k: Option<u8>,
    },
    ApplyEmpty {
        slot_idx: usize,
        item_id: String,
        target_socket_k: Option<u8>,
        is_permanent: bool,
    },
    ReplaceSocket {
        slot_idx: usize,
        socket_k: u8,
        item_id: String,
        evicted_tier: u8,
    },
    HoldFor {
        item_id: String,
    },
}

#[derive(Debug, Clone)]
pub struct SocketActionEval {
    pub kind: SocketActionKind,
    pub net_ev_gold: f32,
    pub gross_host_gold: f32,
}

/// Compare all 4 orthogonal socket actions (`ApplyComponent`, `ApplyEmpty`, `ReplaceSocket`,
/// `HoldFor`) on a single `net_ev_gold` scale.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_best_socket_action(
    db: &MidwayDb,
    ctx: &AugmentCtx<'_>,
    affix_id: &str,
    tier: u8,
    current_gold: i32,
    diff: i32,
    shop_factor: f64,
) -> Option<SocketActionEval> {
    let aff = db.affix(affix_id);
    let short = aff
        .map(|a| a.short.as_str())
        .unwrap_or_else(|| affix_id.trim_start_matches("item_dark_carnival_affix_"));
    let is_item_pool = aff.is_some_and(|a| a.pool == "Item");
    let eff_slots = effective_slots_from_ctx(ctx);
    let no_starred_targets = ctx.starred_targets.is_empty();

    let plan = estimate_starred_wait_rounds(
        db,
        ctx.hero_npc,
        ctx.archetype_id,
        &eff_slots,
        ctx.starred_targets,
        ctx.round,
        current_gold,
        diff,
        shop_factor,
    );

    // Precompute future legal starred hosts and their gross gold values.
    let future_hosts: Vec<(&TargetWaitInfo, f32)> = plan
        .unfinished
        .iter()
        .filter_map(|info| {
            let (v_fut, _) = host_gross_gold(db, ctx, affix_id, tier, &info.item_id, None)?;
            Some((info, v_fut))
        })
        .collect();

    // Action 3: HoldFor(H_future)
    let mut best_hold: Option<SocketActionEval> = None;
    if !no_starred_targets {
        for &(info, v_fut) in &future_hosts {
            let net_ev = v_fut * info.w_future - STASH_DRAG_PER_ROUND_GOLD * info.t_wait;
            if net_ev > 0.0
                && best_hold
                    .as_ref()
                    .is_none_or(|cur| net_ev > cur.net_ev_gold + 1e-3)
            {
                best_hold = Some(SocketActionEval {
                    kind: SocketActionKind::HoldFor {
                        item_id: info.item_id.clone(),
                    },
                    net_ev_gold: net_ev,
                    gross_host_gold: v_fut,
                });
            }
        }
    }

    // Actions 1a (ApplyComponent), 1b (ApplyEmpty), and 2 (ReplaceSocket)
    let mut best_owned: Option<(SocketActionEval, i32, i32)> = None;
    let role = db.effective_stat_bonus_role(ctx.hero_npc, ctx.archetype_id);

    for (slot_idx, slot_opt) in eff_slots.iter().enumerate() {
        let Some(raw_id) = slot_opt.as_deref() else {
            continue;
        };
        let Some(it) = db.item(raw_id) else {
            continue;
        };
        if it.sockets <= 0 {
            continue;
        }
        let canon_id = it.id.as_str();
        let (_, empty_n) = slot_socket_counts(db, ctx, slot_idx, canon_id);
        let in_starred_kit = plan.starred_set.contains(canon_id);
        let is_cheap_transitional = (it.is_boots && it.cost < 2400) || it.cost < 2200;
        let is_permanent = in_starred_kit || (no_starred_targets && !is_cheap_transitional);
        let tie_main = if slot_idx < 6 { 10_000 } else { 0 };
        let tie_stat = it.stat_passive_gold_value_for_role(role).round() as i32;

        // Check Action 1a: ApplyComponent(slot_i -> H_future)
        // Any socketed component can inherit an item augment for free when synthesized into a legal
        // `H_future` (contributing `v_now = 0` while passive, plus full `v_fut * w_future` after craft).
        // Prefer the Ledger-claimed owner; if that owner is illegal for this affix (e.g. a shared
        // component like Claymore claimed by passive Daedalus when placing `item_active_bonus`),
        // fall back to the best legal unfinished target in `future_hosts` that uses `canon_id`.
        if empty_n > 0 {
            let claimed_target = plan.claimed_component_owner[slot_idx]
                .as_deref()
                .and_then(|tid| future_hosts.iter().find(|(t, _)| t.item_id == tid).copied())
                .or_else(|| {
                    future_hosts
                        .iter()
                        .copied()
                        .filter(|(t, _)| db.is_component_of(canon_id, &t.item_id))
                        .max_by(|(a, va), (b, vb)| {
                            (va * a.w_future).total_cmp(&(vb * b.w_future))
                        })
                });
            if let Some((info, v_fut)) = claimed_target {
                let target_id = info.item_id.as_str();
                let (v_now, best_k) =
                    host_gross_gold(db, ctx, affix_id, tier, canon_id, Some(slot_idx))
                        .unwrap_or((0.0, None));
                let net_ev = v_now * info.w_now + v_fut * info.w_future;
                let cand = SocketActionEval {
                    kind: SocketActionKind::ApplyComponent {
                        slot_idx,
                        item_id: canon_id.to_string(),
                        target_item_id: target_id.to_string(),
                        target_socket_k: best_k,
                    },
                    net_ev_gold: net_ev,
                    gross_host_gold: v_fut,
                };
                let prio = if is_item_pool { 300_000 } else { 200_000 } + tie_main + tie_stat;
                if best_owned.as_ref().is_none_or(|(cur, cp, _)| {
                    cand.net_ev_gold > cur.net_ev_gold + 1e-3
                        || ((cand.net_ev_gold - cur.net_ev_gold).abs() <= 1e-3 && prio > *cp)
                }) {
                    best_owned = Some((cand, prio, -(slot_idx as i32)));
                }
                continue;
            }

            // Action 1b: ApplyEmpty(slot_i)
            if let Some((v_now, best_k)) =
                host_gross_gold(db, ctx, affix_id, tier, canon_id, Some(slot_idx))
            {
                let best_park_extract = future_hosts
                    .iter()
                    .map(|(info, v_fut)| {
                        v_now * info.w_now + (*v_fut) * info.w_future - EXTRACT_AND_FRICTION_GOLD
                    })
                    .fold(f32::NEG_INFINITY, f32::max);

                let net_ev = if is_permanent {
                    let occ_drag = if is_item_pool && v_now > 0.0 {
                        PERMANENT_SOCKET_DRAG_GOLD.min(v_now * 0.45)
                    } else {
                        0.0
                    };
                    let ev_stay = v_now - occ_drag;
                    ev_stay.max(best_park_extract)
                } else {
                    let temp_frac = (3.0 / plan.r_rem).clamp(0.15, 0.75);
                    let ev_temp_lose = v_now * temp_frac;
                    ev_temp_lose.max(best_park_extract)
                };

                let cand = SocketActionEval {
                    kind: SocketActionKind::ApplyEmpty {
                        slot_idx,
                        item_id: canon_id.to_string(),
                        target_socket_k: best_k,
                        is_permanent,
                    },
                    net_ev_gold: net_ev,
                    gross_host_gold: v_now,
                };
                let prio = if is_permanent {
                    if is_item_pool { 200_000 } else { 300_000 }
                } else {
                    50_000
                } + tie_main
                    + tie_stat;
                if best_owned.as_ref().is_none_or(|(cur, cp, _)| {
                    cand.net_ev_gold > cur.net_ev_gold + 1e-3
                        || ((cand.net_ev_gold - cur.net_ev_gold).abs() <= 1e-3 && prio > *cp)
                }) {
                    best_owned = Some((cand, prio, -(slot_idx as i32)));
                }
            }
        } else if let Some(dg) = ctx.detailed_gears {
            // Action 2: ReplaceSocket(slot_i, k) on full item (`empty == 0`)
            if is_item_pool && !is_permanent && is_cheap_transitional {
                continue;
            }
            // Do not suggest replacing sockets with `support_adjacent` when we don't know
            // which exact socket is being replaced unless it's a clean socket
            let Some((best_k, min_tier)) = find_lowest_clean_socket(&dg[slot_idx]) else {
                continue;
            };
            let Some((v_now, _)) =
                host_gross_gold(db, ctx, affix_id, tier, canon_id, Some(slot_idx))
            else {
                continue;
            };
            let eviction = clean_socket_eviction_cost_gold(min_tier) as f32;
            let net_ev = v_now - eviction;
            if net_ev < MIN_REPLACE_NET_EV_GOLD {
                continue;
            }
            let cand = SocketActionEval {
                kind: SocketActionKind::ReplaceSocket {
                    slot_idx,
                    socket_k: best_k,
                    item_id: canon_id.to_string(),
                    evicted_tier: min_tier,
                },
                net_ev_gold: net_ev,
                gross_host_gold: v_now,
            };
            let prio = if is_permanent { 150_000 } else { 40_000 } + tie_main + tie_stat;
            if best_owned.as_ref().is_none_or(|(cur, cp, _)| {
                cand.net_ev_gold > cur.net_ev_gold + 1e-3
                    || ((cand.net_ev_gold - cur.net_ev_gold).abs() <= 1e-3 && prio > *cp)
            }) {
                best_owned = Some((cand, prio, -(slot_idx as i32)));
            }
        }
    }

    // For `support_all` / `support_adjacent`, ignore zero/negative-EV actions.
    let best_owned_eval = best_owned.map(|(e, _, _)| e).filter(|e| {
        if matches!(short, "support_all" | "support_adjacent") {
            e.net_ev_gold > 0.0
        } else {
            true
        }
    });

    match (best_hold, best_owned_eval) {
        (Some(hold), Some(owned)) => {
            if hold.net_ev_gold > owned.net_ev_gold + HOLD_OVER_OWNED_MARGIN_GOLD
                && hold.net_ev_gold > 0.0
            {
                Some(hold)
            } else {
                Some(owned)
            }
        }
        (Some(hold), None) => Some(hold),
        (None, Some(owned)) => Some(owned),
        (None, None) => None,
    }
}

/// Convenience wrapper for Shop Step 3C & Doozy visitor EV: returns the best lifetime placement
/// net EV (in gold) for an item-scoped augment across owned slots (including positive-EV full-socket
/// `ReplaceSocket` upgrades where `new_ev - evicted_ev > 0`) & unfinished starred targets.
pub fn best_lifetime_placement_ev_gold(
    db: &MidwayDb,
    ctx: &AugmentCtx<'_>,
    affix_id: &str,
    tier: u8,
    current_gold: i32,
    diff: i32,
    shop_factor: f64,
) -> f32 {
    evaluate_best_socket_action(db, ctx, affix_id, tier, current_gold, diff, shop_factor)
        .map(|e| e.net_ev_gold.max(0.0))
        .unwrap_or(0.0)
}

/// Cross-round Upgrade Tool reservation threshold (in gold):
/// `380g` at R4, `190g` at R9, `0g` at R14+ (floored at `40g`).
#[inline]
pub fn upgrade_reserve_threshold_gold(round: i32) -> f32 {
    (380.0 * ((14 - round).clamp(0, 10) as f32 / 10.0)).max(40.0)
}

/// Cross-round Cleanse Tool reservation threshold (in gold):
/// `260g` at R4, `130g` at R9, `0g` at R14+ (floored at `50g`).
#[inline]
pub fn cleanse_reserve_threshold_gold(round: i32) -> f32 {
    (260.0 * ((14 - round).clamp(0, 10) as f32 / 10.0)).max(50.0)
}

#[derive(Debug, Clone)]
pub struct UpgradeTargetEval {
    pub slot_idx: usize,
    pub socket_k: u8,
    pub from_tier: u8,
    pub item_id: String,
    pub affix_id: String,
    pub marginal_gain_gold: f32,
    pub is_starred: bool,
}

/// Evaluate the best `SocketPickerMode::Upgrade` target across all 9 slots on a unified gold scale,
/// accounting for `item_stat_bonus`, `support_all`, `support_adjacent`, sibling amplifier boosts,
/// and cross-round tool reservation.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_best_upgrade_target(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    round: i32,
    eff_slots: &[Option<String>; 9],
    kit_items: &HashSet<&str>,
    kit_components: &HashSet<String>,
    has_shard: bool,
    has_scepter: bool,
    souvenirs: &[String],
    detailed_gears: &[Vec<ScannedSocketGear>; 9],
    owned_augs: &[crate::core::midway::OwnAug],
    starred_augments: &[String],
    apply_reserve_threshold: bool,
) -> Option<UpgradeTargetEval> {
    let mom = crate::core::midway::mom_engine::embedded_mom_data_zh();
    let owned_souv_ids: HashSet<&str> = souvenirs
        .iter()
        .filter_map(|s| db.souvenir(s).map(|sv| sv.id.as_str()))
        .collect();
    let arch_baseline = db.arch_aug_baseline(hero_npc, arch_id);
    let role = db.effective_stat_bonus_role(hero_npc, arch_id);
    let sup_all_iid = db
        .aug_icon_id("item_dark_carnival_affix_support_all", "")
        .or_else(|| db.aug_icon_id("support_all", ""));
    let sup_adj_iid = db
        .aug_icon_id("item_dark_carnival_affix_support_adjacent", "")
        .or_else(|| db.aug_icon_id("support_adjacent", ""));

    let mut used_tracked: Vec<bool> = vec![false; owned_augs.len()];
    let mut best: Option<UpgradeTargetEval> = None;

    for (slot_idx, gears) in detailed_gears.iter().enumerate() {
        let Some(item_id) = eff_slots[slot_idx].as_deref() else {
            continue;
        };
        let canon_item = db.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);
        let w_surv = host_remaining_survival_weight(
            db,
            hero_npc,
            arch_id,
            kit_items,
            kit_components,
            canon_item,
            round,
        );
        if w_surv <= 0.0 {
            continue;
        }

        // Precompute sibling amplifier percentages and sibling socket gold values on this slot.
        let mut slot_sup_all_pct = 0.0f32;
        let mut slot_sup_adj: Vec<(u8, f32)> = Vec::new();
        let mut socket_gold_by_k: HashMap<u8, f32> = HashMap::new();
        for g in gears {
            if g.is_pure_eldritch || g.tier == 0 {
                continue;
            }
            if sup_all_iid.is_some() && g.matched_icon_id == sup_all_iid {
                slot_sup_all_pct += support_affix_tier_pct("support_all", g.tier.max(2));
            } else if sup_adj_iid.is_some() && g.matched_icon_id == sup_adj_iid {
                slot_sup_adj.push((g.socket_k, support_affix_tier_pct("support_adjacent", g.tier)));
            } else {
                let g_pp = scanned_gear_excess_value_pp(
                    db,
                    hero_npc,
                    arch_id,
                    has_shard,
                    has_scepter,
                    souvenirs,
                    canon_item,
                    g,
                    owned_augs,
                );
                socket_gold_by_k.insert(g.socket_k, g_pp * 500.0);
            }
        }
        let total_sibling_gold: f32 = socket_gold_by_k.values().sum();

        let general_affix_marginal_gold =
            |af: &crate::core::midway::data::MidwayAffix, from_tier: u8, socket_k: u8| -> f32 {
                if af.short == "item_stat_bonus" {
                    let delta_pct = stat_bonus_tier_pct(from_tier + 1) - stat_bonus_tier_pct(from_tier);
                    let host_s = stat_bonus_host_score(db, canon_item, role).unwrap_or(0.0);
                    return delta_pct * host_s * w_surv;
                }
                if af.short == "support_all" {
                    let delta_pct = support_affix_tier_pct("support_all", (from_tier + 1).max(2))
                        - support_affix_tier_pct("support_all", from_tier.max(2));
                    return (delta_pct.max(0.0)) * total_sibling_gold * w_surv;
                }
                if af.short == "support_adjacent" {
                    let delta_pct = support_affix_tier_pct("support_adjacent", from_tier + 1)
                        - support_affix_tier_pct("support_adjacent", from_tier);
                    let adj_sum = (if socket_k > 0 {
                        socket_gold_by_k.get(&(socket_k - 1)).copied().unwrap_or(0.0)
                    } else {
                        0.0
                    }) + socket_gold_by_k
                        .get(&(socket_k + 1))
                        .copied()
                        .unwrap_or(0.0);
                    return (delta_pct.max(0.0)) * adj_sum * w_surv;
                }
                let d_rel_check = affix_marginal_tier_gain(mom, &af.id, from_tier);
                if d_rel_check <= 0.0 {
                    return 0.0;
                }
                let eb_delta = db
                    .arch_aug_win_delta(hero_npc, arch_id, &af.short)
                    .unwrap_or_else(|| {
                        crate::core::midway::compute_augment_causal_score(
                            db, hero_npc, arch_id, af, 0.0,
                        )
                        .0
                    });
                let excess_adj = (eb_delta - 0.5 * arch_baseline).max(0.15);
                let delta_t_rel = (affix_tier_rel_scale(&af.id, from_tier + 1)
                    - affix_tier_rel_scale(&af.id, from_tier))
                .max(0.0);
                let adj_boost: f32 = slot_sup_adj
                    .iter()
                    .filter(|&&(ak, _)| ak.abs_diff(socket_k) == 1)
                    .map(|&(_, p)| p)
                    .sum();
                let amp_mult = 1.0 + slot_sup_all_pct + adj_boost;
                excess_adj * 500.0 * delta_t_rel * w_surv * amp_mult
            };

        for g in gears {
            if g.is_pure_eldritch || !(1..=3).contains(&g.tier) {
                continue;
            }
            let tracked_match = g.matched_icon_id.and_then(|iid| {
                owned_augs
                    .iter()
                    .enumerate()
                    .filter(|(idx, a)| {
                        !used_tracked[*idx]
                            && !crate::core::midway::data::is_eldritch_curse_affix_id(&a.id)
                            && db.affix(&a.id).is_some_and(|af| {
                                db.aug_icon_id(&af.id, &af.target)
                                    .or_else(|| db.aug_icon_id(&af.short, ""))
                                    == Some(iid)
                            })
                    })
                    .max_by_key(|(_, a)| {
                        let host_ok = a
                            .on
                            .as_deref()
                            .and_then(|o| db.item(o).map(|i| i.id.as_str()).or(Some(o)))
                            == Some(canon_item);
                        let tier_ok = a.tier == g.tier as usize;
                        (host_ok, tier_ok)
                    })
                    .map(|(idx, a)| (idx, a.id.to_string()))
            });

            let (gain_gold, rep_affix_id, is_starred) =
                if let Some((t_idx, exact_id)) = tracked_match {
                    used_tracked[t_idx] = true;
                    let Some(af) = db.affix(&exact_id) else {
                        continue;
                    };
                    let gain = general_affix_marginal_gold(af, g.tier, g.socket_k);
                    if gain <= 0.0 {
                        continue;
                    }
                    let starred = crate::core::midway::augment::is_augment_starred(
                        db,
                        &exact_id,
                        starred_augments,
                    );
                    (gain, exact_id, starred)
                } else if let Some(iid) = g.matched_icon_id {
                    let mut cands: Vec<(&crate::core::midway::data::MidwayAffix, f32, f32)> =
                        Vec::new();
                    for af in &db.raw.affixes {
                        if af.pool == "EventNPC" || af.pool == "Eldritch" {
                            continue;
                        }
                        if !af.hero.is_empty() && !hero_npc.is_empty() && af.hero != hero_npc {
                            continue;
                        }
                        if af.pool == "Shard" && !has_shard {
                            continue;
                        }
                        if af.pool == "Scepter" && !has_scepter {
                            continue;
                        }
                        if af.pool == "Souvenir" && !owned_souv_ids.contains(af.target.as_str()) {
                            continue;
                        }
                        let af_iid = db
                            .aug_icon_id(&af.id, &af.target)
                            .or_else(|| db.aug_icon_id(&af.short, ""));
                        if af_iid != Some(iid) {
                            continue;
                        }
                        let gain = general_affix_marginal_gold(af, g.tier, g.socket_k);
                        if gain <= 0.0 {
                            continue;
                        }
                        let share = db
                            .arch_aug_clear_share(hero_npc, arch_id, &af.short)
                            .unwrap_or(1.0)
                            .max(0.1);
                        cands.push((af, gain, share));
                    }
                    if cands.is_empty() {
                        continue;
                    }
                    let starred = cands.iter().any(|(af, _, _)| {
                        crate::core::midway::augment::is_augment_starred(
                            db,
                            &af.id,
                            starred_augments,
                        )
                    });
                    let w_sum: f32 = cands.iter().map(|c| c.2).sum::<f32>().max(1e-6);
                    let mean_gain: f32 =
                        cands.iter().map(|c| c.2 * c.1).sum::<f32>() / w_sum;
                    let rep = cands
                        .iter()
                        .max_by(|a, b| a.1.total_cmp(&b.1))
                        .map(|c| c.0.id.clone())
                        .unwrap_or_default();
                    (mean_gain, rep, starred)
                } else {
                    continue;
                };

            if gain_gold > 0.0
                && best
                    .as_ref()
                    .is_none_or(|b| gain_gold > b.marginal_gain_gold)
            {
                best = Some(UpgradeTargetEval {
                    slot_idx,
                    socket_k: g.socket_k,
                    from_tier: g.tier,
                    item_id: canon_item.to_string(),
                    affix_id: rep_affix_id,
                    marginal_gain_gold: gain_gold,
                    is_starred,
                });
            }
        }
    }

    if let Some(b) = best {
        if apply_reserve_threshold && b.marginal_gain_gold < upgrade_reserve_threshold_gold(round) {
            return None;
        }
        Some(b)
    } else {
        None
    }
}

#[derive(Debug, Clone)]
pub struct CleanseTargetEval {
    pub slot_idx: usize,
    pub socket_k: u8,
    pub item_id: String,
    pub affix_id: String,
    pub recovery_gold: f32,
}

/// Evaluate the best `SocketPickerMode::Cleanse` target across all 9 slots on a unified gold scale,
/// accounting for curse severity, full-socket unlock value, survival weight, and cross-round
/// tool reservation.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_best_cleanse_target(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    round: i32,
    eff_slots: &[Option<String>; 9],
    kit_items: &HashSet<&str>,
    kit_components: &HashSet<String>,
    detailed_gears: &[Vec<ScannedSocketGear>; 9],
    owned_augs: &[crate::core::midway::OwnAug],
    apply_reserve_threshold: bool,
) -> Option<CleanseTargetEval> {
    let mut best: Option<CleanseTargetEval> = None;

    for (slot_idx, gears) in detailed_gears.iter().enumerate() {
        let Some(item_id) = eff_slots[slot_idx].as_deref() else {
            continue;
        };
        let canon_item = db.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);
        let w_surv = host_remaining_survival_weight(
            db,
            hero_npc,
            arch_id,
            kit_items,
            kit_components,
            canon_item,
            round,
        );
        if w_surv <= 0.0 {
            continue;
        }
        let base_cap = db.item(canon_item).map(|i| i.sockets).unwrap_or(0);
        let max_k = gears.iter().map(|g| g.socket_k as i32 + 1).max().unwrap_or(0);
        let total_s = base_cap.max(max_k);
        let empty_sockets = (total_s - gears.len() as i32).max(0);

        for g in gears {
            if !g.is_cursed {
                continue;
            }
            // Look up a matched cursed affix ID if tracked in `owned_augs`.
            let matched_curse_id: Option<&str> = owned_augs
                .iter()
                .filter(|a| {
                    crate::core::midway::data::is_eldritch_curse_affix_id(&a.id)
                        && a.on
                            .as_deref()
                            .map(|o| db.item(o).map(|i| i.id.as_str()).unwrap_or(o))
                            == Some(canon_item)
                })
                .map(|a| a.id.as_str())
                .find(|id| db.affix(id).is_some_and(|af| af.global_delta < 0.0));

            let recovery_gold = eldritch_curse_gold_cost(
                db,
                matched_curse_id,
                g.is_pure_eldritch,
                empty_sockets == 0,
                w_surv,
            );
            let affix_id = if g.is_pure_eldritch {
                "item_dark_carnival_affix_eldritch_curse".to_string()
            } else {
                "item_dark_carnival_affix_eldritch_attached".to_string()
            };

            if best
                .as_ref()
                .is_none_or(|b| recovery_gold > b.recovery_gold)
            {
                best = Some(CleanseTargetEval {
                    slot_idx,
                    socket_k: g.socket_k,
                    item_id: canon_item.to_string(),
                    affix_id,
                    recovery_gold,
                });
            }
        }
    }

    if let Some(b) = best {
        if apply_reserve_threshold && b.recovery_gold < cleanse_reserve_threshold_gold(round) {
            return None;
        }
        Some(b)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::augment::{evaluate_placement, AugmentPlacement};
    use crate::core::midway::data::Archetype;
    use crate::core::midway::mom_place::{PixelRect, Place};
    use crate::core::midway::pregame::{
        resolve_socket_picker_overlay_full, resolve_socket_picker_tool_overlay, ScannedSocketGear,
        SocketHintTag, SocketPickerKind, SocketPickerMode, SocketSlotVisual,
    };
    use crate::core::midway::recommend::build_recommendation_board_for_archetype_with_kit;

    fn load_db() -> MidwayDb {
        MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json must parse")
    }

    #[test]
    fn baked_item_stats_invariants_fix_overbaked_procs_and_missing_passives() {
        let db = load_db();
        let quiver = db.item("item_dc_enchanted_quiver").expect("quiver");
        assert!(
            quiver.stat_passive_gold_value < 3800.0,
            "enchanted quiver general stat value must be < 3800g, got {}",
            quiver.stat_passive_gold_value
        );
        assert!(
            quiver.stat_passive_gold_value_for_role(Archetype::Physical) < 3800.0,
            "enchanted quiver physical stat value must be < 3800g, got {}",
            quiver.stat_passive_gold_value_for_role(Archetype::Physical)
        );
        assert!((quiver.stats.damage - 16.0).abs() < 0.01);

        let hydra = db.item("item_hydras_breath").expect("hydras_breath");
        assert!(
            hydra.stat_passive_gold_value >= 4500.0,
            "hydras_breath stat value must be >= 4500g, got {}",
            hydra.stat_passive_gold_value
        );
        assert!((hydra.stats.damage - 25.0).abs() < 0.01);

        let penta = db.item("item_dc_penta_edged_sword").expect("penta_edged_sword");
        assert!(
            penta.stat_passive_gold_value >= 4500.0,
            "penta_edged_sword stat value must be >= 4500g, got {}",
            penta.stat_passive_gold_value
        );
        assert!((penta.stats.damage - 87.0).abs() < 0.01);

        let dagon5 = db.item("item_dagon_5").expect("dagon_5");
        assert!(
            dagon5.stats.damage.abs() < 1e-4,
            "dagon_5 must have 0.0 permanent right-click damage, got {}",
            dagon5.stats.damage
        );
        assert!(dagon5.stats.passive_util_gold >= 2000.0);

        let crit_phys = stat_bonus_host_score(&db, "item_greater_crit", Archetype::Physical)
            .expect("greater_crit physical score");
        let eul_phys = stat_bonus_host_score(&db, "item_cyclone", Archetype::Physical)
            .expect("cyclone physical score");
        assert!(
            crit_phys > 10.0 * eul_phys,
            "Daedalus physical stat_bonus_host_score ({crit_phys:.1}) must exceed 10x Eul ({eul_phys:.1})"
        );
    }

    #[test]
    fn screenshot9_windranger_r6_focusfire_holds_stat_bonus_for_daedalus_and_slots_component_or_hero_affix() {
        let db = load_db();
        let place = Place::of(PixelRect::new(0, 0, 3840, 2160));
        let hero = "npc_dota_hero_windrunner";
        let arch = "windrunner_windrunner_focusfire";
        let kit_items = vec![
            "item_power_treads".to_string(),
            "item_cyclone".to_string(),
            "item_greater_crit".to_string(),
            "item_satanic".to_string(),
            "item_dc_ballista".to_string(),
            "item_watchers_gaze".to_string(),
        ];
        let starred_set: HashSet<String> = kit_items.iter().cloned().collect();
        let board = build_recommendation_board_for_archetype_with_kit(
            &db,
            hero,
            db.archetype_role(hero, arch),
            arch,
            &[],
            &starred_set,
            &HashSet::new(),
            &HashMap::new(),
            0,
        );

        let slots: [Option<String>; 9] = [
            Some("item_power_treads".into()),
            Some("item_cyclone".into()),
            Some("item_blade_of_alacrity".into()),
            Some("item_staff_of_wizardry".into()),
            None,
            None,
            None,
            None,
            None,
        ];
        let visuals: [SocketSlotVisual; 9] = [
            SocketSlotVisual { filled: 3, empty: 0 },
            SocketSlotVisual { filled: 1, empty: 1 },
            SocketSlotVisual { filled: 0, empty: 1 },
            SocketSlotVisual { filled: 0, empty: 1 },
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
        ];

        // 1) T1 (+25%) item_stat_bonus MUST HoldFor("item_greater_crit"), NOT slot into item_cyclone!
        let ov_stat = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            6,
            &slots,
            &[],
            false,
            false,
            &[],
            &[],
            Some(&visuals),
            None,
            &[],
            "item_dark_carnival_affix_item_stat_bonus",
            1,
            "",
            &[],
            &[],
            0.0,
        );
        assert_eq!(
            ov_stat.kind,
            SocketPickerKind::Unusable,
            "Windranger R6 T1 item_stat_bonus must close [x] to HoldFor Daedalus: {ov_stat:?}"
        );
        assert_eq!(
            ov_stat.tag,
            SocketHintTag::HoldFor {
                item_id: "item_greater_crit".into()
            }
        );

        // Verify evaluate_placement agrees (ReserveForStarred -> item_greater_crit)
        let bag_vec: Vec<String> = slots.iter().flatten().cloned().collect();
        let ctx_s9 = AugmentCtx {
            hero_npc: hero,
            archetype_id: arch,
            round: 6,
            bag: &bag_vec,
            starred_targets: &kit_items,
            item_slots: Some(&slots),
            slot_visuals: Some(&visuals),
            ..Default::default()
        };
        let place_s9 = evaluate_placement(&db, &ctx_s9, "item_dark_carnival_affix_item_stat_bonus");
        assert!(
            matches!(
                place_s9,
                AugmentPlacement::ReserveForStarred { ref item_id, .. } if item_id == "item_greater_crit"
            ),
            "evaluate_placement must ReserveForStarred(item_greater_crit): {place_s9:?}"
        );

        // 2) With Daedalus direct component (`item_demon_edge`) in backpack slot 6 with empty socket:
        //    selects ApplyComponent -> InheritTo("item_greater_crit") for free inheritance!
        let mut slots_comp = slots.clone();
        slots_comp[6] = Some("item_demon_edge".into());
        let mut visuals_comp = visuals;
        visuals_comp[6] = SocketSlotVisual { filled: 0, empty: 1 };
        let ov_comp = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            6,
            &slots_comp,
            &[],
            false,
            false,
            &[],
            &[],
            Some(&visuals_comp),
            None,
            &[],
            "item_dark_carnival_affix_item_stat_bonus",
            1,
            "",
            &[],
            &[],
            0.0,
        );
        assert_eq!(ov_comp.kind, SocketPickerKind::BestItem);
        assert_eq!(ov_comp.target_slot, Some(6));
        assert_eq!(ov_comp.target_item_id.as_deref(), Some("item_demon_edge"));
        assert_eq!(
            ov_comp.tag,
            SocketHintTag::InheritTo {
                final_item_id: "item_greater_crit".into()
            }
        );

        // 3) Normal positive hero affix (Focus Fire affix) at R6 STILL slots immediately into
        //    item_cyclone's empty permanent socket!
        let hero_affix = db
            .raw
            .affixes
            .iter()
            .find(|a| {
                a.hero == hero
                    && a.pool == "Ability"
                    && db.arch_aug_excess_utility(hero, arch, &a.short) > 0.5
            })
            .expect("Windranger focusfire must have a positive ability affix");
        let ov_hero = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            6,
            &slots,
            &[],
            false,
            false,
            &[],
            &[],
            Some(&visuals),
            None,
            &[],
            &hero_affix.id,
            2,
            "",
            &[],
            &[],
            0.0,
        );
        assert_eq!(
            ov_hero.kind,
            SocketPickerKind::AnySocket,
            "Positive hero affix at R6 must slot immediately into permanent Eul: {ov_hero:?}"
        );
        assert_eq!(ov_hero.target_slot, Some(1));
        assert_eq!(ov_hero.target_item_id.as_deref(), Some("item_cyclone"));
    }

    #[test]
    fn screenshot1_oracle_r14_rare_stat_bonus_replaces_octarine_and_spell_prism() {
        let db = load_db();
        let place = Place::of(PixelRect::new(0, 0, 3840, 2160));
        let hero = "npc_dota_hero_oracle";
        let arch = db
            .hero(hero)
            .and_then(|h| h.build_archetypes.first())
            .map(|a| a.id.as_str())
            .unwrap_or("");
        let kit_items = [
            "item_octarine_core".to_string(),
            "item_dc_spell_prism".to_string(),
            "item_wind_waker".to_string(),
            "item_satanic".to_string(),
            "item_greater_crit".to_string(),
        ];
        let starred_set: HashSet<String> = kit_items.iter().cloned().collect();
        let board = build_recommendation_board_for_archetype_with_kit(
            &db,
            hero,
            db.archetype_role(hero, arch),
            arch,
            &[],
            &starred_set,
            &HashSet::new(),
            &HashMap::new(),
            0,
        );

        let slots: [Option<String>; 9] = [
            Some("item_octarine_core".into()),
            Some("item_dc_spell_prism".into()),
            Some("item_arcane_boots".into()),
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        let visuals: [SocketSlotVisual; 9] = [
            SocketSlotVisual { filled: 3, empty: 0 },
            SocketSlotVisual { filled: 3, empty: 0 },
            SocketSlotVisual { filled: 2, empty: 0 },
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
        ];
        let mut gears: [Vec<ScannedSocketGear>; 9] = Default::default();
        gears[0] = vec![
            ScannedSocketGear { socket_k: 0, tier: 3, ..Default::default() },
            ScannedSocketGear { socket_k: 1, tier: 2, ..Default::default() },
            ScannedSocketGear { socket_k: 2, tier: 3, ..Default::default() },
        ];
        gears[1] = vec![
            ScannedSocketGear { socket_k: 0, tier: 2, ..Default::default() },
            ScannedSocketGear { socket_k: 1, tier: 3, ..Default::default() },
            ScannedSocketGear { socket_k: 2, tier: 3, ..Default::default() },
        ];
        gears[2] = vec![
            ScannedSocketGear { socket_k: 0, tier: 1, ..Default::default() },
            ScannedSocketGear { socket_k: 1, tier: 2, ..Default::default() },
        ];

        // #1: Octarine Core (full, clean T2 at k=1) at R14 (w_future == 0 -> HoldFor <= 0)
        let rec1 = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            14,
            &slots,
            &[],
            false,
            false,
            &[],
            &[],
            Some(&visuals),
            Some(&gears),
            &[],
            "item_dark_carnival_affix_item_stat_bonus",
            3,
            "",
            &[],
            &[],
            0.0,
        );
        assert_eq!(rec1.kind, SocketPickerKind::ReplaceSocket);
        assert_eq!(rec1.target_slot, Some(0));
        assert_eq!(rec1.target_socket_k, Some(1));
        assert_eq!(rec1.target_item_id.as_deref(), Some("item_octarine_core"));
        assert_eq!(rec1.tag, SocketHintTag::ReplaceSocket);

        // #2: Once Octarine Core has no clean socket (all cursed/eldritch), picks Spell Prism
        gears[0].iter_mut().for_each(|g| g.is_cursed = true);
        let rec2 = resolve_socket_picker_overlay_full(
            &place,
            &db,
            &board,
            hero,
            14,
            &slots,
            &[],
            false,
            false,
            &[],
            &[],
            Some(&visuals),
            Some(&gears),
            &[],
            "item_dark_carnival_affix_item_stat_bonus",
            3,
            "",
            &[],
            &[],
            0.0,
        );
        assert_eq!(rec2.kind, SocketPickerKind::ReplaceSocket);
        assert_eq!(rec2.target_slot, Some(1));
        assert_eq!(rec2.target_socket_k, Some(0));
        assert_eq!(rec2.target_item_id.as_deref(), Some("item_dc_spell_prism"));
    }

    #[test]
    fn same_tier_high_ev_replaces_full_socket_while_mediocre_same_tier_does_not() {
        let db = load_db();
        let hero = "npc_dota_hero_windrunner";
        let arch = "windrunner_windrunner_focusfire";
        let kit = vec!["item_greater_crit".to_string()];
        let slots: [Option<String>; 9] = [
            Some("item_greater_crit".into()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        let visuals: [SocketSlotVisual; 9] = [
            SocketSlotVisual { filled: 3, empty: 0 },
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
            SocketSlotVisual::default(),
        ];
        let mut gears: [Vec<ScannedSocketGear>; 9] = Default::default();
        gears[0] = vec![
            ScannedSocketGear { socket_k: 0, tier: 2, ..Default::default() },
            ScannedSocketGear { socket_k: 1, tier: 3, ..Default::default() },
            ScannedSocketGear { socket_k: 2, tier: 3, ..Default::default() },
        ];
        let bag = vec!["item_greater_crit".to_string()];
        let ctx = AugmentCtx {
            hero_npc: hero,
            archetype_id: arch,
            round: 14,
            bag: &bag,
            starred_targets: &kit,
            item_slots: Some(&slots),
            slot_visuals: Some(&visuals),
            detailed_gears: Some(&gears),
            ..Default::default()
        };

        // T2 item_stat_bonus (+50%) on Daedalus (~4,000g) replacing T2 clean socket (1,050g) -> net ~+2,950g >= 250g!
        let high_ev = evaluate_best_socket_action(
            &db,
            &ctx,
            "item_dark_carnival_affix_item_stat_bonus",
            2,
            0,
            6,
            1.0,
        )
        .expect("T2 item_stat_bonus on Daedalus must replace T2 socket");
        assert!(
            matches!(
                high_ev.kind,
                SocketActionKind::ReplaceSocket {
                    slot_idx: 0,
                    socket_k: 0,
                    evicted_tier: 2,
                    ..
                }
            ),
            "High-EV same-tier T2 affix must replace T2 socket: {high_ev:?}"
        );
        assert!(high_ev.net_ev_gold >= 2000.0);

        // Mediocre T2 affix with low excess (< 1,300g gross, < 250g net over T2 1,050g) must NOT replace!
        let mediocre = db
            .raw
            .affixes
            .iter()
            .find(|a| {
                a.hero == hero
                    && a.pool == "Ability"
                    && db.arch_aug_excess_utility(hero, arch, &a.short) < 0.0
            })
            .expect("must have a negative-excess Windranger affix");
        let med_ev = evaluate_best_socket_action(&db, &ctx, &mediocre.id, 2, 0, 6, 1.0);
        assert!(
            med_ev.is_none(),
            "Mediocre same-tier T2 affix must NOT overwrite T2 socket: {med_ev:?}"
        );
    }

    #[test]
    fn early_round_upgrade_and_cleanse_reserve_tools_on_low_value_targets_but_fire_on_core_or_r14() {
        let db = load_db();
        let place = Place::of(PixelRect::new(0, 0, 3840, 2160));
        let hero = "npc_dota_hero_windrunner";
        let arch = "windrunner_windrunner_focusfire";
        let kit = ["item_greater_crit".to_string(), "item_satanic".to_string()];
        let starred_set: HashSet<String> = kit.iter().cloned().collect();
        let board = build_recommendation_board_for_archetype_with_kit(
            &db,
            hero,
            db.archetype_role(hero, arch),
            arch,
            &[],
            &starred_set,
            &HashSet::new(),
            &HashMap::new(),
            0,
        );

        // 1) Cleanse at R4 on a disposable non-kit transitional item (item_cyclone has low/zero
        //    retention or item_power_treads not in starred kit) -> NoCleanseTarget!
        let slots_disp: [Option<String>; 9] = [
            Some("item_blade_of_alacrity".into()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        let mut gears_cursed: [Vec<ScannedSocketGear>; 9] = Default::default();
        gears_cursed[0] = vec![ScannedSocketGear {
            socket_k: 0,
            tier: 1,
            is_cursed: true,
            is_pure_eldritch: false,
            matched_icon_id: None,
        }];
        let ov_cleanse_r4 = resolve_socket_picker_tool_overlay(
            &place,
            &db,
            &board,
            SocketPickerMode::Cleanse,
            hero,
            4,
            &slots_disp,
            &[],
            false,
            false,
            &[],
            &gears_cursed,
            &[],
            &[],
            0.0,
        );
        assert_eq!(ov_cleanse_r4.kind, SocketPickerKind::Unusable);
        assert_eq!(ov_cleanse_r4.tag, SocketHintTag::NoCleanseTarget);

        // At R14 endgame, w_surv = 1.0 and threshold = 50g -> cleanses immediately!
        let ov_cleanse_r14 = resolve_socket_picker_tool_overlay(
            &place,
            &db,
            &board,
            SocketPickerMode::Cleanse,
            hero,
            14,
            &slots_disp,
            &[],
            false,
            false,
            &[],
            &gears_cursed,
            &[],
            &[],
            0.0,
        );
        assert_eq!(ov_cleanse_r14.kind, SocketPickerKind::CleanseSocket);
        assert_eq!(ov_cleanse_r14.tag, SocketHintTag::CleanseSocket);

        // 2) Upgrade at R4: low-impact affix on core item below 380g threshold -> NoUpgradeTarget;
        //    high-value item_stat_bonus T1->T2 on Daedalus (~2,000g gain) -> UpgradeSocket!
        let slots_core: [Option<String>; 9] = [
            Some("item_greater_crit".into()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ];
        let low_affix = db
            .raw
            .affixes
            .iter()
            .find(|a| {
                a.hero == hero
                    && a.pool == "Ability"
                    && db.arch_aug_excess_utility(hero, arch, &a.short) < -1.0
                    && affix_marginal_tier_gain(
                        crate::core::midway::mom_engine::embedded_mom_data_zh(),
                        &a.id,
                        1,
                    ) > 0.0
            })
            .expect("must find a low-value Windranger ability affix");
        let low_iid = db
            .aug_icon_id(&low_affix.id, &low_affix.target)
            .or_else(|| db.aug_icon_id(&low_affix.short, ""));
        let mut gears_low: [Vec<ScannedSocketGear>; 9] = Default::default();
        gears_low[0] = vec![ScannedSocketGear {
            socket_k: 0,
            tier: 1,
            is_cursed: false,
            is_pure_eldritch: false,
            matched_icon_id: low_iid,
        }];
        let tracked_low = vec![crate::core::midway::OwnAug {
            id: low_affix.id.clone(),
            tier: 1,
            on: Some("item_greater_crit".into()),
        }];
        let ov_upg_r4_low = resolve_socket_picker_tool_overlay(
            &place,
            &db,
            &board,
            SocketPickerMode::Upgrade,
            hero,
            4,
            &slots_core,
            &[],
            false,
            false,
            &[],
            &gears_low,
            &tracked_low,
            &[],
            0.0,
        );
        assert_eq!(ov_upg_r4_low.kind, SocketPickerKind::Unusable);
        assert_eq!(ov_upg_r4_low.tag, SocketHintTag::NoUpgradeTarget);

        // High-value item_stat_bonus T1->T2 on Daedalus at R4 -> upgrades immediately!
        let stat_iid = db
            .aug_icon_id("item_dark_carnival_affix_item_stat_bonus", "")
            .or_else(|| db.aug_icon_id("item_stat_bonus", ""));
        let mut gears_high: [Vec<ScannedSocketGear>; 9] = Default::default();
        gears_high[0] = vec![ScannedSocketGear {
            socket_k: 0,
            tier: 1,
            is_cursed: false,
            is_pure_eldritch: false,
            matched_icon_id: stat_iid,
        }];
        let tracked_high = vec![crate::core::midway::OwnAug {
            id: "item_dark_carnival_affix_item_stat_bonus".into(),
            tier: 1,
            on: Some("item_greater_crit".into()),
        }];
        let ov_upg_r4_high = resolve_socket_picker_tool_overlay(
            &place,
            &db,
            &board,
            SocketPickerMode::Upgrade,
            hero,
            4,
            &slots_core,
            &[],
            false,
            false,
            &[],
            &gears_high,
            &tracked_high,
            &[],
            0.0,
        );
        assert_eq!(ov_upg_r4_high.kind, SocketPickerKind::UpgradeSocket);
        assert_eq!(
            ov_upg_r4_high.tag,
            SocketHintTag::UpgradeSocket { from_tier: 1 }
        );
    }
}

