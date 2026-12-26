//! Real-time gold + inventory + shop optimal purchase sequence solver & trio (3-pick-1) decider (Spec §2.2, §2.4, §3.2).

use std::collections::{HashMap, HashSet};

use crate::core::rpg::catalog::{
    ArchetypePlan, ArchetypeProfile, BuildSlotRole, RpgCatalogDb, SlotBuildStage,
};
use crate::core::rpg::tracker::BuildTracker;
use crate::core::vision::PixelRect;

pub const ICON_CONFIDENCE_THRESHOLD: f32 = 0.72;
pub const PRICE_CONFIDENCE_THRESHOLD: f32 = 0.75;

/// Valve `dark_carnival_game_mode.vdata` true shop mechanics constants.
pub const VALVE_UPGRADE_BAIT_MULT: f32 = 12.0;
pub const VALVE_ANTIQUE_BASE_WEIGHT: f32 = 0.10;
pub const VALVE_ANTIQUE_BAIT_MULT: f32 = 9.25;
pub const VALVE_ALREADY_SEEN_DECAY: f32 = 0.50;
pub const VALVE_SKIPPED_AFFORDABLE_PENALTY: f32 = 0.05;
pub const VALVE_SCROLL_PRICE_MULT: f32 = 2.0;

/// Reroll economy guardrails (aligned with `midway-of-madness-plus` & Valve quadratic curve).
pub const FREE_REROLL_KEEP_GOLD: u32 = 450;
pub const PAID_REROLL_KEEP_GOLD: u32 = 600;
pub const PAID_REROLL_MAX_RATIO_EARLY: f32 = 0.16;
pub const PAID_REROLL_MAX_RATIO_LATE: f32 = 0.32;

pub const ITEM_AUGMENT_CLEANSER: &str = "item_dark_carnival_socket_tool_cleanse";

/// Valve `m_nShopMaxItemCost` per round: items costing above this cap cannot roll in the shop.
pub fn shop_max_item_cost(round: u8) -> u32 {
    match round {
        0..=1 => 1000,
        2 => 2000,
        3..=4 => 3000,
        5 => 4000,
        6 => 6000,
        _ => 10000,
    }
}

/// Valve `m_nRerollBaseCost` by stage tier.
pub fn reroll_base_cost_for_round(round: u8) -> u32 {
    match round {
        0..=4 => 50,
        5..=9 => 125,
        _ => 200,
    }
}

/// Valve quadratic paid reroll formula: `base + 15*n + 5*n^2` (`n` = paid rerolls already used this stage).
pub fn paid_reroll_cost(round: u8, paid_rerolls_used: u8) -> u32 {
    let base = reroll_base_cost_for_round(round);
    let n = paid_rerolls_used as u32;
    base + 15 * n + 5 * n * n
}

/// Valve Extra Life personal price: `min(800, 500 + 100 * ascension)` (does not escalate within a run).
pub fn extra_life_price(ascension: u8) -> u32 {
    (500 + 100 * (ascension as u32)).min(800)
}

/// Rounds remaining until the next Boss stage (R4, R9, R14).
pub fn rounds_until_next_boss(round: u8) -> u8 {
    match round {
        0..=4 => 4u8.saturating_sub(round),
        5..=9 => 9u8.saturating_sub(round),
        10..=14 => 14u8.saturating_sub(round),
        _ => 0,
    }
}

/// Valve `m_mapLimitedTimeOfferUpgrades`: hero-exclusive LTO upgrades that directly transform
/// Blink / Force Staff / Aether Lens into tier-5 relics/boots on purchase.
pub fn lto_hero_exclusive_upgrade(
    hero_id: u16,
    item_id: &str,
) -> Option<(&'static str, &'static str)> {
    match item_id {
        "item_blink" => match hero_id {
            155 => Some(("item_overwhelming_blink", "专属升盛势闪")), // 拉戈
            128 | 40 => Some(("item_arcane_blink", "专属升秘奥闪")),  // 电炎绝手 / 剧毒术士
            _ => None,
        },
        "item_force_staff" => match hero_id {
            // 斧王(2), 船长(23), 拍拍(70), 白牛(71), 巨魔(95), 军团(104), 紫猫(126), 玛尔斯(129), 破晓(135), 玛西(136), 凯(145)
            2 | 23 | 70 | 71 | 95 | 104 | 126 | 129 | 135 | 136 | 145 => {
                Some(("item_dc_force_boots", "专属升原力鞋"))
            }
            _ => None,
        },
        "item_aether_lens" => match hero_id {
            // 上述 11 英雄 + 风行(21) + 飞机(72)
            2 | 21 | 23 | 70 | 71 | 72 | 95 | 104 | 126 | 129 | 135 | 136 | 145 => {
                Some(("item_dc_telescope", "专属升望远镜"))
            }
            _ => None,
        },
        _ => None,
    }
}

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
    pub is_pinned: bool,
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
    pub is_pinned: bool,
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
    pub current_lives: Option<u8>,
    pub max_lives: Option<u8>,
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
    /// Optional calm, objective risk disclosure (e.g. `带减力量 · 可净化`) on protected core/pinned columns.
    pub risk_note: Option<String>,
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
    /// True only when all 4 free-reroll gates pass and the UI should highlight free reroll.
    pub recommend_free_reroll: bool,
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

