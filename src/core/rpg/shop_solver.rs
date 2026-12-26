//! Real-time gold + inventory + shop optimal purchase sequence solver & trio (3-pick-1) decider (Spec §2.2, §2.4, §3.2).

use std::collections::HashMap;

use crate::core::rpg::catalog::RpgCatalogDb;
use crate::core::rpg::tracker::BuildTracker;
use crate::core::vision::PixelRect;

pub const ICON_CONFIDENCE_THRESHOLD: f32 = 0.72;
pub const PRICE_CONFIDENCE_THRESHOLD: f32 = 0.75;

#[derive(Debug, Clone)]
pub struct ShopCardObservation {
    pub slot_idx: u8,
    pub screen_rect: PixelRect,
    pub item_id: Option<String>,
    pub icon_confidence: f32,
    pub price: Option<u32>,
    pub price_confidence: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopAction {
    FinishNow,
    BuyOrder(u8),
    LockDeficit { missing_gold: u32 },
    Reroll,
    Uncertain,
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopDecision {
    pub slot_idx: u8,
    pub action: ShopAction,
    pub badge_text: String,
    pub reason: String,
    pub target_item_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayBadgeStyle {
    EmeraldFinish,
    BronzePrimary,
    BronzeLock,
    CrimsonAvoid,
    IronUncertain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayBadge {
    pub rect: PixelRect,
    pub highlight_card: bool,
    pub style: OverlayBadgeStyle,
    pub action_label: String,
    pub short_reason: String,
}

#[derive(Debug, Clone)]
pub struct ShopSolveResult {
    pub decisions: Vec<ShopDecision>,
    pub badges: Vec<OverlayBadge>,
    pub recommend_reroll: bool,
    pub total_spend: u32,
    pub remaining_gold: u32,
}

/// Solve optimal buy/finish/lock/reroll sequence for the currently visible shop cards.
/// Strictly guarantees:
/// - Any card with `item_id.is_none() || icon_confidence < 0.72 || price.is_none() || price_confidence < 0.75`
///   receives `ShopAction::Uncertain` (`?`, `未识清`).
/// - Sum of prices of all `FinishNow` + `BuyOrder(_)` cards is strictly `<= available_gold`.
pub fn solve_shop(
    db: &RpgCatalogDb,
    tracker: &BuildTracker,
    cards: &[ShopCardObservation],
    available_gold: u32,
    reroll_cost: u32,
) -> ShopSolveResult {
    let mut decisions: Vec<ShopDecision> = Vec::with_capacity(cards.len());
    let mut badges: Vec<OverlayBadge> = Vec::new();

    // Determine remaining needed components for the active archetype
    let active_arch = tracker
        .active_archetype_id()
        .and_then(|aid| db.archetype(aid));

    // Track per-target missing counts and whether a single purchase finishes that target
    struct TargetNeed {
        target_id: String,
        is_antique: bool,
        priority_idx: usize,
        missing: Vec<String>,
    }

    let mut target_needs: Vec<TargetNeed> = Vec::new();
    if let Some(arch) = active_arch {
        let mut owned = RpgCatalogDb::owned_multiset(&tracker.owned_items);
        for (idx, tid) in arch.target_items.iter().enumerate() {
            let prog = db.compute_recipe_progress(tid, &mut owned);
            if !prog.owned_target {
                let is_antique = db.item(tid).map(|i| i.is_antique).unwrap_or(false);
                target_needs.push(TargetNeed {
                    target_id: tid.clone(),
                    is_antique,
                    priority_idx: idx,
                    missing: prog.missing_components,
                });
            }
        }
    }

    // First pass: classify uncertain cards and gather valid candidates
    #[derive(Clone)]
    struct CandidateCard {
        card_idx: usize,
        slot_idx: u8,
        item_id: String,
        price: u32,
        rect: PixelRect,
        is_finish: bool,
        is_antique_target: bool,
        target_priority: usize,
        target_item_id: Option<String>,
        reason: String,
    }

    let mut uncertain_slots: HashMap<usize, ShopDecision> = HashMap::new();
    let mut candidates: Vec<CandidateCard> = Vec::new();

    for (idx, card) in cards.iter().enumerate() {
        let confident_icon =
            card.item_id.is_some() && card.icon_confidence >= ICON_CONFIDENCE_THRESHOLD;
        let confident_price =
            card.price.is_some() && card.price_confidence >= PRICE_CONFIDENCE_THRESHOLD;

        if !confident_icon || !confident_price {
            let dec = ShopDecision {
                slot_idx: card.slot_idx,
                action: ShopAction::Uncertain,
                badge_text: "?".into(),
                reason: "未识清".into(),
                target_item_id: None,
            };
            badges.push(OverlayBadge {
                rect: card.screen_rect,
                highlight_card: false,
                style: OverlayBadgeStyle::IronUncertain,
                action_label: "?".into(),
                short_reason: "未识清".into(),
            });
            uncertain_slots.insert(idx, dec);
            continue;
        }

        let item_id = card.item_id.as_ref().unwrap();
        let price = card.price.unwrap();

        // Check if this card matches any needed target or missing component
        let mut matched: Option<(bool, bool, usize, String, String)> = None;
        for tn in &target_needs {
            if &tn.target_id == item_id {
                let reason = if tn.is_antique {
                    "即合古董".into()
                } else {
                    "核心成品".into()
                };
                matched = Some((true, tn.is_antique, tn.priority_idx, tn.target_id.clone(), reason));
                break;
            }
            if tn.missing.contains(item_id) {
                let is_last = tn.missing.len() == 1;
                let reason = if is_last && tn.is_antique {
                    "即合古董".into()
                } else if is_last {
                    "齐件成型".into()
                } else if tn.is_antique {
                    "古董配件".into()
                } else {
                    db.item(item_id)
                        .map(|d| d.short_tag.clone())
                        .filter(|t| !t.is_empty() && t.chars().count() <= 8)
                        .unwrap_or_else(|| "路线配件".into())
                };
                matched = Some((is_last, tn.is_antique, tn.priority_idx, tn.target_id.clone(), reason));
                break;
            }
        }

        if let Some((is_finish, is_antique_target, target_priority, target_id, reason)) = matched {
            candidates.push(CandidateCard {
                card_idx: idx,
                slot_idx: card.slot_idx,
                item_id: item_id.clone(),
                price,
                rect: card.screen_rect,
                is_finish,
                is_antique_target,
                target_priority,
                target_item_id: Some(target_id),
                reason,
            });
        }
    }

    // Sort candidates: FinishNow first, then antique targets, then earlier target_priority, then cheaper price
    candidates.sort_by(|a, b| {
        b.is_finish
            .cmp(&a.is_finish)
            .then_with(|| b.is_antique_target.cmp(&a.is_antique_target))
            .then_with(|| a.target_priority.cmp(&b.target_priority))
            .then_with(|| a.price.cmp(&b.price))
            .then_with(|| a.slot_idx.cmp(&b.slot_idx))
    });

    // Track remaining missing counts so duplicate shop cards don't overbuy beyond needed count
    let mut need_counts: HashMap<String, usize> = HashMap::new();
    for tn in &target_needs {
        *need_counts.entry(tn.target_id.clone()).or_insert(0) += 1;
        for m in &tn.missing {
            *need_counts.entry(m.clone()).or_insert(0) += 1;
        }
    }

    let mut remaining_gold = available_gold;
    let mut total_spend = 0u32;
    let mut buy_rank: u8 = 0;
    let mut decided_map: HashMap<usize, ShopDecision> = uncertain_slots;
    let mut any_valuable = false;

    for cand in candidates {
        let needed_left = need_counts.get(&cand.item_id).copied().unwrap_or(0);
        if needed_left == 0 {
            continue;
        }

        if cand.price <= remaining_gold {
            remaining_gold -= cand.price;
            total_spend += cand.price;
            *need_counts.entry(cand.item_id.clone()).or_insert(0) = needed_left - 1;
            any_valuable = true;

            if cand.is_finish {
                let dec = ShopDecision {
                    slot_idx: cand.slot_idx,
                    action: ShopAction::FinishNow,
                    badge_text: "合!".into(),
                    reason: cand.reason.clone(),
                    target_item_id: cand.target_item_id.clone(),
                };
                badges.push(OverlayBadge {
                    rect: cand.rect,
                    highlight_card: true,
                    style: OverlayBadgeStyle::EmeraldFinish,
                    action_label: "合!".into(),
                    short_reason: cand.reason,
                });
                decided_map.insert(cand.card_idx, dec);
            } else if buy_rank < 3 {
                buy_rank += 1;
                let badge_text = format!("买 {buy_rank}");
                let dec = ShopDecision {
                    slot_idx: cand.slot_idx,
                    action: ShopAction::BuyOrder(buy_rank),
                    badge_text: badge_text.clone(),
                    reason: cand.reason.clone(),
                    target_item_id: cand.target_item_id.clone(),
                };
                badges.push(OverlayBadge {
                    rect: cand.rect,
                    highlight_card: false,
                    style: OverlayBadgeStyle::BronzePrimary,
                    action_label: badge_text,
                    short_reason: cand.reason,
                });
                decided_map.insert(cand.card_idx, dec);
            } else {
                // Already assigned 3 buys; skip additional buys to keep HUD clean
                remaining_gold += cand.price;
                total_spend -= cand.price;
            }
        } else {
            let missing_gold = cand.price - remaining_gold;
            any_valuable = true;
            let badge_text = format!("锁 -{missing_gold}g");
            let dec = ShopDecision {
                slot_idx: cand.slot_idx,
                action: ShopAction::LockDeficit { missing_gold },
                badge_text: badge_text.clone(),
                reason: "先锁差钱".into(),
                target_item_id: cand.target_item_id.clone(),
            };
            badges.push(OverlayBadge {
                rect: cand.rect,
                highlight_card: false,
                style: OverlayBadgeStyle::BronzeLock,
                action_label: badge_text,
                short_reason: "先锁差钱".into(),
            });
            decided_map.insert(cand.card_idx, dec);
        }
    }

    for (idx, card) in cards.iter().enumerate() {
        if let Some(dec) = decided_map.remove(&idx) {
            decisions.push(dec);
        } else {
            decisions.push(ShopDecision {
                slot_idx: card.slot_idx,
                action: ShopAction::Skip,
                badge_text: String::new(),
                reason: String::new(),
                target_item_id: None,
            });
        }
    }

    let recommend_reroll = !any_valuable && !cards.is_empty() && available_gold >= reroll_cost;

    ShopSolveResult {
        decisions,
        badges,
        recommend_reroll,
        total_spend,
        remaining_gold,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrioCardKind {
    Souvenir,
    Affix,
}

#[derive(Debug, Clone)]
pub struct TrioCardObservation {
    pub slot_idx: u8,
    pub screen_rect: PixelRect,
    pub kind: TrioCardKind,
    pub id: Option<String>,
    pub confidence: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrioRank {
    Primary,
    Secondary,
    Avoid,
    Uncertain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrioDecision {
    pub slot_idx: u8,
    pub rank: TrioRank,
    pub badge_text: String,
    pub reason: String,
    pub badge: OverlayBadge,
}

/// Decide primary / secondary / avoid / uncertain tags for a 3-pick-1 souvenir or affix popup.
pub fn solve_trio(
    db: &RpgCatalogDb,
    tracker: &BuildTracker,
    cards: &[TrioCardObservation],
) -> Vec<TrioDecision> {
    let active_arch = tracker.active_archetype_id();
    // (card_idx, score, short_tag, has_synergy_or_anchor)
    let mut scored: Vec<(usize, f32, String, bool)> = Vec::new();
    let mut uncertain: HashMap<usize, TrioDecision> = HashMap::new();

    for (idx, c) in cards.iter().enumerate() {
        if c.id.is_none() || c.confidence < ICON_CONFIDENCE_THRESHOLD {
            let badge = OverlayBadge {
                rect: c.screen_rect,
                highlight_card: false,
                style: OverlayBadgeStyle::IronUncertain,
                action_label: "?".into(),
                short_reason: "未识清".into(),
            };
            uncertain.insert(
                idx,
                TrioDecision {
                    slot_idx: c.slot_idx,
                    rank: TrioRank::Uncertain,
                    badge_text: "?".into(),
                    reason: "未识清".into(),
                    badge,
                },
            );
            continue;
        }

        let cid = c.id.as_ref().unwrap();
        let (score, tag, has_synergy) = match c.kind {
            TrioCardKind::Souvenir => {
                if let Some(s) = db.souvenir(cid) {
                    let mut sc = s.d5_winrate;
                    let mut syn = s.is_route_anchor;
                    if let Some(aid) = active_arch {
                        if let Some(&(_, w)) = s.archetype_weights.iter().find(|(k, _)| k == aid) {
                            sc += w * 0.25;
                            if w >= 0.35 {
                                syn = true;
                            }
                        }
                    }
                    // Hero-exclusive signature souvenir gets a clear synergy boost
                    if s.hero_id.is_some() && s.hero_id == tracker.hero_id {
                        sc += 0.08;
                        syn = true;
                    }
                    if s.is_route_anchor {
                        sc += 0.04;
                    }
                    (sc, s.short_tag.clone(), syn)
                } else {
                    (0.40, "通用备选".into(), false)
                }
            }
            TrioCardKind::Affix => {
                if let Some(a) = db.affix(cid) {
                    let mut sc = 0.45 + (a.tier as f32) * 0.03;
                    let mut syn = false;
                    if let Some(aid) = active_arch {
                        if let Some(&(_, w)) = a.archetype_weights.iter().find(|(k, _)| k == aid) {
                            sc += w * 0.25;
                            if w >= 0.35 {
                                syn = true;
                            }
                        }
                    }
                    (sc, a.short_tag.clone(), syn)
                } else {
                    (0.40, "通用强化".into(), false)
                }
            }
        };
        scored.push((idx, score, tag, has_synergy));
    }

    scored.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });

    let best_score = scored.first().map(|s| s.1).unwrap_or(0.0);
    let mut ranked_map: HashMap<usize, TrioDecision> = uncertain;
    for (rank_pos, (idx, score, tag, has_synergy)) in scored.into_iter().enumerate() {
        let c = &cards[idx];
        let clearly_off_build = !has_synergy && (best_score - score) >= 0.14;
        let (rank, badge_text, style, highlight, reason) = if rank_pos == 0 {
            (
                TrioRank::Primary,
                "主推".to_string(),
                OverlayBadgeStyle::BronzePrimary,
                true,
                if tag.chars().count() <= 8 && !tag.is_empty() {
                    tag
                } else {
                    "契合本流".into()
                },
            )
        } else if score < 0.48 || clearly_off_build {
            (
                TrioRank::Avoid,
                "避坑".to_string(),
                OverlayBadgeStyle::CrimsonAvoid,
                false,
                "与本流冲突".into(),
            )
        } else {
            (
                TrioRank::Secondary,
                "备选".to_string(),
                OverlayBadgeStyle::BronzeLock,
                false,
                if tag.chars().count() <= 8 && !tag.is_empty() {
                    tag
                } else {
                    "缺保命可拿".into()
                },
            )
        };
        let badge = OverlayBadge {
            rect: c.screen_rect,
            highlight_card: highlight,
            style,
            action_label: badge_text.clone(),
            short_reason: reason.clone(),
        };
        ranked_map.insert(
            idx,
            TrioDecision {
                slot_idx: c.slot_idx,
                rank,
                badge_text,
                reason,
                badge,
            },
        );
    }

    (0..cards.len())
        .filter_map(|i| ranked_map.remove(&i))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::rpg::catalog::{
        ArchetypePlan, RpgCatalog, RpgHeroEntry, RpgItemDef, RPG_CATALOG_SCHEMA_VERSION,
    };
    use crate::core::rpg::copy_lint::{lint_shop_decisions, lint_trio_decisions};
    use proptest::prelude::*;

    fn solver_db() -> RpgCatalogDb {
        RpgCatalogDb::from_catalog(RpgCatalog {
            schema_version: RPG_CATALOG_SCHEMA_VERSION,
            game_patch: "7.42a".into(),
            updated_at: "2026-12-25".into(),
            attribution: "MIT".into(),
            reroll_base_cost: 150,
            heroes: vec![RpgHeroEntry {
                hero_id: 22,
                npc_name: "npc_dota_hero_zuus".into(),
                zh_name: "宙斯".into(),
                default_unlocked: true,
                d5_winrate: 0.56,
                d5_games: 1000,
                aura_tags: vec![],
                role_dims: [0.2, 0.9, 0.7, 0.3],
                short_reason: "清兵爆发".into(),
                archetype_ids: vec!["zeus_chain".into()],
            }],
            items: vec![
                RpgItemDef {
                    item_id: "item_star_scroll".into(),
                    icon_id: 1,
                    zh_name: "星穹卷轴".into(),
                    cost: 420,
                    is_antique: false,
                    components: vec![],
                    short_tag: "合古董".into(),
                },
                RpgItemDef {
                    item_id: "item_energy_booster".into(),
                    icon_id: 2,
                    zh_name: "能量之球".into(),
                    cost: 800,
                    is_antique: false,
                    components: vec![],
                    short_tag: "回蓝续航".into(),
                },
                RpgItemDef {
                    item_id: "item_staff_of_wizardry".into(),
                    icon_id: 3,
                    zh_name: "魔力法杖".into(),
                    cost: 380,
                    is_antique: false,
                    components: vec![],
                    short_tag: "核心增伤".into(),
                },
                RpgItemDef {
                    item_id: "item_void_stone".into(),
                    icon_id: 4,
                    zh_name: "虚无宝石".into(),
                    cost: 350,
                    is_antique: false,
                    components: vec![],
                    short_tag: "路线配件".into(),
                },
                RpgItemDef {
                    item_id: "item_mystic_staff".into(),
                    icon_id: 5,
                    zh_name: "神秘法杖".into(),
                    cost: 480,
                    is_antique: false,
                    components: vec![],
                    short_tag: "高阶增伤".into(),
                },
                RpgItemDef {
                    item_id: "item_antique_star".into(),
                    icon_id: 6,
                    zh_name: "星穹权杖".into(),
                    cost: 1600,
                    is_antique: true,
                    components: vec![
                        "item_energy_booster".into(),
                        "item_staff_of_wizardry".into(),
                        "item_star_scroll".into(),
                    ],
                    short_tag: "核心爆发".into(),
                },
                RpgItemDef {
                    item_id: "item_core_void".into(),
                    icon_id: 7,
                    zh_name: "虚灵法杖".into(),
                    cost: 1210,
                    is_antique: false,
                    components: vec![
                        "item_staff_of_wizardry".into(),
                        "item_void_stone".into(),
                        "item_mystic_staff".into(),
                    ],
                    short_tag: "核心增伤".into(),
                },
            ],
            souvenirs: vec![],
            affixes: vec![],
            archetypes: vec![ArchetypePlan {
                id: "zeus_chain".into(),
                hero_id: 22,
                zh_name: "法术连发流".into(),
                short_desc: "高爆发清场".into(),
                d5_winrate: 0.56,
                core_souvenirs: vec![],
                key_items: vec!["item_energy_booster".into()],
                target_items: vec!["item_antique_star".into(), "item_core_void".into()],
                skill_order: vec![0, 1, 0, 2, 0, 3],
                skill_summary: "主 1 副 2 有大点大".into(),
            }],
        })
    }

    #[test]
    fn solves_preview_scene_budget_and_badges_cleanly() {
        let db = solver_db();
        let mut tracker = BuildTracker::new();
        tracker.set_hero(22, &db);
        tracker.manual_add_item("item_energy_booster", &db);
        tracker.manual_add_item("item_staff_of_wizardry", &db);

        let dummy_rect = PixelRect {
            x: 0,
            y: 0,
            w: 100,
            h: 100,
        };
        let cards = vec![
            ShopCardObservation {
                slot_idx: 0,
                screen_rect: dummy_rect,
                item_id: Some("item_star_scroll".into()),
                icon_confidence: 0.95,
                price: Some(420),
                price_confidence: 0.98,
            },
            ShopCardObservation {
                slot_idx: 1,
                screen_rect: dummy_rect,
                item_id: Some("item_staff_of_wizardry".into()),
                icon_confidence: 0.95,
                price: Some(380),
                price_confidence: 0.98,
            },
            ShopCardObservation {
                slot_idx: 2,
                screen_rect: dummy_rect,
                item_id: Some("item_void_stone".into()),
                icon_confidence: 0.92,
                price: Some(350),
                price_confidence: 0.95,
            },
            ShopCardObservation {
                slot_idx: 3,
                screen_rect: dummy_rect,
                item_id: Some("item_mystic_staff".into()),
                icon_confidence: 0.92,
                price: Some(480),
                price_confidence: 0.95,
            },
            ShopCardObservation {
                slot_idx: 4,
                screen_rect: dummy_rect,
                item_id: None,
                icon_confidence: 0.40,
                price: None,
                price_confidence: 0.0,
            },
        ];

        let res = solve_shop(&db, &tracker, &cards, 1280, 150);
        assert_eq!(res.decisions[0].action, ShopAction::FinishNow);
        assert_eq!(res.decisions[0].badge_text, "合!");
        assert_eq!(res.decisions[2].action, ShopAction::BuyOrder(1));
        assert_eq!(res.decisions[1].action, ShopAction::BuyOrder(2));
        assert_eq!(
            res.decisions[3].action,
            ShopAction::LockDeficit { missing_gold: 350 }
        );
        assert_eq!(res.decisions[3].badge_text, "锁 -350g");
        assert_eq!(res.decisions[4].action, ShopAction::Uncertain);
        assert_eq!(res.decisions[4].badge_text, "?");
        assert_eq!(res.total_spend, 1150);
        assert_eq!(res.remaining_gold, 130);
        assert!(lint_shop_decisions(&res.decisions).is_empty());

        let trio = solve_trio(
            &db,
            &tracker,
            &[TrioCardObservation {
                slot_idx: 0,
                screen_rect: dummy_rect,
                kind: TrioCardKind::Souvenir,
                id: None,
                confidence: 0.5,
            }],
        );
        assert_eq!(trio[0].rank, TrioRank::Uncertain);
        assert!(lint_trio_decisions(&trio).is_empty());
    }

    fn card_strategy() -> impl Strategy<Value = ShopCardObservation> {
        let item_choices = prop_oneof![
            Just(None),
            Just(Some("item_star_scroll".to_string())),
            Just(Some("item_staff_of_wizardry".to_string())),
            Just(Some("item_void_stone".to_string())),
            Just(Some("item_mystic_staff".to_string())),
            Just(Some("item_unrelated".to_string())),
        ];
        (
            0u8..12,
            item_choices,
            0.0f32..=1.0f32,
            prop::option::of(50u32..2500u32),
            0.0f32..=1.0f32,
        )
            .prop_map(|(slot_idx, item_id, icon_confidence, price, price_confidence)| {
                ShopCardObservation {
                    slot_idx,
                    screen_rect: PixelRect {
                        x: 0,
                        y: 0,
                        w: 80,
                        h: 80,
                    },
                    item_id,
                    icon_confidence,
                    price,
                    price_confidence,
                }
            })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1024))]

        #[test]
        fn prop_shop_solver_strict_budget_and_low_confidence_uncertain(
            cards in prop::collection::vec(card_strategy(), 0..12),
            available_gold in 0u32..4000u32,
            reroll_cost in 50u32..300u32,
        ) {
            let db = solver_db();
            let mut tracker = BuildTracker::new();
            tracker.set_hero(22, &db);
            tracker.manual_add_item("item_energy_booster", &db);

            let res = solve_shop(&db, &tracker, &cards, available_gold, reroll_cost);
            prop_assert_eq!(res.decisions.len(), cards.len());

            let mut spent = 0u32;
            for (card, dec) in cards.iter().zip(res.decisions.iter()) {
                let is_low_conf = card.item_id.is_none()
                    || card.icon_confidence < ICON_CONFIDENCE_THRESHOLD
                    || card.price.is_none()
                    || card.price_confidence < PRICE_CONFIDENCE_THRESHOLD;

                if is_low_conf {
                    prop_assert_eq!(dec.action, ShopAction::Uncertain);
                    prop_assert_eq!(dec.badge_text.as_str(), "?");
                }

                if matches!(dec.action, ShopAction::FinishNow | ShopAction::BuyOrder(_)) {
                    let p = card.price.expect("bought card must have price");
                    spent = spent.saturating_add(p);
                }
            }

            prop_assert!(spent <= available_gold);
            prop_assert_eq!(spent, res.total_spend);
            prop_assert_eq!(available_gold - spent, res.remaining_gold);
            prop_assert!(lint_shop_decisions(&res.decisions).is_empty());
        }
    }
}
