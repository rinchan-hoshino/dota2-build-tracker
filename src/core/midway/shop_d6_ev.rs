//! Stage 2C: Difficulty 6 Unified `EV / Gold` Valuation, Dynamic Life Pricing,
//! Anti-Bankruptcy Pin/Reroll Reserve, Early Transition Injection, and Survival Flex Activation.

use crate::core::midway::data::{Archetype, MidwayDb};

/// Default Difficulty 6 baseline life price (gold) when live shop OCR misses the life card price.
pub const DIFF6_DEFAULT_LIFE_PRICE: i32 = 800;

/// Difficulty 6 survival risk percentage-points (`life_risk_pp`) for buying +1 life.
/// Replaces legacy dead rules (`lp > 1400` silent skip, `lives == 2` only R14+).
pub fn diff6_life_risk_pp(lives: i32, eff_round: i32, is_pre_boss: bool) -> f32 {
    let r = eff_round.clamp(1, 15);
    match lives {
        ..=0 => {
            if is_pre_boss {
                8.5
            } else {
                7.2
            }
        }
        1 => {
            let base = if r >= 12 {
                5.4
            } else if r >= 8 {
                4.8
            } else {
                4.2
            };
            if is_pre_boss { base + 1.0 } else { base }
        }
        2 => {
            // In Difficulty 6, 2 lives entering mid/late boss waves is still lethal against burst,
            // while early non-boss rounds (R1..=R5) prioritize snowballing core items first.
            if r >= 14 {
                3.2
            } else if is_pre_boss && r >= 6 {
                2.8
            } else if r >= 10 {
                2.3
            } else if r >= 6 {
                1.5
            } else {
                0.9
            }
        }
        3 => {
            // 4-heart max-life perk unlocked: modest insurance value pre-boss / R14+
            if r >= 14 {
                1.6
            } else if is_pre_boss && r >= 10 {
                1.2
            } else {
                0.5
            }
        }
        _ => 0.0,
    }
}

/// Unified Difficulty 6 `EV / Gold` score for buying +1 life:
/// `life_ev_per_gold = (life_risk_pp(lives, eff_round, is_pre_boss) * 500.0) / eff_life_price`.
/// Scales naturally with dynamic life price (never silently drops 1-life at `lp > 1400`!).
pub fn diff6_life_ev_per_gold(
    lives: i32,
    eff_round: i32,
    is_pre_boss: bool,
    eff_life_price: i32,
) -> f32 {
    let pp = diff6_life_risk_pp(lives, eff_round, is_pre_boss);
    if pp <= 0.0 {
        return 0.0;
    }
    (pp * 500.0) / (eff_life_price.max(250) as f32)
}

/// Dynamic Difficulty 6 penalty (in win-rate points) for Asmodeal's `-1 max life` item trade
/// (`advise.rs`), replacing static `tune::LIFE_POINTS[1]`.
pub fn diff6_asmodeal_max_life_penalty(lives: i32, base_life_price: i32) -> f64 {
    let price_scale = (base_life_price.max(400) as f64 / DIFF6_DEFAULT_LIFE_PRICE as f64).clamp(0.75, 2.5);
    let base_pp = match lives {
        ..=1 => 7.5,
        2 => 4.8,
        3 => 3.4,
        _ => 2.4, // 4-heart max-life perk cushion
    };
    base_pp * price_scale
}

/// Compute unified `EV / Gold` priority for a standalone right-column augment offer so high-tier
/// core T3/T4 augments compete fairly alongside equipment completions, parts, LTOs, and extra lives
/// instead of being starved by ordinary secondary equipment parts.
pub fn diff6_augment_ev_per_gold(net_ev_gold: f32, eff_price: i32, tier: u8, is_passive_charge: bool) -> f32 {
    let denom = eff_price.max(250) as f32;
    let base_ratio = net_ev_gold / denom;
    let tier_bonus = match tier {
        4 => 0.35,
        3 => 0.18,
        _ => 0.0,
    };
    let charge_bonus = if is_passive_charge { 0.45 } else { 0.0 };
    base_ratio + tier_bonus + charge_bonus
}

