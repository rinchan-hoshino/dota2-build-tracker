use crate::core::midway::augment::{evaluate_augment, AugmentCtx, AugmentEval};
use crate::core::midway::data::{ItemCategory, MidwayDb};
use crate::core::midway::mom::tune;
use crate::core::midway::mom_engine::{RewardOverlayState, SkillUpHint};
use crate::core::midway::pregame::{HeroPickGridOverlay, PerkTreeOverlay, SocketPickerOverlay};
use crate::core::midway::recommend::{HeroPickRec, RecommendationBoard};
use std::collections::{HashMap, HashSet};

/// Single-source-of-truth reroll prompt gate shared by `MomVisionEngine` and `ShopStabilizer`.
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
    /// If `true` while `augment.is_none()`, OCR missed this frame -> column is Unstable (never Locked/Reroll).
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
    /// True if a right-side standalone augment slot triggered color pre-filter but OCR missed this frame.
    pub pending_standalone_ocr: bool,
    pub reroll_cost: Option<i32>,
    pub reroll_free_left: i32,
    pub reroll_rect: Option<NormRect>,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightKind {
    /// Core target finished item (Gold solid frame; antiques get purple-gold antique badge).
    TargetFinished,
    /// Missing component for a target item (Teal solid frame).
    TargetPart,
    /// Target item or part that player cannot afford yet -> suggest Pin (dashed frame + lock).
    SuggestPin,
    /// Already-pinned column or augment slot that is no longer needed (owned / unstarred / obsolete) -> suggest Unpin.
    SuggestUnpin,
    /// High-value augment (either standalone or attached to a shop part card) -> Violet solid frame.
    HighValueAugment,
    /// R1..=R10 early transition filler (soft amber dashed frame, ONLY when 0 core/star hit).
    EarlyFiller,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OverlayBox {
    pub rect: NormRect,
    pub kind: HighlightKind,
    pub is_antique: bool,
    /// True for lower-priority starred targets (rendered with softer low-saturation thin border
    /// so primary / almost-done targets stand out clearly without hiding secondary targets).
    pub secondary: bool,
    /// Metadata flag: true when this shop column or part carries an Eldritch curse (`邪异` / `aug.pen`).
    /// Left-column cursed items are already bright red in Dota 2, so the overlay renders them with
    /// normal recipe priority borders and no redundant red frame or `邪异` badge.
    pub cursed: bool,
    pub label_zh: String,
    pub sub_label_zh: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OverlayScene {
    pub shop_open: bool,
    /// True when `round >= 14 && shop_open` (final shop all-in liquidation: 0 Pin / 0 Save).
    pub is_final_shop: bool,
    /// True when `shop_open` and the active archetype has 0 starred target items
    /// (shows minimal top-of-shop empty-star guidance pill; vanishes immediately on >= 1 star).
    pub no_starred_targets: bool,
    pub stability: Option<StabilityState>,
    /// True only when Scanning / Unstable -> show subtle 6px corner pulse dot.
    pub show_scanning_dot: bool,
    /// True ONLY when ALL visible columns are `Locked` across 2 consecutive frames AND 0 target/augment hits!
    pub show_reroll_hint: bool,
    pub reroll_rect: Option<NormRect>,
    pub reroll_label_zh: String,
    /// True if any column remained occluded for >1.5s.
    pub occluded_hint: bool,
    /// True when shop is cleanly read (`unread == 0`), user has starred targets,
    /// yet 0 boxes & 0 reroll hint apply -> subtle `本轮无目标 · 建议攒钱` pill.
    pub save_gold_hint: bool,
    pub boxes: Vec<OverlayBox>,
    /// Hero selection Top 3 floating badges (empty outside hero pick).
    pub hero_pick_recs: Vec<HeroPickRec>,
    /// Direct 31-hero pick grid overlay (skips locked/picked slots; suppresses duplicate Window 2 picks when active).
    pub hero_pick_grid: Option<HeroPickGridOverlay>,
    /// Direct 8×8 Strange Exchange perk tree overlay (highlights optimal unlit nodes by budget).
    pub perk_tree: Option<PerkTreeOverlay>,
    /// Crumpy / Door Prize / 17-visitor reward popup overlay state.
    pub reward: Option<RewardOverlayState>,
    /// Direct 3×3 socket-picker modal overlay (`选择槽孔应用这个强化至`, `!shop_open && reward.is_none()` only).
    pub socket_picker: Option<SocketPickerOverlay>,
    /// Pure-GSI skill-up recommendation directly on bottom HUD Q/W/E/R skill icon (`ability_points > 0` only).
    pub skill_hint: Option<SkillUpHint>,
    /// Live-detected Dota 2 bottom-HUD gold `+` skill-upgrade buttons in screen-normalized `[0, 1]` coords
    /// (populated only when `ability_points > 0` and shop/reward are closed; empty falls back to calibrated geometry).
    pub hud_plus_buttons: Vec<NormRect>,
    /// Subtle non-intrusive notice when a 2-round visitor (e.g. Ditto) is holding an item (`访客寄存 · {item_zh}`).
    pub held_visitor_notice_zh: Option<String>,
}

/// Active highlight targets derived strictly from the owner's v0.2.8 Star-only tracking rules:
/// - Core: `starred_core == 0` -> ZERO core items highlighted (`∅`); `starred_core >= 1` -> ONLY `starred_core`.
/// - Utility: `starred_util == 0` -> ZERO utility items highlighted (`∅`); `starred_util >= 1` -> ONLY `starred_util`.
/// - Completed items in bag are automatically excluded so finished items turn off highlights.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveTargets {
    /// Target finished item IDs -> (item_zh, is_antique)
    pub finished: HashMap<String, (String, bool)>, // id -> (zh, is_antique)
    /// Unowned intermediate recipe items along active missing craft paths ->
    /// list of top-level target Chinese names they build into (e.g. `item_vladmir` -> `["瑞斯图尔的奉献"]`).
    pub intermediate_finished: HashMap<String, Vec<String>>,
    /// Missing component IDs -> list of parent item Chinese names needing it
    pub missing_parts: HashMap<String, Vec<String>>,
    /// Antiques whose components are all owned -> remind player to hold gold for shop roll
    pub antique_ready_to_roll: Vec<String>,
    /// Top-priority starred target item IDs (Top 1 primary target + any target >=65% complete).
    pub primary_targets: HashSet<String>,
    /// Chinese names of `primary_targets` (for fast parent-name matching on intermediates & parts).
    pub primary_zh: HashSet<String>,
    /// Chinese names of targets that are >=65% complete (or antique ready to roll) for `快合完` cue.
    pub almost_done_zh: HashSet<String>,
}

/// True if the active recommendation board has zero starred items across all buckets
/// (6-slot kits, transition items, core, utility, and other pool).
#[inline]
pub fn board_has_no_stars(board: &RecommendationBoard) -> bool {
    let any_kit_star = board
        .kits
        .iter()
        .any(|k| k.slots.iter().any(|s| s.starred) || k.flex_items.iter().any(|f| f.starred));
    let any_trans_star = board.transitions.iter().any(|t| t.starred);
    !any_kit_star
        && !any_trans_star
        && board
            .core
            .iter()
            .chain(board.utility.iter())
            .chain(board.other.iter())
            .all(|r| !r.starred)
}

/// Unified target match result across ALL shop zones (main columns, bottom `可从物品栏合成`
/// craft strip, and right-side `限时特惠` LTO offers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShopTargetMatch {
    /// Top-level starred finished item (`targets.finished`).
    Finished { zh: String, is_antique: bool },
    /// Unowned intermediate recipe item building into a starred target (`targets.intermediate_finished`).
    Intermediate { item_zh: String, parent_zh: String },
    /// Missing component for a starred target (`targets.missing_parts`).
    MissingPart { parent_zh: String },
}

