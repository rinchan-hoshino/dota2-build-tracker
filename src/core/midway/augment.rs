use crate::core::midway::data::MidwayDb;

/// Augment price premium added onto a shop part card by rarity tier (1..=4).
pub const AUG_PREMIUM: [i32; 5] = [0, 250, 500, 800, 1200];
/// Extra win points by augment rarity tier against common.
pub const TIER_POINTS: [f32; 5] = [0.0, 0.0, 0.9, 1.4, 1.8];
pub const AUGMENT_BASE_POINTS: f32 = 1.3;
pub const ELDRITCH_PENALTY_POINTS: f32 = -0.8;
pub const GOLD_BAR_NORMAL: f32 = 1.7;
pub const GOLD_BAR_LATE: f32 = 0.3;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AugmentPlacement {
    AnySocket,
    /// Owned item in bag with free socket and genuine synergy -> `装入 {item_zh}`.
    BestItem { item_id: String, item_zh: String, why_zh: &'static str },
    /// Optimal starred finished target `final_item_id` is not crafted yet, but bag holds an open-socket
    /// component/intermediate `component_id` from its recursive recipe tree (inherited on craft)
    /// -> `先装 {component_zh} (→{final_item_zh})`.
    BestComponent {
        component_id: String,
        component_zh: String,
        final_item_id: String,
        final_item_zh: String,
        why_zh: &'static str,
    },
    /// Bag has neither the optimal starred target nor any open-socket component for it -> `留给 {item_zh}`.
    ReserveForStarred { item_id: String, item_zh: String, why_zh: &'static str },
    Unusable(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct AugmentEval {
    pub affix_id: String,
    pub affix_zh: String,
    pub tier: u8,
    pub has_penalty: bool,
    pub points: f32,
    pub pts_per_1000g: f32,
    pub is_high_value: bool,
    pub placement: AugmentPlacement,
    /// Short human-friendly badge label for shop overlay (e.g. "优质强化·传说" / "强化一般").
    pub badge_zh: String,
}

#[derive(Debug, Clone, Default)]
pub struct AugmentCtx<'a> {
    pub hero_npc: &'a str,
    pub archetype_id: &'a str,
    pub round: i32,
    pub bag: &'a [String],
    /// Current starred finished target items (used to emit `留给 {item_zh}` when bag holds only transitions).
    pub starred_targets: &'a [String],
    pub has_shard: bool,
    pub has_scepter: bool,
    pub souvenirs: &'a [String],
    /// Number of augments already socketed on each item id (if known).
    pub used_sockets: &'a [(String, i32)],
    /// Visual socket-picker gear scan per owned slot: `(item_id, filled_count, empty_count)`.
    /// When `Some`, overrides `used_sockets` for exact full-slot filtering (`empty == 0`)
    /// and `support_all` / `support_adjacent` scoring.
    pub slot_filled_counts: Option<&'a [(String, u8, u8)]>,
}

pub fn tier_zh(tier: u8) -> &'static str {
    match tier {
        1 => "普通",
        2 => "罕见",
        3 => "稀有",
        4 => "传说",
        5.. => "远古",
        _ => "强化",
    }
}

/// Sanitize an affix display label so raw internal underscore IDs (`xxx_xxx_xxx`) are NEVER shown to players.
pub fn sanitize_affix_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('_') {
        "强化词条".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Score whether `item_id` is a genuinely high-value synergy target for `affix_short`
/// based on the empirical weighted Diff 5..=8 `(augment x item)` table (`db.augment_item_synergy`).
/// Rejects cheap transition boots (e.g. Arcane Boots) and low-synergy / negative-EV pairings.
fn empirical_item_synergy_score(
    db: &MidwayDb,
    affix_short: &str,
    item_id: &str,
) -> Option<(f32, f32)> {
    let it = db.item(item_id)?;
    if it.sockets <= 0 {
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
        // Must have real empirical backing and non-trap performance
        if syn.sample_n < 40 {
            return None;
        }
        if syn.wr_delta < -1.5 && syn.pick_pct < 3.0 {
            return None;
        }
        let score = (syn.win_rate + syn.wr_delta * 1.5 + syn.pick_pct.min(15.0) * 0.5).max(1.0);
        return Some((score, syn.wr_delta));
    }

    // Fallback ONLY when running against a synthetic/minimal test DB without baked synergy table:
    // still enforce genuine late-item cost gate (never Arcane Boots / cheap transitions).
    if it.is_boots && it.cost < 2400 {
        return None;
    }
    if it.cost < 2200 {
        return None;
    }
    let (active, cooldown) = if it.active || it.cooldown > 0.0 {
        (it.active, it.cooldown)
    } else if let Some(mi) = crate::core::midway::mom_engine::embedded_mom_data_zh().item(item_id) {
        (mi.active, mi.cooldown as f32)
    } else {
        (false, 0.0)
    };
    match affix_short {
        "item_active_bonus" => (active && cooldown > 0.0).then_some((it.cost as f32, 0.0)),
        "item_stat_bonus" => Some((it.cost as f32 * if active { 0.7 } else { 1.0 }, 0.0)),
        "item_extra_charge" => {
            (active && cooldown > 0.0).then_some((it.cost as f32 * cooldown.min(60.0) / 30.0, 0.0))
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
    why_zh: &'static str,
) -> AugmentPlacement {
    let final_zh = db
        .item(target_id)
        .map(|i| i.zh.clone())
        .unwrap_or_else(|| target_id.to_string());
    if socket_items.contains(&target_id) {
        return AugmentPlacement::BestItem {
            item_id: target_id.to_string(),
            item_zh: final_zh,
            why_zh,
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
        let comp_zh = db
            .item(comp_id)
            .map(|i| i.zh.clone())
            .unwrap_or_else(|| comp_id.to_string());
        return AugmentPlacement::BestComponent {
            component_id: comp_id.to_string(),
            component_zh: comp_zh,
            final_item_id: target_id.to_string(),
            final_item_zh: final_zh,
            why_zh,
        };
    }
    AugmentPlacement::ReserveForStarred {
        item_id: target_id.to_string(),
        item_zh: final_zh,
        why_zh,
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
            .is_some_and(|st| st.eq_delta >= 1.5 && st.pick_rate >= 0.12)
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
        return AugmentPlacement::Unusable("未知强化");
    };

    if a.pool == "Eldritch" {
        return AugmentPlacement::Unusable("纯负面诅咒");
    }
    if a.pool == "Shard" && !ctx.has_shard {
        return AugmentPlacement::Unusable("需要先买魔晶");
    }
    if a.pool == "Scepter" && !ctx.has_scepter {
        return AugmentPlacement::Unusable("需要先出神杖");
    }
    if a.pool == "Souvenir" && !ctx.souvenirs.iter().any(|s| s == &a.target || s.ends_with(&a.target)) {
        return AugmentPlacement::Unusable("未持有对应纪念品");
    }
    if !a.hero.is_empty() && a.hero != ctx.hero_npc {
        return AugmentPlacement::Unusable("其他英雄专属");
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
        if socket_items.is_empty() {
            // Early game (no completed socketed item yet) still allows buying a great hero/souvenir augment.
            if ctx.round <= 4 && ctx.bag.iter().all(|b| db.item(b).is_none_or(|i| i.sockets == 0)) {
                return AugmentPlacement::AnySocket;
            }
            // Mid/late full-socket transition: if the player has an unowned/not-full starred graduation
            // item with sockets and this augment has positive archetype value, reserve it for that item
            // instead of discarding it as Unusable.
            if db.arch_aug_win_points(ctx.hero_npc, ctx.archetype_id, &a.short) > 0.0 {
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
                        item_zh: best_starred.zh.clone(),
                        why_zh: "留给大件",
                    };
                }
            }
            return AugmentPlacement::Unusable("背包暂无空镶孔");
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
                let (score, _) = empirical_item_synergy_score(db, affix_short, id)?;
                Some((id, score))
            })
            .collect();
        if v.is_empty() {
            return None;
        }
        v.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(y.0)));
        Some(v[0].0.to_string())
    };

    // Global-best 3-tier resolution when the player has starred targets (`starred_targets` non-empty):
    // 1. Score the ENTIRE starred kit globally to pick optimal graduation target `T*`.
    // 2. Map `T*` to current bag: Tier 1 (`T*` in bag) -> Tier 2 (`T*` component in bag) -> Tier 3 (`ReserveForStarred`).
    // Never fall back to a suboptimal/transition bag item when `starred_targets` is non-empty.
    if !ctx.starred_targets.is_empty() {
        return match a.short.as_str() {
            "item_extra_charge" => {
                // 1) Passive-CD charge synergy items in starred_eligible -> highest priority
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
                    return resolve_target_placement(db, &socket_items, passive[0].0, "必选充能");
                }
                if let Some(best_id) = pick_best_id(&starred_eligible, "item_extra_charge") {
                    return resolve_target_placement(db, &socket_items, &best_id, "主动多一次充能");
                }
                AugmentPlacement::Unusable("暂无适配毕业装")
            }
            "item_active_bonus" => {
                if let Some(best_id) = pick_best_id(&starred_eligible, "item_active_bonus") {
                    resolve_target_placement(db, &socket_items, &best_id, "强化主动效果")
                } else {
                    AugmentPlacement::Unusable("暂无适配毕业装")
                }
            }
            "item_stat_bonus" => {
                if let Some(best_id) = pick_best_id(&starred_eligible, "item_stat_bonus") {
                    resolve_target_placement(db, &socket_items, &best_id, "属性收益最高")
                } else {
                    AugmentPlacement::Unusable("暂无适配毕业装")
                }
            }
            "support_adjacent" | "support_all" => {
                if let Some(best_owned) = pick_best_support_owned(db, ctx) {
                    return AugmentPlacement::BestItem {
                        item_zh: db.item(&best_owned).map(|i| i.zh.clone()).unwrap_or_default(),
                        item_id: best_owned,
                        why_zh: "强化已有词条",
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
                    resolve_target_placement(db, &socket_items, best_id, "多孔位收益最高")
                } else {
                    AugmentPlacement::Unusable("暂无适配毕业装")
                }
            }
            other => {
                if !db.augment_item_synergies(other).is_empty() {
                    if let Some(best_id) = pick_best_id(&starred_eligible, other) {
                        return resolve_target_placement(db, &socket_items, &best_id, "适配强化");
                    }
                    return AugmentPlacement::Unusable("暂无适配毕业装");
                }
                if socket_items.is_empty() {
                    if ctx.round <= 4 && ctx.bag.iter().all(|b| db.item(b).is_none_or(|i| i.sockets == 0)) {
                        return AugmentPlacement::AnySocket;
                    }
                    return AugmentPlacement::Unusable("背包暂无空镶孔");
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
                    item_zh: db.item(&best_id).map(|i| i.zh.clone()).unwrap_or_default(),
                    why_zh: "必选充能",
                };
            }
            if let Some(best_id) = pick_best_id(&socket_items, "item_extra_charge") {
                return AugmentPlacement::BestItem {
                    item_id: best_id.to_string(),
                    item_zh: db.item(&best_id).map(|i| i.zh.clone()).unwrap_or_default(),
                    why_zh: "主动多一次充能",
                };
            }
            AugmentPlacement::Unusable("暂无适配毕业装")
        }
        "item_active_bonus" => {
            if let Some(best_id) = pick_best_id(&socket_items, "item_active_bonus") {
                AugmentPlacement::BestItem {
                    item_id: best_id.to_string(),
                    item_zh: db.item(&best_id).map(|i| i.zh.clone()).unwrap_or_default(),
                    why_zh: "强化主动效果",
                }
            } else {
                AugmentPlacement::Unusable("暂无适配毕业装")
            }
        }
        "item_stat_bonus" => {
            if let Some(best_id) = pick_best_id(&socket_items, "item_stat_bonus") {
                AugmentPlacement::BestItem {
                    item_id: best_id.to_string(),
                    item_zh: db.item(&best_id).map(|i| i.zh.clone()).unwrap_or_default(),
                    why_zh: "属性收益最高",
                }
            } else {
                AugmentPlacement::Unusable("暂无适配毕业装")
            }
        }
        "support_adjacent" | "support_all" => {
            if let Some(best_owned) = pick_best_support_owned(db, ctx) {
                return AugmentPlacement::BestItem {
                    item_zh: db.item(&best_owned).map(|i| i.zh.clone()).unwrap_or_default(),
                    item_id: best_owned,
                    why_zh: "强化已有词条",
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
                    item_zh: db.item(&best_id).map(|i| i.zh.clone()).unwrap_or_default(),
                    why_zh: "多孔位收益最高",
                }
            } else {
                AugmentPlacement::Unusable("暂无适配毕业装")
            }
        }
        other => {
            if !db.augment_item_synergies(other).is_empty() {
                if let Some(best_id) = pick_best_id(&socket_items, other) {
                    return AugmentPlacement::BestItem {
                        item_id: best_id.to_string(),
                        item_zh: db.item(&best_id).map(|i| i.zh.clone()).unwrap_or_default(),
                        why_zh: "适配强化",
                    };
                }
                return AugmentPlacement::Unusable("暂无适配毕业装");
            }
            if socket_items.is_empty() {
                if ctx.round <= 4 && ctx.bag.iter().all(|b| db.item(b).is_none_or(|i| i.sockets == 0)) {
                    return AugmentPlacement::AnySocket;
                }
                return AugmentPlacement::Unusable("背包暂无空镶孔");
            }
            AugmentPlacement::AnySocket
        }
    }
}

/// Score a standalone augment offer (right side of shop) or an augment attached to a shop part card.
/// - `is_target_part`: true when the part itself is already a needed component of the player's target build.
/// - `price`: actual shop price (for a part card, the full part+augment price; for standalone offer, the offer price).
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
    let affix_zh = affix
        .map(|a| sanitize_affix_label(&a.zh))
        .unwrap_or_else(|| "强化词条".to_string());
    let short = affix.map(|a| a.short.as_str()).unwrap_or(affix_id);

    let placement = evaluate_placement(db, ctx, affix_id);
    if matches!(placement, AugmentPlacement::Unusable(_)) {
        return AugmentEval {
            affix_id: affix_id.to_string(),
            affix_zh,
            tier,
            has_penalty,
            points: -9.0,
            pts_per_1000g: -9.0,
            is_high_value: false,
            placement,
            badge_zh: "强化不适配".to_string(),
        };
    }

    let is_passive_charge_synergy = short == "item_extra_charge"
        && matches!(
            &placement,
            AugmentPlacement::BestItem { item_id, .. }
                | AugmentPlacement::BestComponent { final_item_id: item_id, .. }
                | AugmentPlacement::ReserveForStarred { item_id, .. }
                if is_passive_charge_synergy_item(item_id)
        );

    // Bonus from verified empirical (augment x item) synergy when targeting a genuine compatible finished item.
    let item_synergy_bonus = match &placement {
        AugmentPlacement::BestItem { item_id, .. }
        | AugmentPlacement::BestComponent { final_item_id: item_id, .. }
        | AugmentPlacement::ReserveForStarred { item_id, .. } => db
            .augment_item_synergy(short, item_id)
            .map(|syn| (syn.wr_delta * 0.35).clamp(0.0, 2.0))
            .unwrap_or(0.0),
        _ => 0.0,
    };

    let t_idx = (tier as usize).min(4);
    let arch_aug_pts = db.arch_aug_win_points(ctx.hero_npc, ctx.archetype_id, short);
    let effective_arch_pts = if is_passive_charge_synergy {
        arch_aug_pts.max(0.0)
    } else {
        arch_aug_pts
    };
    let points = AUGMENT_BASE_POINTS
        + effective_arch_pts
        + TIER_POINTS[t_idx]
        + item_synergy_bonus
        + if has_penalty { ELDRITCH_PENALTY_POINTS } else { 0.0 }
        + if is_passive_charge_synergy { 4.5 } else { 0.0 };

    // For a target part you already want to buy, the marginal cost of the augment is only AUG_PREMIUM[tier]!
    let eff_price = if is_part_attachment && is_target_part {
        AUG_PREMIUM[t_idx].max(250)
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
    } else if is_part_attachment {
        // Attached augments on shop parts must be free of Eldritch penalty and genuinely
        // positive for the active hero/archetype.
        // - Rare/Legendary (tier >= 3): standard gold-bar gate.
        // - Common/Uncommon (tier <= 2): allowed ONLY for high-impact archetype core augments
        //   (`arch_aug_pts >= 4.0`) that clear a strict ROI bar (`>= 5.0` on target part, `>= 4.0` on non-target).
        if has_penalty || arch_aug_pts <= 0.0 {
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
        points > 0.0 && pts_per_1000g >= bar
    };

    let badge_zh = if is_passive_charge_synergy {
        match &placement {
            AugmentPlacement::BestItem { item_zh, .. } => format!("必选充能→{item_zh}"),
            AugmentPlacement::BestComponent { component_zh, final_item_zh, .. } => {
                format!("先装 {component_zh} (→{final_item_zh})")
            }
            AugmentPlacement::ReserveForStarred { item_zh, .. } => format!("买下留给 {item_zh}"),
            _ => "必选充能".to_string(),
        }
    } else if is_high_value {
        match &placement {
            AugmentPlacement::BestItem { item_zh, .. } => format!("装入 {item_zh}"),
            AugmentPlacement::BestComponent { component_zh, final_item_zh, .. } => {
                format!("先装 {component_zh} (→{final_item_zh})")
            }
            AugmentPlacement::ReserveForStarred { item_zh, .. } => format!("买下留给 {item_zh}"),
            _ => format!("优质强化·{}", tier_zh(tier)),
        }
    } else if points <= 0.0 {
        "强化一般".to_string()
    } else {
        format!("普通强化·{}", tier_zh(tier))
    };

    AugmentEval {
        affix_id: affix_id.to_string(),
        affix_zh,
        tier,
        has_penalty,
        points,
        pts_per_1000g,
        is_high_value,
        placement,
        badge_zh,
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
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            slot_filled_counts: None,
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
                AugmentPlacement::BestItem { item_id, why_zh, .. }
                    if item_id == "item_echo_sabre" && *why_zh == "必选充能"
            ),
            "expected BestItem(item_echo_sabre, 必选充能), got {:?}",
            eval_echo.placement
        );
        assert!(eval_echo.badge_zh.starts_with("必选充能→"));

        // 2. Bag has ONLY Ballista (passive CD, no active item!)
        let bag_ballista = vec!["item_dc_ballista".to_string()];
        let ctx_ballista = AugmentCtx {
            hero_npc: "npc_dota_hero_sniper",
            archetype_id: "",
            round: 10,
            bag: &bag_ballista,
            starred_targets: &[],
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
            slot_filled_counts: None,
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

        // 3. mom::augs::place parity check: Echo Sabre alone in bag must NOT return Nothing("no active")
        let mom_data = crate::core::midway::mom_engine::embedded_mom_data_zh();
        let mom_ctx = crate::core::midway::mom::build::Ctx {
            hero: "npc_dota_hero_legion_commander".to_string(),
            bag: vec!["item_echo_sabre".to_string()],
            round: 8,
            ..Default::default()
        };
        let p = crate::core::midway::mom::augs::place(
            mom_data,
            &mom_ctx,
            "item_dark_carnival_affix_item_extra_charge",
        );
        assert!(
            matches!(p, crate::core::midway::mom::augs::Place::Item(ref id, _) if id == "item_echo_sabre"),
            "mom::augs::place must target item_echo_sabre, got {p:?}"
        );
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

        // Core Chakram augments at T1/T2 on target and affordable non-target parts must highlight
        for short in ["shredder_chakram_damage", "shredder_chakram_level", "shredder_chakram_radius"] {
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

        // Eldritch penalty on T2 part attachment must still be blocked
        let cursed = evaluate_augment(&db, &ctx, "shredder_chakram_damage", 2, true, 1500, true, true);
        assert!(!cursed.is_high_value, "Penalized T2 part attachment must stay blocked");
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
                AugmentPlacement::ReserveForStarred { ref item_id, why_zh, .. }
                    if item_id != "item_kaya_and_sange" && why_zh == "留给大件"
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
                    has_shard: true,
                    has_scepter: true,
                    souvenirs: &[],
                    used_sockets: &[],
                    slot_filled_counts: None,
                };
                for a in db.raw.affixes.iter().filter(|a| {
                    a.pool != "EventNPC"
                        && a.pool != "Eldritch"
                        && a.pool != "Souvenir"
                        && (a.hero.is_empty() || a.hero == h.npc)
                }) {
                    total_pairs += 1;
                    let arch_pts = db.arch_aug_win_points(&h.npc, &arch.id, &a.short);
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
                        let is_passive_charge = matches!(
                            &st.placement,
                            AugmentPlacement::BestItem { why_zh, .. }
                                | AugmentPlacement::BestComponent { why_zh, .. }
                                | AugmentPlacement::ReserveForStarred { why_zh, .. }
                                if *why_zh == "必选充能"
                        );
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
        assert!(pin_hits[3] > 0 && pin_hits[3] * 100 < total_pairs * 60, "T3 worthy_pin should be selective (<60%)");
    }
}
