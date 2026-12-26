//! Real-time gold + inventory + shop optimal purchase sequence solver & trio (3-pick-1) decider (Spec §2.2, §2.4, §3.2).

use std::collections::{HashMap, HashSet};

use crate::core::rpg::catalog::{
    ArchetypePlan, ArchetypeProfile, BuildSlotRole, RpgCatalogDb, SlotBuildStage,
};
use crate::core::rpg::tracker::BuildTracker;
use crate::core::vision::PixelRect;

pub const ICON_CONFIDENCE_THRESHOLD: f32 = 0.72;
pub const PRICE_CONFIDENCE_THRESHOLD: f32 = 0.75;

/// Special forged-iron emblem icon IDs reserved for non-item shop actions
/// (Augment / Reroll / Extra Life) when no Dota item icon applies.
pub const ICON_ID_AUGMENT_BADGE: u16 = 0xFF01;
pub const ICON_ID_REROLL_BADGE: u16 = 0xFF02;
pub const ICON_ID_LIFE_BADGE: u16 = 0xFF03;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffixRarity {
    Common,
    Rare,
    Epic,
    Legendary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AffixPolarity {
    None,
    Positive(AffixRarity),
    NegativeCurse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentCardKind {
    Plain,
    Affixed,
    Scroll,
}

#[derive(Debug, Clone)]
pub struct ShopComponentObs {
    pub col_idx: u8,
    pub row_idx: u8,
    pub kind: ComponentCardKind,
    pub card_rect: PixelRect,
    pub item_id: Option<String>,
    pub icon_confidence: f32,
    pub price: Option<u32>,
    pub base_price: Option<u32>,
    pub price_confidence: f32,
    pub is_owned: bool,
    pub has_discount: bool,
    pub affix_polarity: AffixPolarity,
    pub affix_text: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ShopColumnObs {
    pub col_idx: u8,
    pub header_rect: PixelRect,
    pub pin_rect: PixelRect,
    pub item_id: Option<String>,
    pub icon_confidence: f32,
    pub total_price: Option<u32>,
    pub price_confidence: f32,
    pub components: Vec<ShopComponentObs>,
}

#[derive(Debug, Clone)]
pub struct ShopAugmentObs {
    pub card_rect: PixelRect,
    pub pin_rect: PixelRect,
    pub positive_text: Option<String>,
    pub rarity: Option<AffixRarity>,
    pub curse_text: Option<String>,
    pub price: Option<u32>,
    pub price_confidence: f32,
}

#[derive(Debug, Clone)]
pub struct ShopFlashDealObs {
    pub deal_idx: u8,
    pub card_rect: PixelRect,
    pub item_id: Option<String>,
    pub icon_confidence: f32,
    pub price: Option<u32>,
    pub original_price: Option<u32>,
    pub price_confidence: f32,
    pub has_discount: bool,
}

#[derive(Debug, Clone)]
pub struct ShopExtraLifeObs {
    pub card_rect: PixelRect,
    pub price: Option<u32>,
    pub price_confidence: f32,
}

#[derive(Debug, Clone)]
pub struct ShopRerollObs {
    pub button_rect: PixelRect,
    pub free_rerolls: u8,
    pub paid_cost: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct ShopBoardObservation {
    pub columns: Vec<ShopColumnObs>,
    pub augment: Option<ShopAugmentObs>,
    pub flash_deals: Vec<ShopFlashDealObs>,
    pub extra_life: Option<ShopExtraLifeObs>,
    pub reroll: Option<ShopRerollObs>,
    pub visual_gold: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveActionKind {
    FinishNow,
    FlashDealBuy,
    BuyAugment,
    BuyComponent(u8),
    BuyTempo,
    BuyExtraLife,
    PinColumn,
    FreeReroll,
    PaidReroll,
    SaveGold,
    AvoidTrap,
    Uncertain,
}

impl LiveActionKind {
    pub fn is_buy(self) -> bool {
        matches!(
            self,
            LiveActionKind::FinishNow
                | LiveActionKind::FlashDealBuy
                | LiveActionKind::BuyAugment
                | LiveActionKind::BuyComponent(_)
                | LiveActionKind::BuyTempo
                | LiveActionKind::BuyExtraLife
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveShopAction {
    pub kind: LiveActionKind,
    pub score: f32,
    pub badge_text: String,
    pub title: String,
    pub location_hint: String,
    pub icon_id: Option<u16>,
    pub price: Option<u32>,
    pub deficit_gold: Option<u32>,
    pub has_discount: bool,
    pub affix_polarity: AffixPolarity,
    pub short_reason: String,
    pub overlay_rect: PixelRect,
    pub overlay_style: OverlayBadgeStyle,
    pub item_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ShopSolveV2Result {
    pub actions: Vec<LiveShopAction>,
    pub badges: Vec<OverlayBadge>,
    pub effective_gold: u32,
    pub total_spend: u32,
    pub remaining_gold: u32,
    pub free_rerolls: u8,
}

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
    pub curse_text: Option<String>,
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
    pub curse_note: Option<String>,
    pub badge: OverlayBadge,
}

/// Evaluate how strongly a positive ability affix matches `arch` (Spec §4.4.1).
pub fn skill_affix_bonus(
    text: Option<&str>,
    rarity: AffixRarity,
    arch: Option<&ArchetypePlan>,
) -> f32 {
    let (main_v, sub_v, util_v) = match rarity {
        AffixRarity::Common => (24.0, 14.0, 6.0),
        AffixRarity::Rare => (34.0, 22.0, 12.0),
        AffixRarity::Epic => (44.0, 30.0, 18.0),
        AffixRarity::Legendary => (54.0, 38.0, 24.0),
    };

    let (Some(raw), Some(plan)) = (text, arch) else {
        return util_v;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return util_v;
    }

    // Determine primary (top-1) and secondary (top-2) skill slots from first 10 levels
    let mut counts = [0u8; 4];
    for &slot in plan.skill_order.iter().take(10) {
        if (slot as usize) < 4 {
            counts[slot as usize] = counts[slot as usize].saturating_add(1);
        }
    }
    let mut slots_by_priority = [0usize, 1, 2, 3];
    slots_by_priority.sort_by(|&a, &b| counts[b].cmp(&counts[a]).then_with(|| a.cmp(&b)));
    let main_slot = slots_by_priority[0];
    let sub_slot = slots_by_priority[1];

    // Match ability Chinese name (exact substring or >=2-char prefix)
    for (slot_idx, abil_name) in plan.ability_zh_names.iter().enumerate() {
        if abil_name.is_empty() {
            continue;
        }
        let prefix2: String = abil_name.chars().take(2).collect();
        if trimmed.contains(abil_name.as_str())
            || (prefix2.chars().count() >= 2 && trimmed.contains(prefix2.as_str()))
        {
            if slot_idx == main_slot {
                return main_v;
            } else if slot_idx == sub_slot {
                return sub_v;
            } else {
                return util_v + 4.0;
            }
        }
    }

    util_v
}

/// Match an augment's positive Chinese text against the active archetype's 4 abilities
/// and return the corresponding official ability `icon_id` if present (nonzero).
pub fn match_ability_icon_id(text: Option<&str>, arch: Option<&ArchetypePlan>) -> Option<u16> {
    let (Some(raw), Some(plan)) = (text, arch) else {
        return None;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    for (slot_idx, abil_name) in plan.ability_zh_names.iter().enumerate() {
        if abil_name.is_empty() {
            continue;
        }
        let icon_id = plan.ability_icon_ids[slot_idx];
        if icon_id == 0 {
            continue;
        }
        let prefix2: String = abil_name.chars().take(2).collect();
        if trimmed.contains(abil_name.as_str())
            || (prefix2.chars().count() >= 2 && trimmed.contains(prefix2.as_str()))
        {
            return Some(icon_id);
        }
    }
    None
}

/// Evaluate curse severity penalty against `profile` (Spec §4.4.1).
pub fn curse_penalty(curse_text: Option<&str>, profile: ArchetypeProfile) -> f32 {
    let Some(raw) = curse_text else {
        return 14.0; // Unknown red curse still carries moderate risk
    };
    let t = raw.trim();
    if t.is_empty() {
        return 14.0;
    }

    // Universal severe survivability curses
    if t.contains("最大生命") || t.contains("生命值") {
        return 32.0;
    }
    if t.contains("护甲") {
        return 28.0;
    }

    // Profile-specific severe curses
    match profile {
        ArchetypeProfile::RangedPhysical | ArchetypeProfile::MeleePhysical => {
            if t.contains("攻击速度")
                || t.contains("攻速")
                || t.contains("攻击力")
                || t.contains("暴击")
                || t.contains("敏捷")
            {
                return 32.0;
            }
            if t.contains("全属性") || t.contains("移动速度") || t.contains("移速") {
                return 18.0;
            }
            if t.contains("力量") || t.contains("智力") || t.contains("法力") || t.contains("魔法") {
                return 10.0;
            }
        }
        ArchetypeProfile::SpellBurst => {
            if t.contains("技能增强")
                || t.contains("技能伤害")
                || t.contains("冷却")
                || t.contains("法力消耗")
                || t.contains("智力")
            {
                return 32.0;
            }
            if t.contains("全属性") || t.contains("移动速度") || t.contains("法力") {
                return 18.0;
            }
            if t.contains("攻击速度") || t.contains("攻速") || t.contains("攻击力") {
                return 9.0;
            }
        }
        ArchetypeProfile::FrontlineTank => {
            if t.contains("力量") || t.contains("魔抗") || t.contains("生命恢复") || t.contains("减伤") {
                return 32.0;
            }
            if t.contains("全属性") || t.contains("移动速度") {
                return 18.0;
            }
            if t.contains("法力") || t.contains("智力") {
                return 9.0;
            }
        }
        ArchetypeProfile::AuraSupport => {
            if t.contains("冷却") || t.contains("治疗") || t.contains("法力") || t.contains("施法") {
                return 32.0;
            }
            if t.contains("全属性") || t.contains("移动速度") {
                return 18.0;
            }
            if t.contains("攻击速度") || t.contains("攻击力") {
                return 9.0;
            }
        }
    }

    16.0
}

/// Produce a concise, copy_lint-clean short reason (<= 8 chars) for a red curse trap.
fn short_curse_reason(curse_text: Option<&str>, is_augment: bool) -> String {
    if let Some(t) = curse_text {
        if t.contains("攻击速度") || t.contains("攻速") {
            return if is_augment {
                "减攻速不划算".into()
            } else {
                "带邪异减攻速".into()
            };
        }
        if t.contains("最大生命") || t.contains("生命值") {
            return "减血量不划算".into();
        }
        if t.contains("全属性") {
            return "减全属性太亏".into();
        }
        if t.contains("力量") {
            return "带邪异减力量".into();
        }
        if t.contains("敏捷") {
            return "带邪异减敏捷".into();
        }
        if t.contains("智力") {
            return "带邪异减智力".into();
        }
        if t.contains("护甲") {
            return "带邪异减护甲".into();
        }
        if t.contains("攻击力") {
            return "减攻击不划算".into();
        }
        if t.contains("冷却") || t.contains("技能") {
            return "伤技能不划算".into();
        }
    }
    if is_augment {
        "代价太亏别买".into()
    } else {
        "带邪异别买".into()
    }
}

fn short_curse_note(curse_text: Option<&str>) -> Option<String> {
    let raw = curse_text?.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.contains("最大生命") {
        Some("代价 · 减最大生命".into())
    } else if raw.contains("全属性") {
        Some("代价 · 减全属性".into())
    } else if raw.contains("攻击速度") || raw.contains("攻速") {
        Some("代价 · 减攻速".into())
    } else if raw.contains("力量") {
        Some("代价 · 减力量".into())
    } else if raw.contains("护甲") {
        Some("代价 · 减护甲".into())
    } else {
        let compact: String = raw
            .chars()
            .filter(|c| !c.is_whitespace() && !matches!(c, '—' | '-' | ';' | '；'))
            .take(8)
            .collect();
        if compact.is_empty() {
            None
        } else {
            Some(format!("代价 · {compact}"))
        }
    }
}

/// Stage-urgency bonus for each of the 6 build slots by round (Spec §4.4.1).
pub fn slot_stage_bonus(role: BuildSlotRole, round: u8) -> f32 {
    match round {
        0..=3 => match role {
            BuildSlotRole::Boot => 14.0,
            BuildSlotRole::Tempo => 12.0,
            BuildSlotRole::Core1 => 6.0,
            BuildSlotRole::Core2 => 2.0,
            BuildSlotRole::Antique => 4.0,
            BuildSlotRole::Survival => -6.0,
        },
        4..=7 => match role {
            BuildSlotRole::Core1 => 12.0,
            BuildSlotRole::Core2 => 10.0,
            BuildSlotRole::Antique => 10.0,
            BuildSlotRole::Tempo => 6.0,
            BuildSlotRole::Boot => 4.0,
            BuildSlotRole::Survival => 6.0,
        },
        _ => match role {
            BuildSlotRole::Survival => 16.0,
            BuildSlotRole::Antique => 14.0,
            BuildSlotRole::Core2 => 10.0,
            BuildSlotRole::Core1 => 8.0,
            BuildSlotRole::Boot => 4.0,
            BuildSlotRole::Tempo => 4.0,
        },
    }
}

fn col_label(col_idx: u8) -> &'static str {
    match col_idx {
        0 => "左列",
        1 => "中列",
        2 => "右三列",
        _ => "商店列",
    }
}

fn clamp_short_reason(s: &str, fallback: &str) -> String {
    let clean: String = s
        .chars()
        .filter(|c| !matches!(c, '—' | ';' | '；'))
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return fallback.chars().take(8).collect();
    }
    trimmed.chars().take(8).collect()
}

/// Unified expected-value real-time decision solver for the full 4-column Dark Carnival shop (Spec §4.4).
/// Strictly guarantees:
/// 1. Total price of all buy actions (`is_buy()`) <= `effective_gold`.
/// 2. Any low-confidence card yields `LiveActionKind::Uncertain` (`?`, `未识清`) and is never bought.
/// 3. Any `is_owned == true` component card is strictly ignored and never recommended.
/// 4. Every player-visible string passes `copy_lint` (<= 8 chars for `short_reason`, zero jargon).
pub fn solve_shop_v2(
    db: &RpgCatalogDb,
    tracker: &BuildTracker,
    obs: &ShopBoardObservation,
    available_gold: u32,
    reroll_base_cost: u32,
) -> ShopSolveV2Result {
    let effective_gold = if available_gold > 0 {
        available_gold
    } else {
        obs.visual_gold.unwrap_or(0)
    };
    let round = tracker.round.max(1);
    let active_arch = tracker
        .active_archetype_id()
        .and_then(|aid| db.archetype(aid));
    let profile = active_arch
        .map(|a| a.profile)
        .unwrap_or(ArchetypeProfile::RangedPhysical);

    // Compute staged 6-slot build progress
    let slot_progress = active_arch
        .map(|a| db.compute_build_slots_progress(a, round, &tracker.owned_items))
        .unwrap_or_default();

    struct ActiveSlotNeed {
        target_id: String,
        is_antique: bool,
        stage_bonus: f32,
        missing: Vec<String>,
    }

    let mut active_needs: Vec<ActiveSlotNeed> = Vec::new();
    let mut need_counts: HashMap<String, usize> = HashMap::new();
    for sp in &slot_progress {
        if matches!(sp.stage, SlotBuildStage::FinalOwned | SlotBuildStage::EarlyReady) {
            continue;
        }
        let is_antique = db
            .item(&sp.active_target_item_id)
            .map(|d| d.is_antique)
            .unwrap_or(false);
        let stage_bonus = slot_stage_bonus(sp.role, round);
        *need_counts.entry(sp.active_target_item_id.clone()).or_insert(0) += 1;
        for m in &sp.recipe.missing_components {
            *need_counts.entry(m.clone()).or_insert(0) += 1;
        }
        active_needs.push(ActiveSlotNeed {
            target_id: sp.active_target_item_id.clone(),
            is_antique,
            stage_bonus,
            missing: sp.recipe.missing_components.clone(),
        });
    }

    let owns_boot = tracker.owned_items.iter().any(|it| {
        matches!(
            it.as_str(),
            "item_boots"
                | "item_power_treads"
                | "item_phase_boots"
                | "item_arcane_boots"
                | "item_tranquil_boots"
                | "item_guardian_greaves"
                | "item_treads_of_ermacor"
                | "item_dc_force_boots"
                | "item_dc_boots_of_bearing"
        )
    });

    #[derive(Clone)]
    struct CandidateAction {
        kind: LiveActionKind,
        score: f32,
        badge_text: String,
        title: String,
        location_hint: String,
        icon_id: Option<u16>,
        price: u32,
        has_discount: bool,
        affix_polarity: AffixPolarity,
        short_reason: String,
        overlay_rect: PixelRect,
        pin_rect: Option<PixelRect>,
        pin_col_idx: Option<u8>,
        pin_title: Option<String>,
        pin_icon_id: Option<u16>,
        item_id: Option<String>,
        is_finish: bool,
    }

    let mut candidates: Vec<CandidateAction> = Vec::new();
    let mut traps: Vec<LiveShopAction> = Vec::new();
    let mut uncertains: Vec<LiveShopAction> = Vec::new();

    // 1. Evaluate Columns 1..3 (finished headers + dynamic component cards)
    for col in &obs.columns {
        let col_name = col_label(col.col_idx);
        let col_item_zh = col
            .item_id
            .as_deref()
            .and_then(|id| db.item(id))
            .map(|d| d.zh_name.clone());
        let col_icon_id = col
            .item_id
            .as_deref()
            .and_then(|id| db.item(id))
            .map(|d| d.icon_id);

        // 1a. Whole column finished item
        let col_icon_ok =
            col.item_id.is_some() && col.icon_confidence >= ICON_CONFIDENCE_THRESHOLD;
        let col_price_ok =
            col.total_price.is_some() && col.price_confidence >= PRICE_CONFIDENCE_THRESHOLD;
        if col_icon_ok && col_price_ok {
            let cid = col.item_id.as_ref().unwrap();
            let cprice = col.total_price.unwrap();
            if let Some(tn) = active_needs.iter().find(|n| &n.target_id == cid) {
                let score = (90.0 + tn.stage_bonus).clamp(-50.0, 100.0);
                let reason = if tn.is_antique {
                    "即合古董"
                } else {
                    "核心成品"
                };
                candidates.push(CandidateAction {
                    kind: LiveActionKind::FinishNow,
                    score,
                    badge_text: "立刻合!".into(),
                    title: col_item_zh.clone().unwrap_or_else(|| "核心成品".into()),
                    location_hint: format!("{col_name}整件"),
                    icon_id: col_icon_id,
                    price: cprice,
                    has_discount: false,
                    affix_polarity: AffixPolarity::None,
                    short_reason: reason.into(),
                    overlay_rect: col.header_rect,
                    pin_rect: Some(col.pin_rect),
                    pin_col_idx: Some(col.col_idx),
                    pin_title: Some(format!(
                        "钉住{col_name} · {}",
                        col_item_zh.as_deref().unwrap_or("核心件")
                    )),
                    pin_icon_id: col_icon_id,
                    item_id: Some(cid.clone()),
                    is_finish: true,
                });
            }
        } else if col.item_id.is_some() || col.total_price.is_some() {
            // Only emit Uncertain if column header actually failed confidence
            if !col_icon_ok || !col_price_ok {
                uncertains.push(LiveShopAction {
                    kind: LiveActionKind::Uncertain,
                    score: 0.0,
                    badge_text: "?".into(),
                    title: col_item_zh.clone().unwrap_or_else(|| format!("{col_name}大件")),
                    location_hint: format!("{col_name}顶栏"),
                    icon_id: col_icon_id,
                    price: col.total_price,
                    deficit_gold: None,
                    has_discount: false,
                    affix_polarity: AffixPolarity::None,
                    short_reason: "未识清".into(),
                    overlay_rect: col.header_rect,
                    overlay_style: OverlayBadgeStyle::IronUncertain,
                    item_id: None,
                });
            }
        }

        // 1b. Component cards beneath this column
        for comp in &col.components {
            // Strictly ignore owned cards & standalone recipe scrolls
            if comp.is_owned || comp.kind == ComponentCardKind::Scroll {
                continue;
            }
            let loc = format!("{col_name}{}行", comp.row_idx + 1);
            let icon_ok =
                comp.item_id.is_some() && comp.icon_confidence >= ICON_CONFIDENCE_THRESHOLD;
            let price_ok =
                comp.price.is_some() && comp.price_confidence >= PRICE_CONFIDENCE_THRESHOLD;

            if !icon_ok || !price_ok {
                uncertains.push(LiveShopAction {
                    kind: LiveActionKind::Uncertain,
                    score: 0.0,
                    badge_text: "?".into(),
                    title: comp
                        .item_id
                        .as_deref()
                        .and_then(|id| db.item(id))
                        .map(|d| d.zh_name.clone())
                        .unwrap_or_else(|| "未知散件".into()),
                    location_hint: loc,
                    icon_id: comp
                        .item_id
                        .as_deref()
                        .and_then(|id| db.item(id))
                        .map(|d| d.icon_id),
                    price: comp.price,
                    deficit_gold: None,
                    has_discount: comp.has_discount,
                    affix_polarity: comp.affix_polarity,
                    short_reason: "未识清".into(),
                    overlay_rect: comp.card_rect,
                    overlay_style: OverlayBadgeStyle::IronUncertain,
                    item_id: None,
                });
                continue;
            }

            let item_id = comp.item_id.as_ref().unwrap();
            let price = comp.price.unwrap();
            let item_def = db.item(item_id);
            let title = item_def
                .map(|d| d.zh_name.clone())
                .unwrap_or_else(|| "路线散件".into());
            let icon_id = item_def.map(|d| d.icon_id);

            // Base match score
            let mut b_match = 10.0f32;
            let mut is_finish = false;
            let mut is_route_match = false;
            let mut base_reason = "路线配件".to_string();

            for tn in &active_needs {
                if tn.missing.contains(item_id) {
                    is_route_match = true;
                    if tn.missing.len() == 1 {
                        is_finish = true;
                        b_match = 86.0 + tn.stage_bonus;
                        base_reason = if tn.is_antique {
                            "即合古董".into()
                        } else {
                            "齐件成型".into()
                        };
                    } else {
                        b_match = 64.0 + tn.stage_bonus;
                        base_reason = if tn.is_antique {
                            "古董配件".into()
                        } else {
                            item_def
                                .map(|d| d.short_tag.clone())
                                .filter(|t| !t.is_empty() && t.chars().count() <= 8)
                                .unwrap_or_else(|| "路线配件".into())
                        };
                    }
                    break;
                }
            }

            if !is_route_match && round <= 4 {
                let good_tempo = (!owns_boot && item_id == "item_boots")
                    || matches!(item_id.as_str(), "item_lifesteal" | "item_ring_of_health");
                if good_tempo {
                    b_match = 48.0;
                    base_reason = "前期好过渡".into();
                }
            }

            let mut ev = b_match;
            match comp.affix_polarity {
                AffixPolarity::Positive(rarity) => {
                    let bonus = 0.65 * skill_affix_bonus(comp.affix_text.as_deref(), rarity, active_arch);
                    let base_p = comp
                        .base_price
                        .or_else(|| item_def.map(|d| d.cost))
                        .unwrap_or(price);
                    let premium_pen = (price.saturating_sub(base_p) as f32 / 250.0) * 5.0;
                    ev += bonus - premium_pen;
                    if is_route_match && comp.has_discount {
                        base_reason = "打折强化件".into();
                    } else if is_route_match {
                        base_reason = "带强化配件".into();
                    }
                }
                AffixPolarity::NegativeCurse => {
                    let pen = curse_penalty(comp.affix_text.as_deref(), profile);
                    let base_p = comp
                        .base_price
                        .or_else(|| item_def.map(|d| d.cost))
                        .unwrap_or(price);
                    let expensive_pen = if price >= 900 && price >= base_p { 28.0 } else { 0.0 };
                    ev -= pen + expensive_pen;
                    if (is_route_match || b_match >= 48.0) && (ev < 52.0 || pen >= 10.0) {
                        let trap_reason = short_curse_reason(comp.affix_text.as_deref(), false);
                        traps.push(LiveShopAction {
                            kind: LiveActionKind::AvoidTrap,
                            score: ev.min(25.0),
                            badge_text: "避坑".into(),
                            title: title.clone(),
                            location_hint: loc.clone(),
                            icon_id,
                            price: Some(price),
                            deficit_gold: None,
                            has_discount: comp.has_discount,
                            affix_polarity: comp.affix_polarity,
                            short_reason: clamp_short_reason(&trap_reason, "带邪异别买"),
                            overlay_rect: comp.card_rect,
                            overlay_style: OverlayBadgeStyle::CrimsonAvoid,
                            item_id: Some(item_id.clone()),
                        });
                        continue;
                    }
                }
                AffixPolarity::None => {}
            }

            if comp.has_discount && b_match >= 48.0 {
                ev += 10.0;
            }
            ev = ev.clamp(-50.0, 100.0);

            if ev >= 55.0 {
                let kind = if is_finish {
                    LiveActionKind::FinishNow
                } else if is_route_match {
                    LiveActionKind::BuyComponent(0) // rank assigned during budget allocation
                } else {
                    LiveActionKind::BuyTempo
                };
                let pin_label = col_item_zh
                    .as_deref()
                    .map(|z| format!("钉住{col_name} · {z}"))
                    .unwrap_or_else(|| format!("钉住{col_name}"));
                candidates.push(CandidateAction {
                    kind,
                    score: ev,
                    badge_text: if is_finish {
                        "立刻合!".into()
                    } else if is_route_match {
                        "买散件".into()
                    } else {
                        "过渡可拿".into()
                    },
                    title,
                    location_hint: loc,
                    icon_id,
                    price,
                    has_discount: comp.has_discount,
                    affix_polarity: comp.affix_polarity,
                    short_reason: clamp_short_reason(&base_reason, "路线配件"),
                    overlay_rect: comp.card_rect,
                    pin_rect: Some(col.pin_rect),
                    pin_col_idx: Some(col.col_idx),
                    pin_title: Some(pin_label),
                    pin_icon_id: col_icon_id.or(icon_id),
                    item_id: Some(item_id.clone()),
                    is_finish,
                });
            }
        }
    }

    // 2. Evaluate Column 4 Top Augment (Spec §4.4.2)
    if let Some(aug) = &obs.augment {
        if let (Some(price), true) = (aug.price, aug.price_confidence >= PRICE_CONFIDENCE_THRESHOLD)
        {
            let rarity = aug.rarity.unwrap_or(AffixRarity::Common);
            let pos_bonus = skill_affix_bonus(aug.positive_text.as_deref(), rarity, active_arch);
            let cur_pen = if aug.curse_text.is_some() {
                curse_penalty(aug.curse_text.as_deref(), profile)
            } else {
                0.0
            };
            let price_pen = (price as f32 / 100.0) * if round <= 3 { 2.8 } else { 1.6 };
            let ev_aug = (36.0 + pos_bonus - cur_pen - price_pen).clamp(-50.0, 100.0);

            let aug_title = aug
                .positive_text
                .as_deref()
                .and_then(|s| s.split_whitespace().next())
                .filter(|s| !s.is_empty())
                .map(|s| format!("右上强化 · {s}"))
                .unwrap_or_else(|| "右上强化".into());
            let aug_icon_id =
                match_ability_icon_id(aug.positive_text.as_deref(), active_arch)
                    .unwrap_or(ICON_ID_AUGMENT_BADGE);

            if ev_aug >= 62.0 {
                let reason = if pos_bonus >= 34.0 {
                    "主技能大增"
                } else {
                    "词条超值"
                };
                candidates.push(CandidateAction {
                    kind: LiveActionKind::BuyAugment,
                    score: ev_aug,
                    badge_text: "买强化".into(),
                    title: aug_title.clone(),
                    location_hint: "右上强化".into(),
                    icon_id: Some(aug_icon_id),
                    price,
                    has_discount: false,
                    affix_polarity: AffixPolarity::Positive(rarity),
                    short_reason: reason.into(),
                    overlay_rect: aug.card_rect,
                    pin_rect: Some(aug.pin_rect),
                    pin_col_idx: Some(3),
                    pin_title: Some("钉住右上强化".into()),
                    pin_icon_id: Some(aug_icon_id),
                    item_id: None,
                    is_finish: false,
                });
            } else if ev_aug <= 32.0 {
                let trap_reason = short_curse_reason(aug.curse_text.as_deref(), true);
                traps.push(LiveShopAction {
                    kind: LiveActionKind::AvoidTrap,
                    score: ev_aug,
                    badge_text: "避坑".into(),
                    title: aug_title,
                    location_hint: "右上强化".into(),
                    icon_id: Some(aug_icon_id),
                    price: Some(price),
                    deficit_gold: None,
                    has_discount: false,
                    affix_polarity: AffixPolarity::NegativeCurse,
                    short_reason: clamp_short_reason(&trap_reason, "代价太亏"),
                    overlay_rect: aug.card_rect,
                    overlay_style: OverlayBadgeStyle::CrimsonAvoid,
                    item_id: None,
                });
            }
        }
    }

    // 3. Evaluate Column 4 Middle Flash Deals (Spec §4.4.2)
    for deal in &obs.flash_deals {
        let icon_ok = deal.item_id.is_some() && deal.icon_confidence >= ICON_CONFIDENCE_THRESHOLD;
        let price_ok = deal.price.is_some() && deal.price_confidence >= PRICE_CONFIDENCE_THRESHOLD;
        if !icon_ok || !price_ok {
            uncertains.push(LiveShopAction {
                kind: LiveActionKind::Uncertain,
                score: 0.0,
                badge_text: "?".into(),
                title: "限时特惠".into(),
                location_hint: "右列特惠".into(),
                icon_id: deal
                    .item_id
                    .as_deref()
                    .and_then(|id| db.item(id))
                    .map(|d| d.icon_id),
                price: deal.price,
                deficit_gold: None,
                has_discount: deal.has_discount,
                affix_polarity: AffixPolarity::None,
                short_reason: "未识清".into(),
                overlay_rect: deal.card_rect,
                overlay_style: OverlayBadgeStyle::IronUncertain,
                item_id: None,
            });
            continue;
        }

        let item_id = deal.item_id.as_ref().unwrap();
        let price = deal.price.unwrap();
        let item_def = db.item(item_id);
        let title = item_def
            .map(|d| d.zh_name.clone())
            .unwrap_or_else(|| "特惠装备".into());
        let icon_id = item_def.map(|d| d.icon_id);

        // 3a. Non-slot consumables (Aghanim's Shard / Moon Shard)
        if let Some(cons) = active_arch
            .and_then(|a| a.consumables.iter().find(|c| &c.item_id == item_id))
        {
            let already_owned = tracker.owned_items.iter().any(|it| it == item_id);
            if !already_owned && round >= cons.min_round {
                let ev = (cons.deal_priority as f32 + if deal.has_discount { 10.0 } else { 0.0 })
                    .clamp(-50.0, 100.0);
                candidates.push(CandidateAction {
                    kind: LiveActionKind::FlashDealBuy,
                    score: ev,
                    badge_text: "特惠必拿".into(),
                    title,
                    location_hint: "右列特惠".into(),
                    icon_id,
                    price,
                    has_discount: deal.has_discount,
                    affix_polarity: AffixPolarity::None,
                    short_reason: clamp_short_reason(&cons.short_reason, "八折必拿"),
                    overlay_rect: deal.card_rect,
                    pin_rect: None,
                    pin_col_idx: None,
                    pin_title: None,
                    pin_icon_id: icon_id,
                    item_id: Some(item_id.clone()),
                    is_finish: false,
                });
                continue;
            }
        }

        // 3b. Matches active 6-slot target or missing component
        if let Some(tn) = active_needs
            .iter()
            .find(|n| &n.target_id == item_id || n.missing.contains(item_id))
        {
            let ev = (74.0 + tn.stage_bonus + if deal.has_discount { 10.0 } else { 0.0 })
                .clamp(-50.0, 100.0);
            candidates.push(CandidateAction {
                kind: LiveActionKind::FlashDealBuy,
                score: ev,
                badge_text: "特惠必拿".into(),
                title,
                location_hint: "右列特惠".into(),
                icon_id,
                price,
                has_discount: deal.has_discount,
                affix_polarity: AffixPolarity::None,
                short_reason: if deal.has_discount {
                    "八折核心件".into()
                } else {
                    "核心特惠".into()
                },
                overlay_rect: deal.card_rect,
                pin_rect: None,
                pin_col_idx: None,
                pin_title: None,
                pin_icon_id: icon_id,
                item_id: Some(item_id.clone()),
                is_finish: &tn.target_id == item_id,
            });
            continue;
        }

        // 3c. High-synergy utility flash deal (e.g. discounted Blink Dagger for FrontlineTank / MeleePhysical)
        if item_id == "item_blink"
            && deal.has_discount
            && matches!(
                profile,
                ArchetypeProfile::FrontlineTank | ArchetypeProfile::MeleePhysical
            )
            && !tracker.owned_items.iter().any(|it| it == "item_blink")
        {
            candidates.push(CandidateAction {
                kind: LiveActionKind::BuyTempo,
                score: 68.0,
                badge_text: "过渡可拿".into(),
                title,
                location_hint: "右列特惠".into(),
                icon_id,
                price,
                has_discount: true,
                affix_polarity: AffixPolarity::None,
                short_reason: "八折好位移".into(),
                overlay_rect: deal.card_rect,
                pin_rect: None,
                pin_col_idx: None,
                pin_title: None,
                pin_icon_id: icon_id,
                item_id: Some(item_id.clone()),
                is_finish: false,
            });
        }
    }

    // 4. Evaluate Column 4 Bottom Extra Life (Spec §4.4.2)
    if let Some(life) = &obs.extra_life {
        if let (Some(price), true) = (life.price, life.price_confidence >= PRICE_CONFIDENCE_THRESHOLD)
        {
            let base = match round {
                0..=4 => 18.0,
                5..=7 => 44.0,
                _ => 74.0,
            };
            let ev_life = (base - (price.saturating_sub(800) as f32 / 200.0) * 4.0).clamp(-50.0, 100.0);
            if ev_life >= 62.0 {
                candidates.push(CandidateAction {
                    kind: LiveActionKind::BuyExtraLife,
                    score: ev_life,
                    badge_text: "买命保底".into(),
                    title: "生命 +1".into(),
                    location_hint: "右下生命".into(),
                    icon_id: Some(ICON_ID_LIFE_BADGE),
                    price,
                    has_discount: false,
                    affix_polarity: AffixPolarity::None,
                    short_reason: "后期买命防翻".into(),
                    overlay_rect: life.card_rect,
                    pin_rect: None,
                    pin_col_idx: None,
                    pin_title: None,
                    pin_icon_id: Some(ICON_ID_LIFE_BADGE),
                    item_id: None,
                    is_finish: false,
                });
            }
        }
    }

    // 5. Budget allocation + PinColumn + Free/Paid Reroll + SaveGold + up to 2 AvoidTraps
    candidates.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.price.cmp(&b.price))
    });

    let mut actions: Vec<LiveShopAction> = Vec::new();
    let mut badges: Vec<OverlayBadge> = Vec::new();
    let mut rem_gold = effective_gold;
    let mut total_spend = 0u32;
    let mut buy_comp_rank: u8 = 0;
    let mut pinned_cols: HashSet<u8> = HashSet::new();
    let mut any_bought = false;
    let mut skipped_affordable_high = false;

    for cand in candidates {
        // Respect missing component count cap so duplicate shop cards don't overbuy
        if let Some(ref iid) = cand.item_id {
            if matches!(cand.kind, LiveActionKind::BuyComponent(_) | LiveActionKind::FinishNow) {
                let left = need_counts.get(iid).copied().unwrap_or(0);
                if left == 0 {
                    continue;
                }
            }
        }

        if cand.price <= rem_gold {
            let (final_kind, final_badge, style, highlight) = match cand.kind {
                LiveActionKind::FinishNow => (
                    LiveActionKind::FinishNow,
                    "立刻合!".to_string(),
                    OverlayBadgeStyle::EmeraldFinish,
                    true,
                ),
                LiveActionKind::FlashDealBuy => (
                    LiveActionKind::FlashDealBuy,
                    "特惠必拿".to_string(),
                    OverlayBadgeStyle::EmeraldFinish,
                    true,
                ),
                LiveActionKind::BuyAugment => (
                    LiveActionKind::BuyAugment,
                    "买强化".to_string(),
                    OverlayBadgeStyle::BronzePrimary,
                    true,
                ),
                LiveActionKind::BuyComponent(_) => {
                    if buy_comp_rank >= 3 {
                        skipped_affordable_high = true;
                        continue;
                    }
                    buy_comp_rank += 1;
                    (
                        LiveActionKind::BuyComponent(buy_comp_rank),
                        format!("买 {buy_comp_rank}"),
                        OverlayBadgeStyle::BronzePrimary,
                        false,
                    )
                }
                LiveActionKind::BuyTempo => (
                    LiveActionKind::BuyTempo,
                    "过渡可拿".to_string(),
                    OverlayBadgeStyle::BronzePrimary,
                    false,
                ),
                LiveActionKind::BuyExtraLife => (
                    LiveActionKind::BuyExtraLife,
                    "买命保底".to_string(),
                    OverlayBadgeStyle::BronzePrimary,
                    false,
                ),
                other => (other, cand.badge_text.clone(), OverlayBadgeStyle::BronzePrimary, false),
            };

            rem_gold -= cand.price;
            total_spend = total_spend.saturating_add(cand.price);
            any_bought = true;
            if let Some(ref iid) = cand.item_id {
                if let Some(c) = need_counts.get_mut(iid) {
                    *c = c.saturating_sub(1);
                }
            }

            badges.push(OverlayBadge {
                rect: cand.overlay_rect,
                highlight_card: highlight,
                style,
                action_label: final_badge.clone(),
                short_reason: cand.short_reason.clone(),
            });
            actions.push(LiveShopAction {
                kind: final_kind,
                score: cand.score,
                badge_text: final_badge,
                title: cand.title,
                location_hint: cand.location_hint,
                icon_id: cand.icon_id,
                price: Some(cand.price),
                deficit_gold: None,
                has_discount: cand.has_discount,
                affix_polarity: cand.affix_polarity,
                short_reason: cand.short_reason,
                overlay_rect: cand.overlay_rect,
                overlay_style: style,
                item_id: cand.item_id,
            });
        } else if cand.score >= 66.0 {
            if let (Some(pin_rect), Some(col_idx)) = (cand.pin_rect, cand.pin_col_idx) {
                if pinned_cols.insert(col_idx) {
                    let deficit = cand.price.saturating_sub(rem_gold);
                    let reason = if cand.has_discount
                        && matches!(cand.affix_polarity, AffixPolarity::Positive(_))
                    {
                        "留折后强化件"
                    } else if cand.is_finish {
                        "先钉住下轮合"
                    } else {
                        "先钉住下轮拿"
                    };
                    let loc = if col_idx < 3 {
                        format!("{}图钉", col_label(col_idx))
                    } else {
                        "右上图钉".into()
                    };
                    badges.push(OverlayBadge {
                        rect: pin_rect,
                        highlight_card: false,
                        style: OverlayBadgeStyle::BronzeLock,
                        action_label: "钉住列".into(),
                        short_reason: reason.into(),
                    });
                    actions.push(LiveShopAction {
                        kind: LiveActionKind::PinColumn,
                        score: cand.score,
                        badge_text: "钉住列".into(),
                        title: cand.pin_title.unwrap_or(cand.title),
                        location_hint: loc,
                        icon_id: cand.pin_icon_id.or(cand.icon_id),
                        price: Some(cand.price),
                        deficit_gold: Some(deficit),
                        has_discount: cand.has_discount,
                        affix_polarity: cand.affix_polarity,
                        short_reason: reason.into(),
                        overlay_rect: pin_rect,
                        overlay_style: OverlayBadgeStyle::BronzeLock,
                        item_id: cand.item_id,
                    });
                }
            }
        }
    }

    // Reroll / SaveGold decision
    let free_rerolls = obs.reroll.as_ref().map(|r| r.free_rerolls).unwrap_or(0);
    if let Some(reroll) = &obs.reroll {
        if reroll.free_rerolls > 0 && !skipped_affordable_high {
            let reason = if !pinned_cols.is_empty() {
                "钉列后再白刷".to_string()
            } else {
                format!("剩{}次别浪费", reroll.free_rerolls)
            };
            let title = if !pinned_cols.is_empty() {
                "刷新商店 · 先钉再刷".to_string()
            } else {
                "刷新商店".to_string()
            };
            badges.push(OverlayBadge {
                rect: reroll.button_rect,
                highlight_card: false,
                style: OverlayBadgeStyle::BronzePrimary,
                action_label: "免费刷新".into(),
                short_reason: clamp_short_reason(&reason, "白嫖一次新货"),
            });
            actions.push(LiveShopAction {
                kind: LiveActionKind::FreeReroll,
                score: 64.0,
                badge_text: "免费刷新".into(),
                title,
                location_hint: "底中按钮".into(),
                icon_id: Some(ICON_ID_REROLL_BADGE),
                price: Some(0),
                deficit_gold: None,
                has_discount: false,
                affix_polarity: AffixPolarity::None,
                short_reason: clamp_short_reason(&reason, "白嫖一次新货"),
                overlay_rect: reroll.button_rect,
                overlay_style: OverlayBadgeStyle::BronzePrimary,
                item_id: None,
            });
        } else if reroll.free_rerolls == 0 && !any_bought && pinned_cols.is_empty() {
            let paid_cost = reroll.paid_cost.unwrap_or(reroll_base_cost);
            if rem_gold >= paid_cost.saturating_add(450) {
                badges.push(OverlayBadge {
                    rect: reroll.button_rect,
                    highlight_card: false,
                    style: OverlayBadgeStyle::BronzeLock,
                    action_label: "刷新商店".into(),
                    short_reason: "本页无需求".into(),
                });
                actions.push(LiveShopAction {
                    kind: LiveActionKind::PaidReroll,
                    score: 52.0,
                    badge_text: "刷新商店".into(),
                    title: "刷新商店".into(),
                    location_hint: "底中按钮".into(),
                    icon_id: Some(ICON_ID_REROLL_BADGE),
                    price: Some(paid_cost),
                    deficit_gold: None,
                    has_discount: false,
                    affix_polarity: AffixPolarity::None,
                    short_reason: "本页无需求".into(),
                    overlay_rect: reroll.button_rect,
                    overlay_style: OverlayBadgeStyle::BronzeLock,
                    item_id: None,
                });
            } else if rem_gold > 0 {
                actions.push(LiveShopAction {
                    kind: LiveActionKind::SaveGold,
                    score: 40.0,
                    badge_text: "留钱下轮".into(),
                    title: "保留金币".into(),
                    location_hint: "本轮存钱".into(),
                    icon_id: Some(ICON_ID_REROLL_BADGE),
                    price: None,
                    deficit_gold: None,
                    has_discount: false,
                    affix_polarity: AffixPolarity::None,
                    short_reason: "攒核心大件".into(),
                    overlay_rect: reroll.button_rect,
                    overlay_style: OverlayBadgeStyle::BronzeLock,
                    item_id: None,
                });
            }
        }
    } else if !any_bought && pinned_cols.is_empty() && rem_gold > 0 {
        actions.push(LiveShopAction {
            kind: LiveActionKind::SaveGold,
            score: 40.0,
            badge_text: "留钱下轮".into(),
            title: "保留金币".into(),
            location_hint: "本轮存钱".into(),
            icon_id: Some(ICON_ID_REROLL_BADGE),
            price: None,
            deficit_gold: None,
            has_discount: false,
            affix_polarity: AffixPolarity::None,
            short_reason: "攒核心大件".into(),
            overlay_rect: PixelRect { x: 0, y: 0, w: 1, h: 1 },
            overlay_style: OverlayBadgeStyle::BronzeLock,
            item_id: None,
        });
    }

    // Append up to 2 high-confidence AvoidTraps (worst EV first)
    traps.sort_by(|a, b| {
        a.score
            .partial_cmp(&b.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for trap in traps.into_iter().take(2) {
        badges.push(OverlayBadge {
            rect: trap.overlay_rect,
            highlight_card: false,
            style: OverlayBadgeStyle::CrimsonAvoid,
            action_label: trap.badge_text.clone(),
            short_reason: trap.short_reason.clone(),
        });
        actions.push(trap);
    }

    // Append uncertain cards so low-confidence items are transparently surfaced as `?`
    for unc in uncertains {
        badges.push(OverlayBadge {
            rect: unc.overlay_rect,
            highlight_card: false,
            style: OverlayBadgeStyle::IronUncertain,
            action_label: "?".into(),
            short_reason: "未识清".into(),
        });
        actions.push(unc);
    }

    // Order actions cleanly for 2-second player scanning:
    // 0: Immediate Buys -> 1: PinColumn -> 2: Reroll/SaveGold -> 3: AvoidTrap -> 4: Uncertain
    actions.sort_by_key(|a| match a.kind {
        LiveActionKind::FinishNow
        | LiveActionKind::FlashDealBuy
        | LiveActionKind::BuyAugment
        | LiveActionKind::BuyComponent(_)
        | LiveActionKind::BuyTempo
        | LiveActionKind::BuyExtraLife => 0u8,
        LiveActionKind::PinColumn => 1u8,
        LiveActionKind::FreeReroll | LiveActionKind::PaidReroll | LiveActionKind::SaveGold => 2u8,
        LiveActionKind::AvoidTrap => 3u8,
        LiveActionKind::Uncertain => 4u8,
    });

    ShopSolveV2Result {
        actions,
        badges,
        effective_gold,
        total_spend,
        remaining_gold: rem_gold,
        free_rerolls,
    }
}

/// Decide primary / secondary / avoid / uncertain tags for a 3-pick-1 souvenir or affix popup.
pub fn solve_trio(
    db: &RpgCatalogDb,
    tracker: &BuildTracker,
    cards: &[TrioCardObservation],
) -> Vec<TrioDecision> {
    let active_arch = tracker.active_archetype_id();
    let profile = active_arch
        .and_then(|aid| db.archetype(aid))
        .map(|a| a.profile)
        .unwrap_or(ArchetypeProfile::RangedPhysical);
    // (card_idx, score, short_tag, has_synergy_or_anchor, is_anchor, curse_pen, curse_note)
    let mut scored: Vec<(usize, f32, String, bool, bool, f32, Option<String>)> = Vec::new();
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
                    curse_note: short_curse_note(c.curse_text.as_deref()),
                    badge,
                },
            );
            continue;
        }

        let cid = c.id.as_ref().unwrap();
        let (mut score, tag, has_synergy, is_anchor) = match c.kind {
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
                    (sc, s.short_tag.clone(), syn, s.is_route_anchor)
                } else {
                    (0.40, "通用备选".into(), false, false)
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
                    (sc, a.short_tag.clone(), syn, false)
                } else {
                    (0.40, "通用强化".into(), false, false)
                }
            }
        };
        // Apply red-bar curse penalty (scaled to winrate score space)
        let c_pen = if let Some(ref ctxt) = c.curse_text {
            let pen = curse_penalty(Some(ctxt.as_str()), profile);
            score -= (pen / 32.0) * 0.06;
            pen
        } else {
            0.0
        };
        let note = short_curse_note(c.curse_text.as_deref());
        scored.push((idx, score, tag, has_synergy, is_anchor, c_pen, note));
    }

    scored.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });

    let best_score = scored.first().map(|s| s.1).unwrap_or(0.0);
    let mut ranked_map: HashMap<usize, TrioDecision> = uncertain;
    for (rank_pos, (idx, score, tag, has_synergy, is_anchor, c_pen, curse_note)) in
        scored.into_iter().enumerate()
    {
        let c = &cards[idx];
        let clearly_off_build = !has_synergy && (best_score - score) >= 0.14;
        let severe_curse_trap = c_pen >= 28.0 && !is_anchor && (best_score - score) >= 0.12;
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
        } else if score < 0.48 || clearly_off_build || severe_curse_trap {
            (
                TrioRank::Avoid,
                "避坑".to_string(),
                OverlayBadgeStyle::CrimsonAvoid,
                false,
                if severe_curse_trap {
                    "代价太高".into()
                } else {
                    "与本流冲突".into()
                },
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
                curse_note,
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
                ability_icon_ids: [626, 627, 628, 629],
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
                build_slots: vec![],
                consumables: vec![],
                target_items: vec!["item_antique_star".into(), "item_core_void".into()],
                skill_order: vec![0, 1, 0, 2, 0, 3],
                skill_summary: "主 1 副 2 有大点大".into(),
                ability_zh_names: ["弧形闪电".into(), "雷击".into(), "神圣一跃".into(), "雷神之怒".into()],
                ability_icon_ids: [626, 627, 628, 629],
                profile: ArchetypeProfile::SpellBurst,
            }],
        })
    }

    #[test]
    fn augment_action_uses_matched_ability_icon_or_falls_back_to_badge() {
        let db = solver_db();
        let mut tracker = BuildTracker::new();
        tracker.set_hero(22, &db);
        tracker.set_round(3);
        let dummy = PixelRect {
            x: 0,
            y: 0,
            w: 120,
            h: 80,
        };

        // Matched ability ("弧形闪电") -> icon_id == 626
        let obs_match = ShopBoardObservation {
            augment: Some(ShopAugmentObs {
                card_rect: dummy,
                pin_rect: dummy,
                positive_text: Some("弧形闪电 伤害: +80".into()),
                rarity: Some(AffixRarity::Epic),
                curse_text: None,
                price: Some(400),
                price_confidence: 0.95,
            }),
            ..Default::default()
        };
        let res_match = solve_shop_v2(&db, &tracker, &obs_match, 1000, 150);
        let aug_act = res_match
            .actions
            .iter()
            .find(|a| a.kind == LiveActionKind::BuyAugment)
            .expect("expected BuyAugment");
        assert_eq!(aug_act.icon_id, Some(626));

        // Unmatched generic augment -> match_ability_icon_id returns None & solve_shop_v2 falls back to ICON_ID_AUGMENT_BADGE
        assert_eq!(
            match_ability_icon_id(Some("全属性: +15"), db.archetype("zeus_chain")),
            None
        );
        let obs_generic = ShopBoardObservation {
            augment: Some(ShopAugmentObs {
                card_rect: dummy,
                pin_rect: dummy,
                positive_text: Some("全属性: +15".into()),
                rarity: Some(AffixRarity::Common),
                curse_text: Some("最大生命: -10%".into()),
                price: Some(500),
                price_confidence: 0.95,
            }),
            ..Default::default()
        };
        let res_gen = solve_shop_v2(&db, &tracker, &obs_generic, 1000, 150);
        let aug_gen = res_gen
            .actions
            .iter()
            .find(|a| a.kind == LiveActionKind::AvoidTrap && a.location_hint == "右上强化")
            .expect("expected generic augment AvoidTrap");
        assert_eq!(aug_gen.icon_id, Some(ICON_ID_AUGMENT_BADGE));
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
                curse_text: None,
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

        /// G-V2-4: Property test (>= 1024 cases) for `solve_shop_v2` budget safety,
        /// `is_owned` exclusion, low-confidence `Uncertain`, and `copy_lint` compliance.
        #[test]
        fn g_v2_4_prop_solve_shop_v2_budget_owned_and_uncertain_invariants(
            round in 1u8..=12u8,
            available_gold in 0u32..4500u32,
            free_rerolls in 0u8..=3u8,
            comp_flags in prop::collection::vec(
                (0usize..6, 0.0f32..=1.0f32, 50u32..2200u32, 0.0f32..=1.0f32, any::<bool>(), any::<bool>(), 0u8..3),
                0..9
            ),
            aug_price in 200u32..800u32,
            aug_cursed in any::<bool>(),
            deal_price in 400u32..2000u32,
            deal_conf in 0.0f32..=1.0f32,
            life_price in 600u32..1200u32,
        ) {
            use crate::core::rpg::copy_lint::lint_live_shop_actions;

            let db = solver_db();
            let mut tracker = BuildTracker::new();
            tracker.set_hero(22, &db);
            tracker.set_round(round);
            tracker.manual_add_item("item_energy_booster", &db);

            let item_pool: [Option<&str>; 6] = [
                None,
                Some("item_star_scroll"),
                Some("item_staff_of_wizardry"),
                Some("item_void_stone"),
                Some("item_mystic_staff"),
                Some("item_unrelated"),
            ];
            let rect = PixelRect { x: 10, y: 10, w: 80, h: 60 };
            let mut owned_rects: Vec<PixelRect> = Vec::new();
            let mut columns = Vec::new();
            for c in 0..3u8 {
                let mut comps = Vec::new();
                for r in 0..3u8 {
                    let idx = (c * 3 + r) as usize;
                    if let Some(&(it_i, icon_c, price, price_c, is_owned, has_disc, pol_i)) = comp_flags.get(idx) {
                        let crect = PixelRect { x: (c as u32) * 100 + 10, y: (r as u32) * 80 + 100, w: 80, h: 60 };
                        if is_owned {
                            owned_rects.push(crect);
                        }
                        let polarity = match pol_i {
                            0 => AffixPolarity::None,
                            1 => AffixPolarity::Positive(AffixRarity::Common),
                            _ => AffixPolarity::NegativeCurse,
                        };
                        comps.push(ShopComponentObs {
                            col_idx: c,
                            row_idx: r,
                            kind: ComponentCardKind::Affixed,
                            card_rect: crect,
                            item_id: item_pool[it_i].map(str::to_string),
                            icon_confidence: icon_c,
                            price: Some(price),
                            base_price: Some(price.saturating_sub(50)),
                            price_confidence: price_c,
                            is_owned,
                            has_discount: has_disc,
                            affix_polarity: polarity,
                            affix_text: if polarity == AffixPolarity::NegativeCurse {
                                Some("最大生命值:-7%".into())
                            } else {
                                Some("弧形闪电 伤害:+40".into())
                            },
                        });
                    }
                }
                columns.push(ShopColumnObs {
                    col_idx: c,
                    header_rect: rect,
                    pin_rect: rect,
                    item_id: Some("item_core_void".into()),
                    icon_confidence: 0.95,
                    total_price: Some(1210),
                    price_confidence: 0.95,
                    components: comps,
                });
            }

            let obs = ShopBoardObservation {
                columns,
                augment: Some(ShopAugmentObs {
                    card_rect: rect,
                    pin_rect: rect,
                    positive_text: Some("弧形闪电 伤害:+50".into()),
                    rarity: Some(AffixRarity::Rare),
                    curse_text: if aug_cursed { Some("技能增强:-15%".into()) } else { None },
                    price: Some(aug_price),
                    price_confidence: 0.95,
                }),
                flash_deals: vec![ShopFlashDealObs {
                    deal_idx: 0,
                    card_rect: PixelRect { x: 400, y: 200, w: 80, h: 60 },
                    item_id: Some("item_star_scroll".into()),
                    icon_confidence: deal_conf,
                    price: Some(deal_price),
                    original_price: Some(deal_price + 200),
                    price_confidence: 0.95,
                    has_discount: true,
                }],
                extra_life: Some(ShopExtraLifeObs {
                    card_rect: PixelRect { x: 400, y: 400, w: 80, h: 60 },
                    price: Some(life_price),
                    price_confidence: 0.95,
                }),
                reroll: Some(ShopRerollObs {
                    button_rect: PixelRect { x: 200, y: 500, w: 120, h: 40 },
                    free_rerolls,
                    paid_cost: if free_rerolls == 0 { Some(150) } else { None },
                }),
                visual_gold: Some(available_gold),
            };

            let res = solve_shop_v2(&db, &tracker, &obs, available_gold, 150);

            // Invariant 1: Sum of all buy actions strictly <= effective_gold
            let sum_buy: u32 = res
                .actions
                .iter()
                .filter(|a| a.kind.is_buy())
                .filter_map(|a| a.price)
                .sum();
            prop_assert!(sum_buy <= res.effective_gold);
            prop_assert_eq!(sum_buy, res.total_spend);
            prop_assert_eq!(res.effective_gold - sum_buy, res.remaining_gold);

            // Invariant 2: No `is_owned == true` component is EVER recommended for purchase
            for act in &res.actions {
                if act.kind.is_buy() {
                    prop_assert!(!owned_rects.contains(&act.overlay_rect));
                }
            }

            // Invariant 3: Low-confidence flash deal yields Uncertain and is never bought
            if deal_conf < ICON_CONFIDENCE_THRESHOLD {
                let deal_rect = PixelRect { x: 400, y: 200, w: 80, h: 60 };
                prop_assert!(res.actions.iter().any(|a| a.overlay_rect == deal_rect && a.kind == LiveActionKind::Uncertain));
                prop_assert!(!res.actions.iter().any(|a| a.overlay_rect == deal_rect && a.kind.is_buy()));
            }

            // Invariant 4: Every player-visible string passes copy_lint
            prop_assert!(lint_live_shop_actions(&res.actions).is_empty());
        }
    }
}