impl ShopTargetMatch {
    #[inline]
    pub fn format_combine_tag(parent_zh: &str) -> String {
        format!("合→{parent_zh}")
    }
}

/// Single source of truth for matching any item ID against `ActiveTargets` across every shop zone
/// (column headers, column parts, bottom `可从物品栏合成` craftable strip, and right-side `限时特惠`).
///
/// Priority order: `finished` -> `intermediate_finished` -> (if `allow_missing_part`) `missing_parts`.
/// Already-owned finished/intermediate items in `bag_set` are automatically excluded.
pub fn match_shop_item_target(
    targets: &ActiveTargets,
    db: &MidwayDb,
    item_id: &str,
    bag_set: &HashSet<&str>,
    preferred_parents: &[&str],
    allow_missing_part: bool,
) -> Option<ShopTargetMatch> {
    if !bag_set.contains(item_id) {
        if let Some((zh, is_antique)) = targets.finished.get(item_id) {
            return Some(ShopTargetMatch::Finished {
                zh: zh.clone(),
                is_antique: *is_antique,
            });
        }
    }
    // Trust quantity-deducted `craft.intermediate_ids` directly (do NOT exclude `bag_set.contains(item_id)`),
    // so multi-copy intermediates (e.g. 2nd Bracer for Treads of Ermacor) still highlight whole-column!
    if let Some(parent_names) = targets.intermediate_finished.get(item_id) {
        let parent_zh = parent_names
            .iter()
            .find(|p| preferred_parents.contains(&p.as_str()))
            .or_else(|| parent_names.iter().find(|p| targets.primary_zh.contains(*p)))
            .or_else(|| parent_names.first())
            .cloned()
            .unwrap_or_default();
        let item_zh = db
            .item(item_id)
            .map(|it| it.zh.clone())
            .unwrap_or_else(|| item_id.to_string());
        return Some(ShopTargetMatch::Intermediate { item_zh, parent_zh });
    }
    if allow_missing_part {
        if let Some(parent_names) = targets.missing_parts.get(item_id) {
            let parent_zh = parent_names
                .iter()
                .find(|p| preferred_parents.contains(&p.as_str()))
                .or_else(|| parent_names.iter().find(|p| targets.primary_zh.contains(*p)))
                .or_else(|| parent_names.first())
                .cloned()
                .unwrap_or_default();
            return Some(ShopTargetMatch::MissingPart { parent_zh });
        }
    }
    None
}

