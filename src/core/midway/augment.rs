use crate::core::midway::data::MidwayDb;

/// Augment price premium added onto a shop part card by rarity tier (1..=4).
pub const AUG_PREMIUM: [i32; 5] = [0, 250, 500, 800, 1200];
/// Extra win points by augment rarity tier against common.
pub const TIER_POINTS: [f32; 5] = [0.0, 0.0, 0.9, 1.4, 1.8];
pub const AUGMENT_BASE_POINTS: f32 = 1.3;
pub const ELDRITCH_PENALTY_POINTS: f32 = -0.8;
pub const GOLD_BAR_NORMAL: f32 = 1.7;
pub const GOLD_BAR_LATE: f32 = 0.3;
const NAMED_ITEM_LEAD: f32 = 1.25;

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
    BestItem { item_id: String, item_zh: String, why_zh: &'static str },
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
    pub has_shard: bool,
    pub has_scepter: bool,
    pub souvenirs: &'a [String],
    /// Number of augments already socketed on each item id (if known).
    pub used_sockets: &'a [(String, i32)],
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

    // Collect owned items with free sockets (if bag has no finished items yet in R1-R3, still allow AnySocket so early shop parts with top augments aren't hidden).
    let mut socket_items: Vec<&str> = Vec::new();
    for id in ctx.bag {
        if let Some(it) = db.item(id) {
            let used = ctx
                .used_sockets
                .iter()
                .filter(|(k, _)| k == id)
                .map(|(_, c)| *c)
                .sum::<i32>();
            if it.sockets - used > 0 && !socket_items.contains(&id.as_str()) {
                socket_items.push(id.as_str());
            }
        }
    }

    if socket_items.is_empty() {
        // Early game (no completed socketed item yet) still allows buying a great augment-bearing part.
        if ctx.round <= 4 && ctx.bag.iter().all(|b| db.item(b).is_none_or(|i| i.sockets == 0)) {
            return AugmentPlacement::AnySocket;
        }
        return AugmentPlacement::Unusable("背包暂无空镶孔");
    }

    if a.pool != "Item" {
        return AugmentPlacement::AnySocket;
    }

    let pick_best = |scored: Vec<(&str, f32)>, why_zh: &'static str, none_zh: &'static str| {
        let mut v: Vec<(&str, f32)> = scored.into_iter().filter(|x| x.1 > 0.0).collect();
        v.sort_by(|x, y| y.1.total_cmp(&x.1));
        match v.as_slice() {
            [] => AugmentPlacement::Unusable(none_zh),
            [(id, _)] => AugmentPlacement::BestItem {
                item_id: (*id).to_string(),
                item_zh: db.item(id).map(|i| i.zh.clone()).unwrap_or_default(),
                why_zh,
            },
            [(id1, s1), (_, s2), ..] if *s1 >= *s2 * NAMED_ITEM_LEAD => AugmentPlacement::BestItem {
                item_id: (*id1).to_string(),
                item_zh: db.item(id1).map(|i| i.zh.clone()).unwrap_or_default(),
                why_zh,
            },
            _ => AugmentPlacement::AnySocket,
        }
    };

    let item_active_cd = |id: &str, it: &crate::core::midway::data::MidwayItem| -> (bool, f32) {
        if it.active || it.cooldown > 0.0 {
            (it.active, it.cooldown)
        } else if let Some(mi) = crate::core::midway::mom_engine::embedded_mom_data_zh().item(id) {
            (mi.active, mi.cooldown as f32)
        } else {
            (false, 0.0)
        }
    };

    match a.short.as_str() {
        "item_stat_bonus" => pick_best(
            socket_items
                .iter()
                .filter_map(|&id| {
                    let it = db.item(id)?;
                    let (active, _) = item_active_cd(id, it);
                    Some((id, it.cost as f32 * if active { 0.7 } else { 1.0 }))
                })
                .collect(),
            "属性收益最高",
            "无属性装可镶嵌",
        ),
        "item_active_bonus" => pick_best(
            socket_items
                .iter()
                .filter_map(|&id| {
                    let it = db.item(id)?;
                    let (active, cooldown) = item_active_cd(id, it);
                    Some((id, if active && cooldown > 0.0 { it.cost as f32 } else { 0.0 }))
                })
                .collect(),
            "强化主动效果",
            "暂无主动装备",
        ),
        "item_extra_charge" => {
            // Passive-CD charge synergy items (#37998/#38302) receive top priority over normal active items.
            let mut passive_hits: Vec<(&str, f32)> = socket_items
                .iter()
                .filter_map(|&id| {
                    if !is_passive_charge_synergy_item(id) {
                        return None;
                    }
                    let it = db.item(id)?;
                    Some((id, 100_000.0 + it.cost as f32))
                })
                .collect();
            if !passive_hits.is_empty() {
                passive_hits.sort_by(|x, y| y.1.total_cmp(&x.1));
                let (best_id, _) = passive_hits[0];
                return AugmentPlacement::BestItem {
                    item_id: best_id.to_string(),
                    item_zh: db.item(best_id).map(|i| i.zh.clone()).unwrap_or_default(),
                    why_zh: "必选充能",
                };
            }
            pick_best(
                socket_items
                    .iter()
                    .filter_map(|&id| {
                        let it = db.item(id)?;
                        let (active, cooldown) = item_active_cd(id, it);
                        let s = if active && cooldown > 0.0 {
                            it.cost as f32 * cooldown.min(60.0) / 30.0
                        } else {
                            0.0
                        };
                        Some((id, s))
                    })
                    .collect(),
                "主动多一次充能",
                "暂无主动装备",
            )
        }
        _ => AugmentPlacement::AnySocket,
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
            AugmentPlacement::BestItem { item_id, .. } if is_passive_charge_synergy_item(item_id)
        );

    let t_idx = (tier as usize).min(4);
    let arch_aug_pts = db.arch_aug_win_points(ctx.hero_npc, ctx.archetype_id, short);
    let points = AUGMENT_BASE_POINTS
        + arch_aug_pts
        + TIER_POINTS[t_idx]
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
        // Attached augments on shop parts must be at least Rare/Purple (tier >= 3),
        // free of Eldritch penalty, and genuinely positive for the active hero/archetype.
        if tier < 3 || has_penalty || arch_aug_pts <= 0.0 {
            false
        } else if is_target_part {
            points >= 1.8 && pts_per_1000g >= bar
        } else {
            // Non-target shop part carrying a strong augment: must beat gold bar AND have strong absolute points.
            points >= 2.2 && pts_per_1000g >= bar
        }
    } else {
        points > 0.0 && pts_per_1000g >= bar
    };

    let badge_zh = if is_passive_charge_synergy {
        match &placement {
            AugmentPlacement::BestItem { item_zh, .. } => format!("必选充能→{item_zh}"),
            _ => "必选充能".to_string(),
        }
    } else if is_high_value {
        match &placement {
            AugmentPlacement::BestItem { item_zh, .. } => {
                format!("优质强化·{}→{}", tier_zh(tier), item_zh)
            }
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
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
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
            has_shard: false,
            has_scepter: false,
            souvenirs: &[],
            used_sockets: &[],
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
}