/// Extract a clean Chinese ability name from Column 4 augment positive OCR text,
/// preventing glued ASCII stat lines like `"光击阵COOLDOWN: -12%"` or `"光击阵C"`.
/// Prioritizes matching the active archetype's official `ability_zh_names`, then falls back
/// to stripping trailing ASCII letters, digits, and punctuation from the first line.
pub fn extract_augment_skill_name(
    positive_text: Option<&str>,
    arch: Option<&ArchetypePlan>,
) -> Option<String> {
    let raw = positive_text?.trim();
    if raw.is_empty() {
        return None;
    }

    // 1. Prefer exact match against the active hero's official Chinese ability names
    if let Some(plan) = arch {
        let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
        for abil_name in &plan.ability_zh_names {
            if !abil_name.is_empty()
                && (raw.contains(abil_name.as_str()) || compact.contains(abil_name.as_str()))
            {
                return Some(abil_name.clone());
            }
        }
    }

    // 2. Fallback: take the first non-empty line and strip any glued ASCII / digits / symbols
    let first_line = raw.lines().map(str::trim).find(|l| !l.is_empty())?;
    let mut clean = String::new();
    for ch in first_line.chars() {
        if ch.is_ascii_alphanumeric()
            || matches!(
                ch,
                ':' | '：' | '+' | '-' | '%' | '/' | '(' | ')' | '（' | '）' | '.' | ',' | '，'
            )
        {
            break;
        }
        if !ch.is_whitespace() {
            clean.push(ch);
        }
    }
    if clean.chars().count() >= 2 {
        Some(clean)
    } else {
        None
    }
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

    // Universal severe survivability / economy curses (Valve 11 Eldritch affixes)
    if t.contains("最大生命") || t.contains("生命值") {
        return 32.0;
    }
    if t.contains("护甲") {
        return 28.0;
    }
    if t.contains("物价") || t.contains("商店") || t.contains("价格") {
        return 26.0;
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

/// Produce a concise, copy_lint-clean formal short reason for a red curse trap.
fn short_curse_reason(curse_text: Option<&str>, is_augment: bool) -> String {
    if let Some(t) = curse_text {
        if t.contains("攻击速度") || t.contains("攻速") {
            return "攻速减益 · 建议跳过".into();
        }
        if t.contains("最大生命") || t.contains("生命值") {
            return "生命值减益 · 建议跳过".into();
        }
        if t.contains("全属性") {
            return "全属性减益 · 建议跳过".into();
        }
        if t.contains("力量") {
            return "力量减益 · 建议跳过".into();
        }
        if t.contains("敏捷") {
            return "敏捷减益 · 建议跳过".into();
        }
        if t.contains("智力") {
            return "智力减益 · 建议跳过".into();
        }
        if t.contains("护甲") {
            return "护甲减益 · 建议跳过".into();
        }
        if t.contains("攻击力") {
            return "攻击力减益 · 建议跳过".into();
        }
        if t.contains("冷却") || t.contains("技能") {
            return "技能减益 · 建议跳过".into();
        }
        if t.contains("物价") || t.contains("商店") || t.contains("价格") {
            return "商店涨价 · 建议跳过".into();
        }
    }
    if is_augment {
        "负面词条代价过高 · 建议跳过".into()
    } else {
        "邪异减益 · 建议跳过".into()
    }
}

/// Concise (<= 8 chars) calm, copy_lint-clean risk reason for a cleanseable Eldritch curse
/// on a protected core or pinned column (never triggers `AvoidTrap`).
pub fn cleanseable_curse_short_reason(curse_text: Option<&str>) -> String {
    if let Some(t) = curse_text {
        if t.contains("攻击速度") || t.contains("攻速") {
            return "带减攻速·可净化".into();
        }
        if t.contains("最大生命") || t.contains("生命值") {
            return "带减血量·可净化".into();
        }
        if t.contains("物价") || t.contains("商店") || t.contains("价格") {
            return "带加物价·可净化".into();
        }
        if t.contains("全属性") {
            return "减全属·可净化".into();
        }
        if t.contains("力量") {
            return "带减力量·可净化".into();
        }
        if t.contains("敏捷") {
            return "带减敏捷·可净化".into();
        }
        if t.contains("智力") {
            return "带减智力·可净化".into();
        }
        if t.contains("护甲") {
            return "带减护甲·可净化".into();
        }
        if t.contains("攻击力") {
            return "带减攻击·可净化".into();
        }
        if t.contains("冷却") || t.contains("技能") {
            return "带伤技能·可净化".into();
        }
    }
    "带邪异·可净化".into()
}

/// Calm, objective sidebar risk note for protected core/pinned columns carrying an Eldritch curse.
pub fn cleanseable_curse_risk_note(curse_text: Option<&str>) -> String {
    if let Some(t) = curse_text {
        if t.contains("攻击速度") || t.contains("攻速") {
            return "带减攻速 · 可净化".into();
        }
        if t.contains("最大生命") || t.contains("生命值") {
            return "带减最大生命 · 可净化".into();
        }
        if t.contains("物价") || t.contains("商店") || t.contains("价格") {
            return "带涨商店物价 · 可净化".into();
        }
        if t.contains("全属性") {
            return "带减全属性 · 可净化".into();
        }
        if t.contains("力量") {
            return "带减力量 · 可净化".into();
        }
        if t.contains("敏捷") {
            return "带减敏捷 · 可净化".into();
        }
        if t.contains("智力") {
            return "带减智力 · 可净化".into();
        }
        if t.contains("护甲") {
            return "带减护甲 · 可净化".into();
        }
        if t.contains("攻击力") {
            return "带减攻击力 · 可净化".into();
        }
        if t.contains("冷却") || t.contains("技能") {
            return "带伤技能 · 可净化".into();
        }
    }
    "带邪异诅咒 · 可净化".into()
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
    let max_chars = crate::core::rpg::copy_lint::SHORT_REASON_MAX_CHARS;
    let clean: String = s
        .chars()
        .filter(|c| !matches!(c, '—' | ';' | '；'))
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return fallback.chars().take(max_chars).collect();
    }
    trimmed.chars().take(max_chars).collect()
}

/// Unified Valve-accurate column-first real-time decision solver for the full 4-column Dark Carnival shop (Spec §4.4).
/// Strictly guarantees:
/// 1. Total price of all buy actions (`is_buy()`) <= `effective_gold`.
/// 2. Any low-confidence card yields `LiveActionKind::Uncertain` (`?`, `未识清`) and is never bought.
/// 3. Any `is_owned == true` component card is strictly ignored and never recommended.
/// 4. Protected columns (pinned columns, core 6-slot target columns, or affordable core components subject to
///    Valve's `0.05x` skip penalty) NEVER emit `AvoidTrap`; Eldritch curses are disclosed calmly as cleanseable risks.
/// 5. Free and paid rerolls pass all 4 hard gates (pending page actions, keep-gold threshold, `m_nShopMaxItemCost`
///    lock, and `per run` vs `Shopkeeper's Favor` stage preservation).
/// 6. Every player-visible string passes `copy_lint` (<= 8 chars for `short_reason`, zero jargon).
pub fn solve_shop_v2(
    db: &RpgCatalogDb,
    tracker: &BuildTracker,
    obs: &ShopBoardObservation,
    available_gold: u32,
    _reroll_base_cost: u32,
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
        target_cost: u32,
        is_antique: bool,
        stage_bonus: f32,
        owned_component_count: usize,
        missing: Vec<String>,
    }

    let mut active_needs: Vec<ActiveSlotNeed> = Vec::new();
    let mut need_counts: HashMap<String, usize> = HashMap::new();
    for sp in &slot_progress {
        if matches!(sp.stage, SlotBuildStage::FinalOwned | SlotBuildStage::EarlyReady) {
            continue;
        }
        let item_def = db.item(&sp.active_target_item_id);
        let is_antique = item_def.map(|d| d.is_antique).unwrap_or(false);
        let target_cost = item_def.map(|d| d.cost).unwrap_or(sp.recipe.total_cost);
        let stage_bonus = slot_stage_bonus(sp.role, round);
        *need_counts.entry(sp.active_target_item_id.clone()).or_insert(0) += 1;
        for m in &sp.recipe.missing_components {
            *need_counts.entry(m.clone()).or_insert(0) += 1;
        }
        active_needs.push(ActiveSlotNeed {
            target_id: sp.active_target_item_id.clone(),
            target_cost,
            is_antique,
            stage_bonus,
            owned_component_count: sp.recipe.owned_components.len(),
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
        risk_note: Option<String>,
        curse_short_reason: Option<String>,
        overlay_rect: PixelRect,
        pin_rect: Option<PixelRect>,
        pin_col_idx: Option<u8>,
        pin_title: Option<String>,
        pin_icon_id: Option<u16>,
        already_pinned: bool,
        col_is_core: bool,
        col_has_discounted_pos: bool,
        is_unpinnable_lto: bool,
        item_id: Option<String>,
        is_finish: bool,
    }

    let mut candidates: Vec<CandidateAction> = Vec::new();
    let mut deferred_extra_life: Option<CandidateAction> = None;
    let mut traps: Vec<LiveShopAction> = Vec::new();
    let mut uncertains: Vec<LiveShopAction> = Vec::new();

    // 1. Evaluate Columns 1..3 with Column-First Intent & Protected-Column Invariant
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

        let col_icon_ok =
            col.item_id.is_some() && col.icon_confidence >= ICON_CONFIDENCE_THRESHOLD;
        let col_price_ok =
            col.total_price.is_some() && col.price_confidence >= PRICE_CONFIDENCE_THRESHOLD;

        let col_target_need = col
            .item_id
            .as_deref()
            .and_then(|cid| active_needs.iter().find(|n| n.target_id == cid));
        let col_is_core = col_target_need.is_some();
        let col_has_discounted_pos = col.components.iter().any(|c| {
            !c.is_owned
                && c.kind != ComponentCardKind::Scroll
                && c.has_discount
                && matches!(c.affix_polarity, AffixPolarity::Positive(_))
        });

        // Highest-severity Eldritch curse among unowned components in this column (for calm disclosure)
        let col_worst_curse: Option<(&str, f32)> = col
            .components
            .iter()
            .filter(|c| {
                !c.is_owned
                    && c.kind != ComponentCardKind::Scroll
                    && c.affix_polarity == AffixPolarity::NegativeCurse
            })
            .map(|c| {
                let txt = c.affix_text.as_deref().unwrap_or("");
                let sev = curse_penalty(c.affix_text.as_deref(), profile);
                (txt, sev)
            })
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));

        let col_risk_note = col_worst_curse.map(|(txt, _)| {
            cleanseable_curse_risk_note(if txt.is_empty() { None } else { Some(txt) })
        });
        let col_curse_short = col_worst_curse.map(|(txt, _)| {
            cleanseable_curse_short_reason(if txt.is_empty() { None } else { Some(txt) })
        });

        // 1a. Whole column finished item
        if col_icon_ok && col_price_ok {
            let cid = col.item_id.as_ref().unwrap();
            let cprice = col.total_price.unwrap();
            if let Some(tn) = col_target_need {
                let mut score = 86.0 + tn.stage_bonus;
                // Valve 0.05x (-95%) affordable skip-penalty protection
                if cprice <= effective_gold {
                    score += 8.0;
                }
                // Valve 0.5x already-seen decay awareness
                if tracker.seen_items.contains(cid) {
                    score += 3.0;
                }
                // Lightweight Eldritch curse cost (socketed on item, cleanseable via Augment Cleanser)
                if let Some((_, sev)) = col_worst_curse {
                    score -= sev * 0.25;
                }
                score = score.clamp(-50.0, 94.0);

                let reason = if let Some(ref csr) = col_curse_short {
                    csr.clone()
                } else if tn.is_antique {
                    "即合古董".into()
                } else {
                    "核心成品".into()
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
                    affix_polarity: if col_worst_curse.is_some() {
                        AffixPolarity::NegativeCurse
                    } else {
                        AffixPolarity::None
                    },
                    short_reason: clamp_short_reason(&reason, "核心成品"),
                    risk_note: col_risk_note.clone(),
                    curse_short_reason: col_curse_short.clone(),
                    overlay_rect: col.header_rect,
                    pin_rect: Some(col.pin_rect),
                    pin_col_idx: Some(col.col_idx),
                    pin_title: Some(format!(
                        "锁定{col_name} · {}",
                        col_item_zh.as_deref().unwrap_or("核心物品")
                    )),
                    pin_icon_id: col_icon_id,
                    already_pinned: col.is_pinned,
                    col_is_core: true,
                    col_has_discounted_pos,
                    is_unpinnable_lto: false,
                    item_id: Some(cid.clone()),
                    is_finish: true,
                });
            }
        } else if col.item_id.is_some() || col.total_price.is_some() {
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
                    risk_note: None,
                    overlay_rect: col.header_rect,
                    overlay_style: OverlayBadgeStyle::IronUncertain,
                    item_id: None,
                });
            }
        }

        // 1b. Component cards beneath this column
        for comp in &col.components {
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
                    risk_note: None,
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

            let mut b_match = 10.0f32;
            let mut is_finish = false;
            let mut is_route_match = false;
            let mut bait_bonus = 0.0f32;
            let mut base_reason = "路线配件".to_string();

            for tn in &active_needs {
                if tn.missing.contains(item_id) {
                    is_route_match = true;
                    // Valve 12x (regular) / 9.25x (antique) upgrade bait bonus when owning 0 components so far
                    if tn.owned_component_count == 0 {
                        bait_bonus = if tn.is_antique { 8.0 } else { 6.0 };
                    }
                    if tn.missing.len() == 1 {
                        is_finish = true;
                        b_match = 84.0 + tn.stage_bonus;
                        base_reason = if tn.is_antique {
                            "即合古董".into()
                        } else {
                            "齐件成型".into()
                        };
                    } else {
                        b_match = 62.0 + tn.stage_bonus;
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

            // HARD INVARIANT: Any component inside a pinned column, a core 6-slot column,
            // or matching a core target (where skipping an affordable piece triggers Valve's -95% penalty)
            // is PROTECTED and MUST NEVER emit `AvoidTrap`.
            let is_protected = col.is_pinned || col_is_core || is_route_match;

            let mut ev = b_match + bait_bonus;
            if is_route_match && price <= effective_gold {
                // Valve 0.05x (-95%) affordable skip penalty protection
                ev += 6.0;
            }
            if is_route_match && tracker.seen_items.contains(item_id) {
                // Valve 0.5x already-seen decay awareness
                ev += 3.0;
            }

            let mut risk_note: Option<String> = None;
            let mut curse_short: Option<String> = None;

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
                    let raw_pen = curse_penalty(comp.affix_text.as_deref(), profile);
                    if is_protected {
                        // Lightweight penalty (aligned with midway-of-madness-plus -0.8 winrate pts;
                        // Eldritch curses bind to the item socket and can be cleansed with Augment Cleanser).
                        ev -= raw_pen * 0.25;
                        let csr = cleanseable_curse_short_reason(comp.affix_text.as_deref());
                        risk_note = Some(cleanseable_curse_risk_note(comp.affix_text.as_deref()));
                        base_reason = csr.clone();
                        curse_short = Some(csr);
                    } else {
                        // Non-core, unpinned column: warn only for severe/lethal Eldritch curses on tempting items
                        ev -= raw_pen;
                        if raw_pen >= 24.0 && (comp.has_discount || b_match >= 48.0) {
                            let trap_reason = short_curse_reason(comp.affix_text.as_deref(), false);
                            traps.push(LiveShopAction {
                                kind: LiveActionKind::AvoidTrap,
                                score: ev.min(25.0),
                                badge_text: "谨慎购买".into(),
                                title: title.clone(),
                                location_hint: loc.clone(),
                                icon_id,
                                price: Some(price),
                                deficit_gold: None,
                                has_discount: comp.has_discount,
                                affix_polarity: comp.affix_polarity,
                                short_reason: clamp_short_reason(&trap_reason, "邪异减益 · 建议跳过"),
                                risk_note: None,
                                overlay_rect: comp.card_rect,
                                overlay_style: OverlayBadgeStyle::CrimsonAvoid,
                                item_id: Some(item_id.clone()),
                            });
                        }
                        continue;
                    }
                }
                AffixPolarity::None => {}
            }

            if comp.has_discount && b_match >= 48.0 {
                ev += 10.0;
            }
            ev = ev.clamp(-50.0, 94.0);

            if ev >= 55.0 {
                let kind = if is_finish {
                    LiveActionKind::FinishNow
                } else if is_route_match {
                    LiveActionKind::BuyComponent(0)
                } else {
                    LiveActionKind::BuyTempo
                };
                let pin_label = col_item_zh
                    .as_deref()
                    .map(|z| format!("锁定{col_name} · {z}"))
                    .unwrap_or_else(|| format!("锁定{col_name}"));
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
                    risk_note: risk_note.or_else(|| col_risk_note.clone()),
                    curse_short_reason: curse_short.or_else(|| col_curse_short.clone()),
                    overlay_rect: comp.card_rect,
                    pin_rect: Some(col.pin_rect),
                    pin_col_idx: Some(col.col_idx),
                    pin_title: Some(pin_label),
                    pin_icon_id: col_icon_id.or(icon_id),
                    already_pinned: col.is_pinned,
                    col_is_core,
                    col_has_discounted_pos,
                    is_unpinnable_lto: false,
                    item_id: Some(item_id.clone()),
                    is_finish,
                });
            }
        }
    }

    // 2. Evaluate Column 4 Top Independent Augment Scroll (2.0x Valve scroll premium + pinnable)
    if let Some(aug) = &obs.augment {
        if let (Some(price), true) = (aug.price, aug.price_confidence >= PRICE_CONFIDENCE_THRESHOLD)
        {
            let rarity = aug.rarity.unwrap_or(AffixRarity::Common);
            let pos_bonus = skill_affix_bonus(aug.positive_text.as_deref(), rarity, active_arch);
            let raw_cur_pen = if aug.curse_text.is_some() {
                curse_penalty(aug.curse_text.as_deref(), profile)
            } else {
                0.0
            };
            // Valve m_flAffixEnchantmentScrollPriceMultiplier = 2.0: independent scrolls cost 2x vs component affixes
            let scroll_premium_pen = match rarity {
                AffixRarity::Common => 14.0,
                AffixRarity::Rare => 6.0,
                AffixRarity::Epic | AffixRarity::Legendary => 0.0,
            };
            let price_pen = (price as f32 / 100.0) * if round <= 4 { 3.2 } else { 1.8 };
            let eff_cur_pen = if aug.is_pinned {
                raw_cur_pen * 0.25
            } else {
                raw_cur_pen
            };
            let ev_aug =
                (42.0 + pos_bonus - scroll_premium_pen - eff_cur_pen - price_pen).clamp(-50.0, 95.0);

            let aug_title = extract_augment_skill_name(aug.positive_text.as_deref(), active_arch)
                .map(|s| format!("右上强化 · {s}"))
                .unwrap_or_else(|| "右上强化".into());
            let aug_icon_id = match_ability_icon_id(aug.positive_text.as_deref(), active_arch)
                .unwrap_or(ICON_ID_AUGMENT_BADGE);

            let aug_risk_note = aug
                .curse_text
                .as_deref()
                .map(|t| cleanseable_curse_risk_note(Some(t)));
            let aug_curse_short = aug
                .curse_text
                .as_deref()
                .map(|t| cleanseable_curse_short_reason(Some(t)));

            if ev_aug >= 66.0 {
                let reason = if let Some(ref csr) = aug_curse_short {
                    csr.clone()
                } else if rarity == AffixRarity::Legendary {
                    "传说核心强化".into()
                } else if pos_bonus >= 34.0 {
                    "主技能大增".into()
                } else {
                    "高阶好词条".into()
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
                    short_reason: clamp_short_reason(&reason, "高阶好词条"),
                    risk_note: aug_risk_note,
                    curse_short_reason: aug_curse_short,
                    overlay_rect: aug.card_rect,
                    pin_rect: Some(aug.pin_rect),
                    pin_col_idx: Some(3),
                    pin_title: Some("锁定右上强化".into()),
                    pin_icon_id: Some(aug_icon_id),
                    already_pinned: aug.is_pinned,
                    col_is_core: false,
                    col_has_discounted_pos: false,
                    is_unpinnable_lto: false,
                    item_id: None,
                    is_finish: false,
                });
            } else if !aug.is_pinned && aug.curse_text.is_some() && (raw_cur_pen >= 24.0 || ev_aug <= 32.0) {
                let trap_reason = short_curse_reason(aug.curse_text.as_deref(), true);
                traps.push(LiveShopAction {
                    kind: LiveActionKind::AvoidTrap,
                    score: ev_aug,
                    badge_text: "谨慎购买".into(),
                    title: aug_title,
                    location_hint: "右上强化".into(),
                    icon_id: Some(aug_icon_id),
                    price: Some(price),
                    deficit_gold: None,
                    has_discount: false,
                    affix_polarity: AffixPolarity::NegativeCurse,
                    short_reason: clamp_short_reason(&trap_reason, "负面词条代价过高 · 建议跳过"),
                    risk_note: None,
                    overlay_rect: aug.card_rect,
                    overlay_style: OverlayBadgeStyle::CrimsonAvoid,
                    item_id: None,
                });
            }
        }
    }

    // 3. Evaluate Column 4 Middle Limited-Time Offers (Fixed 20% off, CANNOT be pinned)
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
                risk_note: None,
                overlay_rect: deal.card_rect,
                overlay_style: OverlayBadgeStyle::IronUncertain,
                item_id: None,
            });
            continue;
        }

        let item_id = deal.item_id.as_ref().unwrap();
        let price = deal.price.unwrap();
        let item_def = db.item(item_id);
        let souv_def = db.souvenir(item_id);
        let title = item_def
            .map(|d| d.zh_name.clone())
            .or_else(|| souv_def.map(|s| s.zh_name.clone()))
            .unwrap_or_else(|| "特惠装备".into());
        let icon_id = item_def
            .map(|d| d.icon_id)
            .or_else(|| souv_def.map(|s| s.icon_id));

        // 3a. Souvenir in LTO (~13% rate, unpinnable, permanent power)
        if souv_def.is_some() || item_id.starts_with("item_dark_carnival_relic_") {
            if !tracker.owned_souvenirs.iter().any(|s| s == item_id) {
                candidates.push(CandidateAction {
                    kind: LiveActionKind::FlashDealBuy,
                    score: 98.0,
                    badge_text: "限时特惠".into(),
                    title,
                    location_hint: "右列特惠".into(),
                    icon_id,
                    price,
                    has_discount: deal.has_discount,
                    affix_polarity: AffixPolarity::None,
                    short_reason: "稀有纪念品".into(),
                    risk_note: None,
                    curse_short_reason: None,
                    overlay_rect: deal.card_rect,
                    pin_rect: None,
                    pin_col_idx: None,
                    pin_title: None,
                    pin_icon_id: icon_id,
                    already_pinned: false,
                    col_is_core: false,
                    col_has_discounted_pos: false,
                    is_unpinnable_lto: true,
                    item_id: Some(item_id.clone()),
                    is_finish: false,
                });
            }
            continue;
        }

        // 3b. Non-slot consumables (Aghanim's Shard / Moon Shard)
        if let Some(cons) = active_arch
            .and_then(|a| a.consumables.iter().find(|c| &c.item_id == item_id))
        {
            let already_owned = tracker.owned_items.iter().any(|it| it == item_id);
            if !already_owned && round >= cons.min_round {
                let ev = (cons.deal_priority as f32 + if deal.has_discount { 12.0 } else { 0.0 })
                    .clamp(88.0, 97.0);
                candidates.push(CandidateAction {
                    kind: LiveActionKind::FlashDealBuy,
                    score: ev,
                    badge_text: "限时特惠".into(),
                    title,
                    location_hint: "右列特惠".into(),
                    icon_id,
                    price,
                    has_discount: deal.has_discount,
                    affix_polarity: AffixPolarity::None,
                    short_reason: clamp_short_reason(&cons.short_reason, "限时 8 折 · 优先购买"),
                    risk_note: None,
                    curse_short_reason: None,
                    overlay_rect: deal.card_rect,
                    pin_rect: None,
                    pin_col_idx: None,
                    pin_title: None,
                    pin_icon_id: icon_id,
                    already_pinned: false,
                    col_is_core: false,
                    col_has_discounted_pos: false,
                    is_unpinnable_lto: true,
                    item_id: Some(item_id.clone()),
                    is_finish: false,
                });
                continue;
            }
        } else if item_id == "item_aghanims_shard"
            && !tracker.owned_items.iter().any(|it| it == item_id)
            && round >= 2
        {
            // Fallback Shard recognition even for minimal test catalogs without consumables list
            candidates.push(CandidateAction {
                kind: LiveActionKind::FlashDealBuy,
                score: 96.0,
                badge_text: "限时特惠".into(),
                title,
                location_hint: "右列特惠".into(),
                icon_id,
                price,
                has_discount: deal.has_discount,
                affix_polarity: AffixPolarity::None,
                short_reason: "限时 8 折 · 优先购买".into(),
                risk_note: None,
                curse_short_reason: None,
                overlay_rect: deal.card_rect,
                pin_rect: None,
                pin_col_idx: None,
                pin_title: None,
                pin_icon_id: icon_id,
                already_pinned: false,
                col_is_core: false,
                col_has_discounted_pos: false,
                is_unpinnable_lto: true,
                item_id: Some(item_id.clone()),
                is_finish: false,
            });
            continue;
        }

        // 3c. Valve `m_mapLimitedTimeOfferUpgrades` hero-exclusive relic/boot upgrade
        if let Some((upgrade_id, upg_reason)) = tracker
            .hero_id
            .and_then(|hid| lto_hero_exclusive_upgrade(hid, item_id))
        {
            if !tracker.owned_items.iter().any(|it| it == upgrade_id) {
                let upg_icon = db.item(upgrade_id).map(|d| d.icon_id).or(icon_id);
                candidates.push(CandidateAction {
                    kind: LiveActionKind::FlashDealBuy,
                    score: 95.0,
                    badge_text: "限时特惠".into(),
                    title,
                    location_hint: "右列特惠".into(),
                    icon_id: upg_icon,
                    price,
                    has_discount: deal.has_discount,
                    affix_polarity: AffixPolarity::None,
                    short_reason: clamp_short_reason(upg_reason, "专属古董升级"),
                    risk_note: None,
                    curse_short_reason: None,
                    overlay_rect: deal.card_rect,
                    pin_rect: None,
                    pin_col_idx: None,
                    pin_title: None,
                    pin_icon_id: upg_icon,
                    already_pinned: false,
                    col_is_core: false,
                    col_has_discounted_pos: false,
                    is_unpinnable_lto: true,
                    item_id: Some(item_id.clone()),
                    is_finish: false,
                });
                continue;
            }
        }

        // 3d. Augment Cleanser in LTO: strong buy ONLY when carrying an Eldritch curse
        if item_id == ITEM_AUGMENT_CLEANSER {
            if tracker.has_eldritch_curse {
                candidates.push(CandidateAction {
                    kind: LiveActionKind::FlashDealBuy,
                    score: 84.0,
                    badge_text: "限时特惠".into(),
                    title,
                    location_hint: "右列特惠".into(),
                    icon_id,
                    price,
                    has_discount: deal.has_discount,
                    affix_polarity: AffixPolarity::None,
                    short_reason: "洗掉邪异诅咒".into(),
                    risk_note: None,
                    curse_short_reason: None,
                    overlay_rect: deal.card_rect,
                    pin_rect: None,
                    pin_col_idx: None,
                    pin_title: None,
                    pin_icon_id: icon_id,
                    already_pinned: false,
                    col_is_core: false,
                    col_has_discounted_pos: false,
                    is_unpinnable_lto: true,
                    item_id: Some(item_id.clone()),
                    is_finish: false,
                });
            }
            continue;
        }

        // 3e. Matches active 6-slot target or missing component
        if let Some(tn) = active_needs
            .iter()
            .find(|n| &n.target_id == item_id || n.missing.contains(item_id))
        {
            let ev = (82.0 + tn.stage_bonus + if deal.has_discount { 8.0 } else { 0.0 })
                .clamp(65.0, 95.0);
            candidates.push(CandidateAction {
                kind: LiveActionKind::FlashDealBuy,
                score: ev,
                badge_text: "限时特惠".into(),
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
                risk_note: None,
                curse_short_reason: None,
                overlay_rect: deal.card_rect,
                pin_rect: None,
                pin_col_idx: None,
                pin_title: None,
                pin_icon_id: icon_id,
                already_pinned: false,
                col_is_core: false,
                col_has_discounted_pos: false,
                is_unpinnable_lto: true,
                item_id: Some(item_id.clone()),
                is_finish: &tn.target_id == item_id,
            });
            continue;
        }
        // Non-core ordinary 80% LTO items are intentionally skipped so they never drain core economy.
    }

    // 4. Evaluate Column 4 Bottom Extra Life (Personal independent, min(800, 500 + 100*ascension), never escalates)
    if let Some(life) = &obs.extra_life {
        if let (Some(price), true) = (life.price, life.price_confidence >= PRICE_CONFIDENCE_THRESHOLD)
        {
            let cur_lives = life.current_lives.or(tracker.lives);
            let max_lives = life.max_lives.unwrap_or(tracker.max_lives).max(1);
            let at_full_lives = cur_lives.is_some_and(|l| l >= max_lives);

            if !at_full_lives {
                let expected_price = extra_life_price(tracker.ascension_level());
                let to_boss = rounds_until_next_boss(round);
                let (mut ev_life, reason) = match cur_lives {
                    Some(0) => {
                        if to_boss <= 1 || round >= 6 {
                            (92.0f32, "零命防发条咒")
                        } else {
                            (78.0, "零命尽快补")
                        }
                    }
                    Some(1) => {
                        if to_boss <= 1 || round >= 8 {
                            (80.0, "残命近王必买")
                        } else if round >= 5 {
                            (66.0, "一命稳容错")
                        } else {
                            (42.0, "先出核心装")
                        }
                    }
                    Some(2) => {
                        if round >= 11 && effective_gold >= price.saturating_add(400) {
                            (63.0, "决战补满容错")
                        } else {
                            (36.0, "先买装再买命")
                        }
                    }
                    Some(_) => (18.0, "余命充足"),
                    None => {
                        if round >= 9 && (to_boss <= 1 || round >= 11) {
                            (64.0, "后期买命防翻")
                        } else {
                            (32.0, "先出核心装")
                        }
                    }
                };
                if price < expected_price {
                    ev_life += 3.0;
                }
                ev_life = ev_life.clamp(-50.0, 96.0);

                if ev_life >= 62.0 {
                    let life_cand = CandidateAction {
                        kind: LiveActionKind::BuyExtraLife,
                        score: ev_life,
                        badge_text: "买命保底".into(),
                        title: "生命 +1".into(),
                        location_hint: "右下生命".into(),
                        icon_id: Some(ICON_ID_LIFE_BADGE),
                        price,
                        has_discount: price < expected_price,
                        affix_polarity: AffixPolarity::None,
                        short_reason: clamp_short_reason(reason, "后期买命防翻"),
                        risk_note: None,
                        curse_short_reason: None,
                        overlay_rect: life.card_rect,
                        pin_rect: None,
                        pin_col_idx: None,
                        pin_title: None,
                        pin_icon_id: Some(ICON_ID_LIFE_BADGE),
                        already_pinned: false,
                        col_is_core: false,
                        col_has_discounted_pos: false,
                        is_unpinnable_lto: false,
                        item_id: None,
                        is_finish: false,
                    };
                    if ev_life >= 75.0 {
                        candidates.push(life_cand);
                    } else {
                        // Non-emergency life: buy core items & evaluate worthwhile rerolls first
                        // (Extra Life never disappears on shop reroll).
                        deferred_extra_life = Some(life_cand);
                    }
                }
            }
        }
    }

    // 5. Two-Pass Budget Allocation:
    //    Pass 1: Allocate affordable immediate buys (unpinnable LTOs beat ties over pinnable columns).
    //    Pass 2: Recommend PinColumn with TRUE post-buy remaining gold deficit.
    candidates.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.is_unpinnable_lto.cmp(&a.is_unpinnable_lto))
            .then_with(|| a.price.cmp(&b.price))
    });

    let mut actions: Vec<LiveShopAction> = Vec::new();
    let mut badges: Vec<OverlayBadge> = Vec::new();
    let mut rem_gold = effective_gold;
    let mut total_spend = 0u32;
    let mut buy_comp_rank: u8 = 0;
    let mut bought_col_whole: HashSet<u8> = HashSet::new();
    let mut bought_component_cols: HashSet<u8> = HashSet::new();
    let mut newly_pinned_cols: HashSet<u8> = HashSet::new();
    let mut any_bought = false;
    let mut skipped_affordable_high = false;
    let mut unbought_candidates: Vec<CandidateAction> = Vec::new();

    // Pass 1: Affordable immediate buys
    for cand in candidates {
        if let Some(col_idx) = cand.pin_col_idx {
            if bought_col_whole.contains(&col_idx) {
                continue;
            }
        }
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
                    "限时特惠".to_string(),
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
                        unbought_candidates.push(cand);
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
                    true,
                ),
                other => (
                    other,
                    cand.badge_text.clone(),
                    OverlayBadgeStyle::BronzePrimary,
                    false,
                ),
            };

            rem_gold -= cand.price;
            total_spend = total_spend.saturating_add(cand.price);
            any_bought = true;
            if let Some(ref iid) = cand.item_id {
                if let Some(c) = need_counts.get_mut(iid) {
                    *c = c.saturating_sub(1);
                }
            }
            if let Some(col_idx) = cand.pin_col_idx {
                if final_kind == LiveActionKind::FinishNow && cand.location_hint.contains("整件") {
                    bought_col_whole.insert(col_idx);
                } else if matches!(final_kind, LiveActionKind::BuyComponent(_)) && cand.col_is_core {
                    bought_component_cols.insert(col_idx);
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
                risk_note: cand.risk_note,
                overlay_rect: cand.overlay_rect,
                overlay_style: style,
                item_id: cand.item_id,
            });
        } else {
            unbought_candidates.push(cand);
        }
    }

    // Pass 2: PinColumn Recommendations (multi-column & top-right augment supported, TRUE post-buy deficit)
    for cand in unbought_candidates {
        if cand.score < 66.0 || cand.already_pinned {
            continue;
        }
        let (Some(pin_rect), Some(col_idx)) = (cand.pin_rect, cand.pin_col_idx) else {
            continue;
        };
        if bought_col_whole.contains(&col_idx) || !newly_pinned_cols.insert(col_idx) {
            continue;
        }

        let deficit = cand.price.saturating_sub(rem_gold);
        let reason = if bought_component_cols.contains(&col_idx) && cand.col_is_core {
            // Owner Rule 3: buying 1 component without pinning lets the column reroll next stage
            "锁定保留至下回合".to_string()
        } else if let Some(ref csr) = cand.curse_short_reason {
            csr.clone()
        } else if cand.col_has_discounted_pos
            || (cand.has_discount && matches!(cand.affix_polarity, AffixPolarity::Positive(_)))
        {
            "保留折扣强化物品".to_string()
        } else if cand.is_finish {
            "锁定槽位 · 下回合合成".to_string()
        } else {
            "锁定槽位 · 下回合购买".to_string()
        };
        let reason = clamp_short_reason(&reason, "锁定槽位 · 下回合购买");
        let loc = if col_idx < 3 {
            format!("{}锁定", col_label(col_idx))
        } else {
            "右上锁定".into()
        };
        badges.push(OverlayBadge {
            rect: pin_rect,
            highlight_card: false,
            style: OverlayBadgeStyle::BronzeLock,
            action_label: "锁定槽位".into(),
            short_reason: reason.clone(),
        });
        actions.push(LiveShopAction {
            kind: LiveActionKind::PinColumn,
            score: cand.score,
            badge_text: "锁定槽位".into(),
            title: cand.pin_title.unwrap_or(cand.title),
            location_hint: loc,
            icon_id: cand.pin_icon_id.or(cand.icon_id),
            price: Some(cand.price),
            deficit_gold: Some(deficit),
            has_discount: cand.has_discount,
            affix_polarity: cand.affix_polarity,
            short_reason: reason,
            risk_note: cand.risk_note,
            overlay_rect: pin_rect,
            overlay_style: OverlayBadgeStyle::BronzeLock,
            item_id: cand.item_id,
        });
    }

    // 6. Reroll 4 Hard Gates + Deferred Non-Emergency Extra Life + SaveGold
    let free_rerolls = obs.reroll.as_ref().map(|r| r.free_rerolls).unwrap_or(0);
    let max_item_cost = shop_max_item_cost(round);
    let all_targets_cost_locked = !active_needs.is_empty()
        && active_needs.iter().all(|n| n.target_cost > max_item_cost);
    let has_bait = active_needs
        .iter()
        .any(|n| n.target_cost <= max_item_cost && n.owned_component_count > 0);
    let has_favor = tracker.has_shopkeepers_favor();
    let has_pending_page_action =
        any_bought || !newly_pinned_cols.is_empty() || skipped_affordable_high;

    let mut recommend_free_reroll = false;
    let mut emitted_reroll = false;

    if let Some(reroll) = &obs.reroll {
        if reroll.free_rerolls > 0 {
            // Gate 1: No pending must-buys or unpinned core columns on current page
            // Gate 2: Post-buy remaining gold >= FREE_REROLL_KEEP_GOLD (450g)
            // Gate 3: Active core targets are not locked behind `m_nShopMaxItemCost`
            // Gate 4: Distinguish `Shopkeeper's Favor` (per stage) vs upgrade-tree `per run` (persists across rounds)
            let gate1_ok = !has_pending_page_action;
            let gate2_ok = rem_gold >= FREE_REROLL_KEEP_GOLD;
            let gate3_ok = !all_targets_cost_locked;
            let gate4_reason: Option<&str> = if has_favor {
                Some("店主眷顾可刷")
            } else if round <= 4 {
                None
            } else if round <= 6 {
                if has_bait && rem_gold >= 1000 {
                    Some("有诱饵可白刷")
                } else {
                    None
                }
            } else if round >= 10 || has_bait || rem_gold >= 900 {
                Some("高上限可白刷")
            } else {
                None
            };

            if gate1_ok && gate2_ok && gate3_ok {
                if let Some(reason_txt) = gate4_reason {
                    recommend_free_reroll = true;
                    emitted_reroll = true;
                    badges.push(OverlayBadge {
                        rect: reroll.button_rect,
                        highlight_card: false,
                        style: OverlayBadgeStyle::BronzePrimary,
                        action_label: "免费刷新".into(),
                        short_reason: clamp_short_reason(reason_txt, "时机好可白刷"),
                    });
                    actions.push(LiveShopAction {
                        kind: LiveActionKind::FreeReroll,
                        score: 64.0,
                        badge_text: "免费刷新".into(),
                        title: "刷新商店".into(),
                        location_hint: "底中按钮".into(),
                        icon_id: Some(ICON_ID_REROLL_BADGE),
                        price: Some(0),
                        deficit_gold: None,
                        has_discount: false,
                        affix_polarity: AffixPolarity::None,
                        short_reason: clamp_short_reason(reason_txt, "时机好可白刷"),
                        risk_note: None,
                        overlay_rect: reroll.button_rect,
                        overlay_style: OverlayBadgeStyle::BronzePrimary,
                        item_id: None,
                    });
                }
            }
        } else if !has_pending_page_action && !all_targets_cost_locked {
            // Paid reroll: Valve quadratic formula `base + 15*n + 5*n^2`,
            // ratio <= 16% (R13+ <= 32%), and keep >= 600g after rerolling.
            let paid_cost = reroll
                .paid_cost
                .unwrap_or_else(|| paid_reroll_cost(round, tracker.paid_rerolls_this_round));
            let max_ratio = if round >= 13 {
                PAID_REROLL_MAX_RATIO_LATE
            } else {
                PAID_REROLL_MAX_RATIO_EARLY
            };
            let ratio_ok = (paid_cost as f32) <= (rem_gold as f32) * max_ratio;
            let keep_ok = rem_gold >= paid_cost.saturating_add(PAID_REROLL_KEEP_GOLD);
            let early_ok = round >= 5 || has_bait || rem_gold >= 1200;

            if ratio_ok && keep_ok && early_ok {
                emitted_reroll = true;
                badges.push(OverlayBadge {
                    rect: reroll.button_rect,
                    highlight_card: false,
                    style: OverlayBadgeStyle::BronzeLock,
                    action_label: "刷新商店".into(),
                    short_reason: "当前无推荐购买项".into(),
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
                    short_reason: "当前无推荐购买项".into(),
                    risk_note: None,
                    overlay_rect: reroll.button_rect,
                    overlay_style: OverlayBadgeStyle::BronzeLock,
                    item_id: None,
                });
            }
        }
    }

    // Non-emergency Extra Life: only buy if no worthwhile reroll is taking priority
    if !emitted_reroll {
        if let Some(life_cand) = deferred_extra_life {
            if life_cand.price <= rem_gold {
                rem_gold -= life_cand.price;
                total_spend = total_spend.saturating_add(life_cand.price);
                any_bought = true;
                badges.push(OverlayBadge {
                    rect: life_cand.overlay_rect,
                    highlight_card: false,
                    style: OverlayBadgeStyle::BronzePrimary,
                    action_label: "买命保底".into(),
                    short_reason: life_cand.short_reason.clone(),
                });
                actions.push(LiveShopAction {
                    kind: LiveActionKind::BuyExtraLife,
                    score: life_cand.score,
                    badge_text: "买命保底".into(),
                    title: life_cand.title,
                    location_hint: life_cand.location_hint,
                    icon_id: life_cand.icon_id,
                    price: Some(life_cand.price),
                    deficit_gold: None,
                    has_discount: life_cand.has_discount,
                    affix_polarity: AffixPolarity::None,
                    short_reason: life_cand.short_reason,
                    risk_note: None,
                    overlay_rect: life_cand.overlay_rect,
                    overlay_style: OverlayBadgeStyle::BronzePrimary,
                    item_id: None,
                });
            }
        }
    }

    if !any_bought && newly_pinned_cols.is_empty() && !emitted_reroll && rem_gold > 0 {
        let save_reason = if all_targets_cost_locked {
            "留钱等高上限"
        } else {
            "攒核心大件"
        };
        let rect = obs
            .reroll
            .as_ref()
            .map(|r| r.button_rect)
            .unwrap_or(PixelRect {
                x: 0,
                y: 0,
                w: 1,
                h: 1,
            });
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
            short_reason: save_reason.into(),
            risk_note: None,
            overlay_rect: rect,
            overlay_style: OverlayBadgeStyle::BronzeLock,
            item_id: None,
        });
    }

    // Append up to 2 high-confidence AvoidTraps (only non-core / unpinned independent scrolls)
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
        recommend_free_reroll,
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
                    (0.40, "通用可选".into(), false, false)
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
                "推荐".to_string(),
                OverlayBadgeStyle::BronzePrimary,
                true,
                if tag.chars().count() <= 14 && !tag.is_empty() {
                    tag
                } else {
                    "契合当前方案".into()
                },
            )
        } else if score < 0.48 || clearly_off_build || severe_curse_trap {
            (
                TrioRank::Avoid,
                "谨慎购买".to_string(),
                OverlayBadgeStyle::CrimsonAvoid,
                false,
                if severe_curse_trap {
                    "负面词条代价过高 · 建议跳过".into()
                } else {
                    "与当前方案冲突".into()
                },
            )
        } else {
            (
                TrioRank::Secondary,
                "可选".to_string(),
                OverlayBadgeStyle::BronzeLock,
                false,
                if tag.chars().count() <= 14 && !tag.is_empty() {
                    tag
                } else {
                    "可补充防御能力".into()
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
                skill_summary: "优先 Q · 次选 W · 终极技能优先".into(),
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
                is_pinned: false,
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
                is_pinned: false,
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
    fn protected_pinned_and_core_columns_never_emit_avoid_trap() {
        use crate::core::rpg::copy_lint::lint_live_shop_actions;

        let db = RpgCatalogDb::from_json(include_bytes!("../../../assets/rpg_catalog.json")).expect("embedded rpg catalog");
        let mut tracker = BuildTracker::new();
        tracker.set_hero(123, &db); // Hoodwink
        tracker.manual_select_archetype("hoodwink_acorn", &db);
        tracker.set_round(2);
        tracker.manual_add_item("item_boots", &db);

        let rect = PixelRect { x: 10, y: 10, w: 120, h: 60 };
        let obs = ShopBoardObservation {
            columns: vec![
                // Col 0: Core column (Dragon Lance) with Eldritch-cursed Blade of Alacrity
                ShopColumnObs {
                    col_idx: 0,
                    header_rect: rect,
                    pin_rect: rect,
                    is_pinned: false,
                    item_id: Some("item_dragon_lance".into()),
                    icon_confidence: 0.96,
                    total_price: Some(2110),
                    price_confidence: 0.98,
                    components: vec![ShopComponentObs {
                        col_idx: 0,
                        row_idx: 0,
                        kind: ComponentCardKind::Affixed,
                        card_rect: PixelRect { x: 10, y: 100, w: 120, h: 90 },
                        item_id: Some("item_blade_of_alacrity".into()),
                        icon_confidence: 0.95,
                        price: Some(1000),
                        base_price: Some(1000),
                        price_confidence: 0.98,
                        is_owned: false,
                        has_discount: false,
                        affix_polarity: AffixPolarity::NegativeCurse,
                        affix_text: Some("力量: -3".into()),
                    }],
                },
                // Col 1: Pinned non-core column with lethal Eldritch curse
                ShopColumnObs {
                    col_idx: 1,
                    header_rect: PixelRect { x: 200, y: 10, w: 120, h: 60 },
                    pin_rect: PixelRect { x: 200, y: 10, w: 40, h: 30 },
                    is_pinned: true,
                    item_id: Some("item_cyclone".into()),
                    icon_confidence: 0.95,
                    total_price: Some(2600),
                    price_confidence: 0.95,
                    components: vec![ShopComponentObs {
                        col_idx: 1,
                        row_idx: 0,
                        kind: ComponentCardKind::Affixed,
                        card_rect: PixelRect { x: 200, y: 100, w: 120, h: 90 },
                        item_id: Some("item_void_stone".into()),
                        icon_confidence: 0.95,
                        price: Some(700),
                        base_price: Some(700),
                        price_confidence: 0.95,
                        is_owned: false,
                        has_discount: true,
                        affix_polarity: AffixPolarity::NegativeCurse,
                        affix_text: Some("最大生命值: -7%".into()),
                    }],
                },
                // Col 2: Unpinned non-core column with severe Eldritch curse on tempting tempo item
                ShopColumnObs {
                    col_idx: 2,
                    header_rect: PixelRect { x: 400, y: 10, w: 120, h: 60 },
                    pin_rect: PixelRect { x: 400, y: 10, w: 40, h: 30 },
                    is_pinned: false,
                    item_id: Some("item_arcane_boots".into()),
                    icon_confidence: 0.95,
                    total_price: Some(1400),
                    price_confidence: 0.95,
                    components: vec![ShopComponentObs {
                        col_idx: 2,
                        row_idx: 0,
                        kind: ComponentCardKind::Affixed,
                        card_rect: PixelRect { x: 400, y: 100, w: 120, h: 90 },
                        item_id: Some("item_ring_of_health".into()),
                        icon_confidence: 0.95,
                        price: Some(700),
                        base_price: Some(700),
                        price_confidence: 0.95,
                        is_owned: false,
                        has_discount: true,
                        affix_polarity: AffixPolarity::NegativeCurse,
                        affix_text: Some("最大生命值: -7%".into()),
                    }],
                },
            ],
            ..Default::default()
        };

        let res = solve_shop_v2(&db, &tracker, &obs, 1200, 50);
        // Core column (col 0) & Pinned column (col 1) MUST NEVER emit AvoidTrap
        assert!(
            !res.actions.iter().any(|a| {
                a.kind == LiveActionKind::AvoidTrap
                    && (a.location_hint.starts_with("左列") || a.location_hint.starts_with("中列"))
            }),
            "Protected core/pinned column must never emit AvoidTrap: {:?}",
            res.actions
        );
        // Core component is bought with calm cleanseable risk disclosure
        let core_buy = res
            .actions
            .iter()
            .find(|a| a.item_id.as_deref() == Some("item_blade_of_alacrity") && a.kind.is_buy())
            .expect("core cursed component should still be recommended");
        assert!(
            core_buy.short_reason.contains("可净化")
                || core_buy.risk_note.as_deref().unwrap_or("").contains("可净化"),
            "expected calm cleanseable risk note on core cursed component: {:?}",
            core_buy
        );
        // Unpinned non-core column (col 2) DOES emit AvoidTrap for severe curse
        assert!(
            res.actions
                .iter()
                .any(|a| a.kind == LiveActionKind::AvoidTrap && a.location_hint.starts_with("右三列")),
            "unpinned non-core lethal curse should emit AvoidTrap"
        );
        assert!(lint_live_shop_actions(&res.actions).is_empty());
    }

    #[test]
    fn real_screen2_1206g_shard_86g_regression_no_core_trap_no_free_reroll() {
        use crate::core::rpg::copy_lint::lint_live_shop_actions;

        let db = RpgCatalogDb::from_json(include_bytes!("../../../assets/rpg_catalog.json")).expect("embedded rpg catalog");
        let mut tracker = BuildTracker::new();
        tracker.set_hero(123, &db); // Hoodwink
        tracker.manual_select_archetype("hoodwink_acorn", &db);
        tracker.set_round(2);
        tracker.lives = Some(2);
        tracker.max_lives = 3;
        tracker.manual_add_item("item_boots", &db);

        let obs = ShopBoardObservation {
            columns: vec![ShopColumnObs {
                col_idx: 0,
                header_rect: PixelRect { x: 200, y: 120, w: 160, h: 120 },
                pin_rect: PixelRect { x: 260, y: 150, w: 32, h: 24 },
                is_pinned: false,
                item_id: Some("item_dragon_lance".into()),
                icon_confidence: 0.96,
                total_price: Some(2110),
                price_confidence: 0.98,
                components: vec![ShopComponentObs {
                    col_idx: 0,
                    row_idx: 0,
                    kind: ComponentCardKind::Affixed,
                    card_rect: PixelRect { x: 200, y: 270, w: 160, h: 130 },
                    item_id: Some("item_blade_of_alacrity".into()),
                    icon_confidence: 0.95,
                    price: Some(1000),
                    base_price: Some(1000),
                    price_confidence: 0.98,
                    is_owned: false,
                    has_discount: false,
                    affix_polarity: AffixPolarity::NegativeCurse,
                    affix_text: Some("力量: -3".into()),
                }],
            }],
            augment: Some(ShopAugmentObs {
                card_rect: PixelRect { x: 900, y: 140, w: 180, h: 160 },
                pin_rect: PixelRect { x: 970, y: 125, w: 32, h: 24 },
                is_pinned: false,
                positive_text: Some("野地奇袭 作用范围: +65".into()),
                rarity: Some(AffixRarity::Common),
                curse_text: Some("攻击速度: -5".into()),
                price: Some(500),
                price_confidence: 0.96,
            }),
            flash_deals: vec![ShopFlashDealObs {
                deal_idx: 0,
                card_rect: PixelRect { x: 900, y: 340, w: 180, h: 90 },
                item_id: Some("item_aghanims_shard".into()),
                icon_confidence: 0.98,
                price: Some(1120),
                original_price: Some(1400),
                price_confidence: 0.99,
                has_discount: true,
            }],
            extra_life: Some(ShopExtraLifeObs {
                card_rect: PixelRect { x: 900, y: 700, w: 180, h: 100 },
                price: Some(800),
                price_confidence: 0.99,
                current_lives: Some(2),
                max_lives: Some(3),
            }),
            reroll: Some(ShopRerollObs {
                button_rect: PixelRect { x: 600, y: 820, w: 140, h: 42 },
                free_rerolls: 1,
                paid_cost: None,
            }),
            visual_gold: Some(1206),
        };

        let res = solve_shop_v2(&db, &tracker, &obs, 1206, 50);
        assert_eq!(res.total_spend, 1120);
        assert_eq!(res.remaining_gold, 86);
        assert!(res.actions.iter().any(|a| {
            a.kind == LiveActionKind::FlashDealBuy
                && a.item_id.as_deref() == Some("item_aghanims_shard")
        }));
        let pin = res
            .actions
            .iter()
            .find(|a| a.kind == LiveActionKind::PinColumn && a.location_hint == "左列锁定")
            .expect("expected PinColumn for Dragon Lance");
        assert_eq!(pin.deficit_gold, Some(2024));
        assert!(pin.risk_note.as_deref().unwrap_or("").contains("可净化"));
        assert!(
            !res.actions
                .iter()
                .any(|a| a.kind == LiveActionKind::AvoidTrap && a.location_hint.starts_with("左列")),
            "Dragon Lance component must not emit AvoidTrap"
        );
        assert!(res
            .actions
            .iter()
            .any(|a| a.kind == LiveActionKind::AvoidTrap && a.location_hint == "右上强化"));
        assert!(!res.recommend_free_reroll);
        assert!(!res.actions.iter().any(|a| a.kind == LiveActionKind::FreeReroll));
        assert!(lint_live_shop_actions(&res.actions).is_empty());
    }

    #[test]
    fn reroll_gates_keep_gold_cost_cap_and_shopkeepers_favor() {
        use crate::core::rpg::copy_lint::lint_live_shop_actions;
        use crate::core::rpg::tracker::SOUVENIR_SHOPKEEPERS_FAVOR;

        let db = RpgCatalogDb::from_json(include_bytes!("../../../assets/rpg_catalog.json")).expect("embedded rpg catalog");
        let mut tracker = BuildTracker::new();
        tracker.set_hero(123, &db);
        tracker.manual_select_archetype("hoodwink_acorn", &db);

        let empty_free_obs = ShopBoardObservation {
            reroll: Some(ShopRerollObs {
                button_rect: PixelRect { x: 600, y: 820, w: 140, h: 42 },
                free_rerolls: 1,
                paid_cost: None,
            }),
            ..Default::default()
        };

        // 1. Keep-gold gate: R7 with 449g (< 450g) -> NEVER recommend free reroll
        tracker.set_round(7);
        let r_low = solve_shop_v2(&db, &tracker, &empty_free_obs, 449, 125);
        assert!(!r_low.recommend_free_reroll);
        assert!(!r_low.actions.iter().any(|a| a.kind == LiveActionKind::FreeReroll));

        // R7 with 900g -> recommends free reroll
        let r_ok = solve_shop_v2(&db, &tracker, &empty_free_obs, 900, 125);
        assert!(r_ok.recommend_free_reroll);
        assert!(r_ok.actions.iter().any(|a| a.kind == LiveActionKind::FreeReroll));

        // 2. R1-R4 upgrade-tree preservation vs Shopkeeper's Favor
        tracker.set_round(3); // cap = 3000g (Power Treads 1400g & Dragon Lance 2000g are unlocked)
        let r_no_favor = solve_shop_v2(&db, &tracker, &empty_free_obs, 1200, 50);
        assert!(!r_no_favor.recommend_free_reroll);
        assert!(!r_no_favor.actions.iter().any(|a| a.kind == LiveActionKind::FreeReroll));

        tracker.manual_add_souvenir(SOUVENIR_SHOPKEEPERS_FAVOR, &db);
        let r_with_favor = solve_shop_v2(&db, &tracker, &empty_free_obs, 1200, 50);
        assert!(r_with_favor.recommend_free_reroll);
        let fr = r_with_favor
            .actions
            .iter()
            .find(|a| a.kind == LiveActionKind::FreeReroll)
            .expect("expected FreeReroll with Shopkeeper's Favor");
        assert_eq!(fr.short_reason, "店主眷顾可刷");

        // 3. m_nShopMaxItemCost lock gate: R1 cap = 1000g.
        // Switch to hoodwink_magic where all 6 active targets cost > 1000g (Arcane Boots 1400g+, Kaya 2100g+, etc.).
        // Even WITH Shopkeeper's Favor and 2000g, MUST NOT recommend reroll!
        tracker.manual_select_archetype("hoodwink_magic", &db);
        tracker.set_round(1);
        let r_locked = solve_shop_v2(&db, &tracker, &empty_free_obs, 2000, 50);
        assert!(!r_locked.recommend_free_reroll);
        assert!(!r_locked.actions.iter().any(|a| {
            matches!(a.kind, LiveActionKind::FreeReroll | LiveActionKind::PaidReroll)
        }));
        assert!(r_locked
            .actions
            .iter()
            .any(|a| a.kind == LiveActionKind::SaveGold && a.short_reason == "留钱等高上限"));
        assert!(lint_live_shop_actions(&r_with_favor.actions).is_empty());
        assert!(lint_live_shop_actions(&r_locked.actions).is_empty());
    }

    #[test]
    fn lto_hero_exclusive_upgrades_souvenir_cleanser_and_noncore_filtering() {
        use crate::core::rpg::copy_lint::lint_live_shop_actions;
        use crate::core::rpg::tracker::SOUVENIR_SHOPKEEPERS_FAVOR;

        let db = RpgCatalogDb::from_json(include_bytes!("../../../assets/rpg_catalog.json")).expect("embedded rpg catalog");
        let rect = PixelRect { x: 900, y: 340, w: 180, h: 90 };

        // Hero-exclusive LTO upgrade mapping checks
        assert_eq!(
            lto_hero_exclusive_upgrade(2, "item_force_staff").map(|x| x.0),
            Some("item_dc_force_boots")
        );
        assert_eq!(
            lto_hero_exclusive_upgrade(21, "item_aether_lens").map(|x| x.0),
            Some("item_dc_telescope")
        );
        assert_eq!(
            lto_hero_exclusive_upgrade(128, "item_blink").map(|x| x.0),
            Some("item_arcane_blink")
        );
        assert_eq!(lto_hero_exclusive_upgrade(123, "item_force_staff"), None);

        // Axe (hero_id = 2): Force Staff LTO -> Force Boots upgrade + Souvenir LTO
        let mut axe = BuildTracker::new();
        axe.set_hero(2, &db);
        axe.set_round(3);
        let obs_axe = ShopBoardObservation {
            flash_deals: vec![
                ShopFlashDealObs {
                    deal_idx: 0,
                    card_rect: rect,
                    item_id: Some("item_force_staff".into()),
                    icon_confidence: 0.96,
                    price: Some(1760),
                    original_price: Some(2200),
                    price_confidence: 0.98,
                    has_discount: true,
                },
                ShopFlashDealObs {
                    deal_idx: 1,
                    card_rect: PixelRect { x: 900, y: 450, w: 180, h: 90 },
                    item_id: Some(SOUVENIR_SHOPKEEPERS_FAVOR.into()),
                    icon_confidence: 0.95,
                    price: Some(600),
                    original_price: Some(750),
                    price_confidence: 0.98,
                    has_discount: true,
                },
            ],
            ..Default::default()
        };
        let res_axe = solve_shop_v2(&db, &axe, &obs_axe, 3000, 50);
        assert!(res_axe.actions.iter().any(|a| {
            a.kind == LiveActionKind::FlashDealBuy
                && a.item_id.as_deref() == Some("item_force_staff")
                && a.short_reason == "专属升原力鞋"
        }));
        assert!(res_axe.actions.iter().any(|a| {
            a.kind == LiveActionKind::FlashDealBuy
                && a.item_id.as_deref() == Some(SOUVENIR_SHOPKEEPERS_FAVOR)
                && a.short_reason == "稀有纪念品"
        }));
        assert!(lint_live_shop_actions(&res_axe.actions).is_empty());

        // Augment Cleanser + Non-core ordinary 80% deal on Hoodwink
        let mut hw = BuildTracker::new();
        hw.set_hero(123, &db);
        hw.manual_select_archetype("hoodwink_acorn", &db);
        hw.set_round(4);
        hw.has_eldritch_curse = false;

        let obs_cleanse = ShopBoardObservation {
            flash_deals: vec![
                ShopFlashDealObs {
                    deal_idx: 0,
                    card_rect: rect,
                    item_id: Some(ITEM_AUGMENT_CLEANSER.into()),
                    icon_confidence: 0.96,
                    price: Some(400),
                    original_price: Some(500),
                    price_confidence: 0.98,
                    has_discount: true,
                },
                ShopFlashDealObs {
                    deal_idx: 1,
                    card_rect: PixelRect { x: 900, y: 450, w: 180, h: 90 },
                    item_id: Some("item_vladmir".into()), // non-core ordinary 80% item
                    icon_confidence: 0.96,
                    price: Some(1760),
                    original_price: Some(2200),
                    price_confidence: 0.98,
                    has_discount: true,
                },
            ],
            ..Default::default()
        };
        let res_no_curse = solve_shop_v2(&db, &hw, &obs_cleanse, 2500, 50);
        assert!(
            !res_no_curse.actions.iter().any(|a| a.kind == LiveActionKind::FlashDealBuy),
            "Cleanser without curse and non-core 80% deal must not be bought"
        );

        hw.has_eldritch_curse = true;
        let res_with_curse = solve_shop_v2(&db, &hw, &obs_cleanse, 2500, 50);
        assert!(res_with_curse.actions.iter().any(|a| {
            a.kind == LiveActionKind::FlashDealBuy
                && a.item_id.as_deref() == Some(ITEM_AUGMENT_CLEANSER)
                && a.short_reason == "洗掉邪异诅咒"
        }));
        assert!(!res_with_curse
            .actions
            .iter()
            .any(|a| a.item_id.as_deref() == Some("item_vladmir") && a.kind.is_buy()));
        assert!(lint_live_shop_actions(&res_with_curse.actions).is_empty());
    }

    #[test]
    fn independent_augment_scroll_2x_premium_and_pinned_protection() {
        let db = RpgCatalogDb::from_json(include_bytes!("../../../assets/rpg_catalog.json")).expect("embedded rpg catalog");
        let mut tracker = BuildTracker::new();
        tracker.set_hero(123, &db);
        tracker.manual_select_archetype("hoodwink_acorn", &db);
        tracker.set_round(2);
        let rect = PixelRect { x: 900, y: 140, w: 180, h: 160 };

        // Early Common scroll (500g, no curse): 2.0x scroll premium suppresses blind buying
        let obs_common = ShopBoardObservation {
            augment: Some(ShopAugmentObs {
                card_rect: rect,
                pin_rect: rect,
                is_pinned: false,
                positive_text: Some("爆栗出击 弹射次数: +1".into()),
                rarity: Some(AffixRarity::Common),
                curse_text: None,
                price: Some(500),
                price_confidence: 0.96,
            }),
            ..Default::default()
        };
        let res_common = solve_shop_v2(&db, &tracker, &obs_common, 1000, 50);
        assert!(!res_common.actions.iter().any(|a| a.kind == LiveActionKind::BuyAugment));

        // Pinned cursed augment: MUST NOT emit AvoidTrap
        let obs_pinned_cursed = ShopBoardObservation {
            augment: Some(ShopAugmentObs {
                card_rect: rect,
                pin_rect: rect,
                is_pinned: true,
                positive_text: Some("野地奇袭 作用范围: +65".into()),
                rarity: Some(AffixRarity::Common),
                curse_text: Some("攻击速度: -5".into()),
                price: Some(500),
                price_confidence: 0.96,
            }),
            ..Default::default()
        };
        let res_pinned = solve_shop_v2(&db, &tracker, &obs_pinned_cursed, 1000, 50);
        assert!(!res_pinned.actions.iter().any(|a| a.kind == LiveActionKind::AvoidTrap));
    }

    #[test]
    fn extra_life_pricing_full_lives_boss_urgency_and_reroll_deferral() {
        use crate::core::rpg::tracker::SOUVENIR_SHOPKEEPERS_FAVOR;

        // Valve formula: min(800, 500 + 100 * asc), capped at 800g on D5 (asc=4)
        assert_eq!(extra_life_price(0), 500);
        assert_eq!(extra_life_price(1), 600);
        assert_eq!(extra_life_price(2), 700);
        assert_eq!(extra_life_price(3), 800);
        assert_eq!(extra_life_price(4), 800);
        assert_eq!(extra_life_price(5), 800);

        let db = RpgCatalogDb::from_json(include_bytes!("../../../assets/rpg_catalog.json")).expect("embedded rpg catalog");
        let mut tracker = BuildTracker::new();
        tracker.set_hero(123, &db);
        tracker.manual_select_archetype("hoodwink_acorn", &db);
        let life_rect = PixelRect { x: 900, y: 700, w: 180, h: 100 };
        let reroll_rect = PixelRect { x: 600, y: 820, w: 140, h: 42 };

        // Full lives (3/3): never buy extra life
        tracker.set_round(8);
        let obs_full = ShopBoardObservation {
            extra_life: Some(ShopExtraLifeObs {
                card_rect: life_rect,
                price: Some(800),
                price_confidence: 0.98,
                current_lives: Some(3),
                max_lives: Some(3),
            }),
            ..Default::default()
        };
        let res_full = solve_shop_v2(&db, &tracker, &obs_full, 2000, 125);
        assert!(!res_full.actions.iter().any(|a| a.kind == LiveActionKind::BuyExtraLife));

        // 0/3 lives near Boss (R3 -> R4 boss): emergency BuyExtraLife takes priority over reroll
        tracker.set_round(3);
        tracker.manual_add_souvenir(SOUVENIR_SHOPKEEPERS_FAVOR, &db);
        let obs_zero = ShopBoardObservation {
            extra_life: Some(ShopExtraLifeObs {
                card_rect: life_rect,
                price: Some(800),
                price_confidence: 0.98,
                current_lives: Some(0),
                max_lives: Some(3),
            }),
            reroll: Some(ShopRerollObs {
                button_rect: reroll_rect,
                free_rerolls: 1,
                paid_cost: None,
            }),
            ..Default::default()
        };
        let res_zero = solve_shop_v2(&db, &tracker, &obs_zero, 1500, 50);
        assert!(res_zero
            .actions
            .iter()
            .any(|a| a.kind == LiveActionKind::BuyExtraLife && a.short_reason == "零命防发条咒"));

        // Non-emergency 1/3 lives far from Boss (R5 -> R9 boss, 4 rounds away):
        // defers to worthwhile FreeReroll (with Shopkeeper's Favor)
        tracker.set_round(5);
        let obs_defer = ShopBoardObservation {
            extra_life: Some(ShopExtraLifeObs {
                card_rect: life_rect,
                price: Some(800),
                price_confidence: 0.98,
                current_lives: Some(1),
                max_lives: Some(3),
            }),
            reroll: Some(ShopRerollObs {
                button_rect: reroll_rect,
                free_rerolls: 1,
                paid_cost: None,
            }),
            ..Default::default()
        };
        let res_defer = solve_shop_v2(&db, &tracker, &obs_defer, 1500, 125);
        assert!(res_defer.actions.iter().any(|a| a.kind == LiveActionKind::FreeReroll));
        assert!(!res_defer.actions.iter().any(|a| a.kind == LiveActionKind::BuyExtraLife));
    }

    #[test]
    fn paid_reroll_quadratic_formula_matches_valve_vdata() {
        // R1-R4 base = 50: 50 + 15n + 5n^2
        assert_eq!(paid_reroll_cost(1, 0), 50);
        assert_eq!(paid_reroll_cost(4, 1), 70);
        assert_eq!(paid_reroll_cost(4, 2), 100);
        assert_eq!(paid_reroll_cost(4, 3), 140);

        // R5-R9 base = 125: 125 + 15n + 5n^2
        assert_eq!(paid_reroll_cost(5, 0), 125);
        assert_eq!(paid_reroll_cost(7, 1), 145);
        assert_eq!(paid_reroll_cost(9, 2), 175);
        assert_eq!(paid_reroll_cost(9, 3), 215);

        // R10+ base = 200: 200 + 15n + 5n^2
        assert_eq!(paid_reroll_cost(10, 0), 200);
        assert_eq!(paid_reroll_cost(12, 1), 220);
        assert_eq!(paid_reroll_cost(14, 2), 250);
        assert_eq!(paid_reroll_cost(14, 3), 290);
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
                    is_pinned: false,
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
                    is_pinned: false,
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
                    current_lives: Some(2),
                    max_lives: Some(3),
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