/// Priority candidate tuple: `(item_id, item_zh, is_antique, antique_wait, total_cost, rem_gold)`.
type PriorityCandidate = (String, String, bool, bool, i32, i32);

/// Compute serial priority tiers on `ActiveTargets` inspired by `mom::build` ordering:
/// `(started >= 0.30, antique_wait, completion_ratio, is_antique, Reverse(rem_gold))`.
/// Promotes Top 1 target AND any target with `completion_ratio >= 0.65 || antique_wait` into
/// `primary_targets` / `primary_zh`, and tags `>= 65%` targets in `almost_done_zh`.
fn finalize_target_priorities(out: &mut ActiveTargets, candidates: &[PriorityCandidate]) {
    let mut best: Option<((bool, bool, i32, bool, std::cmp::Reverse<i32>), &str, &str)> = None;
    for (id, zh, is_antique, antique_wait, total_cost, rem_gold) in candidates {
        let total = (*total_cost).max(1);
        let rem = (*rem_gold).max(0);
        let ratio = if *antique_wait {
            1.0f64
        } else {
            ((total - rem) as f64 / total as f64).clamp(0.0, 1.0)
        };
        if ratio >= 0.65 || *antique_wait {
            out.almost_done_zh.insert(zh.clone());
            out.primary_targets.insert(id.clone());
            out.primary_zh.insert(zh.clone());
        }
        let started = ratio >= 0.30;
        let ratio_bps = (ratio * 10_000.0).round() as i32;
        let key = (started, *antique_wait, ratio_bps, *is_antique, std::cmp::Reverse(rem));
        let is_better = match &best {
            None => true,
            Some((best_key, best_id, _)) => key > *best_key || (key == *best_key && id.as_str() < *best_id),
        };
        if is_better {
            best = Some((key, id.as_str(), zh.as_str()));
        }
    }
    if let Some((_, best_id, best_zh)) = best {
        out.primary_targets.insert(best_id.to_string());
        out.primary_zh.insert(best_zh.to_string());
    }
}