/// Anti-bankruptcy reroll floor (`min_after`) when `lives <= 1` (unbought) or pre-boss `lives <= 2`
/// (unbought): forces post-reroll gold to stay `>= eff_life_price` so the player is NEVER baited
/// into rerolling away their life-buying gold before a boss wave.
pub fn diff6_survival_reroll_floor(
    base_min_after: i32,
    lives: i32,
    life_bought: bool,
    life_max: bool,
    eff_life_price: Option<i32>,
    is_pre_boss: bool,
) -> i32 {
    if life_bought || life_max {
        return base_min_after;
    }
    let Some(lp) = eff_life_price.filter(|&p| p > 0) else {
        return base_min_after;
    };
    let needs_life_floor = lives <= 1 || (is_pre_boss && lives <= 2);
    if needs_life_floor {
        base_min_after.max(lp)
    } else {
        base_min_after
    }
}

/// Active dynamic slot injections exposed for both the Shop decision engine and Stage 2B GPUI sidebar:
/// - `early_transitions`: `<= 2500g` tempo/farming transitions injected during R1–R5 when `kit0`'s
///   first two items are both `> 3500g` and no big core item is completed yet.
/// - `survival_flex_slots`: defensive/lifesteal flex items promoted into slots 5–6 when `kit0` is a
///   zero-survival glass cannon or when live `lives <= 1` / pre-boss survival gap triggers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveDynamicSlots {
    pub early_transitions: Vec<String>,
    pub survival_flex_slots: Vec<String>,
    pub triggered_early_tempo: bool,
    pub triggered_survival_flex: bool,
}

/// Returns true if an item ID provides meaningful Difficulty 6 survival / sustain / defensive save.
pub fn is_survival_or_sustain_item(item_id: &str) -> bool {
    matches!(
        item_id,
        "item_black_king_bar"
            | "item_satanic"
            | "item_bloodstone"
            | "item_eternal_shroud"
            | "item_wind_waker"
            | "item_cyclone"
            | "item_sphere"
            | "item_shivas_guard"
            | "item_assault"
            | "item_heart"
            | "item_crimson_guard"
            | "item_pipe"
            | "item_guardian_greaves"
            | "item_aeon_disk"
            | "item_glimmer_cape"
            | "item_lotus_orb"
            | "item_blade_mail"
            | "item_vanguard"
            | "item_vladmir"
            | "item_sange_and_yasha"
            | "item_kaya_and_sange"
            | "item_hurricane_pike"
            | "item_manta"
            | "item_dc_paladin_sword"
            | "item_dc_minotaur_horn"
            | "item_dc_arcanists_armor"
            | "item_dc_giants_ring"
            | "item_dc_trident"
            | "item_vampire_fangs"
            | "item_mask_of_madness"
            | "item_berserkers_sabatons"
    )
}