pub fn derive_active_targets(board: &RecommendationBoard, _auto_core_top_k: usize) -> ActiveTargets {
    let mut out = ActiveTargets::default();
    let mut seen = HashSet::new();
    let mut candidates: Vec<(String, String, bool, bool, i32, i32)> = Vec::new();

    let mut add_target = |item_id: &str,
                          zh: &str,
                          category: ItemCategory,
                          craft: &crate::core::midway::recipe::CraftTree| {
        if craft.completed || !seen.insert(item_id.to_string()) {
            return;
        }
        let is_antique = category == ItemCategory::Antique;
        out.finished
            .insert(item_id.to_string(), (zh.to_string(), is_antique));
        if craft.antique_wait_shop_roll {
            out.antique_ready_to_roll.push(zh.to_string());
        }
        candidates.push((
            item_id.to_string(),
            zh.to_string(),
            is_antique,
            craft.antique_wait_shop_roll,
            craft.total_cost,
            craft.remaining_gold_needed,
        ));
        for inter_id in &craft.intermediate_ids {
            let entry = out.intermediate_finished.entry(inter_id.clone()).or_default();
            if !entry.iter().any(|p| p == zh) {
                entry.push(zh.to_string());
            }
        }
        for part_id in &craft.missing_any_ids {
            let entry = out.missing_parts.entry(part_id.clone()).or_default();
            if !entry.iter().any(|p| p == zh) {
                entry.push(zh.to_string());
            }
        }
    };

    // 1. Starred items in 6-slot kits
    for kit in &board.kits {
        for slot in &kit.slots {
            if slot.starred {
                add_target(&slot.item_id, &slot.zh, slot.category, &slot.craft);
            }
        }
    }

    // 2. Manually starred transition items (unstarred transitions NEVER light up!)
    for tr_item in &board.transitions {
        if tr_item.starred {
            add_target(
                &tr_item.transition.item_id,
                &tr_item.zh,
                tr_item.category,
                &tr_item.craft,
            );
        }
    }

    // 3. Starred items in Core / Utility / Other pools
    for item in board
        .core
        .iter()
        .chain(board.utility.iter())
        .chain(board.other.iter())
        .filter(|r| r.starred)
    {
        add_target(&item.item_id, &item.zh, item.category, &item.craft);
    }

    finalize_target_priorities(&mut out, &candidates);
    out
}

/// Shop-aware active target derivation (Fix 11): re-resolves every starred target against the
/// current `bag` and `shop_available` item set via `resolve_craft_tree_for_shop`, guaranteeing
/// mutually exclusive multi-recipe branches (Vambrace / Power Treads / Apex / Trident / Ermacor)
/// never highlight two incompatible branches in the same shop.
pub fn derive_active_targets_for_shop(
    board: &RecommendationBoard,
    db: &MidwayDb,
    bag: &[String],
    shop_available: &HashSet<String>,
) -> ActiveTargets {
    let mut out = ActiveTargets::default();
    let mut seen = HashSet::new();
    let mut candidates: Vec<(String, String, bool, bool, i32, i32)> = Vec::new();

    let mut add_target = |item_id: &str,
                          zh: &str,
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
        out.finished
            .insert(item_id.to_string(), (zh.to_string(), is_antique));
        if craft.antique_wait_shop_roll {
            out.antique_ready_to_roll.push(zh.to_string());
        }
        candidates.push((
            item_id.to_string(),
            zh.to_string(),
            is_antique,
            craft.antique_wait_shop_roll,
            craft.total_cost,
            craft.remaining_gold_needed,
        ));
        for inter_id in &craft.intermediate_ids {
            let entry = out.intermediate_finished.entry(inter_id.clone()).or_default();
            if !entry.iter().any(|p| p == zh) {
                entry.push(zh.to_string());
            }
        }
        for part_id in &craft.missing_any_ids {
            let entry = out.missing_parts.entry(part_id.clone()).or_default();
            if !entry.iter().any(|p| p == zh) {
                entry.push(zh.to_string());
            }
        }
    };

    for kit in &board.kits {
        for slot in &kit.slots {
            if slot.starred {
                add_target(&slot.item_id, &slot.zh, slot.category, &slot.craft);
            }
        }
    }
    for tr_item in &board.transitions {
        if tr_item.starred {
            add_target(
                &tr_item.transition.item_id,
                &tr_item.zh,
                tr_item.category,
                &tr_item.craft,
            );
        }
    }
    for item in board
        .core
        .iter()
        .chain(board.utility.iter())
        .chain(board.other.iter())
        .filter(|r| r.starred)
    {
        add_target(&item.item_id, &item.zh, item.category, &item.craft);
    }

    finalize_target_priorities(&mut out, &candidates);
    out
}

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
/// Mathematical invariant: `show_reroll_hint` is NEVER true unless `state == StabilityState::Locked`
/// (meaning every visible column, every part, every attached augment, and every standalone augment
/// matched identically across 2 consecutive frames with 0 unread slots and 0 pending OCR strips).
#[derive(Debug, Clone)]
pub struct ShopStabilizer {
    pub state: StabilityState,
    prev_signature: Option<FrameSignature>,
    locked_frame: Option<RawShopFrame>,
    unstable_since_ms: Option<u64>,
    /// Up to 2 grace frames when already Locked and a single column is momentarily hovered/occluded,
    /// preserving existing column boxes to prevent flicker while immediately suppressing reroll hints.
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

    /// Ingest a raw shop vision frame and update the anti-jitter state machine.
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
            // Check 2-frame hover anti-flicker shield: if already Locked and only 1 column was
            // momentarily occluded (e.g. mouse hover) while all other column headers still match,
            // keep `locked_frame` for up to 2 frames so existing highlights don't flicker, while
            // switching state to Unstable so `show_reroll_hint` is immediately suppressed!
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
                // Two consecutive frames agreed on EVERY column header, part, and augment -> Locked!
                self.state = StabilityState::Locked;
                self.locked_frame = Some(frame);
                self.unstable_since_ms = None;
                self.hover_grace_frames = 0;
            }
            _ => {
                // First frame seeing this layout (or layout just changed after reroll) -> Scanning.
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

    /// Item IDs currently visible as buyable parts or headers in the latest locked shop frame
    /// (used by the side panel's inline craft tree to badge components currently available in shop).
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

    /// Build the full-screen transparent overlay scene from current stabilizer state, targets, gold, and augment context.
    #[allow(clippy::too_many_arguments)]
    pub fn build_overlay_scene(
        &self,
        db: &MidwayDb,
        board: &RecommendationBoard,
        gold: i32,
        round: i32,
        early_fill_enabled: bool,
        aug_ctx: &AugmentCtx<'_>,
        now_ms: u64,
        hero_pick_recs: Vec<HeroPickRec>,
    ) -> OverlayScene {
        if self.state == StabilityState::Idle {
            return OverlayScene {
                shop_open: false,
                stability: Some(StabilityState::Idle),
                hero_pick_recs,
                ..Default::default()
            };
        }

        let is_final_shop = round >= 14;
        let no_starred_targets = board_has_no_stars(board);
        // Not locked yet? Strictly suppress reroll hint and show subtle scanning dot!
        let Some(frame) = &self.locked_frame else {
            return OverlayScene {
                shop_open: true,
                is_final_shop,
                no_starred_targets,
                stability: Some(self.state),
                show_scanning_dot: true,
                show_reroll_hint: false,
                occluded_hint: self.is_occluded_long(now_ms),
                ..Default::default()
            };
        };

        let targets = derive_active_targets(board, 5);
        let bag_set: HashSet<&str> = aug_ctx.bag.iter().map(|s| s.as_str()).collect();
        let mut boxes = Vec::new();
        let mut any_primary_hit = false;

        // 1. Evaluate each locked column header & its visible parts (including attached augments!).
        for col in &frame.columns {
            let Some(col_id) = col.item_id.as_deref() else {
                continue;
            };

            let mut skip_ordinary_parts = false;
            let mut col_preferred_parents: Vec<&str> = Vec::new();

            match match_shop_item_target(&targets, db, col_id, &bag_set, &[], false) {
                Some(ShopTargetMatch::Finished { zh, is_antique }) => {
                    if let Some((z, _)) = targets.finished.get(col_id) {
                        col_preferred_parents.push(z.as_str());
                    }
                    let affordable = col.total_price <= 0 || gold >= col.total_price;
                    if affordable {
                        any_primary_hit = true;
                        skip_ordinary_parts = true;
                        let is_primary =
                            targets.primary_targets.contains(col_id) || targets.primary_zh.contains(&zh);
                        let is_almost_done = targets.almost_done_zh.contains(&zh);
                        boxes.push(OverlayBox {
                            rect: col.header_rect,
                            kind: HighlightKind::TargetFinished,
                            is_antique,
                            secondary: !is_primary,
                            cursed: false,
                            label_zh: if is_almost_done {
                                format!("快合完·{zh}")
                            } else if is_antique {
                                format!("古董·{zh}")
                            } else {
                                format!("核心·{zh}")
                            },
                            sub_label_zh: None,
                        });
                    } else if !is_final_shop {
                        any_primary_hit = true;
                        let is_primary =
                            targets.primary_targets.contains(col_id) || targets.primary_zh.contains(&zh);
                        boxes.push(OverlayBox {
                            rect: col.header_rect,
                            kind: HighlightKind::SuggestPin,
                            is_antique,
                            secondary: !is_primary,
                            cursed: false,
                            label_zh: if col.pinned {
                                format!("已锁·{zh}")
                            } else {
                                format!("建议锁定·{zh}")
                            },
                            sub_label_zh: Some(format!("差 {} 金", (col.total_price - gold).max(0))),
                        });
                    }
                }
                Some(ShopTargetMatch::Intermediate { item_zh, parent_zh }) => {
                    if let Some(parent_names) = targets.intermediate_finished.get(col_id) {
                        for p in parent_names {
                            col_preferred_parents.push(p.as_str());
                        }
                    }
                    let affordable = col.total_price <= 0 || gold >= col.total_price;
                    if affordable {
                        any_primary_hit = true;
                        skip_ordinary_parts = true;
                        let is_primary = targets.primary_zh.contains(&parent_zh);
                        let sub = if col.total_price > 0 {
                            format!("{item_zh} · {}g", col.total_price)
                        } else {
                            item_zh
                        };
                        boxes.push(OverlayBox {
                            rect: col.header_rect,
                            kind: HighlightKind::TargetFinished,
                            is_antique: false,
                            secondary: !is_primary,
                            cursed: false,
                            label_zh: ShopTargetMatch::format_combine_tag(&parent_zh),
                            sub_label_zh: Some(sub),
                        });
                    }
                }
                _ => {}
            }

            // Evaluate parts inside this column
            for part in &col.parts {
                if part.owned {
                    continue;
                }
                let parents = targets.missing_parts.get(&part.item_id);
                let is_target_part = parents.is_some();

                let aug_eval: Option<AugmentEval> = part.augment.as_ref().map(|a| {
                    evaluate_augment(
                        db,
                        aug_ctx,
                        &a.affix_id,
                        a.tier,
                        a.has_penalty,
                        part.price,
                        true,
                        is_target_part,
                    )
                });

                if !skip_ordinary_parts {
                    if let Some(parent_names) = parents {
                        let target_hint = parent_names
                            .iter()
                            .find(|p| col_preferred_parents.contains(&p.as_str()))
                            .or_else(|| parent_names.first())
                            .map(|n| format!("合→{n}"))
                            .unwrap_or_else(|| "配件".to_string());
                        let affordable = part.price <= 0 || gold >= part.price;
                        let sub_label = aug_eval.as_ref().and_then(|ae| {
                            if ae.is_high_value {
                                Some(ae.badge_zh.clone())
                            } else if ae.points <= 0.0 {
                                Some("强化一般".to_string())
                            } else {
                                None
                            }
                        });
                        if affordable {
                            any_primary_hit = true;
                            let chosen_parent = parent_names
                                .iter()
                                .find(|p| col_preferred_parents.contains(&p.as_str()))
                                .or_else(|| parent_names.iter().find(|p| targets.primary_zh.contains(*p)))
                                .or_else(|| parent_names.first());
                            let is_primary = chosen_parent
                                .is_some_and(|p| targets.primary_zh.contains(p));
                            boxes.push(OverlayBox {
                                rect: part.rect,
                                kind: HighlightKind::TargetPart,
                                is_antique: false,
                                secondary: !is_primary,
                                cursed: false,
                                label_zh: target_hint,
                                sub_label_zh: sub_label,
                            });
                        }
                        // Ordinary unaffordable parts NEVER trigger SuggestPin (matches original plan.rs).
                        continue;
                    }
                }
                if let Some(ae) = aug_eval.filter(|ae| ae.is_high_value) {
                    // Non-target part (or skipped part under affordable header) carrying a HIGH-VALUE augment!
                    let affordable = part.price <= 0 || gold >= part.price;
                    if affordable {
                        any_primary_hit = true;
                        boxes.push(OverlayBox {
                            rect: part.rect,
                            kind: HighlightKind::HighValueAugment,
                            is_antique: false,
                            secondary: false,
                            cursed: false,
                            label_zh: ae.badge_zh,
                            sub_label_zh: Some(ae.affix_zh),
                        });
                    }
                }
            }
        }

        // 2. Evaluate right-side standalone augments.
        for offer in &frame.standalone_augments {
            let ae = evaluate_augment(
                db,
                aug_ctx,
                &offer.affix_id,
                offer.tier,
                offer.has_penalty,
                offer.price,
                false,
                false,
            );
            if ae.is_high_value {
                if offer.price <= 0 || gold >= offer.price {
                    any_primary_hit = true;
                    boxes.push(OverlayBox {
                        rect: offer.rect,
                        kind: HighlightKind::HighValueAugment,
                        is_antique: false,
                        secondary: false,
                        cursed: false,
                        label_zh: ae.badge_zh,
                        sub_label_zh: Some(ae.affix_zh),
                    });
                } else if round < 14 {
                    let gap = offer.price - gold;
                    let sub = match &ae.placement {
                        crate::core::midway::augment::AugmentPlacement::BestItem { item_zh, .. } => {
                            format!("装入 {item_zh} · 差 {gap}g")
                        }
                        crate::core::midway::augment::AugmentPlacement::BestComponent {
                            component_zh,
                            final_item_zh,
                            ..
                        } => format!("先装 {component_zh} (→{final_item_zh}) · 差 {gap}g"),
                        crate::core::midway::augment::AugmentPlacement::ReserveForStarred {
                            item_zh,
                            ..
                        } => format!("锁定留给 {item_zh} · 差 {gap}g"),
                        _ => format!("差 {gap}g"),
                    };
                    boxes.push(OverlayBox {
                        rect: offer.rect,
                        kind: HighlightKind::SuggestPin,
                        is_antique: false,
                        secondary: false,
                        cursed: false,
                        label_zh: "锁定".to_string(),
                        sub_label_zh: Some(sub),
                    });
                }
            }
        }

        // 3. R1..=R10 Early transition fillers (Decision 3A: ONLY when 0 core/star/augment hits!).
        if !any_primary_hit
            && early_fill_enabled
            && (1..=10).contains(&round)
            && aug_ctx.bag.len() <= 4
        {
            let filler_set: HashSet<&str> =
                board.early_fillers.iter().map(|s| s.as_str()).collect();
            for col in &frame.columns {
                if let Some(cid) = col.item_id.as_deref() {
                    if filler_set.contains(cid)
                        && !aug_ctx.bag.iter().any(|b| b == cid)
                        && (col.total_price <= 0 || gold >= col.total_price)
                    {
                        let zh = db.item(cid).map(|i| i.zh.as_str()).unwrap_or(cid);
                        boxes.push(OverlayBox {
                            rect: col.header_rect,
                            kind: HighlightKind::EarlyFiller,
                            is_antique: false,
                            secondary: true,
                            cursed: false,
                            label_zh: format!("过渡·{zh}"),
                            sub_label_zh: None,
                        });
                    }
                }
            }
        }

        // 4. Reroll hint: strictly gated by shared `should_prompt_reroll` (`StabilityState::Locked`
        //    + 0 primary hits + `!no_starred_targets` + `mom::plan` economy thresholds).
        let is_strictly_locked = self.state == StabilityState::Locked;
        let reroll_tuple = if frame.reroll_free_left > 0 {
            Some((0, frame.reroll_free_left))
        } else {
            frame.reroll_cost.map(|c| (c, 0))
        };
        let show_reroll_hint = should_prompt_reroll(
            is_strictly_locked,
            any_primary_hit,
            no_starred_targets,
            is_final_shop,
            round,
            gold,
            reroll_tuple,
        );
        let reroll_label_zh = if !show_reroll_hint {
            String::new()
        } else if frame.reroll_free_left > 0 {
            format!("免费刷新 ({})", frame.reroll_free_left)
        } else if let Some(cost) = frame.reroll_cost {
            if is_final_shop {
                format!("清仓刷新 {cost}g")
            } else {
                format!("刷新商店 {cost}g")
            }
        } else {
            String::new()
        };

        OverlayScene {
            shop_open: true,
            is_final_shop,
            no_starred_targets,
            stability: Some(self.state),
            show_scanning_dot: !is_strictly_locked,
            show_reroll_hint,
            reroll_rect: frame.reroll_rect,
            reroll_label_zh,
            occluded_hint: !is_strictly_locked && self.is_occluded_long(now_ms),
            save_gold_hint: is_strictly_locked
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
            held_visitor_notice_zh: None,
        }
    }
}