/// Compute `ActiveDynamicSlots` for a hero archetype's primary kit in Difficulty 6.
#[allow(clippy::too_many_arguments)]
pub fn compute_active_dynamic_slots(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    role: Archetype,
    kit_items: &[String],
    flex_items: &[String],
    bag: &[String],
    round: i32,
    lives: i32,
    is_pre_boss: bool,
) -> ActiveDynamicSlots {
    let mut out = ActiveDynamicSlots::default();

    // 1. Early-game tempo transition injection (R1..=R5):
    // Trigger when kit0's first two items are both > 3500g and player hasn't finished any >3500g kit item yet.
    let first_two_expensive = kit_items.len() >= 2
        && kit_items[..2]
            .iter()
            .all(|id| db.item(id).is_some_and(|it| it.cost > 3500));
    let has_finished_big_core = kit_items.iter().any(|id| {
        db.item(id).is_some_and(|it| it.cost > 3500) && bag.iter().any(|b| b == id)
    });
    if (1..=5).contains(&round) && first_two_expensive && !has_finished_big_core {
        if let Some(arch) = db.build_archetype(hero_npc, arch_id) {
            for tr in &arch.transitions {
                if out.early_transitions.len() >= 2 {
                    break;
                }
                if kit_items.iter().any(|k| k == &tr.item_id)
                    || bag.iter().any(|b| b == &tr.item_id)
                {
                    continue;
                }
                if db.item(&tr.item_id).is_some_and(|it| it.cost > 0 && it.cost <= 2500) {
                    out.early_transitions.push(tr.item_id.clone());
                }
            }
        }
        out.triggered_early_tempo = !out.early_transitions.is_empty();
    }

    // 2. Difficulty 6 glass-cannon / low-life survival flex activation (slots 5-6):
    let kit_has_survival = kit_items.iter().any(|id| is_survival_or_sustain_item(id));
    let bag_has_survival = bag.iter().any(|id| is_survival_or_sustain_item(id));
    let survival_gap = (!kit_has_survival && !bag_has_survival)
        || (lives <= 1 && !bag_has_survival)
        || (is_pre_boss && round >= 6 && lives <= 2 && !bag_has_survival);

    if survival_gap {
        // Prefer survival items already listed in this kit's `flex_items`
        for fid in flex_items {
            if out.survival_flex_slots.len() >= 2 {
                break;
            }
            if is_survival_or_sustain_item(fid)
                && !kit_items.iter().any(|k| k == fid)
                && !bag.iter().any(|b| b == fid)
                && !out.survival_flex_slots.iter().any(|s| s == fid)
            {
                out.survival_flex_slots.push(fid.clone());
            }
        }
        // Fallback to role-matched core Difficulty 6 survival items if `flex_items` had none
        if out.survival_flex_slots.is_empty() {
            let defaults: &[&str] = match role {
                Archetype::Physical => &["item_satanic", "item_black_king_bar"],
                Archetype::Magic => &["item_bloodstone", "item_eternal_shroud", "item_wind_waker"],
                Archetype::Frontline => &["item_shivas_guard", "item_eternal_shroud"],
                Archetype::Support => &["item_wind_waker", "item_glimmer_cape"],
            };
            for &did in defaults {
                if out.survival_flex_slots.len() >= 2 {
                    break;
                }
                if db.item(did).is_some()
                    && !kit_items.iter().any(|k| k == did)
                    && !bag.iter().any(|b| b == did)
                {
                    out.survival_flex_slots.push(did.to_string());
                }
            }
        }
        out.triggered_survival_flex = !out.survival_flex_slots.is_empty();
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::recommend::build_recommendation_board_for_archetype;
    use crate::core::midway::shop::{
        derive_active_targets, plan_shop_overlay_with_modes, HighlightKind, NormRect,
        ShopPlanInput, ShopPlanOffer,
    };
    use crate::core::model::MidwaySectionMode;
    use std::collections::HashSet;

    #[test]
    fn diff6_life_valuation_never_silently_drops_1life_above_1400g_and_scales_preboss_2life() {
        // Legacy bug: lp=1600g at 1 life silently dropped below 2.5/k threshold!
        let ev_1life_1600 = diff6_life_ev_per_gold(1, 9, false, 1600);
        assert!(ev_1life_1600 > 1.4, "1-life at 1600g must remain high EV: {ev_1life_1600}");

        // 2 lives before a boss wave (R7/R11) at 800g must outrank R5 non-boss 2 lives
        let ev_2life_r7_preboss = diff6_life_ev_per_gold(2, 7, true, 800);
        let ev_2life_r5_safe = diff6_life_ev_per_gold(2, 5, false, 800);
        assert!(ev_2life_r7_preboss >= 1.35, "pre-boss 2-life EV={ev_2life_r7_preboss}");
        assert!(ev_2life_r5_safe < 1.0, "early safe 2-life EV={ev_2life_r5_safe}");

        // Asmodeal max-life penalty scales monotonically with fewer lives
        let pen_1 = diff6_asmodeal_max_life_penalty(1, 800);
        let pen_2 = diff6_asmodeal_max_life_penalty(2, 800);
        let pen_4 = diff6_asmodeal_max_life_penalty(4, 800);
        assert!(pen_1 > pen_2 && pen_2 > pen_4);
    }

    #[test]
    fn pinned_god_augment_and_low_life_prevent_bankrupt_reroll() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let empty = HashSet::new();
        let forced = std::collections::HashMap::new();
        let board = build_recommendation_board_for_archetype(
            &db,
            "npc_dota_hero_marci",
            Archetype::Physical,
            "marci_unleash",
            &[],
            &empty,
            &empty,
            &forced,
        );
        let bag = vec!["item_echo_sabre".to_string()];
        let targets = derive_active_targets(&board, &db, 9);

        let rect_aug = NormRect { x: 0.72, y: 0.34, w: 0.14, h: 0.12 };
        let rect_life = NormRect { x: 0.72, y: 0.73, w: 0.14, h: 0.10 };
        let rect_reroll = NormRect { x: 0.48, y: 0.81, w: 0.10, h: 0.03 };

        // Scenario: R9 (pre-boss), 2 lives, life=800g (unbought because gold=750g),
        // pinned right-column T4 augment costs 1800g, paid reroll costs 100g -> MUST NOT prompt paid reroll!
        let scene = plan_shop_overlay_with_modes(
            ShopPlanInput {
                db: &db,
                board: &board,
                targets: &targets,
                bag: &bag,
                item_slots: None,
                starred_targets: &[],
                pinned_extra_items: &[],
                starred_augments: &[],
                gold: 750,
                round: 9,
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
                columns: vec![],
                crafts: vec![],
                offers: vec![ShopPlanOffer {
                    item_id: "item_dark_carnival_affix_item_extra_charge".into(),
                    price: 1800,
                    was_price: 1800,
                    lto: false,
                    tier: 4,
                    has_penalty: false,
                    rect: rect_aug,
                }],
                aug_pinned: Some(true),
                first_aug_rect: Some(rect_aug),
                life_offer: Some((800, false, rect_life)),
                reroll: Some((100, 0, rect_reroll)),
                unread: 0,
                unread_elapsed_ms: 0,
            },
            MidwaySectionMode::Kit,
            MidwaySectionMode::Kit,
        );
        assert!(
            !scene.show_reroll_hint,
            "Paid reroll MUST be blocked when pre-boss 2-life floor (800g) & pinned T4 aug reserve apply! boxes={:?}",
            scene.boxes
        );
        assert!(
            !scene.boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy),
            "Nothing affordable at 750g"
        );
    }

    #[test]
    fn dynamic_slots_inject_early_transitions_and_glass_cannon_survival_flex() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let expensive_glass_kit = vec![
            "item_greater_crit".to_string(), // >3500g
            "item_butterfly".to_string(),    // >3500g
            "item_monkey_king_bar".to_string(),
            "item_mjollnir".to_string(),
            "item_silver_edge".to_string(),
            "item_swift_blink".to_string(),
        ];
        let flex = vec!["item_satanic".to_string(), "item_black_king_bar".to_string()];
        let dyn_slots = compute_active_dynamic_slots(
            &db,
            "npc_dota_hero_sniper",
            "sniper_phys",
            Archetype::Physical,
            &expensive_glass_kit,
            &flex,
            &[],
            2,
            3,
            false,
        );
        assert!(dyn_slots.triggered_survival_flex, "glass-cannon kit must activate survival flex slots");
        assert!(dyn_slots.survival_flex_slots.iter().any(|s| s == "item_satanic"));
    }
}
