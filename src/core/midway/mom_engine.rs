//! Portable Mode 2 vision, reward, skill-up, and combat-state engine.
//! Directly wraps the ported `midway-of-madness-cn` modules (`mom`, `ocr_nn`, `mom_place`, `mom_icons`)
//! so macOS `cargo test` / `xtask verify-real-4k` and Windows runtime execute 100% identical code.
#![allow(dead_code)]

use crate::core::midway::augment::{
    evaluate_augment, AugmentCtx, AugmentPlacement, PASSIVE_CHARGE_SYNERGY_ITEMS,
};
use crate::core::midway::data::MidwayDb;
use crate::core::midway::mom::{
    advise::{self, Reward},
    build::{Ctx, OwnAug},
    data::Data as MomData,
    engine::round_of,
    game::Game as MomGame,
    read::{self, Line, Screen, ShopRead},
    tongue::Tongue,
};
use crate::core::midway::mom_icons::{
    read_souvenir_row, scan_craft_icons, scan_inventory, scan_lives, scan_mates, scan_shop_icons,
    scan_shop_pins,
};
use crate::core::midway::mom_place::{Part, PixelRect, Place, Shot};
use crate::core::midway::ocr_nn::OcrReader;
use crate::core::midway::pregame::{
    self, HeroPickGridOverlay, HeroPickSlotBadge, HeroSlotAvailability, PerkTreeOverlay,
};
use crate::core::midway::recommend::{recommend_hero_picks, RecommendationBoard};
use crate::core::midway::shop::{
    board_has_no_stars, derive_active_targets_for_shop,
    match_shop_item_target, HighlightKind, NormRect, OverlayBox, OverlayScene, ShopTargetMatch,
    StabilityState,
};
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

/// Single option card inside a Crumpy / Door Prize / Visitor reward popup.
#[derive(Debug, Clone, PartialEq)]
pub struct RewardCardOverlay {
    pub id: String,
    pub name_zh: String,
    /// Normalized screen center X (`0.0..=1.0`).
    pub x: f32,
    /// Normalized screen card top/anchor Y (`0.0..=1.0`).
    pub y: f32,
    /// Estimated normalized card width (`0.0..=1.0`).
    pub card_w: f32,
    /// Immutable baseline raw win-rate delta from `advise::reward` before relative centering.
    pub raw_win_delta: f32,
    /// Real win-rate delta in percentage points (e.g. `+1.2`, `-0.6`), post-finalization.
    pub win_delta: f32,
    /// Concise Chinese reason / sample count (e.g. `10,837 局`).
    pub why_zh: String,
}

/// Overlay state for Crumpy (炸毛怪), Door Prize (入场奖品), and all 17 in-run visitors.
#[derive(Debug, Clone, PartialEq)]
pub struct RewardOverlayState {
    pub npc_en: String,
    pub npc_zh: String,
    pub cards: Vec<RewardCardOverlay>,
    /// Index of the recommended card (`None` when `skip == true`).
    pub pick_idx: Option<usize>,
    /// True when walking away / skipping is better than picking any card.
    pub skip: bool,
    pub skip_reason_zh: Option<String>,
}

/// Pure-GSI skill-up recommendation rendered directly on the bottom HUD Q/W/E/R skill icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillUpHint {
    pub key_label: String, // "Q", "W", "E", "R"
    pub ability_id: String,
    pub ability_zh: String,
    /// True when the player currently has an unspent skill point (`free > 0`).
    /// False when showing the upcoming next-level plan (`free == 0`).
    pub ready_now: bool,
    /// Hero level at which this skill should be learned (current level if `ready_now`, else next level).
    pub next_level: i32,
    /// 0-based skill bar icon index (`0 = Q`, `1 = W`, `2 = E`, `total_slots - 1 = R`).
    pub slot_index: u8,
    /// Total visible skill slots in the bottom HUD (`4..=6`).
    pub total_slots: u8,
}

/// Live run context shared between the Win32 main thread (GSI + session) and the Mode 2 WGC scanner.
/// Eliminates hardcoded defaults (`gold = 0`, `round = 1`, `diff = 6`, empty souvenirs/teammates)
/// when invoking `MomVisionEngine::analyze_shot`.
#[derive(Debug, Clone)]
pub struct MidwayCaptureCtx {
    pub hero: String,
    pub diff: i32,
    pub round: i32,
    pub gold: i32,
    /// True when `gold` comes from authoritative Valve GSI (`live_match_active == true`).
    /// When true, OCR `shop.gold` MUST NOT overwrite `gold`.
    pub gsi_gold_active: bool,
    pub factor: f64,
    pub bag: Vec<String>,
    /// Exact 9-slot GSI inventory/backpack mapping (`slot0..slot8`) matching the 3×3 socket-picker modal 1:1.
    pub item_slots: [Option<String>; 9],
    pub bag_updated_at: std::time::Instant,
    pub scepter: bool,
    pub shard: bool,
    pub souvs: Vec<String>,
    pub augs: Vec<OwnAug>,
    pub team: Vec<String>,
    pub mate_items: Vec<String>,
    pub lives: Option<i32>,
    /// Unspent hero skill points from Valve GSI (`> 0` triggers `<0.3ms` gold `+` button scan when shop is closed).
    pub ability_points: i32,
}

impl Default for MidwayCaptureCtx {
    fn default() -> Self {
        Self {
            hero: String::new(),
            diff: 6,
            round: 1,
            gold: 0,
            gsi_gold_active: false,
            factor: 1.0,
            bag: Vec::new(),
            item_slots: Default::default(),
            bag_updated_at: std::time::Instant::now(),
            scepter: false,
            shard: false,
            souvs: Vec::new(),
            augs: Vec::new(),
            team: Vec::new(),
            mate_items: Vec::new(),
            lives: None,
            ability_points: 0,
        }
    }
}

impl MidwayCaptureCtx {
    /// Convert into `mom::build::Ctx` forwarding every live field with zero loss.
    pub fn to_mom_ctx(&self) -> Ctx {
        Ctx {
            hero: self.hero.clone(),
            diff: self.diff.max(1),
            round: self.round.clamp(1, 15),
            bag: self.bag.clone(),
            gold: self.gold.max(0),
            factor: if self.factor > 0.5 { self.factor } else { 1.0 },
            team: self.team.clone(),
            mate_items: self.mate_items.clone(),
            scepter: self.scepter,
            shard: self.shard,
            souvs: self.souvs.clone(),
            augs: self.augs.clone(),
            cap: 9,
            lives: self.lives,
            ..Ctx::default()
        }
    }
}

/// Three-way classification of a single Midway frame for combat-state debouncing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatSignal {
    /// Positive active-combat encounter banner (stage 1..=15, `up_next == false`, no safe-room cues).
    ActiveCombat,
    /// Explicit non-combat signal (shop open, reward popup, `up_next == true`, backstage/intro/
    /// completed/stand-on-button banner, or GSI not in active match). Exits combat immediately.
    ExplicitSafe,
    /// Ambiguous / occluded / blank OCR frame (e.g. spell VFX hid the top-center banner).
    Ambiguous,
}

/// Anti-jitter combat-state debouncer for Mode 2 (`Midway`).
///
/// - Entering combat requires `>= 2` consecutive `ActiveCombat` frames (never collapses on 1-frame noise).
/// - Explicit safe signals (`ExplicitSafe`) exit combat immediately with 0 delay.
/// - Ambiguous frames during combat hold `in_combat = true` until `>= 3` consecutive ambiguous frames
///   OR `>= 2500ms` elapsed without a combat banner, preventing panel flash & protecting
///   `CombatCollapseController::combat_override_expanded`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CombatDebounce {
    pub in_combat: bool,
    enter_streak: u8,
    ambiguous_streak: u8,
    ambiguous_since_ms: Option<u64>,
}

impl CombatDebounce {
    pub const ENTER_CONFIRM_FRAMES: u8 = 2;
    pub const AMBIGUOUS_EXIT_FRAMES: u8 = 3;
    pub const AMBIGUOUS_EXIT_MS: u64 = 2500;

    pub fn update(&mut self, signal: CombatSignal, now_ms: u64) -> bool {
        match signal {
            CombatSignal::ExplicitSafe => {
                self.force_safe();
            }
            CombatSignal::ActiveCombat => {
                self.ambiguous_streak = 0;
                self.ambiguous_since_ms = None;
                if !self.in_combat {
                    self.enter_streak = self.enter_streak.saturating_add(1);
                    if self.enter_streak >= Self::ENTER_CONFIRM_FRAMES {
                        self.in_combat = true;
                    }
                }
            }
            CombatSignal::Ambiguous => {
                self.enter_streak = 0;
                if self.in_combat {
                    self.ambiguous_streak = self.ambiguous_streak.saturating_add(1);
                    let since = *self.ambiguous_since_ms.get_or_insert(now_ms);
                    if self.ambiguous_streak >= Self::AMBIGUOUS_EXIT_FRAMES
                        || now_ms.saturating_sub(since) >= Self::AMBIGUOUS_EXIT_MS
                    {
                        self.in_combat = false;
                        self.ambiguous_streak = 0;
                        self.ambiguous_since_ms = None;
                    }
                }
            }
        }
        self.in_combat
    }

    /// Immediately exit combat (e.g. GSI transitioned to HeroSelection / Idle / PostGame).
    pub fn force_safe(&mut self) {
        self.in_combat = false;
        self.enter_streak = 0;
        self.ambiguous_streak = 0;
        self.ambiguous_since_ms = None;
    }
}

/// Raw pre-game hero-pick grid availability scan (before teammate synergy ranking).
#[derive(Debug, Clone)]
pub struct RawHeroPickScan {
    pub available_slots: Vec<(String, NormRect)>,
    pub locked_count: usize,
    pub picked_count: usize,
}

/// Raw pre-game 8×8 perk modal scan (before archetype-specific priority solving).
#[derive(Debug, Clone)]
pub struct RawPerkModalScan {
    pub lit_per_row: [u8; 8],
    pub available_points: i32,
    pub total_points: Option<i32>,
    pub frame_rect: PixelRect,
}

/// Raw detected 3×3 augment socket-picker modal (`选择槽孔应用这个强化至`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSocketPickerScan {
    pub affix_id: String,
    pub affix_zh: String,
    pub tier: u8,
    pub frame_rect: PixelRect,
    /// Visual filled/empty socket gear counts scanned from each of the 9 modal cells.
    pub slot_gears: Option<[pregame::SocketSlotVisual; 9]>,
}

/// Full structured output from analyzing a single Dota 2 Midway frame.
#[derive(Debug, Clone)]
pub struct MomFrameAnalysis {
    pub shop: ShopRead,
    pub raw_reward: Option<Reward>,
    pub reward: Option<RewardOverlayState>,
    pub hero_pick_scan: Option<RawHeroPickScan>,
    pub perk_modal_scan: Option<RawPerkModalScan>,
    pub socket_picker_scan: Option<RawSocketPickerScan>,
    /// Exact 9-slot GSI mapping (`slot0..slot8`) synced from live session / capture ctx.
    pub item_slots: [Option<String>; 9],
    pub has_shard: bool,
    pub has_scepter: bool,
    /// True when produced from a real WGC screenshot (enforces bottom-HUD gold `+` presence gate
    /// for `OverlayScene.skill_hint`); false for synthetic unit-test structs without a screenshot.
    pub has_live_frame: bool,
    pub souvenirs: Vec<String>,
    pub mates: Vec<String>,
    pub lives: Option<i32>,
    pub teammate_inv: Vec<String>,
    pub round: Option<(i32, bool)>,
    pub in_combat: bool,
    pub combat_signal: CombatSignal,
    pub hero_from_screen: Option<String>,
    pub screen_lines: Vec<Line>,
    /// Live-detected bottom-HUD gold `+` buttons (populated only when `ability_points > 0` and shop/reward are closed).
    pub hud_plus_buttons: Vec<NormRect>,
}

static EMBEDDED_MOM_DATA_ZH: OnceLock<MomData> = OnceLock::new();

/// Load the embedded `mom-core` database configured for Simplified Chinese (`zh`) UI & game language.
pub fn embedded_mom_data_zh() -> &'static MomData {
    EMBEDDED_MOM_DATA_ZH.get_or_init(|| {
        let mut d = MomData::load(&|file| match file {
            "items.json" => Some(include_str!("mom_data/items.json").to_string()),
            "affixes.json" => Some(include_str!("mom_data/affixes.json").to_string()),
            "souvenirs.json" => Some(include_str!("mom_data/souvenirs.json").to_string()),
            _ => None,
        });
        d.speak("zh", "zh");
        d
    })
}

/// Get the `Tongue` translator built for Chinese Dota 2 (`zh`).
pub fn build_zh_tongue(data: &MomData) -> Option<Arc<Tongue>> {
    data.tongue.clone()
}

/// Classify a single Midway frame into `ActiveCombat`, `ExplicitSafe`, or `Ambiguous`.
///
/// Safety invariant (spec §7.1):
/// - If `shop_open` or `reward_present`, ALWAYS `ExplicitSafe`.
/// - If `round_of(screen)` reports `up_next == true`, ALWAYS `ExplicitSafe`.
/// - If top-center banner contains safe-room cues (`后台`, `介绍`, `接下来`, `站到按钮上`,
///   `UP NEXT`, `BACKSTAGE`, `INTRO`, `COMPLETED`, `完成`, `准备`), ALWAYS `ExplicitSafe`.
/// - Positive active stage (`1..=15`, `up_next == false`) without safe-room cues -> `ActiveCombat`.
/// - Otherwise (occluded/blank banner) -> `Ambiguous` (defaults to non-combat when not already in combat).
pub fn classify_combat_signal(
    screen: &Screen,
    round: Option<(i32, bool)>,
    shop_open: bool,
    reward_present: bool,
) -> CombatSignal {
    if shop_open || reward_present {
        return CombatSignal::ExplicitSafe;
    }
    if let Some((_, up_next)) = round {
        if up_next {
            return CombatSignal::ExplicitSafe;
        }
    }

    // Inspect top-center banner region (y < 0.14, x in 0.22..0.78) in both translated (`l.s`) and raw (`l.raw`) text.
    let mut top_texts = Vec::new();
    for l in &screen.lines {
        if l.y < 0.14 && l.x > 0.22 && l.x < 0.78 {
            top_texts.push(l.s.as_str());
            if !l.raw.is_empty() {
                top_texts.push(l.raw.as_str());
            }
        }
    }

    for &t in &top_texts {
        let up = t.to_uppercase();
        let compact = up.replace(' ', "");
        if t.contains("后台")
            || t.contains("介绍")
            || t.contains("接下来")
            || t.contains("站到按钮")
            || t.contains("按钮上")
            || t.contains("完成")
            || t.contains("准备")
            || compact.contains("UPNEXT")
            || compact.contains("BACKSTAGE")
            || compact.contains("INTRO")
            || compact.contains("COMPL")
            || compact.contains("STANDBY")
            || compact.contains("STANDON")
        {
            return CombatSignal::ExplicitSafe;
        }
    }

    // Positive combat signal: `round_of` detected an active stage/sideshow/finale with `up_next == false`
    // AND no safe-room / completed cue appeared in the top banner.
    if matches!(round, Some((r, false)) if (1..=15).contains(&r)) {
        CombatSignal::ActiveCombat
    } else {
        CombatSignal::Ambiguous
    }
}

/// Single-frame boolean helper: `true` iff `classify_combat_signal` returns `ActiveCombat`.
pub fn detect_in_combat(
    screen: &Screen,
    round: Option<(i32, bool)>,
    shop_open: bool,
    reward_present: bool,
) -> bool {
    matches!(
        classify_combat_signal(screen, round, shop_open, reward_present),
        CombatSignal::ActiveCombat
    )
}

fn npc_zh_label(npc: &str) -> &'static str {
    match npc {
        "Crumpy" => "炸毛怪",
        "Door Prize" => "入场奖品",
        "Pogo" => "波戈",
        "Asmodeal" | "Life Broker" => "阿斯摩蒂尔",
        "Doozy" => "超绝蛙",
        "Recycleseus" => "回收怪",
        "Smitty" => "斯密蒂",
        "Ditto" => "迪托",
        "Shifty" => "希夫蒂",
        "Fortuna" => "福尔图娜",
        "Eggmund" => "蛋蒙德",
        "Rubick" => "拉比克",
        "Tubby" => "塔比",
        "Keeno" => "基诺",
        "Bashy" => "巴希",
        "Splashy" => "斯普拉希",
        "Zappy" => "扎皮",
        "Old Iron" | "Iron" => "老铁",
        "Copycat" => "复印哥",
        "Egg" => "蛋叔",
        "Clown" => "小丑",
        _ => "访客奖励",
    }
}

/// Visitors that require paying gold, sacrificing max life, scrapping an item, or taking a curse
/// (i.e. walking away / `Leave` is a real positive-EV option).
/// All other visitors (`Crumpy`, `Door Prize`, `Pogo`, `Fortuna`, `Tubby`, `Keeno`, `Bashy`,
/// `Splashy`, `Zappy`, etc.) offer zero-cost free choices and MUST NEVER trigger `skip = true`.
pub fn is_costly_visitor(npc_en: &str) -> bool {
    matches!(
        npc_en,
        "Asmodeal"
            | "Life Broker"
            | "Doozy"
            | "Recycleseus"
            | "Smitty"
            | "Ditto"
            | "Shifty"
            | "Rubick"
            | "Eggmund"
    )
}

/// Finalize `pick_idx`, `skip`, and within-offer relative deltas on a `RewardOverlayState`:
/// - For zero-cost free multi-choice dialogs (`!is_costly_visitor && no "leave" card`):
///   1) Re-center `win_delta` relative to the mean of the offered choices (`raw_i - mean`) so
///      global selection bias can never mark all free cards negative; the best card is always `>= 0.0%`.
///   2) Hard-forbid `skip = true` (`skip_reason_zh = None`) and always highlight `best_idx`.
/// - For costly/optional dialogs: keep raw deltas anchored to `Leave = 0.0%` and only allow
///   `skip = true` when no explicit `leave` card is present and `best_score < -0.15`.
fn finalize_reward_overlay(reward: &mut RewardOverlayState) {
    let has_leave = reward.cards.iter().any(|c| c.id == "leave");
    let is_free_pick = !is_costly_visitor(&reward.npc_en) && !has_leave;

    if is_free_pick && reward.cards.len() >= 2 {
        let mean: f32 =
            reward.cards.iter().map(|c| c.win_delta).sum::<f32>() / reward.cards.len() as f32;
        for c in &mut reward.cards {
            let centered = ((c.win_delta - mean) * 10.0).round() / 10.0;
            c.win_delta = if centered.abs() < 0.05 { 0.0 } else { centered };
        }
    }

    if is_free_pick {
        let mut best_idx = None;
        let mut best_score = f32::NEG_INFINITY;
        for (idx, c) in reward.cards.iter().enumerate() {
            if c.win_delta > best_score {
                best_score = c.win_delta;
                best_idx = Some(idx);
            }
        }
        reward.skip = false;
        reward.pick_idx = best_idx;
        reward.skip_reason_zh = None;
        return;
    }

    // Costly / optional visitor: NEVER highlight `leave` as a green `+0.0%` winner!
    // Evaluate only real non-leave options; if a multi-option visitor like Doozy has missing/unrecognized
    // cards (`non_leave_cnt < 2`), refuse to blindly recommend leaving.
    let mut best_non_leave_idx = None;
    let mut best_non_leave_score = f32::NEG_INFINITY;
    let mut non_leave_cnt = 0usize;
    for (idx, c) in reward.cards.iter().enumerate() {
        if c.id == "leave" {
            continue;
        }
        non_leave_cnt += 1;
        if c.win_delta > best_non_leave_score {
            best_non_leave_score = c.win_delta;
            best_non_leave_idx = Some(idx);
        }
    }

    if best_non_leave_idx.is_some()
        && (best_non_leave_score > 0.0 || (!has_leave && best_non_leave_score >= -0.15))
    {
        reward.skip = false;
        reward.pick_idx = best_non_leave_idx;
        reward.skip_reason_zh = None;
    } else if has_leave && reward.npc_en == "Doozy" && non_leave_cnt < 2 {
        // Unrecognized card guard: never blindly push Leave when a Doozy card failed OCR.
        reward.skip = false;
        reward.pick_idx = None;
        reward.skip_reason_zh = None;
    } else if best_non_leave_score < -0.15 {
        reward.skip = true;
        reward.pick_idx = None;
        reward.skip_reason_zh = Some(if has_leave {
            "本轮建议离开".to_string()
        } else {
            "本轮负收益 建议跳过".to_string()
        });
    } else {
        reward.skip = false;
        reward.pick_idx = None;
        reward.skip_reason_zh = None;
    }
}

/// Convert `mom::advise::Reward` into `RewardOverlayState` with 16:9-to-screen normalized coords.
pub fn reward_to_overlay(r: &Reward, place: &Place) -> RewardOverlayState {
    let mut cards = Vec::with_capacity(r.opts.len());
    for opt in &r.opts {
        let (nx, ny) = place.mid_norm_to_screen(opt.x, opt.y);
        let clean_why = opt
            .why
            .replace(" · 收藏中没有", "")
            .replace("收藏中没有 · ", "")
            .replace("收藏中没有", "")
            .replace(" · new for your collection", "")
            .replace("new for your collection", "")
            .trim()
            .to_string();
        cards.push(RewardCardOverlay {
            id: opt.id.clone(),
            name_zh: opt.name.clone(),
            x: nx,
            y: ny,
            card_w: 0.145,
            raw_win_delta: opt.score as f32,
            win_delta: opt.score as f32,
            why_zh: clean_why,
        });
    }
    let mut state = RewardOverlayState {
        npc_en: r.npc.clone(),
        npc_zh: npc_zh_label(&r.npc).to_string(),
        cards,
        pick_idx: None,
        skip: false,
        skip_reason_zh: None,
    };
    finalize_reward_overlay(&mut state);
    state
}

fn dialog_npc_key(npc_en: &str) -> &str {
    match npc_en {
        "Crumpy" | "Door Prize" => "DoorPrize",
        "Pogo" => "ScrollDealer",
        "Recycleseus" => "Scrappy",
        "Smitty" => "AugmentTuner",
        "Ditto" => "Ditto",
        "Shifty" => "AugmentSmith",
        "Fortuna" => "OgreMagi",
        "Eggmund" => "EggKeeper",
        "Rubick" => "Rubick",
        "Tubby" => "Tubby",
        "Keeno" => "Tonko",
        "Bashy" => "Bashy",
        "Splashy" => "Splashy",
        "Zappy" => "Zappy",
        "Asmodeal" | "Life Broker" => "LifeBroker",
        other => other,
    }
}

/// Canonicalize a `RewardCardOverlay::id` into the short option key used by `visitor_stats`
/// across all 17 visitors (stripping `item_dark_carnival_affix_event_npc_*` clown prefixes and
/// mapping `LifeBroker` / `Doozy` aliases).
fn visitor_option_key<'a>(dialog_npc: &str, card_id: &'a str) -> Option<&'a str> {
    if let Some(rest) = card_id.strip_prefix("item_dark_carnival_affix_event_npc_") {
        if let Some(opt) = rest.strip_prefix("tiny_") {
            return Some(opt);
        }
        if let Some(opt) = rest.strip_prefix("tonko_") {
            return Some(opt);
        }
        if let Some(opt) = rest.strip_prefix("zappy_") {
            return Some(opt);
        }
        if let Some(opt) = rest.strip_prefix("splashy_") {
            return Some(opt);
        }
        if rest == "life_broker_shop_discount" {
            return Some("trade_shop_discount");
        }
        if let Some(opt) = rest.strip_prefix("life_broker_") {
            return Some(opt);
        }
        return Some(rest);
    }
    match (dialog_npc, card_id) {
        ("LifeBroker", "gold") => Some("trade_gold"),
        ("LifeBroker", "hexed") => Some("trade_shop_discount"),
        ("Doozy", "charge") => Some("item_extra_charge"),
        ("Doozy", "amplifier") => Some("universal_amplifier"),
        _ => None,
    }
}

/// Apply active `(hero_npc, arch_id)` Diff-5 `visitor_stats` and `souv_stats` unbiased win-rate deltas
/// onto Window 1 `RewardOverlayState` cards, then recompute `pick_idx` and `skip`.
pub fn apply_archetype_reward_deltas(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    reward: &mut RewardOverlayState,
) {
    apply_archetype_reward_deltas_with_ctx(db, hero_npc, arch_id, &[], &HashSet::new(), reward);
}

/// Context-aware variant of `apply_archetype_reward_deltas` (Fix 15): also links Doozy's
/// `"charge"` (`item_extra_charge`) against the player's owned `bag` and `starred_items` for
/// `PASSIVE_CHARGE_SYNERGY_ITEMS` (Ballista / Echo Sabre / Enchanted Quiver / Prince's Knife),
/// ensuring holding or starring Ballista NEVER scores Doozy Charge negatively.
///
/// Strictly idempotent: always resets each card to its immutable `raw_win_delta` before applying
/// archetype/context overrides and running `finalize_reward_overlay` once, preventing drift or
/// snap-back across repeated GSI/OCR recomputations and archetype switches.
pub fn apply_archetype_reward_deltas_with_ctx(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    bag: &[String],
    starred_items: &HashSet<String>,
    reward: &mut RewardOverlayState,
) {
    let dialog_npc = dialog_npc_key(&reward.npc_en);
    for card in &mut reward.cards {
        // Always start from immutable raw baseline so repeated calls & archetype switches are 100% idempotent.
        card.win_delta = card.raw_win_delta;

        // Fix 15: Doozy's "charge" (`item_extra_charge`) synergy with owned or starred passive-charge items
        if dialog_npc == "Doozy" && (card.id == "charge" || card.id == "item_extra_charge") {
            if let Some(owned_id) = bag
                .iter()
                .find(|id| PASSIVE_CHARGE_SYNERGY_ITEMS.contains(&id.as_str()))
            {
                let item_zh = db
                    .item(owned_id)
                    .map(|it| it.zh.as_str())
                    .unwrap_or(owned_id.as_str());
                let aug_ctx = AugmentCtx {
                    hero_npc,
                    archetype_id: arch_id,
                    round: 7,
                    bag,
                    starred_targets: &[],
                    has_shard: false,
                    has_scepter: false,
                    souvenirs: &[],
                    used_sockets: &[],
                    slot_filled_counts: None,
                };
                let eval = evaluate_augment(db, &aug_ctx, "item_extra_charge", 4, false, 0, false, false);
                card.win_delta = eval.points.max(8.0);
                card.why_zh = format!("必选充能→{item_zh}");
                continue;
            }
            if let Some(star_id) = starred_items
                .iter()
                .find(|id| PASSIVE_CHARGE_SYNERGY_ITEMS.contains(&id.as_str()))
            {
                let item_zh = db
                    .item(star_id)
                    .map(|it| it.zh.as_str())
                    .unwrap_or(star_id.as_str());
                card.win_delta = card.win_delta.max(4.5);
                card.why_zh = format!("配合目标·{item_zh}");
                continue;
            }
        }

        let mut delta = db.arch_visitor_delta(hero_npc, arch_id, dialog_npc, &card.id);
        if delta.is_none() {
            if let Some(mapped) = visitor_option_key(dialog_npc, &card.id) {
                delta = db.arch_visitor_delta(hero_npc, arch_id, dialog_npc, mapped);
            }
        }
        if delta.is_none() && card.id == "augment" {
            delta = db.arch_visitor_delta(hero_npc, arch_id, "SouvenirDealer", "souvenir_augment");
        }
        if delta.is_none() {
            if let Some(stripped) = card.id.strip_prefix("buy_") {
                delta = db.arch_visitor_delta(hero_npc, arch_id, dialog_npc, stripped);
            }
        }
        if delta.is_none() {
            let short = card
                .id
                .strip_prefix("item_dark_carnival_relic_")
                .unwrap_or(&card.id);
            delta = db
                .arch_visitor_delta(hero_npc, arch_id, "DoorPrize", short)
                .or_else(|| {
                    let s = db.arch_souv_win_points(hero_npc, arch_id, short);
                    if s.abs() > 0.001 {
                        Some(s)
                    } else {
                        None
                    }
                });
        }
        if let Some(d) = delta {
            // Pure positive paid Doozy Augment Amplifier (`raw_win_delta > 0.0` means affordable + enough augs):
            // never let noisy negative selection-bias drag it below +0.5% and lose to Leave (0.0%).
            if dialog_npc == "Doozy"
                && (card.id == "amplifier" || card.id == "universal_amplifier")
                && card.raw_win_delta > 0.0
            {
                card.win_delta = d.max(0.5);
            } else {
                card.win_delta = d;
            }
        }
    }
    finalize_reward_overlay(reward);
}

/// Portable Mode 2 vision & recommendation engine.
pub struct MomVisionEngine {
    reader: OcrReader,
    data: &'static MomData,
}

impl MomVisionEngine {
    pub fn new(reader: OcrReader) -> Self {
        let data = embedded_mom_data_zh();
        let tongue = build_zh_tongue(data);
        Self {
            reader: reader.with_tongue(tongue),
            data,
        }
    }

    /// Initialize automatically from disk models (`FULCRUM_MODELS_DIR` -> `<exe_dir>/models` -> `%LOCALAPPDATA%\Fulcrum\models`).
    pub fn load_auto() -> Result<Self, String> {
        let data = embedded_mom_data_zh();
        let tongue = build_zh_tongue(data);
        let reader = OcrReader::load_auto(tongue)?;
        Ok(Self { reader, data })
    }

    pub fn load_from_dir(dir: &std::path::Path) -> Result<Self, String> {
        let data = embedded_mom_data_zh();
        let tongue = build_zh_tongue(data);
        let reader = OcrReader::load_from_dir(dir, tongue)?;
        Ok(Self { reader, data })
    }

    pub fn data(&self) -> &'static MomData {
        self.data
    }

    /// Analyze a full-screen Dota 2 BGRA `Shot` end-to-end:
    /// - Shop detection & dynamic 3/4-column reading (with CN colon-split merge & icon backup)
    /// - Crumpy / Door Prize / 17-visitor reward recognition & scoring
    /// - Bottom-right owned souvenirs row reading
    /// - Top-left teammates & lives reading
    /// - Safe-room vs active combat (`in_combat`) classification
    pub fn analyze_shot(
        &self,
        full_shot: &Shot,
        ctx: &Ctx,
        last_factor: f64,
    ) -> Result<MomFrameAnalysis, String> {
        self.analyze_shot_with_skill_points(full_shot, ctx, last_factor, false)
    }

    /// Full frame analysis with optional `<0.3ms` bottom-HUD gold `+` button anchoring
    /// (enabled ONLY when GSI reports `ability_points > 0` and shop/reward are closed).
    pub fn analyze_shot_with_skill_points(
        &self,
        full_shot: &Shot,
        ctx: &Ctx,
        last_factor: f64,
        scan_skill_plus: bool,
    ) -> Result<MomFrameAnalysis, String> {
        let place = Place::of(PixelRect::new(0, 0, full_shot.w, full_shot.h));
        let (sign_open, _wide, _sig) = place.detect_shop_sign(full_shot);
        let part = if sign_open { Part::Shop } else { Part::Run };
        let norm_shot = place.normalize_shot(full_shot, part, self.reader.width());

        let mut lines = self.reader.lines(&norm_shot)?;
        if let Some(st) = self.reader.stage_line(&norm_shot) {
            lines.push(st);
        }
        let hero_from_screen = if ctx.hero.is_empty() || !sign_open {
            self.reader.hero_name_line(&norm_shot).map(|l| {
                let s = l.s.clone();
                lines.push(l);
                s
            })
        } else {
            None
        };

        let icons = if sign_open {
            scan_shop_icons(&norm_shot, &lines)
        } else {
            Vec::new()
        };
        let pins = if sign_open {
            scan_shop_pins(&norm_shot, &lines)
        } else {
            Vec::new()
        };
        let screen = Screen {
            ar: norm_shot.w as f64 / norm_shot.h.max(1) as f64,
            lines: lines.clone(),
            pins,
            icons,
        };

        let mut shop = read::read(self.data, &screen, &ctx.hero, &ctx.bag, last_factor);
        let round = round_of(&screen);

        // Unified purchased/dimmed card filter for fixed non-scrolling right-side `shop.offers`
        // (covers BOTH `offer.lto == false` standalone Augment cards and `offer.lto == true` LTO cards).
        // Never applied to left-side `shop.cols` parts because those live in a scrollable container
        // whose bottom fade-out gradient naturally darkens buyable bottom parts.
        if shop.open {
            if !shop.craft_at.is_empty() {
                shop.craft_ids = scan_craft_icons(&norm_shot, &shop.craft_at);
            }
            shop.offers.retain(|offer| {
                if offer.price <= 0 {
                    return true;
                }
                let (y0, y1) = if offer.lto {
                    (offer.y - 0.01, offer.y + 0.075)
                } else {
                    ((offer.y - 0.01).max(0.13), (offer.y + 0.125).min(0.295))
                };
                !is_shop_card_purchased_dimmed(
                    full_shot,
                    &place,
                    offer.x - 0.055,
                    y0,
                    offer.x + 0.055,
                    y1,
                    offer.lto,
                )
            });
        }

        // Bottom-right owned souvenirs row MUST be read BEFORE `advise::reward` so Crumpy's
        // "Souvenir Augment" card immediately sees owned souvenirs even on the very first frame.
        let souv_shot = full_shot.crop_rect(place.souvenirs());
        let souvenirs = read_souvenir_row(&souv_shot);

        let mut eff_ctx = ctx.clone();
        for s in &souvenirs {
            if !eff_ctx.souvs.contains(s) {
                eff_ctx.souvs.push(s.clone());
            }
        }

        let raw_reward = if !shop.open {
            advise::reward(self.data, &screen, &eff_ctx)
        } else {
            None
        };
        let reward = raw_reward.as_ref().map(|r| reward_to_overlay(r, &place));

        let mates = scan_mates(&norm_shot);
        let lives = scan_lives(&norm_shot);
        let teammate_inv = if !shop.open {
            scan_inventory(&norm_shot)
        } else {
            vec![]
        };

        let combat_signal = classify_combat_signal(&screen, round, shop.open, reward.is_some());
        let in_combat = matches!(combat_signal, CombatSignal::ActiveCombat);

        // Pre-game & modal screens (only when shop & reward are closed):
        // 1) 31-Hero Pick Grid (auto-skipping locked & picked slots)
        // 2) 8×8 Strange Exchange upgrade tree modal
        // 3) 3×3 Augment Socket-Picker modal (`选择槽孔应用这个强化至`)
        let mut hero_pick_scan = None;
        let mut perk_modal_scan = None;
        let mut socket_picker_scan = None;
        if !shop.open && reward.is_none() {
            if pregame::is_hero_pick_screen_by_lines(&lines) {
                let mut available_slots = Vec::new();
                let mut locked_count = 0usize;
                let mut picked_count = 0usize;
                for &(npc, x_norm) in &pregame::HERO_PICK_SLOTS {
                    let r = pregame::pick_row_norm_rect(
                        &place,
                        x_norm,
                        pregame::HERO_PICK_ROW_Y,
                        pregame::HERO_PICK_SLOT_W,
                        pregame::HERO_PICK_ROW_H,
                    );
                    let (status, _, _) = pregame::classify_hero_pick_slot(full_shot, r);
                    match status {
                        HeroSlotAvailability::Locked => locked_count += 1,
                        HeroSlotAvailability::Picked => picked_count += 1,
                        HeroSlotAvailability::Available => {
                            available_slots.push((npc.to_string(), r));
                        }
                    }
                }
                if !available_slots.is_empty() {
                    hero_pick_scan = Some(RawHeroPickScan {
                        available_slots,
                        locked_count,
                        picked_count,
                    });
                }
            } else if pregame::is_in_game_perk_modal(full_shot, &place, &lines) {
                let lit_per_row = pregame::scan_perk_lit_matrix(full_shot, &place);
                let (available_points, total_points, _) =
                    pregame::parse_perk_points_from_lines(&lines, &lit_per_row);
                perk_modal_scan = Some(RawPerkModalScan {
                    lit_per_row,
                    available_points,
                    total_points,
                    frame_rect: PixelRect::new(0, 0, full_shot.w, full_shot.h),
                });
            } else if pregame::is_socket_picker_modal_by_lines(&lines) {
                if let Some(aug) = read::read_socket_picker_augment(self.data, &screen, &ctx.hero) {
                    let affix_zh = self.data.name(&aug.id);
                    let slot_gears = pregame::scan_socket_picker_gears(full_shot, &place);
                    socket_picker_scan = Some(RawSocketPickerScan {
                        affix_id: aug.id,
                        affix_zh,
                        tier: aug.tier as u8,
                        frame_rect: PixelRect::new(0, 0, full_shot.w, full_shot.h),
                        slot_gears: Some(slot_gears),
                    });
                }
            }
        }

        let hud_plus_buttons =
            if scan_skill_plus && !shop.open && reward.is_none() && socket_picker_scan.is_none() {
                pregame::scan_hud_plus_buttons(full_shot, &place)
            } else {
                Vec::new()
            };

        Ok(MomFrameAnalysis {
            shop,
            raw_reward,
            reward,
            hero_pick_scan,
            perk_modal_scan,
            socket_picker_scan,
            item_slots: Default::default(),
            has_shard: eff_ctx.shard,
            has_scepter: eff_ctx.scepter,
            has_live_frame: true,
            souvenirs,
            mates,
            lives,
            teammate_inv,
            round,
            in_combat,
            combat_signal,
            hero_from_screen,
            screen_lines: lines,
            hud_plus_buttons,
        })
    }

    /// Detailed per-stage latency profiler for release benchmarking (`xtask bench-frame`).
    pub fn profile_shot_breakdown(
        &self,
        full_shot: &Shot,
        ctx: &Ctx,
        last_factor: f64,
        scan_skill_plus: bool,
    ) -> Result<String, String> {
        use std::time::Instant;
        let t_all = Instant::now();
        let place = Place::of(PixelRect::new(0, 0, full_shot.w, full_shot.h));

        let t0 = Instant::now();
        let (sign_open, _wide, _sig) = place.detect_shop_sign(full_shot);
        let sign_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = Instant::now();
        let part = if sign_open { Part::Shop } else { Part::Run };
        let norm_shot = place.normalize_shot(full_shot, part, self.reader.width());
        let norm_ms = t1.elapsed().as_secs_f64() * 1000.0;

        let (mut lines, det_ms, rec_ms, box_cnt) = self.reader.lines_profiled(&norm_shot)?;

        let t2 = Instant::now();
        if let Some(st) = self.reader.stage_line(&norm_shot) {
            lines.push(st);
        }
        let stage_ms = t2.elapsed().as_secs_f64() * 1000.0;

        let t3 = Instant::now();
        if ctx.hero.is_empty() || !sign_open {
            if let Some(l) = self.reader.hero_name_line(&norm_shot) {
                lines.push(l);
            }
        }
        let hero_ms = t3.elapsed().as_secs_f64() * 1000.0;

        let t4 = Instant::now();
        let icons = if sign_open { scan_shop_icons(&norm_shot, &lines) } else { Vec::new() };
        let icons_ms = t4.elapsed().as_secs_f64() * 1000.0;

        let t5 = Instant::now();
        let pins = if sign_open { scan_shop_pins(&norm_shot, &lines) } else { Vec::new() };
        let pins_ms = t5.elapsed().as_secs_f64() * 1000.0;

        let screen = Screen {
            ar: norm_shot.w as f64 / norm_shot.h.max(1) as f64,
            lines: lines.clone(),
            pins,
            icons,
        };
        let t6 = Instant::now();
        let mut shop = read::read(self.data, &screen, &ctx.hero, &ctx.bag, last_factor);
        let read_ms = t6.elapsed().as_secs_f64() * 1000.0;

        let t7 = Instant::now();
        if shop.open && !shop.craft_at.is_empty() {
            shop.craft_ids = scan_craft_icons(&norm_shot, &shop.craft_at);
        }
        let craft_ms = t7.elapsed().as_secs_f64() * 1000.0;

        let t8 = Instant::now();
        let souv_shot = full_shot.crop_rect(place.souvenirs());
        let _souvs = read_souvenir_row(&souv_shot);
        let souv_ms = t8.elapsed().as_secs_f64() * 1000.0;

        let t9 = Instant::now();
        let _mates = scan_mates(&norm_shot);
        let mates_ms = t9.elapsed().as_secs_f64() * 1000.0;

        let t10 = Instant::now();
        let _lives = scan_lives(&norm_shot);
        let _inv = if !shop.open { scan_inventory(&norm_shot) } else { vec![] };
        let lives_inv_ms = t10.elapsed().as_secs_f64() * 1000.0;

        let t11 = Instant::now();
        let plus = if scan_skill_plus {
            pregame::scan_hud_plus_buttons(full_shot, &place)
        } else {
            Vec::new()
        };
        let plus_ms = t11.elapsed().as_secs_f64() * 1000.0;

        let total_ms = t_all.elapsed().as_secs_f64() * 1000.0;
        Ok(format!(
            "total={total_ms:.1}ms | sign={sign_ms:.2}ms | 4k->1920={norm_ms:.1}ms ({}x{}) | det={det_ms:.1}ms | rec={rec_ms:.1}ms ({box_cnt} boxes) | stage={stage_ms:.1}ms | hero={hero_ms:.1}ms | shop_icons={icons_ms:.1}ms | pins={pins_ms:.2}ms | read={read_ms:.2}ms | craft={craft_ms:.2}ms | souv={souv_ms:.1}ms | mates={mates_ms:.1}ms | lives+inv={lives_inv_ms:.2}ms | plus={plus_ms:.2}ms ({} btns)",
            norm_shot.w, norm_shot.h, plus.len()
        ))
    }

    /// Pure-GSI skill-up recommendation (`advise::skills` + `skills.json`).
    pub fn recommend_skill_up(
        &self,
        game: &MomGame,
        owned_souvenirs: &[String],
    ) -> Option<SkillUpHint> {
        recommend_skill_up_gsi(self.data, game, owned_souvenirs)
    }

    /// Build a Fulcrum `OverlayScene` from a `MomFrameAnalysis` + active `RecommendationBoard`.
    ///
    /// Strictly enforces spec §2 & §3 invariants:
    /// - ZERO `1-2-3` purchase order numbers;
    /// - `unread == 0` NEVER triggers `occluded_hint`;
    /// - Partial `unread > 0` STILL highlights every clearly readable column (only suppresses reroll halo!);
    /// - Uses exact OCR/place-measured card rectangles (zero fixed `row_step`!).
    pub fn build_overlay_scene(
        &self,
        analysis: &MomFrameAnalysis,
        db: &MidwayDb,
        board: &RecommendationBoard,
        bag: &[String],
        gold: i32,
        gsi_gold_authoritative: bool,
        unread_elapsed_ms: u64,
        skill_hint: Option<SkillUpHint>,
    ) -> OverlayScene {
        build_mom_overlay_scene(
            analysis,
            db,
            board,
            bag,
            gold,
            gsi_gold_authoritative,
            unread_elapsed_ms,
            skill_hint,
        )
    }
}

/// Unified purchased/dimmed shop card detector for fixed non-scrolling right-side `shop.offers`
/// (both standalone Augment cards and LTO cards, `price > 0` only).
///
/// Unpurchased cards always render either bright-gold price/coin pixels (`r > 165.0 && g > 125.0 && b < 95.0`)
/// or bright-red unaffordable price pixels (`r > 165.0 && g < 90.0 && b < 90.0`), typically `0.4%..4.2%`.
/// Purchased cards are darkened by the game (~0.4x), extinguishing both bright-gold and bright-red
/// pixels to `0.00%`.
fn is_shop_card_purchased_dimmed(
    full_shot: &Shot,
    place: &Place,
    sx0: f64,
    sy0: f64,
    sx1: f64,
    sy1: f64,
    is_lto: bool,
) -> bool {
    if full_shot.w < 320 || full_shot.h < 180 {
        return false;
    }
    let (nx0, ny0) = place.shop_norm_to_screen(sx0, sy0);
    let (nx1, ny1) = place.shop_norm_to_screen(sx1, sy1);
    let x0 = (nx0 * full_shot.w as f32).max(0.0) as i32;
    let x1 = (nx1 * full_shot.w as f32).min(full_shot.w as f32) as i32;
    let y0 = (ny0 * full_shot.h as f32).max(0.0) as i32;
    let y1 = (ny1 * full_shot.h as f32).min(full_shot.h as f32) as i32;
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    let (mut sum_l, mut max_l, mut cnt) = (0.0f64, 0.0f64, 0u64);
    let (mut warm_gold, mut warm_red) = (0u64, 0u64);
    let step = ((full_shot.h / 540).max(1)) as usize;
    for yy in (y0..y1).step_by(step) {
        for xx in (x0..x1).step_by(step) {
            let (r, g, b) = full_shot.px(xx, yy);
            let lum = 0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64;
            sum_l += lum;
            if lum > max_l {
                max_l = lum;
            }
            if r > 165.0 && g > 125.0 && b < 95.0 {
                warm_gold += 1;
            } else if r > 165.0 && g < 90.0 && b < 90.0 {
                warm_red += 1;
            }
            cnt += 1;
        }
    }
    if cnt == 0 {
        return false;
    }
    let mean_lum = sum_l / cnt as f64;
    let gold_pct = warm_gold as f64 / cnt as f64;
    let red_pct = warm_red as f64 / cnt as f64;
    let no_bright_price = gold_pct < 0.0008 && red_pct < 0.0015;
    if is_lto {
        (no_bright_price && mean_lum < 48.0) || mean_lum < 26.0 || max_l < 145.0
    } else {
        no_bright_price && mean_lum < 55.0
    }
}

fn bare_skill_name(s: &str) -> &str {
    s.trim_end_matches("_dc")
}

fn is_sub_or_innate_skill(name: &str) -> bool {
    name.contains("_return")
        || name.contains("_cancel")
        || name.contains("generic_hidden")
        || name.contains("innate")
        || name.contains("empty")
        || name.contains("stop_")
        || name.contains("release")
        || name.contains("end_")
}

/// Pure-GSI skill-up recommendation (`advise::skills` + `skills.json`), usable without loading OCR models.
///
/// - Filters `game.skills` to the hero's genuine 4 core skills (3 basic + 1 ultimate) using
///   `data.skills[&hero]["o"]` + `s.ult` so innate/sub-abilities (e.g. `kunkka_return`) never inflate `spent`.
/// - Aligns `early_ult` with `mom/engine.rs:343` (`Some(3)` / `Some(4)` / `None`).
/// - When `free > 0`, returns `Some(SkillUpHint)` with `ready_now = true` ("立即加").
/// - When `free == 0`, returns `None` (no next-level preview pill).
pub fn recommend_skill_up_gsi(
    data: &MomData,
    game: &MomGame,
    owned_souvenirs: &[String],
) -> Option<SkillUpHint> {
    recommend_skill_up_gsi_for_arch(data, game, owned_souvenirs, None)
}

/// Select the hero's genuine 4 core skills (`[Q, W, E, R]` in HUD order) from GSI `game.skills`.
///
/// First-principles cross-31-hero rules:
/// - Pass 1 matches any skill in `order_set` (`skills.json` ∪ `arch_skill_order`), even when
///   `level == 0 && !s.active` (custom-mode Midway may report `ability_active: false` on unlearned skills).
/// - Pass 2 fills any remaining basic slots strictly with `!s.passive && s.active` active abilities,
///   preventing 7.36+ passive innates (e.g. `kunkka_admirals_rum`, `oracle_prognosticate`,
///   `lina_combustion`, `sniper_keen_scope`, which start at `level == 1` without `"innate"` in name)
///   from polluting `base` and inflating `spent`.
/// - Pass 3 allows unlearned (`level == 0`) or multi-rank (`level >= 2`) passive basic skills if still < 3.
fn select_core_hero_skills<'a>(
    data: &MomData,
    game: &'a MomGame,
    arch_skill_order: Option<&[String]>,
) -> Option<(
    Vec<&'a crate::core::midway::mom::game::Skill>,
    &'a crate::core::midway::mom::game::Skill,
    Vec<String>,
)> {
    if game.hero.is_empty() || game.level <= 0 || game.skills.is_empty() {
        return None;
    }

    let mut order_set: HashSet<String> = data.skills[&game.hero]["o"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(|s| bare_skill_name(s).to_string()))
        .collect();
    if let Some(ord) = arch_skill_order {
        for s in ord {
            order_set.insert(bare_skill_name(s).to_string());
        }
    }

    // 1. Select the hero's genuine ultimate (prefer `order_set`, then active non-sub ult).
    let ult_skill = game
        .skills
        .iter()
        .find(|s| s.ult && order_set.contains(bare_skill_name(&s.name)))
        .or_else(|| {
            game.skills
                .iter()
                .find(|s| s.ult && s.active && !is_sub_or_innate_skill(&s.name))
        })
        .or_else(|| game.skills.iter().find(|s| s.ult))?;

    // 2. Select up to 3 genuine basic skills (preferring `order_set`, strictly excluding 7.36+ passive innates).
    let mut basic_skills: Vec<&crate::core::midway::mom::game::Skill> = Vec::new();
    for s in &game.skills {
        if !s.ult
            && order_set.contains(bare_skill_name(&s.name))
            && !basic_skills.iter().any(|b| b.name == s.name)
        {
            basic_skills.push(s);
            if basic_skills.len() == 3 {
                break;
            }
        }
    }
    if basic_skills.len() < 3 {
        for s in &game.skills {
            if !s.ult
                && !is_sub_or_innate_skill(&s.name)
                && !s.passive
                && s.active
                && !basic_skills.iter().any(|b| b.name == s.name)
            {
                basic_skills.push(s);
                if basic_skills.len() == 3 {
                    break;
                }
            }
        }
    }
    if basic_skills.len() < 3 {
        // Allow genuine passive basic skills (unlearned level 0 or upgraded level >= 2) while
        // still rejecting 1-rank 7.36+ passive innates (`passive && level == 1`).
        for s in &game.skills {
            if !s.ult
                && !is_sub_or_innate_skill(&s.name)
                && s.active
                && (!s.passive || s.level == 0 || s.level >= 2)
                && !basic_skills.iter().any(|b| b.name == s.name)
            {
                basic_skills.push(s);
                if basic_skills.len() == 3 {
                    break;
                }
            }
        }
    }
    if basic_skills.len() < 3 {
        // Custom-mode Midway may report `ability_active: false` on unlearned (`level == 0`)
        // core basic skills not listed in `order_set` (e.g. `kunkka_x_marks_the_spot`).
        for s in &game.skills {
            if !s.ult
                && !is_sub_or_innate_skill(&s.name)
                && !s.passive
                && s.level == 0
                && !basic_skills.iter().any(|b| b.name == s.name)
            {
                basic_skills.push(s);
                if basic_skills.len() == 3 {
                    break;
                }
            }
        }
    }
    if basic_skills.len() < 3 {
        for s in &game.skills {
            if !s.ult
                && !is_sub_or_innate_skill(&s.name)
                && (!s.passive || s.level == 0 || s.level >= 2)
                && !basic_skills.iter().any(|b| b.name == s.name)
            {
                basic_skills.push(s);
                if basic_skills.len() == 3 {
                    break;
                }
            }
        }
    }
    // Preserve original Dota HUD Q/W/E slot order among the selected basic skills.
    basic_skills.sort_by_key(|b| {
        game.skills
            .iter()
            .position(|s| s.name == b.name)
            .unwrap_or(99)
    });

    let mut base: Vec<String> = basic_skills.iter().map(|s| s.name.clone()).collect();
    if !base.contains(&ult_skill.name) {
        base.push(ult_skill.name.clone());
    }
    // Reject placeholder / unpicked heroes that do not have 4 genuine skills in GSI.
    if base.len() < 4 {
        return None;
    }
    Some((basic_skills, ult_skill, base))
}

/// Compute free/gifted skill levels `(spent + attr - level).max(0)` for the hero's 4 core skills,
/// matching original `mom/engine.rs:193` so bonus skill levels from souvenirs/visitors never
/// cause `free` to undercount to `0`.
pub fn compute_skill_gift(
    data: &MomData,
    game: &MomGame,
    arch_skill_order: Option<&[String]>,
) -> i32 {
    let Some((_, _, base)) = select_core_hero_skills(data, game, arch_skill_order) else {
        return 0;
    };
    let spent: i32 = game
        .skills
        .iter()
        .filter(|s| base.contains(&s.name))
        .map(|s| s.level)
        .sum();
    (spent + game.attr - game.level).max(0)
}

/// Archetype-aware pure-GSI skill-up recommendation prioritizing Diff-5 `arch_skill_order`
/// for the active `(Hero x Archetype)` before falling back to `data.skills[hero]["o"]`.
pub fn recommend_skill_up_gsi_for_arch(
    data: &MomData,
    game: &MomGame,
    owned_souvenirs: &[String],
    arch_skill_order: Option<&[String]>,
) -> Option<SkillUpHint> {
    recommend_skill_up_gsi_for_arch_with_gift(data, game, owned_souvenirs, arch_skill_order, 0)
}

/// Archetype-aware pure-GSI skill-up recommendation with tracked per-match `gift` skill levels.
pub fn recommend_skill_up_gsi_for_arch_with_gift(
    data: &MomData,
    game: &MomGame,
    owned_souvenirs: &[String],
    arch_skill_order: Option<&[String]>,
    gift: i32,
) -> Option<SkillUpHint> {
    let (basic_skills, ult_skill, base) = select_core_hero_skills(data, game, arch_skill_order)?;

    let early_ult = owned_souvenirs
        .iter()
        .filter_map(|s| data.souvs.get(s))
        .filter(|v| v.desc.contains("can be learned at level 1") && v.core.contains(&game.hero))
        .map(|v| if v.desc.contains("+1 max level") { 4 } else { 3 })
        .max();

    let sk = advise::skills_with_order(data, game, &base, gift.max(0), early_ult, arch_skill_order);
    if sk.free <= 0 {
        return None;
    }
    let next_name = sk.next?;
    build_skill_up_hint(data, game, &basic_skills, ult_skill, &base, next_name)
}

/// Live-HUD ground-truth fallback: when real bright-gold `+` buttons are detected on the bottom
/// HUD while GSI derived `free == 0` (e.g., unrecorded free skill point or Invoker Lv1 innate
/// Invoke), recompute with `free = 1` and STRICTLY verify that the recommended skill's slot
/// aligns to an actual visible `+` button (never recommending a maxed skill or locked ultimate).
#[allow(clippy::too_many_arguments)]
pub fn recommend_skill_up_gsi_for_arch_with_live_plus(
    data: &MomData,
    game: &MomGame,
    owned_souvenirs: &[String],
    arch_skill_order: Option<&[String]>,
    gift: i32,
    plus_buttons: &[NormRect],
    frame_w: i32,
    frame_h: i32,
) -> Option<SkillUpHint> {
    if plus_buttons.is_empty() {
        return recommend_skill_up_gsi_for_arch_with_gift(
            data,
            game,
            owned_souvenirs,
            arch_skill_order,
            gift,
        );
    }
    let (basic_skills, ult_skill, base) = select_core_hero_skills(data, game, arch_skill_order)?;
    let place = Place::of(PixelRect::new(0, 0, frame_w.max(640), frame_h.max(360)));

    // First try standard GSI calculation; if it produces a hint whose slot has a real `+`, use it.
    if let Some(h) = recommend_skill_up_gsi_for_arch_with_gift(
        data,
        game,
        owned_souvenirs,
        arch_skill_order,
        gift,
    ) {
        if pregame::resolve_hud_skill_rects(
            &place,
            h.slot_index,
            h.total_slots,
            h.key_label == "R",
            plus_buttons,
        )
        .is_some()
        {
            return Some(h);
        }
    }

    // Ground-truth fallback: live gold `+` buttons are visibly present on the HUD, so force
    // `ability_points = Some(1)` and pick the highest-priority learnable skill whose slot
    // strictly matches a real detected `+` button.
    let mut forced_game = game.clone();
    forced_game.ability_points = Some(1);
    let early_ult = owned_souvenirs
        .iter()
        .filter_map(|s| data.souvs.get(s))
        .filter(|v| v.desc.contains("can be learned at level 1") && v.core.contains(&game.hero))
        .map(|v| if v.desc.contains("+1 max level") { 4 } else { 3 })
        .max();
    let sk = advise::skills_with_order(
        data,
        &forced_game,
        &base,
        gift.max(0),
        early_ult,
        arch_skill_order,
    );
    if let Some(next_name) = sk.next {
        if let Some(h) = build_skill_up_hint(data, game, &basic_skills, ult_skill, &base, next_name)
        {
            if pregame::resolve_hud_skill_rects(
                &place,
                h.slot_index,
                h.total_slots,
                h.key_label == "R",
                plus_buttons,
            )
            .is_some()
            {
                return Some(h);
            }
        }
    }

    // If top-ranked skill lacked a `+` button on screen (e.g. stale rank), pick the first
    // learnable skill from the planned sequence or base whose slot matches a visible `+`.
    let learnable_now = |s: &crate::core::midway::mom::game::Skill| -> bool {
        if s.ult {
            let reqs: &[i32] = match early_ult {
                Some(m) => &[1, 6, 12, 18][..m.clamp(1, 4) as usize],
                None => &[6, 12, 18],
            };
            (s.level as usize) < reqs.len() && game.level >= reqs[s.level as usize]
        } else {
            s.level < 4 && game.level > 2 * s.level
        }
    };
    let mut candidates: Vec<String> = sk
        .plan
        .into_iter()
        .map(|(_, name)| name)
        .filter(|n| !n.is_empty())
        .collect();
    for b in &base {
        if !candidates.contains(b) {
            candidates.push(b.clone());
        }
    }
    for cand in candidates {
        let Some(sk_obj) = game.skills.iter().find(|s| s.name == cand) else {
            continue;
        };
        if !learnable_now(sk_obj) {
            continue;
        }
        if let Some(h) = build_skill_up_hint(data, game, &basic_skills, ult_skill, &base, cand) {
            if pregame::resolve_hud_skill_rects(
                &place,
                h.slot_index,
                h.total_slots,
                h.key_label == "R",
                plus_buttons,
            )
            .is_some()
            {
                return Some(h);
            }
        }
    }
    None
}

fn build_skill_up_hint(
    data: &MomData,
    game: &MomGame,
    basic_skills: &[&crate::core::midway::mom::game::Skill],
    ult_skill: &crate::core::midway::mom::game::Skill,
    base: &[String],
    next_name: String,
) -> Option<SkillUpHint> {
    let ready_now = true;
    let next_level = game.level;

    // Count genuine visible bottom-HUD skill slots:
    // the 4 core slots (`base`) plus any genuinely active/unlocked extra skills that occupy
    // a 5th/6th HUD slot (strictly excluding passive innate orbs like `windrunner_easy_breezy`
    // and unlearned/hidden Shard/Scepter slots with `level == 0` or `!active`).
    let extra_visible_slots = game
        .skills
        .iter()
        .filter(|s| {
            !base.contains(&s.name)
                && !is_sub_or_innate_skill(&s.name)
                && !s.passive
                && s.active
                && s.level > 0
        })
        .count();
    let visible_slots = (base.len() + extra_visible_slots).clamp(4, 6) as u8;

    let (key_label, slot_index) = if ult_skill.name == next_name {
        ("R", visible_slots.saturating_sub(1))
    } else {
        match basic_skills.iter().position(|s| s.name == next_name) {
            Some(0) => ("Q", 0),
            Some(1) => ("W", 1),
            Some(2) => ("E", 2),
            _ => ("R", visible_slots.saturating_sub(1)),
        }
    };

    let ability_zh = data.name(&next_name);
    let ability_zh = if ability_zh.is_empty() || ability_zh == next_name {
        next_name.clone()
    } else {
        ability_zh
    };
    Some(SkillUpHint {
        key_label: key_label.to_string(),
        ability_id: next_name,
        ability_zh,
        ready_now,
        next_level,
        slot_index,
        total_slots: visible_slots,
    })
}

/// Pure free-function builder for `OverlayScene` from `MomFrameAnalysis` + `RecommendationBoard`.
#[allow(clippy::too_many_arguments)]
pub fn build_mom_overlay_scene(
    analysis: &MomFrameAnalysis,
    db: &MidwayDb,
    board: &RecommendationBoard,
    bag: &[String],
    gold: i32,
    gsi_gold_authoritative: bool,
    unread_elapsed_ms: u64,
    skill_hint: Option<SkillUpHint>,
) -> OverlayScene {
    build_mom_overlay_scene_full(
        analysis,
        db,
        board,
        bag,
        gold,
        gsi_gold_authoritative,
        unread_elapsed_ms,
        skill_hint,
        analysis.round.map(|(r, _)| r).unwrap_or(1),
        6,
        &[],
        analysis.lives,
    )
}

/// Exact 16:9 horizontal centers of the 3-column (narrow) and 4-column (wide) shop layouts
/// from `midway-of-madness-cn/src/core/src/engine.rs`.
const SHOP_COLS_THREE: [f64; 3] = [0.2628, 0.4203, 0.5773];
const SHOP_COLS_FOUR: [f64; 4] = [0.1844, 0.3417, 0.4990, 0.6563];
const SHOP_RIGHT_CX_NARROW: f64 = 0.737;
const SHOP_RIGHT_CX_WIDE: f64 = 0.8155;

#[inline]
fn snap_shop_column_x(x: f64) -> Option<f64> {
    SHOP_COLS_THREE
        .into_iter()
        .chain(SHOP_COLS_FOUR)
        .find(|m| (m - x).abs() < 0.03)
}

#[inline]
fn shop_is_wide(shop: &ShopRead) -> bool {
    shop.cols
        .iter()
        .any(|c| snap_shop_column_x(c.x).is_some_and(|m| SHOP_COLS_FOUR.contains(&m)))
        || shop.offers.iter().any(|o| o.x > 0.78)
}

#[inline]
fn norm_rect_from_center(cx: f64, cy: f64, w: f64, h: f64) -> NormRect {
    let wf = w as f32;
    let hf = h as f32;
    NormRect {
        x: ((cx - w * 0.5) as f32).clamp(0.0, 1.0 - wf),
        y: ((cy - h * 0.5) as f32).clamp(0.0, 1.0 - hf),
        w: wf,
        h: hf,
    }
}

/// Full-context builder for `OverlayScene` from `MomFrameAnalysis` + `RecommendationBoard`.
/// Handles final-shop liquidation (`round >= 14`: 0 `SuggestPin`, `is_final_shop = true`, aggressive reroll),
/// exact 16:9 center-aligned narrow/wide geometry (`midway-of-madness-cn` parity), life-buy gating
/// (never prompts at >= 2 lives outside final shop), bottom `craft_at` craftable strip, and 4-way right-column offers.
#[allow(clippy::too_many_arguments)]
pub fn build_mom_overlay_scene_full(
    analysis: &MomFrameAnalysis,
    db: &MidwayDb,
    board: &RecommendationBoard,
    bag: &[String],
    gold: i32,
    gsi_gold_authoritative: bool,
    unread_elapsed_ms: u64,
    skill_hint: Option<SkillUpHint>,
    session_round: i32,
    _diff: i32,
    used_sockets: &[(String, i32)],
    session_lives: Option<i32>,
) -> OverlayScene {
        let shop = &analysis.shop;
        if !shop.open {
            let hero_pick_grid = analysis.hero_pick_scan.as_ref().map(|scan| {
                let mate_set: HashSet<&str> = analysis.mates.iter().map(|s| s.as_str()).collect();
                let mut avail_map = std::collections::HashMap::new();
                let mut picked_extra = 0usize;
                for (npc, rect) in &scan.available_slots {
                    if mate_set.contains(npc.as_str()) {
                        picked_extra += 1;
                    } else {
                        avail_map.insert(npc.as_str(), *rect);
                    }
                }
                let avail_vec: Vec<String> = avail_map.keys().map(|s| (*s).to_string()).collect();
                let all_recs = recommend_hero_picks(db, &analysis.mates, &avail_vec);
                let mut badges = Vec::new();
                for rec in all_recs {
                    if let Some(&rect) = avail_map.get(rec.hero_npc.as_str()) {
                        let rank = (badges.len() + 1) as u8;
                        let pct = rec.score.round() as i32;
                        let badge_zh = if pct >= 0 {
                            format!("#{rank} +{pct}%")
                        } else {
                            format!("#{rank} {pct}%")
                        };
                        badges.push(HeroPickSlotBadge {
                            rank,
                            hero_npc: rec.hero_npc,
                            hero_zh: rec.zh,
                            score_delta: rec.score,
                            badge_zh,
                            rect,
                        });
                        if badges.len() >= 5 {
                            break;
                        }
                    }
                }
                HeroPickGridOverlay {
                    badges,
                    available_count: avail_map.len(),
                    locked_count: scan.locked_count,
                    picked_count: scan.picked_count + picked_extra,
                }
            });

            let perk_tree: Option<PerkTreeOverlay> = analysis.perk_modal_scan.as_ref().map(|scan| {
                let place = Place::of(scan.frame_rect);
                pregame::solve_perk_tree(
                    &place,
                    scan.lit_per_row,
                    scan.available_points,
                    scan.total_points,
                    board.archetype,
                )
            });

            let socket_picker = analysis.socket_picker_scan.as_ref().map(|scan| {
                let place = Place::of(scan.frame_rect);
                pregame::resolve_socket_picker_overlay(
                    &place,
                    db,
                    board,
                    &board.hero_npc,
                    analysis.round.map(|(r, _)| r).unwrap_or(session_round),
                    &analysis.item_slots,
                    bag,
                    analysis.has_shard,
                    analysis.has_scepter,
                    &analysis.souvenirs,
                    used_sockets,
                    scan.slot_gears.as_ref(),
                    &scan.affix_id,
                    &scan.affix_zh,
                )
            });

            // First-principles presence gate:
            // - Never show skill-up over reward / hero pick grid / 8×8 perk tree / 3×3 socket picker.
            // - When driven by a real WGC screenshot (`has_live_frame == true`), ONLY show skill-up
            //   when live bottom-HUD gold `+` buttons are visibly present (`!hud_plus_buttons.is_empty()`),
            //   eliminating any ghost `↑ 加点` on lobby / loading / hero-pick / pre-pick screens!
            let show_skill = analysis.reward.is_none()
                && hero_pick_grid.is_none()
                && perk_tree.is_none()
                && socket_picker.is_none()
                && (!analysis.has_live_frame || !analysis.hud_plus_buttons.is_empty());
            return OverlayScene {
                shop_open: false,
                is_final_shop: false,
                no_starred_targets: false,
                stability: Some(StabilityState::Idle),
                show_scanning_dot: false,
                show_reroll_hint: false,
                reroll_rect: None,
                reroll_label_zh: String::new(),
                occluded_hint: false,
                save_gold_hint: false,
                boxes: Vec::new(),
                hero_pick_recs: Vec::new(),
                hero_pick_grid,
                perk_tree,
                reward: analysis.reward.clone(),
                socket_picker,
                skill_hint: if show_skill { skill_hint } else { None },
                hud_plus_buttons: if show_skill {
                    analysis.hud_plus_buttons.clone()
                } else {
                    Vec::new()
                },
                held_visitor_notice_zh: None,
            };
        }

        let eff_round = analysis
            .round
            .map(|(r, _)| r)
            .unwrap_or(session_round)
            .clamp(1, 15);
        let is_final_shop = eff_round >= 14;
        let eff_lives = analysis.lives.or(session_lives).unwrap_or(2).clamp(0, 4) as usize;
        let wide = shop_is_wide(shop);
        let right_cx = if wide {
            SHOP_RIGHT_CX_WIDE
        } else {
            SHOP_RIGHT_CX_NARROW
        };

        let mut shop_available: HashSet<String> = HashSet::new();
        for col in &shop.cols {
            shop_available.insert(col.id.clone());
            for part in &col.parts {
                if !part.owned {
                    shop_available.insert(part.id.clone());
                }
            }
        }
        for offer in &shop.offers {
            if offer.lto {
                shop_available.insert(offer.id.clone());
            }
        }
        for cid in shop.craft_ids.iter().flatten() {
            shop_available.insert(cid.clone());
        }
        let targets = derive_active_targets_for_shop(board, db, bag, &shop_available);
        let no_starred_targets = board_has_no_stars(board);
        let bag_set: HashSet<&str> = bag.iter().map(|s| s.as_str()).collect();
        // Authoritative Valve GSI gold ALWAYS takes precedence over OCR gold when in a live match.
        let eff_gold = if gsi_gold_authoritative {
            gold
        } else {
            shop.gold.unwrap_or(gold)
        };
        let has_shard = analysis.has_shard || bag_set.contains("item_aghanims_shard");
        let mut starred_targets: Vec<String> = Vec::new();
        for kit in &board.kits {
            for sl in &kit.slots {
                if sl.starred && !starred_targets.iter().any(|x| x == &sl.item_id) {
                    starred_targets.push(sl.item_id.clone());
                }
            }
        }
        for it in board.core.iter().chain(board.utility.iter()).chain(board.other.iter()) {
            if it.starred && !starred_targets.iter().any(|x| x == &it.item_id) {
                starred_targets.push(it.item_id.clone());
            }
        }
        let aug_ctx = AugmentCtx {
            hero_npc: &board.hero_npc,
            archetype_id: &board.archetype_id,
            round: eff_round,
            bag,
            starred_targets: &starred_targets,
            has_shard,
            has_scepter: analysis.has_scepter || bag_set.contains("item_ultimate_scepter"),
            souvenirs: &analysis.souvenirs,
            used_sockets,
            slot_filled_counts: None,
        };

        // Full-screen 16:9 normalized card geometry (1:1 aligned to original `engine.rs` & real 4K borders,
        // rendered directly via Place::shop_norm_to_screen with ZERO secondary compression).
        let col_w: f64 = 0.136;
        let right_w: f64 = 0.142;

        let mut boxes = Vec::new();
        // Fix 14: Only mandatory buys (direct-buy target finished/craftable/part, mandatory life-buy,
        // positive-EV Shard, or passive-charge synergy "必选充能") suppress the Reroll halo.
        // Optional augments, souvenir offers, late-antique Pin-Later hints, SuggestPin, and SuggestUnpin
        // NEVER suppress Reroll.
        let mut has_mandatory_buy = false;

        for col in &shop.cols {
            let cx = snap_shop_column_x(col.x).unwrap_or(col.x);
            let header_rect = norm_rect_from_center(cx, 0.197, col_w, 0.102);
            // Detect whether any unowned part in this column carries an Eldritch curse (pure `邪异`
            // or `aug.pen`). Left-column cursed slots are already bright red in-game, so keep normal
            // recipe recommendations and priority borders without adding a redundant red frame/badge.
            let col_has_unowned_cursed_part = col.parts.iter().any(|p| !p.owned && p.is_cursed());
            // Column headers use mutually exclusive branches, so at most 1 SuggestPin per column.
            // When the column header itself is an affordable top-level target or unowned intermediate
            // recipe item, buy the whole column cleanly and skip fragmenting ordinary parts below
            // (high-value augments attached to parts are still evaluated).
            let mut skip_ordinary_parts = false;
            // Top-level target names this column belongs to; parts below prefer attributing to these
            // parents so e.g. Blades of Attack in a Vladmir's column attributes to Ristul's Devotion.
            let mut col_preferred_parents: Vec<&str> = Vec::new();
            // Tracks whether this column still has an active buy/hold reason (used by Fix 10 to emit
            // `SuggestUnpin` on stale/owned pinned columns without ever unpinning active targets).
            let mut col_has_active_need = false;

            match match_shop_item_target(&targets, db, &col.id, &bag_set, &[], false) {
                Some(ShopTargetMatch::Finished { zh, is_antique }) => {
                    if let Some((z, _)) = targets.finished.get(&col.id) {
                        col_preferred_parents.push(z.as_str());
                    }
                    let is_primary =
                        targets.primary_targets.contains(&col.id) || targets.primary_zh.contains(&zh);
                    let is_almost_done = targets.almost_done_zh.contains(&zh);
                    let can_buy = eff_gold >= col.total || col.total <= 0;
                    if can_buy {
                        skip_ordinary_parts = true;
                        col_has_active_need = true;
                        if is_antique
                            && !is_final_shop
                            && db.is_early_for_late_antique(
                                &board.hero_npc,
                                &board.archetype_id,
                                &col.id,
                                eff_round,
                            )
                        {
                            // Fix 9: Late-scaling antiques (data-driven `p50 >= 10 && round + 2 < p50 && late_wr >= early_wr + 2.0`)
                            // hand the choice back to the player instead of urging an early purchase.
                            let lbl = if col.pinned == Some(true) {
                                "已锁 · 留后期"
                            } else {
                                "先锁 · 留后期"
                            };
                            boxes.push(OverlayBox {
                                rect: header_rect,
                                kind: HighlightKind::SuggestPin,
                                is_antique: true,
                                secondary: !is_primary,
                                cursed: col_has_unowned_cursed_part,
                                label_zh: lbl.to_string(),
                                sub_label_zh: Some(zh),
                            });
                        } else {
                            has_mandatory_buy = true;
                            let lbl = if is_almost_done {
                                "快合完"
                            } else if is_antique {
                                if is_primary { "主攻古董" } else { "古董目标" }
                            } else if is_primary {
                                "主攻目标"
                            } else {
                                "核心目标"
                            };
                            boxes.push(OverlayBox {
                                rect: header_rect,
                                kind: HighlightKind::TargetFinished,
                                is_antique,
                                secondary: !is_primary,
                                cursed: col_has_unowned_cursed_part,
                                label_zh: lbl.to_string(),
                                sub_label_zh: Some(zh),
                            });
                        }
                    } else if !is_final_shop {
                        col_has_active_need = true;
                        if col.pinned != Some(true) {
                            boxes.push(OverlayBox {
                                rect: header_rect,
                                kind: HighlightKind::SuggestPin,
                                is_antique,
                                secondary: !is_primary,
                                cursed: col_has_unowned_cursed_part,
                                label_zh: "锁定此列".to_string(),
                                sub_label_zh: Some(format!("{zh} · 差 {}g", col.total - eff_gold)),
                            });
                        }
                    }
                }
                Some(ShopTargetMatch::Intermediate { item_zh, parent_zh }) => {
                    if let Some(parent_names) = targets.intermediate_finished.get(&col.id) {
                        for p in parent_names {
                            col_preferred_parents.push(p.as_str());
                        }
                    }
                    let is_primary = targets.primary_zh.contains(&parent_zh);
                    let is_almost_done = targets.almost_done_zh.contains(&parent_zh);
                    let can_buy = eff_gold >= col.total || col.total <= 0;
                    let combine_tag = ShopTargetMatch::format_combine_tag(&parent_zh);
                    if can_buy {
                        has_mandatory_buy = true;
                        skip_ordinary_parts = true;
                        col_has_active_need = true;
                        let sub = if col.total > 0 {
                            format!("{item_zh} · {}g", col.total)
                        } else {
                            item_zh
                        };
                        let lbl = if is_almost_done {
                            format!("快合完 {combine_tag}")
                        } else if is_primary {
                            format!("主攻 {combine_tag}")
                        } else {
                            combine_tag
                        };
                        boxes.push(OverlayBox {
                            rect: header_rect,
                            kind: HighlightKind::TargetFinished,
                            is_antique: false,
                            secondary: !is_primary,
                            cursed: col_has_unowned_cursed_part,
                            label_zh: lbl,
                            sub_label_zh: Some(sub),
                        });
                    } else if !is_final_shop {
                        col_has_active_need = true;
                        if col.pinned != Some(true) {
                            boxes.push(OverlayBox {
                                rect: header_rect,
                                kind: HighlightKind::SuggestPin,
                                is_antique: false,
                                secondary: !is_primary,
                                cursed: col_has_unowned_cursed_part,
                                label_zh: "锁定此列".to_string(),
                                sub_label_zh: Some(format!(
                                    "{combine_tag} · 差 {}g",
                                    col.total - eff_gold
                                )),
                            });
                        }
                    }
                }
                _ => {}
            }

            for part in &col.parts {
                let part_rect = norm_rect_from_center(cx, part.y + 0.014, col_w, 0.056);

                if !skip_ordinary_parts && !part.owned {
                    if let Some(ShopTargetMatch::MissingPart { parent_zh }) =
                        match_shop_item_target(
                            &targets,
                            db,
                            &part.id,
                            &bag_set,
                            &col_preferred_parents,
                            true,
                        )
                    {
                        // Ordinary unaffordable parts NEVER trigger `SuggestPin` (aligns with `plan.rs:89-96`).
                        if eff_gold >= part.price || part.price <= 0 {
                            has_mandatory_buy = true;
                            col_has_active_need = true;
                            let is_primary = targets.primary_zh.contains(&parent_zh);
                            let is_almost_done = targets.almost_done_zh.contains(&parent_zh);
                            let combine_tag = ShopTargetMatch::format_combine_tag(&parent_zh);
                            let lbl = if is_almost_done {
                                format!("快合完 {combine_tag}")
                            } else if is_primary {
                                format!("主攻 {combine_tag}")
                            } else {
                                combine_tag
                            };
                            boxes.push(OverlayBox {
                                rect: part_rect,
                                kind: HighlightKind::TargetPart,
                                is_antique: false,
                                secondary: !is_primary,
                                cursed: part.is_cursed(),
                                label_zh: lbl,
                                sub_label_zh: None,
                            });
                        } else if !is_final_shop {
                            col_has_active_need = true;
                        }
                    }
                }

                if !part.owned && part.price > 0 {
                    if let Some(aug) = &part.aug {
                        let is_target_part = targets.missing_parts.contains_key(&part.id);
                        let eval = evaluate_augment(
                            db,
                            &aug_ctx,
                            &aug.id,
                            aug.tier.clamp(1, 4) as u8,
                            aug.pen.is_some(),
                            part.price.max(0),
                            true,
                            is_target_part,
                        );
                        if eval.is_high_value {
                            let aug_top = (part_rect.y + part_rect.h).clamp(0.0, 0.92);
                            let aug_h = if part.end > part.y + 0.03 {
                                ((part.end + 0.022) as f32 - aug_top).clamp(0.058, 0.105)
                            } else {
                                0.072
                            };
                            let aug_rect = NormRect {
                                x: part_rect.x,
                                y: aug_top.min(1.0 - aug_h),
                                w: part_rect.w,
                                h: aug_h,
                            };
                            let can_buy_part = eff_gold >= part.price;
                            if can_buy_part {
                                col_has_active_need = true;
                                let is_mandatory_charge = matches!(
                                    &eval.placement,
                                    AugmentPlacement::BestItem { why_zh, .. } if *why_zh == "必选充能"
                                );
                                if is_mandatory_charge {
                                    has_mandatory_buy = true;
                                }
                                let label = match &eval.placement {
                                    AugmentPlacement::BestItem { item_zh, why_zh, .. } => {
                                        if *why_zh == "必选充能" {
                                            format!("必选充能→{item_zh}")
                                        } else {
                                            format!("装入 {item_zh}")
                                        }
                                    }
                                    AugmentPlacement::ReserveForStarred { item_zh, .. } => {
                                        format!("留给 {item_zh}")
                                    }
                                    _ => format!("高价值强化 +{:.1}%", eval.points),
                                };
                                boxes.push(OverlayBox {
                                    rect: aug_rect,
                                    kind: HighlightKind::HighValueAugment,
                                    is_antique: false,
                                    secondary: false,
                                    cursed: false,
                                    label_zh: label,
                                    sub_label_zh: Some(eval.affix_zh),
                                });
                            }
                            // Ordinary shop parts (even carrying an augment) NEVER trigger `SuggestPin`
                            // (matches original `plan.rs` & owner rule: never pin ordinary small parts).
                        }
                    }
                }
            }

            // Fix 10: Already-pinned column with no remaining buy/hold target -> suggest unpinning
            // so the player doesn't waste a shop refresh slot.
            if col.pinned == Some(true) && !col_has_active_need {
                boxes.push(OverlayBox {
                    rect: header_rect,
                    kind: HighlightKind::SuggestUnpin,
                    is_antique: false,
                    secondary: false,
                    cursed: false,
                    label_zh: "建议解锁".to_string(),
                    sub_label_zh: if bag_set.contains(col.id.as_str()) {
                        Some("已拥有".to_string())
                    } else {
                        None
                    },
                });
            }
        }

        // Bottom "Craftable from inventory" strip (`shop.craft` + `shop.craft_at` + `shop.craft_ids`),
        // 1:1 aligned to original `engine.rs:329` `(cx, cy, 0.086, 0.050)`.
        // Trusts `scan_craft_icons` visual icon recognition directly (Dota 2 only places an item here
        // when all ingredients are complete, so stale/delayed GSI bag snapshots never veto a visually
        // recognized craft icon, and unrecognized `None` slots are skipped cleanly without price guessing).
        if !shop.craft.is_empty() && !shop.craft_at.is_empty() {
            let mut matched_craft_ids: HashSet<&str> = HashSet::new();
            let candidate_ids: Vec<&str> = targets
                .finished
                .keys()
                .chain(targets.intermediate_finished.keys())
                .map(|s| s.as_str())
                .collect();

            for (idx, &craft_price) in shop.craft.iter().enumerate() {
                let Some(&(cx, cy)) = shop.craft_at.get(idx) else {
                    break;
                };
                if craft_price > eff_gold {
                    continue;
                }
                let Some(icon_id) = shop.craft_ids.get(idx).and_then(|o| o.as_deref()) else {
                    continue;
                };
                if matched_craft_ids.contains(icon_id)
                    || !candidate_ids.iter().any(|&c| c == icon_id)
                {
                    continue;
                }
                let Some(m) = match_shop_item_target(&targets, db, icon_id, &bag_set, &[], false)
                else {
                    continue;
                };
                matched_craft_ids.insert(icon_id);
                has_mandatory_buy = true;
                match m {
                    ShopTargetMatch::Finished { zh, is_antique } => {
                        let is_primary = targets.primary_targets.contains(icon_id)
                            || targets.primary_zh.contains(&zh);
                        boxes.push(OverlayBox {
                            rect: norm_rect_from_center(cx, cy, 0.086, 0.050),
                            kind: HighlightKind::TargetFinished,
                            is_antique,
                            secondary: !is_primary,
                            cursed: false,
                            label_zh: "可合成".to_string(),
                            sub_label_zh: Some(format!("{zh} · {craft_price}g")),
                        });
                    }
                    ShopTargetMatch::Intermediate { item_zh, parent_zh } => {
                        let is_primary = targets.primary_zh.contains(&parent_zh);
                        boxes.push(OverlayBox {
                            rect: norm_rect_from_center(cx, cy, 0.086, 0.050),
                            kind: HighlightKind::TargetFinished,
                            is_antique: false,
                            secondary: !is_primary,
                            cursed: false,
                            label_zh: "可合成".to_string(),
                            sub_label_zh: Some(format!(
                                "{item_zh} {} · {craft_price}g",
                                ShopTargetMatch::format_combine_tag(&parent_zh)
                            )),
                        });
                    }
                    ShopTargetMatch::MissingPart { .. } => {}
                }
            }
        }

        // Right-side offers (snapped to exact narrow/wide right column center) & Aghanim's Shard column
        let mut any_aug_offer_needed = false;
        let mut first_aug_offer_rect: Option<NormRect> = None;
        for offer in &shop.offers {
            let is_shard = offer.id == "item_aghanims_shard";
            let souv_opt = db.souvenir(&offer.id);
            let rect = if is_shard && !offer.lto {
                let shard_cx = snap_shop_column_x(offer.x).unwrap_or(offer.x);
                norm_rect_from_center(shard_cx, offer.y + 0.014, col_w, 0.056)
            } else if offer.lto || souv_opt.is_some() {
                let oh = 0.093f32;
                let ow = right_w as f32;
                NormRect {
                    x: ((right_cx - right_w * 0.5) as f32).clamp(0.0, 1.0 - ow),
                    y: (offer.y as f32 - 0.032).clamp(0.0, 1.0 - oh),
                    w: ow,
                    h: oh,
                }
            } else {
                let oh = 0.124f32;
                let ow = right_w as f32;
                NormRect {
                    x: ((right_cx - right_w * 0.5) as f32).clamp(0.0, 1.0 - ow),
                    y: (offer.y as f32 - 0.012).clamp(0.0, 1.0 - oh),
                    w: ow,
                    h: oh,
                }
            };

            if is_shard {
                // Fix 13: Gate Aghanim's Shard strictly by archetype Diff-5 `lto_stats` win-rate delta
                // (never blindly push Shard on negative-EV archetypes).
                let shard_delta = db.arch_lto_delta(
                    &board.hero_npc,
                    &board.archetype_id,
                    "item_aghanims_shard",
                );
                let shard_min = if (offer.lto && offer.was > offer.price) || is_final_shop {
                    1.5
                } else {
                    2.0
                };
                if !has_shard
                    && (offer.price <= 0 || eff_gold >= offer.price)
                    && shard_delta.is_some_and(|pts| pts >= shard_min)
                {
                    let pts = shard_delta.unwrap();
                    has_mandatory_buy = true;
                    boxes.push(OverlayBox {
                        rect,
                        kind: HighlightKind::TargetFinished,
                        is_antique: false,
                        secondary: false,
                        cursed: false,
                        label_zh: if offer.lto {
                            format!("特惠魔晶 +{pts:.1}%")
                        } else {
                            format!("魔晶 +{pts:.1}%")
                        },
                        sub_label_zh: if offer.price > 0 {
                            Some(format!("{}g", offer.price))
                        } else {
                            None
                        },
                    });
                }
            } else if let Some(souv) = souv_opt {
                let pts = db
                    .arch_lto_delta(&board.hero_npc, &board.archetype_id, &offer.id)
                    .unwrap_or_else(|| {
                        db.arch_souv_win_points(&board.hero_npc, &board.archetype_id, &souv.short)
                    });
                let threshold = if is_final_shop { 0.5 } else { 1.5 };
                if pts >= threshold && (offer.price <= 0 || eff_gold >= offer.price) {
                    boxes.push(OverlayBox {
                        rect,
                        kind: HighlightKind::HighValueAugment,
                        is_antique: false,
                        secondary: false,
                        cursed: false,
                        label_zh: format!("纪念品 +{pts:.1}%"),
                        sub_label_zh: Some(souv.zh.clone()),
                    });
                }
            } else if offer.lto {
                if offer.price <= 0 || eff_gold >= offer.price {
                    let lto_delta = db.arch_lto_delta(&board.hero_npc, &board.archetype_id, &offer.id);
                    match match_shop_item_target(&targets, db, &offer.id, &bag_set, &[], true) {
                        Some(ShopTargetMatch::Finished { zh, is_antique }) => {
                            has_mandatory_buy = true;
                            let is_primary = targets.primary_targets.contains(&offer.id)
                                || targets.primary_zh.contains(&zh);
                            let lbl = match lto_delta {
                                Some(d) => format!("特惠目标 {d:+.1}%"),
                                None => "特惠目标".to_string(),
                            };
                            boxes.push(OverlayBox {
                                rect,
                                kind: HighlightKind::TargetFinished,
                                is_antique,
                                secondary: !is_primary,
                                cursed: false,
                                label_zh: lbl,
                                sub_label_zh: Some(zh),
                            });
                        }
                        Some(ShopTargetMatch::Intermediate { item_zh, parent_zh }) => {
                            has_mandatory_buy = true;
                            let is_primary = targets.primary_zh.contains(&parent_zh);
                            boxes.push(OverlayBox {
                                rect,
                                kind: HighlightKind::TargetFinished,
                                is_antique: false,
                                secondary: !is_primary,
                                cursed: false,
                                label_zh: format!(
                                    "特惠 {}",
                                    ShopTargetMatch::format_combine_tag(&parent_zh)
                                ),
                                sub_label_zh: Some(item_zh),
                            });
                        }
                        Some(ShopTargetMatch::MissingPart { parent_zh }) => {
                            has_mandatory_buy = true;
                            let is_primary = targets.primary_zh.contains(&parent_zh);
                            boxes.push(OverlayBox {
                                rect,
                                kind: HighlightKind::TargetPart,
                                is_antique: false,
                                secondary: !is_primary,
                                cursed: false,
                                label_zh: format!(
                                    "特惠 {}",
                                    ShopTargetMatch::format_combine_tag(&parent_zh)
                                ),
                                sub_label_zh: None,
                            });
                        }
                        None => {}
                    }
                }
            } else {
                first_aug_offer_rect.get_or_insert(rect);
                let eval = evaluate_augment(
                    db,
                    &aug_ctx,
                    &offer.id,
                    offer.tier.clamp(1, 4) as u8,
                    offer.pen.is_some(),
                    offer.price.max(0),
                    false,
                    false,
                );
                if eval.is_high_value && (offer.price <= 0 || eff_gold >= offer.price || !is_final_shop) {
                    any_aug_offer_needed = true;
                }
                if eval.is_high_value {
                    if offer.price <= 0 || eff_gold >= offer.price {
                        let is_mandatory_charge = matches!(
                            &eval.placement,
                            AugmentPlacement::BestItem { why_zh, .. } if *why_zh == "必选充能"
                        );
                        if is_mandatory_charge {
                            has_mandatory_buy = true;
                        }
                        let label = match &eval.placement {
                            AugmentPlacement::BestItem { item_zh, why_zh, .. } => {
                                if *why_zh == "必选充能" {
                                    format!("必选充能→{item_zh}")
                                } else {
                                    format!("装入 {item_zh}")
                                }
                            }
                            AugmentPlacement::BestComponent {
                                component_zh,
                                final_item_zh,
                                ..
                            } => format!("先装 {component_zh} (→{final_item_zh})"),
                            AugmentPlacement::ReserveForStarred { item_zh, .. } => {
                                format!("买下留给 {item_zh}")
                            }
                            _ => format!("高价值强化 +{:.1}%", eval.points),
                        };
                        boxes.push(OverlayBox {
                            rect,
                            kind: HighlightKind::HighValueAugment,
                            is_antique: false,
                            secondary: false,
                            cursed: false,
                            label_zh: label,
                            sub_label_zh: Some(eval.affix_zh),
                        });
                    } else if !is_final_shop {
                        // Tiered right-side unaffordable standalone Augment SuggestPin gate:
                        // Pin genuinely scarce / archetype-defining augments (including AnySocket
                        // hero/souvenir augments and ReserveForStarred graduation augments) while
                        // avoiding low-value T1/T2 spam:
                        // 1) Passive-charge synergy (`必选充能`), OR
                        // 2) Legendary T4 (`offer.tier >= 4`), OR
                        // 3) Clean Rare T3 (`offer.tier >= 3 && pen.is_none() && arch_pts >= 2.0`), OR
                        // 4) Clean Uncommon T2 archetype-core (`offer.tier == 2 && pen.is_none() && arch_pts >= 5.0 && pts_per_1000g >= 5.0`).
                        let is_usable = !matches!(eval.placement, AugmentPlacement::Unusable(_));
                        let is_passive_charge = matches!(
                            &eval.placement,
                            AugmentPlacement::BestItem { why_zh, .. }
                                | AugmentPlacement::BestComponent { why_zh, .. }
                                | AugmentPlacement::ReserveForStarred { why_zh, .. }
                                if *why_zh == "必选充能"
                        );
                        let arch_pts = db.arch_aug_win_points(
                            &board.hero_npc,
                            &board.archetype_id,
                            &offer.id,
                        );
                        let worthy_pin = is_usable
                            && (is_passive_charge
                                || offer.tier >= 4
                                || (offer.tier >= 3 && offer.pen.is_none() && arch_pts >= 2.0)
                                || (offer.tier == 2
                                    && offer.pen.is_none()
                                    && arch_pts >= 5.0
                                    && eval.pts_per_1000g >= 5.0));
                        if worthy_pin {
                            let already_pinned = shop.aug_pin == Some(true);
                            let gap = offer.price - eff_gold;
                            let sub = match &eval.placement {
                                AugmentPlacement::BestItem { item_zh, .. } => {
                                    format!("装入 {item_zh} · 差 {gap}g")
                                }
                                AugmentPlacement::BestComponent {
                                    component_zh,
                                    final_item_zh,
                                    ..
                                } => format!("先装 {component_zh} (→{final_item_zh}) · 差 {gap}g"),
                                AugmentPlacement::ReserveForStarred { item_zh, .. } => {
                                    if already_pinned {
                                        format!("留给 {item_zh} · 差 {gap}g")
                                    } else {
                                        format!("锁定留给 {item_zh} · 差 {gap}g")
                                    }
                                }
                                _ => format!("差 {gap}g"),
                            };
                            boxes.push(OverlayBox {
                                rect,
                                kind: HighlightKind::SuggestPin,
                                is_antique: false,
                                secondary: false,
                                cursed: false,
                                label_zh: if already_pinned {
                                    "已锁".to_string()
                                } else {
                                    "锁定".to_string()
                                },
                                sub_label_zh: Some(sub),
                            });
                        }
                    }
                }
            }
        }

        // Fix 10: Already-pinned right-side standalone augment slot with no high-value augment -> SuggestUnpin.
        if shop.aug_pin == Some(true) && !any_aug_offer_needed {
            let aug_rect = first_aug_offer_rect
                .unwrap_or_else(|| norm_rect_from_center(right_cx, 0.20, right_w, 0.124));
            boxes.push(OverlayBox {
                rect: aug_rect,
                kind: HighlightKind::SuggestUnpin,
                is_antique: false,
                secondary: false,
                cursed: false,
                label_zh: "建议解锁".to_string(),
                sub_label_zh: None,
            });
        }

        // Right-bottom Extra Life box (exact 1:1 original `engine.rs:331` narrow/wide center `(cx, 0.738, 0.142, 0.100)`).
        // Non-final rounds (`eff_round < 14`) with `>= 2` lives NEVER proactively highlight buying a life.
        if let Some(life_price) = shop.life {
            let should_buy_life = !shop.life_max
                && eff_gold >= life_price
                && (eff_lives <= 1 || (is_final_shop && eff_lives < 3));
            if should_buy_life {
                has_mandatory_buy = true;
                boxes.push(OverlayBox {
                    rect: norm_rect_from_center(right_cx, 0.738, right_w, 0.100),
                    kind: HighlightKind::TargetFinished,
                    is_antique: false,
                    secondary: false,
                    cursed: false,
                    label_zh: if eff_lives == 0 {
                        "必买命".to_string()
                    } else {
                        "买命".to_string()
                    },
                    sub_label_zh: Some(format!("{life_price}g")),
                });
            }
        }

        // Strict occlusion & reroll safety invariants:
        // - unread == 0 NEVER triggers occluded_hint
        // - unread > 0 suppresses reroll halo
        // - Final shop (R14/R15) aggressively prompts reroll whenever spare gold can roll & buy
        let occluded_hint = shop.unread > 0 && unread_elapsed_ms >= 1500;
        let reroll_rect = shop
            .reroll
            .map(|_| norm_rect_from_center(0.535, 0.824, 0.102, 0.040));
        let show_reroll_hint = crate::core::midway::shop::should_prompt_reroll(
            shop.unread == 0,
            has_mandatory_buy,
            no_starred_targets,
            is_final_shop,
            eff_round,
            eff_gold,
            shop.reroll,
        );
        let reroll_label_zh = match shop.reroll {
            Some((_, free)) if free > 0 => format!("免费刷新 ({free})"),
            Some((cost, _)) if is_final_shop => format!("清仓刷新 {cost}g"),
            Some((cost, _)) => format!("刷新商店 {cost}g"),
            None => "刷新商店".to_string(),
        };

        OverlayScene {
            shop_open: true,
            is_final_shop,
            no_starred_targets,
            stability: Some(if shop.unread == 0 {
                StabilityState::Locked
            } else {
                StabilityState::Unstable
            }),
            show_scanning_dot: shop.unread > 0,
            show_reroll_hint,
            reroll_rect,
            reroll_label_zh,
            occluded_hint,
            save_gold_hint: shop.unread == 0
                && !no_starred_targets
                && boxes.is_empty()
                && !show_reroll_hint,
            boxes,
            hero_pick_recs: Vec::new(),
            hero_pick_grid: None,
            perk_tree: None,
            reward: None,
            socket_picker: None,
            // Suppress bottom HUD Q/W/E/R skill-up highlight while shop is open so it never occludes
            // the shop's bottom gold bar or `刷新商店` button.
            skill_hint: None,
            hud_plus_buttons: Vec::new(),
            held_visitor_notice_zh: None,
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_line(s: &str, raw: &str, x: f64, y: f64) -> Line {
        Line {
            s: s.to_string(),
            raw: raw.to_string(),
            x,
            y,
            w: 0.12,
            h: 0.02,
        }
    }

    #[test]
    fn combat_detection_never_falsely_triggers_in_safe_room_shop_or_reward() {
        let backstage_screen = Screen {
            ar: 16.0 / 9.0,
            lines: vec![mk_line("UP NEXT: STAGE 1-2", "后台 · 接下来: 关卡 1-2", 0.44, 0.05)],
            pins: vec![],
            icons: vec![],
        };
        assert!(!detect_in_combat(&backstage_screen, Some((2, true)), false, false));
        assert!(!detect_in_combat(&backstage_screen, Some((2, false)), true, false));
        assert!(!detect_in_combat(&backstage_screen, Some((2, false)), false, true));

        let intro_screen = Screen {
            ar: 16.0 / 9.0,
            lines: vec![mk_line("INTRO", "介绍", 0.48, 0.05)],
            pins: vec![],
            icons: vec![],
        };
        assert!(!detect_in_combat(&intro_screen, None, false, false));

        let stand_btn_screen = Screen {
            ar: 16.0 / 9.0,
            lines: vec![mk_line("STAGE 1-3", "站到按钮上开始", 0.45, 0.06)],
            pins: vec![],
            icons: vec![],
        };
        assert!(!detect_in_combat(&stand_btn_screen, Some((3, false)), false, false));

        // Ambiguous / empty screen defaults to false
        let empty = Screen::default();
        assert!(!detect_in_combat(&empty, None, false, false));

        // Genuine active combat banner (stage active, not up_next, no safe-room cues)
        let active_combat = Screen {
            ar: 16.0 / 9.0,
            lines: vec![mk_line("STAGE 2-1", "关卡 2-1", 0.46, 0.05)],
            pins: vec![],
            icons: vec![],
        };
        assert!(detect_in_combat(&active_combat, Some((6, false)), false, false));
    }

    #[test]
    fn combat_debounce_anti_jitter_preserves_override_and_exits_immediately_on_explicit_safe() {
        use crate::core::ui_nav::CombatCollapseController;

        let mut deb = CombatDebounce::default();
        let mut ctrl = CombatCollapseController::default();

        // Single ActiveCombat frame does NOT enter combat (prevents 1-frame OCR noise collapse)
        assert!(!deb.update(CombatSignal::ActiveCombat, 1000));
        ctrl.on_combat_state(deb.in_combat);
        assert!(!ctrl.is_collapsed());

        // Second consecutive ActiveCombat frame confirms combat -> auto-collapse
        assert!(deb.update(CombatSignal::ActiveCombat, 1400));
        ctrl.on_combat_state(deb.in_combat);
        assert!(ctrl.is_collapsed());

        // User manually expands during combat -> sets combat_override_expanded
        ctrl.on_manual_expand();
        assert!(!ctrl.is_collapsed());
        assert!(ctrl.combat_override_expanded);

        // 1-2 ambiguous / VFX-occluded OCR frames during combat MUST keep in_combat == true,
        // NEVER flash expanded, and NEVER clear combat_override_expanded!
        assert!(deb.update(CombatSignal::Ambiguous, 1800));
        ctrl.on_combat_state(deb.in_combat);
        assert!(!ctrl.is_collapsed());
        assert!(ctrl.combat_override_expanded);

        assert!(deb.update(CombatSignal::Ambiguous, 2200));
        ctrl.on_combat_state(deb.in_combat);
        assert!(!ctrl.is_collapsed());
        assert!(ctrl.combat_override_expanded);

        // Recovery combat banner resets ambiguous streak
        assert!(deb.update(CombatSignal::ActiveCombat, 2600));
        ctrl.on_combat_state(deb.in_combat);
        assert!(ctrl.combat_override_expanded);

        // Explicit safe signal (shop open / reward / up_next / safe-room) exits combat IMMEDIATELY (0 delay)
        assert!(!deb.update(CombatSignal::ExplicitSafe, 3000));
        ctrl.on_combat_state(deb.in_combat);
        assert!(!ctrl.is_collapsed());
        assert!(!ctrl.combat_override_expanded);

        // Re-enter combat (2 frames) and verify >= 3 consecutive Ambiguous frames exit combat
        assert!(!deb.update(CombatSignal::ActiveCombat, 4000));
        assert!(deb.update(CombatSignal::ActiveCombat, 4400));
        ctrl.on_combat_state(deb.in_combat);
        assert!(ctrl.is_collapsed());
        assert!(deb.update(CombatSignal::Ambiguous, 4800));
        assert!(deb.update(CombatSignal::Ambiguous, 5200));
        assert!(!deb.update(CombatSignal::Ambiguous, 5600)); // 3rd ambiguous frame exits
        ctrl.on_combat_state(deb.in_combat);
        assert!(!ctrl.is_collapsed()); // auto-expands cleanly

        // Also verify >= 2500ms of Ambiguous exits even in 2 slow frames
        assert!(!deb.update(CombatSignal::ActiveCombat, 7000));
        assert!(deb.update(CombatSignal::ActiveCombat, 7400));
        assert!(deb.update(CombatSignal::Ambiguous, 8000));
        assert!(!deb.update(CombatSignal::Ambiguous, 10500)); // 2500ms elapsed
    }

    #[test]
    fn shop_overlay_emits_at_most_one_suggest_pin_per_column() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::read::{Column, Part as ShopPart};
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::HashMap;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        let stars: HashSet<String> = ["item_desolator".to_string()].into_iter().collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_kunkka",
            Archetype::Physical,
            &[],
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );

        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(947),
                cols: vec![Column {
                    id: "item_desolator".to_string(),
                    total: 3500,
                    x: 0.56,
                    pinned: Some(false),
                    parts: vec![
                        ShopPart {
                            id: "item_mithril_hammer".to_string(),
                            price: 1600,
                            owned: false,
                            y: 0.30,
                            end: 0.36,
                            aug: None,
                            eldritch: None,
                            seen: true,
                        },
                        ShopPart {
                            id: "item_mithril_hammer".to_string(),
                            price: 1600,
                            owned: false,
                            y: 0.42,
                            end: 0.48,
                            aug: None,
                            eldritch: None,
                            seen: true,
                        },
                    ],
                    ..Default::default()
                }],
                offers: vec![],
                reroll: Some((100, 0)),
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: None,
            teammate_inv: vec![],
            round: Some((2, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let scene = build_mom_overlay_scene(&analysis, &db, &board, &[], 947, true, 0, None);
        let pin_count = scene
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::SuggestPin)
            .count();
        assert_eq!(pin_count, 1, "column must emit at most 1 SuggestPin box");
    }

    #[test]
    fn midway_capture_ctx_forwards_all_live_fields_to_mom_ctx() {
        let cap = MidwayCaptureCtx {
            hero: "npc_dota_hero_kunkka".to_string(),
            diff: 4,
            round: 7,
            gold: 893,
            gsi_gold_active: true,
            factor: 1.04,
            bag: vec!["item_power_treads".to_string()],
            item_slots: Default::default(),
            bag_updated_at: std::time::Instant::now(),
            scepter: true,
            shard: true,
            souvs: vec!["item_dark_carnival_relic_clasureme_cloak".to_string()],
            augs: vec![OwnAug {
                id: "affix_test".to_string(),
                tier: 2,
                on: Some("item_power_treads".to_string()),
            }],
            team: vec!["npc_dota_hero_sniper".to_string()],
            mate_items: vec!["item_vladmir".to_string()],
            lives: Some(1),
            ability_points: 0,
        };
        let ctx = cap.to_mom_ctx();
        assert_eq!(ctx.hero, "npc_dota_hero_kunkka");
        assert_eq!(ctx.diff, 4);
        assert_eq!(ctx.round, 7);
        assert_eq!(ctx.gold, 893);
        assert!((ctx.factor - 1.04).abs() < 1e-6);
        assert_eq!(ctx.bag, vec!["item_power_treads"]);
        assert!(ctx.scepter);
        assert!(ctx.shard);
        assert_eq!(ctx.souvs, vec!["item_dark_carnival_relic_clasureme_cloak"]);
        assert_eq!(ctx.augs.len(), 1);
        assert_eq!(ctx.team, vec!["npc_dota_hero_sniper"]);
        assert_eq!(ctx.mate_items, vec!["item_vladmir"]);
        assert_eq!(ctx.cap, 9);
    }

    #[test]
    fn rubick_visitor_respects_live_gold_893_vs_100() {
        let data = embedded_mom_data_zh();
        let screen = Screen {
            ar: 16.0 / 9.0,
            lines: vec![
                mk_line("PURCHASE THE TOME", "购买书", 0.30, 0.41),
                mk_line("500", "500", 0.30, 0.56),
                mk_line("PURCHASE THE SCROLL", "购买卷轴", 0.48, 0.41),
                mk_line("250", "250", 0.48, 0.56),
                mk_line("LEAVE", "离开", 0.66, 0.41),
            ],
            pins: vec![],
            icons: vec![],
        };

        // With 893 gold: player can afford both 500g Tome and 250g Scroll -> ZERO "金钱不足"!
        let ctx_893 = MidwayCaptureCtx {
            hero: "npc_dota_hero_kunkka".to_string(),
            diff: 1,
            round: 2,
            gold: 893,
            ..MidwayCaptureCtx::default()
        }
        .to_mom_ctx();
        let r_893 = advise::reward(data, &screen, &ctx_893).expect("Rubick reward recognized");
        assert_eq!(r_893.npc, "Rubick");
        assert_eq!(r_893.opts.len(), 3);
        for opt in &r_893.opts {
            assert!(
                !opt.why.contains("金钱不足") && !opt.why.contains("can't pay"),
                "893g must NOT report insufficient gold on {:?}: why={}",
                opt.id,
                opt.why
            );
        }

        // With 300 gold: can afford 250g Scroll, cannot afford 500g Tome -> Leave must NOT say "金钱不足"
        let ctx_300 = MidwayCaptureCtx {
            hero: "npc_dota_hero_kunkka".to_string(),
            diff: 1,
            round: 2,
            gold: 300,
            ..MidwayCaptureCtx::default()
        }
        .to_mom_ctx();
        let r_300 = advise::reward(data, &screen, &ctx_300).expect("Rubick reward recognized");
        let leave_300 = r_300.opts.iter().find(|o| o.id == "leave").unwrap();
        assert!(!leave_300.why.contains("金钱不足"));

        // With 100 gold: neither 500g nor 250g is affordable -> both paid options report "金钱不足"
        let ctx_100 = MidwayCaptureCtx {
            hero: "npc_dota_hero_kunkka".to_string(),
            diff: 1,
            round: 2,
            gold: 100,
            ..MidwayCaptureCtx::default()
        }
        .to_mom_ctx();
        let r_100 = advise::reward(data, &screen, &ctx_100).expect("Rubick reward recognized");
        let paid_cant_pay = r_100
            .opts
            .iter()
            .filter(|o| o.id != "leave" && o.why.contains("金钱不足"))
            .count();
        assert_eq!(paid_cant_pay, 2, "100g must mark both 500g and 250g as 金钱不足");
    }

    #[test]
    fn bug5_gsi_gold_authoritative_overrides_truncated_ocr_and_highlights_affordable_parts() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::read::{Column, Part as ShopPart};
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::HashMap;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        let stars: HashSet<String> = ["item_echo_sabre".to_string()].into_iter().collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_kunkka",
            Archetype::Physical,
            &["item_void_stone".to_string()],
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        // Simulate OCR misreading 1,197 as 197 while GSI authoritatively reports 1197.
        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(197),
                cols: vec![Column {
                    id: "item_echo_sabre".to_string(),
                    total: 1800,
                    x: 0.267,
                    pinned: Some(false),
                    parts: vec![
                        ShopPart {
                            id: "item_ogre_axe".to_string(),
                            price: 1000,
                            owned: false,
                            y: 0.278,
                            end: 0.34,
                            aug: None,
                            eldritch: None,
                            seen: true,
                        },
                        ShopPart {
                            id: "item_broadsword".to_string(),
                            price: 800,
                            owned: false,
                            y: 0.433,
                            end: 0.49,
                            aug: None,
                            eldritch: None,
                            seen: true,
                        },
                        ShopPart {
                            id: "item_void_stone".to_string(),
                            price: 0,
                            owned: true,
                            y: 0.503,
                            end: 0.56,
                            aug: None,
                            eldritch: None,
                            seen: true,
                        },
                    ],
                    ..Default::default()
                }],
                offers: vec![],
                reroll: Some((50, 0)),
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: None,
            teammate_inv: vec![],
            round: Some((1, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let hint = Some(SkillUpHint {
            key_label: "W".into(),
            ability_id: "kunkka_tidebringer".into(),
            ability_zh: "潮汐使者".into(),
            ready_now: true,
            next_level: 6,
            slot_index: 1,
            total_slots: 4,
        });
        let scene = build_mom_overlay_scene(
            &analysis,
            &db,
            &board,
            &["item_void_stone".to_string()],
            1197,
            true,
            0,
            hint.clone(),
        );
        // Header should show missing 603g (1800 - 1197), NOT 1603g (1800 - 197)!
        let header_pin = scene
            .boxes
            .iter()
            .find(|b| b.kind == HighlightKind::SuggestPin)
            .expect("echo sabre header should suggest pin");
        assert!(
            header_pin
                .sub_label_zh
                .as_deref()
                .is_some_and(|s| s.contains("603g")),
            "expected diff 603g, got {:?}",
            header_pin.sub_label_zh
        );
        // Both affordable parts (Ogre Axe 1000g & Broadsword 800g) MUST emit green TargetPart boxes!
        let part_hits = scene
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::TargetPart)
            .count();
        assert_eq!(part_hits, 2, "both affordable parts must be highlighted");
        // Skill-up hint MUST be suppressed while shop is open so it never occludes gold or `刷新商店`!
        assert_eq!(scene.skill_hint, None);
        assert!(scene.hud_plus_buttons.is_empty());
    }

    #[test]
    fn bug5_shop_ocr_recovers_truncated_leading_comma_gold_from_hud() {
        let data = embedded_mom_data_zh();
        let sc = Screen {
            ar: 16.0 / 9.0,
            lines: vec![
                mk_line("RE-ROLL SHOP 50", "刷新商店50", 0.498, 0.820),
                mk_line(",197", ",197", 0.453, 0.818),
                mk_line("1,197", "1,197", 0.951, 0.964),
            ],
            pins: vec![],
            icons: vec![],
        };
        let shop = read::read(data, &sc, "npc_dota_hero_kunkka", &[], 1.0);
        assert!(shop.open);
        assert_eq!(shop.gold, Some(1197));
    }

    #[test]
    fn bug6_kunkka_gsi_with_sub_ability_and_all_31_heroes_always_produce_skill_hint() {
        use crate::core::gsi::parse_gsi_payload;
        use crate::core::midway::mom::game::Skill;
        use crate::core::model::{HeroDb, MetaMatrix};

        let data = embedded_mom_data_zh();
        let empty_hero_db = HeroDb::from_matrix(MetaMatrix {
            schema_version: 1,
            source: "t".into(),
            updated_at: "t".into(),
            heroes: vec![],
        });

        // Real Valve Dota 2 GSI JSON for Kunkka Lv6 with extra sub-ability `kunkka_return` and innate:
        // free = 1 (ability_points: 1)
        let payload_free1 = br#"{
            "map": {
                "customgamename": "dark_carnival",
                "matchid": "999999",
                "game_state": "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS",
                "clock_time": 180
            },
            "player": { "team_name": "radiant", "gold": 1197, "name": "owner" },
            "hero": {
                "name": "npc_dota_hero_kunkka",
                "id": 23,
                "level": 6,
                "ability_points": 1,
                "attributes_level": 0,
                "alive": true
            },
            "abilities": {
                "ability0": { "name": "kunkka_torrent", "level": 2, "ultimate": false, "ability_active": true },
                "ability1": { "name": "kunkka_tidebringer", "level": 3, "ultimate": false, "ability_active": true },
                "ability2": { "name": "kunkka_x_marks_the_spot", "level": 0, "ultimate": false, "ability_active": true },
                "ability3": { "name": "kunkka_return", "level": 1, "ultimate": false, "ability_active": true },
                "ability4": { "name": "kunkka_admirals_rum", "level": 1, "ultimate": false, "ability_active": true },
                "ability5": { "name": "kunkka_ghostship", "level": 0, "ultimate": true, "ability_active": true }
            }
        }"#;
        let snap1 = parse_gsi_payload(payload_free1, &empty_hero_db).unwrap();
        let h1 = recommend_skill_up_gsi(data, &snap1.mom_game, &[])
            .expect("Kunkka Lv6 free=1 must produce skill hint");
        assert!(h1.ready_now, "free=1 must be ready_now");
        assert_eq!(h1.key_label, "R", "Lv6 Kunkka should learn Ghostship (R)");

        // Same hero with ability_points: 0 (all 6 points spent) -> must show Lv7 next-level plan, NOT None!
        let payload_free0 = br#"{
            "map": {
                "customgamename": "dark_carnival",
                "matchid": "999999",
                "game_state": "DOTA_GAMERULES_STATE_GAME_IN_PROGRESS",
                "clock_time": 185
            },
            "player": { "team_name": "radiant", "gold": 1197, "name": "owner" },
            "hero": {
                "name": "npc_dota_hero_kunkka",
                "id": 23,
                "level": 6,
                "ability_points": 0,
                "attributes_level": 0,
                "alive": true
            },
            "abilities": {
                "ability0": { "name": "kunkka_torrent", "level": 2, "ultimate": false, "ability_active": true },
                "ability1": { "name": "kunkka_tidebringer", "level": 3, "ultimate": false, "ability_active": true },
                "ability2": { "name": "kunkka_x_marks_the_spot", "level": 0, "ultimate": false, "ability_active": true },
                "ability3": { "name": "kunkka_return", "level": 1, "ultimate": false, "ability_active": true },
                "ability4": { "name": "kunkka_ghostship", "level": 1, "ultimate": true, "ability_active": true }
            }
        }"#;
        let snap0 = parse_gsi_payload(payload_free0, &empty_hero_db).unwrap();
        assert!(
            recommend_skill_up_gsi(data, &snap0.mom_game, &[]).is_none(),
            "Kunkka Lv6 free=0 must return None (no next-level preview when ability_points == 0)"
        );

        // Sweep ALL 31 Midway heroes in both free=1 (Some ready_now) and free=0 (None):
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        assert_eq!(db.raw.heroes.len(), 31);
        for hero in &db.raw.heroes {
            let order: Vec<String> = data.skills[&hero.npc]["o"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(String::from))
                .collect();
            let mut uniq: Vec<String> = Vec::new();
            for s in order {
                if !uniq.contains(&s) {
                    uniq.push(s);
                }
            }
            while uniq.len() < 4 {
                uniq.push(format!("{}_dummy_{}", hero.short, uniq.len()));
            }
            let skills_free1 = vec![
                Skill { name: uniq[0].clone(), level: 1, ult: false, passive: false, active: true },
                Skill { name: uniq[1].clone(), level: 1, ult: false, passive: false, active: true },
                Skill { name: uniq[2].clone(), level: 0, ult: false, passive: false, active: true },
                Skill { name: format!("{}_innate_extra", hero.short), level: 1, ult: false, passive: true, active: true },
                Skill { name: uniq[3].clone(), level: 0, ult: true, passive: false, active: true },
            ];
            let g_free1 = MomGame {
                event: true,
                id: "1".into(),
                state: "game_in_progress".into(),
                hero: hero.npc.clone(),
                level: 3,
                ability_points: Some(1),
                alive: true,
                skills: skills_free1.clone(),
                ..Default::default()
            };
            let rec1 = recommend_skill_up_gsi(data, &g_free1, &[])
                .unwrap_or_else(|| panic!("hero {} free=1 returned None", hero.npc));
            assert!(rec1.ready_now, "hero {} free=1 should be ready_now", hero.npc);

            let g_free0 = MomGame {
                ability_points: Some(0),
                ..g_free1
            };
            assert!(
                recommend_skill_up_gsi(data, &g_free0, &[]).is_none(),
                "hero {} free=0 must return None",
                hero.npc
            );
        }
    }

    #[test]
    fn bug9_crumpy_mandatory_pick_never_sets_skip() {
        let place = Place::of(PixelRect::new(0, 0, 1920, 1080));
        let raw = Reward {
            npc: "Crumpy".into(),
            close: false,
            opts: vec![
                crate::core::midway::mom::advise::Opt {
                    id: "a".into(),
                    name: "奥尤社麦芽生啤".into(),
                    score: -0.6,
                    why: "5,444 局数据".into(),
                    x: 0.42,
                    y: 0.38,
                    icon: String::new(),
                },
                crate::core::midway::mom::advise::Opt {
                    id: "b".into(),
                    name: "尼西埃图腾".into(),
                    score: -0.9,
                    why: "9,549 局数据".into(),
                    x: 0.58,
                    y: 0.38,
                    icon: String::new(),
                },
                crate::core::midway::mom::advise::Opt {
                    id: "augment".into(),
                    name: "纪念品强化".into(),
                    score: -1.0,
                    why: String::new(),
                    x: 0.75,
                    y: 0.38,
                    icon: String::new(),
                },
            ],
        };
        let ov = reward_to_overlay(&raw, &place);
        assert!(!ov.skip, "mandatory Crumpy pick must never set skip=true");
        assert_eq!(ov.pick_idx, Some(0), "must pick highest scoring card");
    }

    #[test]
    fn final_shop_r14_and_r15_have_zero_pin_zero_save_and_zero_suggest_pin() {
        use crate::core::midway::mom::build::{Build, Goal};
        use crate::core::midway::mom::plan::{plan, Kind};
        use crate::core::midway::mom::read::{Column, Offer, Part as ShopPart};

        let d = embedded_mom_data_zh();
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json");
        let build = Build {
            goals: vec![Goal {
                id: "item_desolator".into(),
                points: 8.5,
                need: 3500,
                share: 0.0,
                by: 14,
                new: false,
            }],
            fill: vec![],
            extra: vec![],
            alt: vec![],
            budget: 5000,
            cost: 3500,
            score: 8.5,
        };
        let shop = ShopRead {
            open: true,
            factor: 1.0,
            cols: vec![Column {
                id: "item_desolator".into(),
                total: 3500,
                shown: 3500,
                x: 0.35,
                pinned: Some(false),
                sure: true,
                parts: vec![ShopPart {
                    id: "item_mithril_hammer".into(),
                    price: 1600,
                    owned: false,
                    y: 0.30,
                    end: 0.36,
                    aug: None,
                    eldritch: None,
                    seen: true,
                }],
                ..Default::default()
            }],
            offers: vec![Offer {
                id: "item_aghanims_shard".into(),
                price: 1400,
                x: 0.78,
                y: 0.30,
                sure: true,
                ..Default::default()
            }],
            reroll: Some((100, 0)),
            life: Some(800),
            ..Default::default()
        };

        for round in [14, 15] {
            let ctx = Ctx {
                hero: "npc_dota_hero_sniper".into(),
                diff: 6,
                round,
                gold: 1200,
                factor: 1.0,
                cap: 9,
                lives: Some(1),
                ..Ctx::default()
            };
            let steps = plan(d, &ctx, &build, &shop, &[]);
            assert!(
                !steps.iter().any(|s| s.kind == Kind::Pin),
                "round {round} must emit ZERO Kind::Pin, got: {steps:?}"
            );
            assert!(
                !steps.iter().any(|s| matches!(s.kind, Kind::Save | Kind::Later)),
                "round {round} must emit ZERO Kind::Save / Kind::Later, got: {steps:?}"
            );
            assert!(
                steps.iter().any(|s| s.kind == Kind::Life),
                "round {round} with 1 life and 1200g must buy life under LAST_BAR, got: {steps:?}"
            );

            // Overlay must also emit ZERO SuggestPin and set is_final_shop = true
            let board = crate::core::midway::recommend::build_recommendation_board(
                &db,
                "npc_dota_hero_sniper",
                crate::core::midway::data::Archetype::Physical,
                &[],
                &HashSet::from(["item_desolator".to_string()]),
                &HashSet::new(),
                &std::collections::HashMap::new(),
            );
            let analysis = MomFrameAnalysis {
                shop: shop.clone(),
                raw_reward: None,
                reward: None,
                hero_pick_scan: None,
                perk_modal_scan: None,
                socket_picker_scan: None,
                item_slots: Default::default(),
                has_shard: false,
                has_scepter: false,
                has_live_frame: false,
                souvenirs: vec![],
                mates: vec![],
                lives: Some(1),
                teammate_inv: vec![],
                round: Some((round, true)),
                in_combat: false,
                combat_signal: CombatSignal::ExplicitSafe,
                hero_from_screen: None,
                screen_lines: vec![],
            hud_plus_buttons: vec![],
            };
            let scene = build_mom_overlay_scene_full(
                &analysis, &db, &board, &[], 1200, true, 0, None, round, 6, &[], Some(1),
            );
            assert!(scene.is_final_shop, "round {round} must set is_final_shop");
            assert_eq!(
                scene
                    .boxes
                    .iter()
                    .filter(|b| b.kind == HighlightKind::SuggestPin)
                    .count(),
                0,
                "round {round} overlay must emit ZERO SuggestPin"
            );
        }
    }

    #[test]
    fn zero_lives_prioritizes_buying_life_via_life_points_0() {
        use crate::core::midway::mom::build::Build;
        use crate::core::midway::mom::plan::{plan, Kind};

        let d = embedded_mom_data_zh();
        let shop = ShopRead {
            open: true,
            factor: 1.0,
            life: Some(1000),
            ..Default::default()
        };
        let build = Build::default();

        // 0 lives -> LIFE_POINTS[0] = 4.0 -> 4.0 / 1.0k = 4.0 >= GOLD_BAR (1.7) -> buys life
        let ctx_zero = Ctx {
            hero: "npc_dota_hero_sniper".into(),
            diff: 6,
            round: 8,
            gold: 1200,
            factor: 1.0,
            cap: 9,
            lives: Some(0),
            ..Ctx::default()
        };
        let steps_zero = plan(d, &ctx_zero, &build, &shop, &[]);
        assert!(
            steps_zero.iter().any(|s| s.kind == Kind::Life),
            "0 lives must buy life (LIFE_POINTS[0] = 4.0), got: {steps_zero:?}"
        );

        // 4 lives -> LIFE_POINTS[4] = 0.0 -> never buys life
        let ctx_full = Ctx {
            lives: Some(4),
            ..ctx_zero.clone()
        };
        let steps_full = plan(d, &ctx_full, &build, &shop, &[]);
        assert!(
            !steps_full.iter().any(|s| s.kind == Kind::Life),
            "4+ lives must NOT buy life (LIFE_POINTS[4] = 0.0), got: {steps_full:?}"
        );

        // 2 lives on non-final round with 800g life -> must NOT buy life!
        let shop_800 = ShopRead {
            open: true,
            factor: 1.0,
            life: Some(800),
            ..Default::default()
        };
        let ctx_two_mid = Ctx {
            lives: Some(2),
            round: 6,
            gold: 1200,
            ..ctx_zero.clone()
        };
        let steps_two_mid = plan(d, &ctx_two_mid, &build, &shop_800, &[]);
        assert!(
            !steps_two_mid.iter().any(|s| s.kind == Kind::Life),
            "2 lives in non-final round must NOT suggest buying life, got: {steps_two_mid:?}"
        );

        // 2 lives in final shop (R14) -> allowed to buy life
        let ctx_two_final = Ctx {
            lives: Some(2),
            round: 14,
            gold: 1200,
            ..ctx_zero
        };
        let steps_two_final = plan(d, &ctx_two_final, &build, &shop_800, &[]);
        assert!(
            steps_two_final.iter().any(|s| s.kind == Kind::Life),
            "2 lives in R14 final shop may buy life, got: {steps_two_final:?}"
        );
    }

    #[test]
    fn v028_life_buy_priority_and_narrow_vs_wide_geometry() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::read::Column;
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::HashMap;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_kunkka",
            Archetype::Physical,
            &[],
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
        );

        let mk_shop = |cols_x: &[f64]| MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(1200),
                life: Some(800),
                life_max: false,
                cols: cols_x
                    .iter()
                    .map(|&x| Column {
                        id: "item_power_treads".into(),
                        total: 1400,
                        x,
                        sure: true,
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            round: Some((5, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        // 1) Non-final round (R5) with 2 lives & 800g life -> ZERO life-buy box!
        let narrow = mk_shop(&[0.262, 0.420, 0.577]);
        let s_2lives_mid = build_mom_overlay_scene_full(
            &narrow, &db, &board, &[], 1200, true, 0, None, 5, 6, &[], Some(2),
        );
        assert!(
            !s_2lives_mid
                .boxes
                .iter()
                .any(|b| b.label_zh.contains("买命")),
            "2 lives in non-final round must NEVER highlight buy-life"
        );

        // 2) 1 life on narrow shop (3+1 cols) -> "买命" centered at cx=0.737, cy=0.738, w=0.142, h=0.100
        let mut narrow_1 = narrow.clone();
        narrow_1.lives = Some(1);
        let s_1life_narrow = build_mom_overlay_scene_full(
            &narrow_1, &db, &board, &[], 1200, true, 0, None, 5, 6, &[], Some(1),
        );
        let b_narrow = s_1life_narrow
            .boxes
            .iter()
            .find(|b| b.label_zh == "买命")
            .expect("1 life should emit 买命");
        assert!(((b_narrow.rect.x + b_narrow.rect.w * 0.5) - 0.737).abs() < 0.002);
        assert!(((b_narrow.rect.y + b_narrow.rect.h * 0.5) - 0.738).abs() < 0.002);
        assert!((b_narrow.rect.w - 0.142).abs() < 0.002);
        assert!((b_narrow.rect.h - 0.100).abs() < 0.002);

        // 3) 0 lives on wide shop (4+1 cols) -> "必买命" centered at cx=0.8155, cy=0.738
        let mut wide_0 = mk_shop(&[0.184, 0.342, 0.499, 0.656]);
        wide_0.lives = Some(0);
        let s_0life_wide = build_mom_overlay_scene_full(
            &wide_0, &db, &board, &[], 1200, true, 0, None, 5, 6, &[], Some(0),
        );
        let b_wide = s_0life_wide
            .boxes
            .iter()
            .find(|b| b.label_zh == "必买命")
            .expect("0 lives should emit 必买命");
        assert!(((b_wide.rect.x + b_wide.rect.w * 0.5) - 0.8155).abs() < 0.002);

        // 4) Final shop (R14) with 2 lives -> "买命" allowed
        let mut narrow_r14 = narrow.clone();
        narrow_r14.round = Some((14, false));
        let s_r14_2lives = build_mom_overlay_scene_full(
            &narrow_r14, &db, &board, &[], 1200, true, 0, None, 14, 6, &[], Some(2),
        );
        assert!(
            s_r14_2lives.boxes.iter().any(|b| b.label_zh == "买命"),
            "R14 final shop with 2 lives should allow 买命"
        );
    }

    #[test]
    fn v028_ordinary_unaffordable_part_never_triggers_suggest_pin() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::read::{Aug, Column, Part as ShopPart};
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::HashMap;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        // Star Desolator (needs Mithril Hammer), NOT Vanguard!
        let stars: HashSet<String> = ["item_desolator".to_string()].into_iter().collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_kunkka",
            Archetype::Physical,
            &[],
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );

        // Column header is NOT a starred target (item_black_king_bar), only carries an unaffordable
        // ordinary part (item_mithril_hammer 1600g while player has 500g) -> ZERO SuggestPin!
        let ordinary_part_only = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(500),
                cols: vec![Column {
                    id: "item_black_king_bar".into(),
                    total: 4050,
                    x: 0.420,
                    pinned: Some(false),
                    parts: vec![ShopPart {
                        id: "item_mithril_hammer".into(),
                        price: 1600,
                        owned: false,
                        y: 0.28,
                        end: 0.34,
                        aug: None,
                        eldritch: None,
                        seen: true,
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            round: Some((3, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };
        let scene_ord = build_mom_overlay_scene_full(
            &ordinary_part_only, &db, &board, &[], 500, true, 0, None, 3, 6, &[], Some(2),
        );
        assert_eq!(
            scene_ord
                .boxes
                .iter()
                .filter(|b| b.kind == HighlightKind::SuggestPin)
                .count(),
            0,
            "unaffordable ordinary part on non-target column must NEVER emit SuggestPin"
        );

        // Even when an unaffordable ordinary part carries a high-value augment (e.g. item_extra_charge),
        // it must NEVER emit SuggestPin (strict parity with original `plan.rs` & owner redline).
        let mut with_hv_aug = ordinary_part_only;
        with_hv_aug.shop.cols[0].parts[0].aug = Some(Aug {
            id: "item_extra_charge".into(),
            tier: 3,
            pen: None,
        });
        let bag = vec!["item_echo_sabre".to_string()];
        let scene_hv = build_mom_overlay_scene_full(
            &with_hv_aug, &db, &board, &bag, 500, true, 0, None, 3, 6, &[], Some(2),
        );
        assert_eq!(
            scene_hv
                .boxes
                .iter()
                .filter(|b| b.kind == HighlightKind::SuggestPin)
                .count(),
            0,
            "unaffordable ordinary part must NEVER emit SuggestPin even with a high-value augment"
        );
    }

    #[test]
    fn round_of_and_tongue_parse_en_and_zh_final_stage_titles() {
        let d = embedded_mom_data_zh();
        let t = d.tongue.as_ref().expect("zh tongue");
        for (raw, expected) in [
            ("接下来：盛大终场", 14),
            ("盛大终场", 14),
            ("压轴大戏", 14),
            ("最终舞台", 14),
            ("第14关", 14),
            ("阶段3终幕", 14),
            ("UP NEXT: GRAND FINALE", 14),
            ("接下来：安可", 15),
            ("安可", 15),
            ("加演", 15),
            ("第15关", 15),
            ("UP NEXT: ENCORE", 15),
        ] {
            let line = Line {
                s: raw.to_string(),
                raw: raw.to_string(),
                x: 0.44,
                y: 0.04,
                w: 0.14,
                h: 0.025,
            };
            let translated = t.screen(vec![line]);
            let sc = Screen {
                ar: 16.0 / 9.0,
                lines: translated,
                pins: vec![],
                icons: vec![],
            };
            let got = round_of(&sc).map(|(r, _)| r);
            assert_eq!(got, Some(expected), "failed to parse final round title: {raw}");
        }
    }

    #[test]
    fn tongue_maps_levels_plus_1_and_read_rejects_unmatched_tier_zero() {
        let d = embedded_mom_data_zh();
        let t = d.tongue.as_ref().expect("zh tongue");
        assert_eq!(
            t.label("LEVELS"),
            Some("Additional Levels"),
            "LEVELS must map deterministically to Additional Levels"
        );
        assert_eq!(
            t.label("额外等级"),
            Some("Additional Levels"),
            "额外等级 must map deterministically to Additional Levels"
        );
        let lines = t.screen(vec![Line {
            s: "LEVELS: +1".into(),
            raw: "LEVELS: +1".into(),
            x: 0.72,
            y: 0.32,
            w: 0.08,
            h: 0.018,
        }]);
        assert!(
            lines[0].s.starts_with("ADDITIONAL LEVELS: +1"),
            "expected ADDITIONAL LEVELS: +1, got: {}",
            lines[0].s
        );
    }

    #[test]
    fn v028_intermediate_finished_column_headers_highlight_without_part_fragmentation() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::read::{Column, Part as ShopPart};
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::HashMap;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        let bag = vec!["item_pers".to_string(), "item_lifesteal".to_string()];
        let stars: HashSet<String> = [
            "item_dc_spell_prism".to_string(),
            "item_ristuls_devotion".to_string(),
            "item_greater_crit".to_string(),
        ]
        .into_iter()
        .collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_legion_commander",
            Archetype::Physical,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );

        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(1877),
                cols: vec![
                    Column {
                        id: "item_vladmir".into(),
                        total: 1215,
                        x: 0.256,
                        pinned: Some(false),
                        parts: vec![
                            ShopPart {
                                id: "item_buckler".into(),
                                price: 425,
                                owned: false,
                                y: 0.30,
                                end: 0.36,
                                aug: None,
                                eldritch: None,
                                seen: true,
                            },
                            ShopPart {
                                id: "item_ring_of_basilius".into(),
                                price: 425,
                                owned: false,
                                y: 0.38,
                                end: 0.44,
                                aug: None,
                                eldritch: None,
                                seen: true,
                            },
                            ShopPart {
                                id: "item_lifesteal".into(),
                                price: 900,
                                owned: true,
                                y: 0.46,
                                end: 0.52,
                                aug: None,
                                eldritch: None,
                                seen: true,
                            },
                            ShopPart {
                                id: "item_blades_of_attack".into(),
                                price: 450,
                                owned: false,
                                y: 0.54,
                                end: 0.60,
                                aug: None,
                                eldritch: None,
                                seen: true,
                            },
                        ],
                        ..Default::default()
                    },
                    Column {
                        id: "item_dc_quickening_charm".into(),
                        total: 600,
                        x: 0.584,
                        pinned: Some(false),
                        parts: vec![ShopPart {
                            id: "item_pers".into(),
                            price: 1400,
                            owned: true,
                            y: 0.30,
                            end: 0.36,
                            aug: None,
                            eldritch: None,
                            seen: true,
                        }],
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            round: Some((6, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let scene = build_mom_overlay_scene_full(
            &analysis, &db, &board, &bag, 1877, true, 0, None, 6, 6, &[], Some(2),
        );

        let finished_boxes: Vec<&OverlayBox> = scene
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::TargetFinished)
            .collect();
        assert_eq!(
            finished_boxes.len(),
            2,
            "both Vladmir's (1215g) and Quickening Charm (600g) headers must highlight at 1877g; got: {:?}",
            scene.boxes
        );
        assert!(
            finished_boxes.iter().any(|b| b.label_zh.ends_with("合→瑞斯图尔的奉献")
                && b.sub_label_zh.as_deref() == Some("弗拉迪米尔的祭品 · 1215g")),
            "col 1 must highlight Vladmir's header -> 瑞斯图尔的奉献; got: {:?}",
            finished_boxes
        );
        assert!(
            finished_boxes.iter().any(|b| b.label_zh.ends_with("合→法术棱镜")
                && b.sub_label_zh.as_deref() == Some("加速护符 · 600g")),
            "col 3 must highlight Quickening Charm header -> 法术棱镜; got: {:?}",
            finished_boxes
        );
        assert!(
            scene.boxes.iter().all(|b| b.kind != HighlightKind::TargetPart),
            "when column header is affordable, ordinary parts below must not fragment into TargetPart boxes (especially no → 代达罗斯之殇); got: {:?}",
            scene.boxes
        );
    }

    #[test]
    fn v028_unaffordable_intermediate_column_prefers_own_parent_attribution() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::read::{Column, Part as ShopPart};
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::HashMap;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        let bag = vec!["item_pers".to_string(), "item_lifesteal".to_string()];
        let stars: HashSet<String> = [
            "item_dc_spell_prism".to_string(),
            "item_ristuls_devotion".to_string(),
            "item_greater_crit".to_string(),
        ]
        .into_iter()
        .collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_legion_commander",
            Archetype::Physical,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );

        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(500),
                cols: vec![Column {
                    id: "item_vladmir".into(),
                    total: 1215,
                    x: 0.256,
                    pinned: Some(false),
                    parts: vec![ShopPart {
                        id: "item_blades_of_attack".into(),
                        price: 450,
                        owned: false,
                        y: 0.54,
                        end: 0.60,
                        aug: None,
                        eldritch: None,
                        seen: true,
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            round: Some((6, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let scene = build_mom_overlay_scene_full(
            &analysis, &db, &board, &bag, 500, true, 0, None, 6, 6, &[], Some(2),
        );
        let part_boxes: Vec<&OverlayBox> = scene
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::TargetPart)
            .collect();
        assert_eq!(
            part_boxes.len(),
            1,
            "affordable Blades of Attack (450g) must highlight when Vladmir's (1215g) is unaffordable at 500g; got: {:?}",
            scene.boxes
        );
        assert_eq!(
            part_boxes[0].label_zh, "合→瑞斯图尔的奉献",
            "Blades of Attack inside Vladmir's column must attribute to 瑞斯图尔的奉献, not 代达罗斯之殇"
        );
        let pin_boxes: Vec<&OverlayBox> = scene
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::SuggestPin)
            .collect();
        assert_eq!(
            pin_boxes.len(),
            1,
            "unaffordable intermediate column Vladmir's must emit 1 SuggestPin on header; got: {:?}",
            scene.boxes
        );
        assert_eq!(pin_boxes[0].label_zh, "锁定此列");
        assert_eq!(
            pin_boxes[0].sub_label_zh.as_deref(),
            Some("合→瑞斯图尔的奉献 · 差 715g")
        );
    }

    #[test]
    fn v029_unaffordable_intermediate_cyclone_for_wind_waker_emits_pin() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::read::{Aug, Column, Part as ShopPart};
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::HashMap;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        let bag = vec![];
        let stars: HashSet<String> = ["item_wind_waker".to_string()].into_iter().collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_shredder",
            Archetype::Magic,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );

        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(7),
                cols: vec![Column {
                    id: "item_cyclone".into(),
                    total: 2485,
                    x: 0.4203,
                    pinned: Some(false),
                    parts: vec![ShopPart {
                        id: "item_staff_of_wizardry".into(),
                        price: 1000,
                        owned: false,
                        y: 0.34,
                        end: 0.42,
                        aug: Some(Aug {
                            id: "item_extra_charge".into(),
                            tier: 4,
                            pen: None,
                        }),
                        eldritch: None,
                        seen: true,
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            round: Some((6, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let scene = build_mom_overlay_scene_full(
            &analysis, &db, &board, &bag, 7, true, 0, None, 6, 6, &[], Some(2),
        );
        let pin_boxes: Vec<&OverlayBox> = scene
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::SuggestPin)
            .collect();
        assert_eq!(
            pin_boxes.len(),
            1,
            "unaffordable intermediate Eul's Scepter (2485g) for starred Wind Waker at 7g must emit exactly 1 SuggestPin (col_pin_emitted prevents stacking); got: {:?}",
            scene.boxes
        );
        assert_eq!(pin_boxes[0].label_zh, "锁定此列");
        assert_eq!(
            pin_boxes[0].sub_label_zh.as_deref(),
            Some("合→风之杖 · 差 2478g")
        );

        // Final shop (R14) must suppress SuggestPin
        let mut final_analysis = analysis;
        final_analysis.round = Some((14, true));
        let final_scene = build_mom_overlay_scene_full(
            &final_analysis, &db, &board, &bag, 7, true, 0, None, 14, 6, &[], Some(2),
        );
        assert!(
            final_scene
                .boxes
                .iter()
                .all(|b| b.kind != HighlightKind::SuggestPin),
            "final shop R14 must not emit SuggestPin on intermediate column"
        );
    }

    #[test]
    fn owned_part_never_emits_attached_augment_or_pin() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::read::{Aug, Column, Part as ShopPart};
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::{HashMap, HashSet};

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        let bag = vec!["item_tiara_of_selemene".to_string()];
        let stars: HashSet<String> = ["item_arcane_armor".to_string()].into_iter().collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_shredder",
            Archetype::Magic,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );

        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(4135),
                cols: vec![Column {
                    id: "item_pavise".into(),
                    total: 772,
                    x: 0.4203,
                    pinned: Some(false),
                    parts: vec![ShopPart {
                        id: "item_tiara_of_selemene".into(),
                        price: 0,
                        owned: true,
                        y: 0.30,
                        end: 0.42,
                        aug: Some(Aug {
                            id: "item_extra_charge".into(),
                            tier: 4,
                            pen: None,
                        }),
                        eldritch: None,
                        seen: true,
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            round: Some((3, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let scene = build_mom_overlay_scene_full(
            &analysis, &db, &board, &bag, 4135, true, 0, None, 3, 6, &[], Some(2),
        );
        assert!(
            scene.boxes.iter().all(|b| !matches!(
                b.kind,
                HighlightKind::HighValueAugment | HighlightKind::SuggestPin
            )),
            "owned shop part must NEVER emit HighValueAugment or SuggestPin; got: {:?}",
            scene.boxes
        );
    }

    #[test]
    fn all_31_heroes_and_neutrals_have_clean_guide_zh() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        assert_eq!(db.raw.heroes.len(), 31);
        assert_eq!(db.raw.neutral_archetypes.len(), 5);
        for h in &db.raw.heroes {
            assert!(!h.build_archetypes.is_empty(), "hero {} has no build_archetypes", h.npc);
            let mut seen_ids = std::collections::HashSet::new();
            for a in &h.build_archetypes {
                assert!(seen_ids.insert(&a.id), "duplicate archetype id {} on {}", a.id, h.npc);
                let len = a.guide_zh.chars().count();
                assert!(
                    (38..=68).contains(&len),
                    "guide_zh length {} out of 38..=68 for {}: {}",
                    len,
                    a.id,
                    a.guide_zh
                );
                for bad in ["；", ";", "——", "—", "item_", "npc_"] {
                    assert!(!a.guide_zh.contains(bad), "forbidden '{}' in {}", bad, a.id);
                }
            }
        }
        for n in &db.raw.neutral_archetypes {
            let len = n.guide_zh.chars().count();
            assert!((38..=68).contains(&len), "neutral guide_zh length {} for {}", len, n.id);
            for bad in ["；", ";", "——", "—", "item_", "npc_"] {
                assert!(!n.guide_zh.contains(bad), "forbidden '{}' in {}", bad, n.id);
            }
        }
    }

    #[test]
    fn v0210_windrunner_visible_slots_excludes_innate_passive_and_unlearned_shard() {
        use crate::core::midway::mom::game::Skill;

        let data = embedded_mom_data_zh();
        let base_game = MomGame {
            event: true,
            id: "wr_test".into(),
            state: "game_in_progress".into(),
            hero: "npc_dota_hero_windrunner".into(),
            level: 5,
            ability_points: Some(1),
            alive: true,
            skills: vec![
                Skill { name: "windrunner_shackleshot".into(), level: 1, ult: false, passive: false, active: true },
                Skill { name: "windrunner_powershot".into(), level: 2, ult: false, passive: false, active: true },
                Skill { name: "windrunner_windrun".into(), level: 1, ult: false, passive: false, active: true },
                Skill { name: "windrunner_gale_force".into(), level: 0, ult: false, passive: false, active: true },
                Skill { name: "windrunner_easy_breezy".into(), level: 1, ult: false, passive: true, active: true },
                Skill { name: "windrunner_focusfire".into(), level: 0, ult: true, passive: false, active: true },
            ],
            ..Default::default()
        };
        let hint = recommend_skill_up_gsi(data, &base_game, &[])
            .expect("Windranger with 1 unspent point must return SkillUpHint");
        assert!(hint.ready_now);
        assert_eq!(
            hint.total_slots, 4,
            "Windranger without Shard must report 4 visible HUD slots (excluding innate passive & unlearned Shard), got {:?}",
            hint
        );

        // Once Aghanim's Shard unlocks `windrunner_gale_force` (`level == 1, passive == false`), it occupies slot 5.
        let mut shard_game = base_game;
        shard_game.skills[3].level = 1;
        let hint_shard = recommend_skill_up_gsi(data, &shard_game, &[])
            .expect("Windranger with Shard must return SkillUpHint");
        assert_eq!(
            hint_shard.total_slots, 5,
            "Windranger with unlocked Shard skill must report 5 visible HUD slots, got {:?}",
            hint_shard
        );
    }

    #[test]
    fn v0210_skill_up_slot_x_monotonically_tracks_q_w_e_r_on_4_and_5_slots() {
        use crate::core::midway::mom::game::Skill;
        use crate::core::midway::pregame::resolve_hud_skill_rects;

        let data = embedded_mom_data_zh();
        let place = Place::of(PixelRect::new(0, 0, 3836, 2156));

        // Simulate Windranger advancing levels where optimal recommendation hits E -> W -> R -> Q
        let mk_wr = |q: i32, w: i32, e: i32, r: i32, lvl: i32, has_shard: bool| MomGame {
            event: true,
            id: "wr_mono".into(),
            state: "game_in_progress".into(),
            hero: "npc_dota_hero_windrunner".into(),
            level: lvl,
            ability_points: Some(1),
            alive: true,
            skills: vec![
                Skill { name: "windrunner_shackleshot_dc".into(), level: q, ult: false, passive: false, active: true },
                Skill { name: "windrunner_powershot_dc".into(), level: w, ult: false, passive: false, active: true },
                Skill { name: "windrunner_windrun_dc".into(), level: e, ult: false, passive: false, active: true },
                Skill { name: "windrunner_gale_force_dc".into(), level: if has_shard { 1 } else { 0 }, ult: false, passive: false, active: true },
                Skill { name: "windrunner_focusfire_cancel_dc".into(), level: 1, ult: false, passive: false, active: true },
                Skill { name: "windrunner_tailwind_dc".into(), level: 1, ult: false, passive: true, active: true },
                Skill { name: "windrunner_focusfire_dc".into(), level: r, ult: true, passive: false, active: true },
            ],
            ..Default::default()
        };

        for has_shard in [false, true] {
            let expected_slots: u8 = if has_shard { 5 } else { 4 };
            // Case Q: W=4, E=4, R=1, Q=0 at lvl 10 -> must recommend Q (slot 0)
            let h_q = recommend_skill_up_gsi(data, &mk_wr(0, 4, 4, 1, 10, has_shard), &[]).unwrap();
            // Case W: E=2, W=0, Q=1 at lvl 4 -> must recommend W (slot 1)
            let h_w = recommend_skill_up_gsi(data, &mk_wr(1, 0, 2, 0, 4, has_shard), &[]).unwrap();
            // Case E: Q=0, W=0, E=0 at lvl 1 -> must recommend E (slot 2)
            let h_e = recommend_skill_up_gsi(data, &mk_wr(0, 0, 0, 0, 1, has_shard), &[]).unwrap();
            // Case R: Q=0, W=2, E=3, R=0 at lvl 6 -> must recommend R (slot 3 or 4)
            let h_r = recommend_skill_up_gsi(data, &mk_wr(0, 2, 3, 0, 6, has_shard), &[]).unwrap();

            assert_eq!((h_q.key_label.as_str(), h_q.slot_index, h_q.total_slots), ("Q", 0, expected_slots));
            assert_eq!((h_w.key_label.as_str(), h_w.slot_index, h_w.total_slots), ("W", 1, expected_slots));
            assert_eq!((h_e.key_label.as_str(), h_e.slot_index, h_e.total_slots), ("E", 2, expected_slots));
            assert_eq!((h_r.key_label.as_str(), h_r.slot_index, h_r.total_slots), ("R", expected_slots - 1, expected_slots));

            let xs: Vec<f32> = [&h_q, &h_w, &h_e, &h_r]
                .iter()
                .map(|h| {
                    resolve_hud_skill_rects(
                        &place,
                        h.slot_index,
                        h.total_slots,
                        h.key_label == "R",
                        &[],
                    )
                    .expect("offline fallback returns Some")
                    .0
                    .x
                })
                .collect();
            for pair in xs.windows(2) {
                assert!(
                    pair[1] > pair[0] + 0.025,
                    "has_shard={has_shard}: Q/W/E/R X coords must strictly increase across distinct slots, got {xs:?}"
                );
            }
        }
    }

    #[test]
    fn v0210_craft_strip_highlights_dragon_lance_for_ballista_and_avoids_550g_collision() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::HashMap;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        // Bag has Blade of Alacrity + Belt of Strength -> can craft Dragon Lance (550g recipe),
        // which is an intermediate item for starred Ballista (`item_dc_ballista`).
        // Also star Sange & Yasha (whose components Sange/Yasha ALSO have 550g recipes!) to test collision safety.
        let bag = vec![
            "item_power_treads".to_string(),
            "item_lifesteal".to_string(),
            "item_blade_of_alacrity".to_string(),
            "item_reaver".to_string(),
            "item_belt_of_strength".to_string(),
        ];
        let stars: HashSet<String> = [
            "item_dc_ballista".to_string(),
            "item_sange_and_yasha".to_string(),
        ]
        .into_iter()
        .collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_windrunner",
            Archetype::Physical,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );

        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(719),
                craft: vec![550],
                craft_at: vec![(0.455, 0.755)],
                craft_ids: vec![Some("item_dragon_lance".to_string())],
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            round: Some((7, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let scene = build_mom_overlay_scene_full(
            &analysis, &db, &board, &bag, 719, true, 0, None, 7, 6, &[], Some(3),
        );
        let craft_boxes: Vec<&OverlayBox> = scene
            .boxes
            .iter()
            .filter(|b| b.label_zh == "可合成")
            .collect();
        assert_eq!(
            craft_boxes.len(),
            1,
            "craft strip must highlight Dragon Lance (550g) for starred Ballista; got: {:?}",
            scene.boxes
        );
        assert_eq!(
            craft_boxes[0].sub_label_zh.as_deref(),
            Some("魔龙枪 合→弩炮 · 550g"),
            "must NOT collide with 550g Sange/Yasha; got: {:?}",
            craft_boxes[0]
        );

        // Unrecognized visual icon (`craft_ids: vec![None]`) -> NEVER guess by price!
        let mut analysis_no_icon = analysis.clone();
        analysis_no_icon.shop.craft_ids = vec![None];
        let scene_no_icon = build_mom_overlay_scene_full(
            &analysis_no_icon, &db, &board, &bag, 719, true, 0, None, 7, 6, &[], Some(3),
        );
        assert!(
            scene_no_icon.boxes.iter().all(|b| b.label_zh != "可合成"),
            "unrecognized craft icon (`None`) must NEVER guess by price; got: {:?}",
            scene_no_icon.boxes
        );
    }

    #[test]
    fn v0210_lto_highlights_intermediate_finished_item() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::read::Offer;
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::HashMap;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        let stars: HashSet<String> = ["item_dc_ballista".to_string()].into_iter().collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_windrunner",
            Archetype::Physical,
            &[],
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(2000),
                offers: vec![Offer {
                    id: "item_dragon_lance".into(),
                    tier: 0,
                    pen: None,
                    price: 1520,
                    x: 0.737,
                    y: 0.34,
                    lto: true,
                    ..Default::default()
                }],
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            round: Some((7, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };
        let scene = build_mom_overlay_scene_full(
            &analysis, &db, &board, &[], 2000, true, 0, None, 7, 6, &[], Some(3),
        );
        assert!(
            scene.boxes.iter().any(|b| {
                b.kind == HighlightKind::TargetFinished
                    && b.label_zh == "特惠 合→弩炮"
                    && b.sub_label_zh.as_deref() == Some("魔龙枪")
            }),
            "LTO intermediate item Dragon Lance must highlight '特惠 合→弩炮' / '魔龙枪'; got: {:?}",
            scene.boxes
        );
    }

    #[test]
    fn v031_fix9_late_antique_pin_hint_uses_real_item_timings() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json parses");
        let make_col = |id: &str, total: i32, pinned: bool| crate::core::midway::mom::read::Column {
            id: id.to_string(),
            total,
            parts: vec![],
            recipe: 0,
            recipe_y: 0.0,
            pinned: Some(pinned),
            shown: total,
            x: 0.30,
            sure: true,
        };
        let make_analysis = |cols: Vec<crate::core::midway::mom::read::Column>, round: i32| MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                cols,
                gold: Some(6000),
                factor: 1.0,
                unread: 0,
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            round: Some((round, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let mut stars = HashSet::new();
        stars.insert("item_dc_ballista".to_string());
        stars.insert("item_dc_devils_will".to_string());
        stars.insert("item_treads_of_ermacor".to_string());
        let board = crate::core::midway::recommend::build_recommendation_board_for_archetype(
            &db,
            "npc_dota_hero_gyrocopter",
            crate::core::midway::data::Archetype::Physical,
            "gyrocopter_phys_flak",
            &[],
            &stars,
            &HashSet::new(),
            &std::collections::HashMap::new(),
        );

        // 1. R7 affordable Ballista (unpinned) -> SuggestPin "先锁 · 留后期"
        let sc_r7_unpinned = build_mom_overlay_scene_full(
            &make_analysis(vec![make_col("item_dc_ballista", 4000, false)], 7),
            &db, &board, &[], 6000, true, 0, None, 7, 6, &[], Some(3),
        );
        assert!(
            sc_r7_unpinned.boxes.iter().any(|b| b.kind == HighlightKind::SuggestPin && b.label_zh == "先锁 · 留后期"),
            "R7 affordable Ballista (unpinned) must prompt '先锁 · 留后期', got: {:?}",
            sc_r7_unpinned.boxes
        );

        // 2. R7 affordable Ballista (already pinned) -> SuggestPin "已锁 · 留后期" (NO SuggestUnpin!)
        let sc_r7_pinned = build_mom_overlay_scene_full(
            &make_analysis(vec![make_col("item_dc_ballista", 4000, true)], 7),
            &db, &board, &[], 6000, true, 0, None, 7, 6, &[], Some(3),
        );
        assert!(
            sc_r7_pinned.boxes.iter().any(|b| b.kind == HighlightKind::SuggestPin && b.label_zh == "已锁 · 留后期"),
            "R7 affordable Ballista (pinned) must show '已锁 · 留后期', got: {:?}",
            sc_r7_pinned.boxes
        );
        assert!(
            !sc_r7_pinned.boxes.iter().any(|b| b.kind == HighlightKind::SuggestUnpin),
            "R7 pinned Ballista held for late game must NEVER emit SuggestUnpin"
        );

        // 3. R11 affordable Ballista -> TargetFinished direct buy!
        let sc_r11 = build_mom_overlay_scene_full(
            &make_analysis(vec![make_col("item_dc_ballista", 4000, true)], 11),
            &db, &board, &[], 6000, true, 0, None, 11, 6, &[], Some(3),
        );
        assert!(
            sc_r11.boxes.iter().any(|b| b.kind == HighlightKind::TargetFinished && b.is_antique),
            "R11 Ballista must prompt direct gold TargetFinished buy, got: {:?}",
            sc_r11.boxes
        );

        // 4. R7 affordable Devil's Will & Treads of Ermacor -> direct TargetFinished buy (never delayed!)
        let sc_early_ok = build_mom_overlay_scene_full(
            &make_analysis(
                vec![
                    make_col("item_dc_devils_will", 3500, false),
                    crate::core::midway::mom::read::Column {
                        x: 0.45,
                        ..make_col("item_treads_of_ermacor", 2500, false)
                    },
                ],
                7,
            ),
            &db, &board, &[], 6000, true, 0, None, 7, 6, &[], Some(3),
        );
        assert_eq!(
            sc_early_ok.boxes.iter().filter(|b| b.kind == HighlightKind::TargetFinished).count(),
            2,
            "R7 Devil's Will & Treads of Ermacor must both prompt direct TargetFinished buy, got: {:?}",
            sc_early_ok.boxes
        );
    }

    #[test]
    fn v031_fix10_suggest_unpin_stale_or_owned_columns_and_aug_slot() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json parses");
        let mut stars = HashSet::new();
        stars.insert("item_greater_crit".to_string()); // Daedalus (starred & owned in bag)
        stars.insert("item_satanic".to_string());      // Satanic (starred & unaffordable)
        let bag = vec!["item_greater_crit".to_string()];
        let board = crate::core::midway::recommend::build_recommendation_board_for_archetype(
            &db,
            "npc_dota_hero_gyrocopter",
            crate::core::midway::data::Archetype::Physical,
            "gyrocopter_phys_flak",
            &bag,
            &stars,
            &HashSet::new(),
            &std::collections::HashMap::new(),
        );

        let col_owned = crate::core::midway::mom::read::Column {
            id: "item_greater_crit".to_string(),
            total: 4000,
            parts: vec![],
            recipe: 0,
            recipe_y: 0.0,
            pinned: Some(true),
            shown: 4000,
            x: 0.28,
            sure: true,
        };
        let col_unstarred = crate::core::midway::mom::read::Column {
            id: "item_radiance".to_string(),
            total: 4500,
            parts: vec![],
            recipe: 0,
            recipe_y: 0.0,
            pinned: Some(true),
            shown: 4500,
            x: 0.42,
            sure: true,
        };
        let col_unaffordable_core = crate::core::midway::mom::read::Column {
            id: "item_satanic".to_string(),
            total: 5000,
            parts: vec![],
            recipe: 0,
            recipe_y: 0.0,
            pinned: Some(true),
            shown: 5000,
            x: 0.56,
            sure: true,
        };
        let low_val_aug = crate::core::midway::mom::read::Offer {
            id: "item_dark_carnival_affix_armor".to_string(),
            price: 500,
            tier: 1,
            pen: None,
            lto: false,
            was: 0,
            x: 0.74,
            y: 0.20,
            sure: true,
        };

        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                cols: vec![col_owned, col_unstarred, col_unaffordable_core],
                offers: vec![low_val_aug],
                gold: Some(1200),
                factor: 1.0,
                aug_pin: Some(true),
                unread: 0,
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            round: Some((7, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let scene = build_mom_overlay_scene_full(
            &analysis, &db, &board, &bag, 1200, true, 0, None, 7, 6, &[], Some(3),
        );
        let unpins: Vec<_> = scene
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::SuggestUnpin)
            .collect();
        // Expect 3 SuggestUnpin: col_owned (with "已拥有"), col_unstarred, and pinned low-value aug slot;
        // col_unaffordable_core (x=0.56) MUST NOT get SuggestUnpin!
        assert_eq!(
            unpins.len(),
            3,
            "Expected 3 SuggestUnpin (owned col, unstarred col, low-value pinned aug), got: {:?}",
            unpins
        );
        assert!(
            unpins.iter().any(|b| b.sub_label_zh.as_deref() == Some("已拥有")),
            "Owned pinned column should carry sub_label '已拥有'"
        );
        assert!(
            !unpins.iter().any(|b| (b.rect.x + b.rect.w * 0.5 - 0.56).abs() < 0.04),
            "Pinned unaffordable core column MUST NEVER trigger SuggestUnpin"
        );
    }

    #[test]
    fn v031_fix13_shard_lto_delta_gate_rect_and_consumed_guard() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json parses");
        let make_scene = |hero: &str, arch_id: &str, lto: bool, price: i32, was: i32, has_shard: bool| {
            let board = crate::core::midway::recommend::build_recommendation_board_for_archetype(
                &db,
                hero,
                crate::core::midway::data::Archetype::Physical,
                arch_id,
                &[],
                &HashSet::new(),
                &HashSet::new(),
                &std::collections::HashMap::new(),
            );
            let offer = crate::core::midway::mom::read::Offer {
                id: "item_aghanims_shard".to_string(),
                price,
                was,
                tier: 0,
                pen: None,
                lto,
                x: if lto { 0.74 } else { 0.30 },
                y: 0.30,
                sure: true,
            };
            let analysis = MomFrameAnalysis {
                shop: ShopRead {
                    open: true,
                    offers: vec![offer],
                    gold: Some(2000),
                    factor: 1.0,
                    unread: 0,
                    ..Default::default()
                },
                raw_reward: None,
                reward: None,
                hero_pick_scan: None,
                perk_modal_scan: None,
                socket_picker_scan: None,
                item_slots: Default::default(),
                has_shard,
                has_scepter: false,
                has_live_frame: false,
                souvenirs: vec![],
                mates: vec![],
                lives: Some(3),
                teammate_inv: vec![],
                round: Some((7, true)),
                in_combat: false,
                combat_signal: CombatSignal::ExplicitSafe,
                hero_from_screen: None,
                screen_lines: vec![],
                hud_plus_buttons: vec![],
            };
            build_mom_overlay_scene_full(
                &analysis, &db, &board, &[], 2000, true, 0, None, 7, 5, &[], Some(3),
            )
        };

        // 1. Negative-EV archetypes (hoodwink_ctrl_bushwhack, windrunner) -> 0 shard highlights!
        let sc_neg1 = make_scene("npc_dota_hero_hoodwink", "hoodwink_ctrl_bushwhack", false, 1400, 0, false);
        assert!(sc_neg1.boxes.is_empty(), "Negative-EV hoodwink_ctrl_bushwhack must NOT push Shard: {:?}", sc_neg1.boxes);
        let sc_neg2 = make_scene("npc_dota_hero_hoodwink", "hoodwink_ctrl_bushwhack", true, 1000, 1400, false);
        assert!(sc_neg2.boxes.is_empty(), "Negative-EV LTO Shard must NOT push Shard: {:?}", sc_neg2.boxes);
        let sc_wr = make_scene("npc_dota_hero_windrunner", "windrunner_phys_focus", true, 1000, 1400, false);
        assert!(sc_wr.boxes.is_empty(), "Negative-EV windrunner must NOT push Shard: {:?}", sc_wr.boxes);

        // 2. Weak-positive archetype (hoodwink_phys_acorn ~ +1.3% < 1.5%/2.0%) -> 0 shard highlights!
        let sc_weak = make_scene("npc_dota_hero_hoodwink", "hoodwink_phys_acorn", false, 1400, 0, false);
        assert!(sc_weak.boxes.is_empty(), "Weak-positive hoodwink_phys_acorn must NOT force Shard: {:?}", sc_weak.boxes);

        // 3. Strong-positive archetype (lina_phys_fiery ~ +8.2%) -> highlights with delta & proper rect!
        let sc_col = make_scene("npc_dota_hero_lina", "lina_phys_fiery", false, 1400, 0, false);
        assert_eq!(sc_col.boxes.len(), 1, "lina_phys_fiery standalone Shard must highlight: {:?}", sc_col.boxes);
        assert!(sc_col.boxes[0].label_zh.starts_with("魔晶 +"), "expected '魔晶 +XX.X%', got {:?}", sc_col.boxes[0].label_zh);
        assert!(sc_col.boxes[0].rect.x < 0.50, "standalone Shard must use column rect, got {:?}", sc_col.boxes[0].rect);

        let sc_lto = make_scene("npc_dota_hero_lina", "lina_phys_fiery", true, 1100, 1400, false);
        assert_eq!(sc_lto.boxes.len(), 1, "lina_phys_fiery LTO Shard must highlight: {:?}", sc_lto.boxes);
        assert!(sc_lto.boxes[0].label_zh.starts_with("特惠魔晶 +"), "expected '特惠魔晶 +XX.X%', got {:?}", sc_lto.boxes[0].label_zh);
        assert!(sc_lto.boxes[0].rect.x > 0.60, "LTO Shard must use right-side offer rect, got {:?}", sc_lto.boxes[0].rect);

        // 4. Consumed Shard (`analysis.has_shard == true`) -> NEVER pushes Shard again!
        let sc_owned = make_scene("npc_dota_hero_lina", "lina_phys_fiery", false, 1400, 0, true);
        assert!(sc_owned.boxes.is_empty(), "Consumed Shard (has_shard=true) must NEVER push Shard again");
    }

    #[test]
    fn v031_fix14_optional_augment_never_suppresses_reroll_and_fix15_doozy_charge_ballista_synergy() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json parses");

        // --- Fix 14: Optional high-value augment alone MUST NOT suppress reroll halo ---
        let mut stars = HashSet::new();
        stars.insert("item_satanic".to_string());
        let aug_bag = vec!["item_power_treads".to_string()];
        let board = crate::core::midway::recommend::build_recommendation_board_for_archetype(
            &db,
            "npc_dota_hero_shredder",
            crate::core::midway::data::Archetype::Magic,
            "shredder_magic_chakram",
            &aug_bag,
            &stars,
            &HashSet::new(),
            &std::collections::HashMap::new(),
        );
        let optional_aug = crate::core::midway::mom::read::Offer {
            id: "item_dark_carnival_affix_shredder_chakram_radius".to_string(),
            price: 1000,
            tier: 3,
            pen: None,
            lto: false,
            was: 0,
            x: 0.74,
            y: 0.20,
            sure: true,
        };
        let analysis_aug_only = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                cols: vec![],
                offers: vec![optional_aug],
                gold: Some(3000),
                reroll: Some((100, 0)),
                factor: 1.0,
                unread: 0,
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            round: Some((10, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };
        let sc_aug_only = build_mom_overlay_scene_full(
            &analysis_aug_only, &db, &board, &aug_bag, 3000, true, 0, None, 10, 5, &[], Some(3),
        );
        assert!(
            sc_aug_only.boxes.iter().any(|b| b.kind == HighlightKind::HighValueAugment),
            "Expected optional HighValueAugment box, got {:?}",
            sc_aug_only.boxes
        );
        assert!(
            sc_aug_only.show_reroll_hint,
            "Fix 14: Optional augment alone MUST NOT suppress reroll hint!"
        );

        // With an affordable core target in shop -> MUST suppress reroll hint
        let mut analysis_with_core = analysis_aug_only.clone();
        analysis_with_core.shop.cols.push(crate::core::midway::mom::read::Column {
            id: "item_satanic".to_string(),
            total: 2000,
            parts: vec![],
            recipe: 0,
            recipe_y: 0.0,
            pinned: Some(false),
            shown: 2000,
            x: 0.30,
            sure: true,
        });
        let sc_with_core = build_mom_overlay_scene_full(
            &analysis_with_core, &db, &board, &aug_bag, 3000, true, 0, None, 10, 5, &[], Some(3),
        );
        assert!(
            !sc_with_core.show_reroll_hint,
            "Fix 14: Affordable core target MUST suppress reroll hint!"
        );

        // --- Fix 15: Doozy Charge with Ballista in bag (even on negative-base hoodwink_ctrl_bushwhack) ---
        let mut rew = RewardOverlayState {
            npc_en: "Doozy".to_string(),
            npc_zh: "杜齐".to_string(),
            cards: vec![
                RewardCardOverlay {
                    id: "charge".to_string(),
                    name_zh: "物品充能".to_string(),
                    why_zh: String::new(),
                    raw_win_delta: -1.7,
                    win_delta: -1.7,
                    x: 0.42,
                    y: 0.40,
                    card_w: 0.14,
                },
                RewardCardOverlay {
                    id: "leave".to_string(),
                    name_zh: "离开".to_string(),
                    why_zh: String::new(),
                    raw_win_delta: 0.0,
                    win_delta: 0.0,
                    x: 0.64,
                    y: 0.40,
                    card_w: 0.14,
                },
            ],
            pick_idx: Some(1),
            skip: false,
            skip_reason_zh: None,
        };
        let hw_bag = vec!["item_dc_ballista".to_string()];
        apply_archetype_reward_deltas_with_ctx(
            &db,
            "npc_dota_hero_hoodwink",
            "hoodwink_ctrl_bushwhack",
            &hw_bag,
            &HashSet::new(),
            &mut rew,
        );
        assert_eq!(rew.pick_idx, Some(0), "Fix 15: Doozy Charge must rank #1 when holding Ballista: {:?}", rew);
        assert!(rew.cards[0].win_delta >= 8.0, "Fix 15: Doozy Charge must be strong positive: {:?}", rew.cards[0]);
        assert!(rew.cards[0].why_zh.contains("弩炮"), "Fix 15: Doozy Charge why_zh must mention 弩炮: {:?}", rew.cards[0]);
    }

    #[test]
    fn v031_fix12b_craft_strip_trusts_visual_icon_despite_stale_gsi_bag() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json parses");

        let mut stars = HashSet::new();
        stars.insert("item_maelstrom".to_string());
        // Stale/delayed GSI bag intentionally omits `item_mithril_hammer` and only reports `item_javelin`.
        let stale_bag = vec!["item_javelin".to_string()];
        let board = crate::core::midway::recommend::build_recommendation_board_for_archetype(
            &db,
            "npc_dota_hero_hoodwink",
            crate::core::midway::data::Archetype::Physical,
            "hoodwink_phys_acorn",
            &stale_bag,
            &stars,
            &HashSet::new(),
            &std::collections::HashMap::new(),
        );

        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                cols: vec![],
                offers: vec![],
                craft: vec![600],
                craft_at: vec![(0.42, 0.80)],
                craft_ids: vec![Some("item_maelstrom".to_string())],
                gold: Some(2000),
                reroll: Some((100, 0)),
                factor: 1.0,
                unread: 0,
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            round: Some((7, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let sc = build_mom_overlay_scene_full(
            &analysis,
            &db,
            &board,
            &stale_bag,
            2000,
            true,
            0,
            None,
            7,
            5,
            &[],
            Some(3),
        );

        let craft_box = sc
            .boxes
            .iter()
            .find(|b| b.label_zh == "可合成")
            .expect("Fix 12b: visual icon match must highlight 可合成 despite stale GSI bag");
        assert_eq!(craft_box.kind, HighlightKind::TargetFinished);
        assert!(
            craft_box
                .sub_label_zh
                .as_deref()
                .unwrap_or("")
                .contains("漩涡"),
            "Expected sub_label_zh to contain 漩涡, got {:?}",
            craft_box.sub_label_zh
        );
        // `has_mandatory_buy == true` suppresses the reroll hint even with 2000g / 100g reroll.
        assert!(
            !sc.show_reroll_hint,
            "Fix 12b: craftable target must set has_mandatory_buy == true (suppressing reroll hint)"
        );

        // Unrecognized visual icon (`craft_ids: [None]`) must NOT guess by price or false-highlight.
        let mut analysis_none = analysis.clone();
        analysis_none.shop.craft_ids = vec![None];
        let sc_none = build_mom_overlay_scene_full(
            &analysis_none,
            &db,
            &board,
            &stale_bag,
            2000,
            true,
            0,
            None,
            7,
            5,
            &[],
            Some(3),
        );
        assert!(
            sc_none.boxes.iter().all(|b| b.label_zh != "可合成"),
            "Fix 12b: craft_ids=[None] must skip cleanly without guessing; got {:?}",
            sc_none.boxes
        );
    }

    #[test]
    fn reward_deltas_are_idempotent_and_map_all_clown_event_npc_keys() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json parses");
        let place = Place::of(PixelRect::new(0, 0, 1920, 1080));

        // 1. Exact reproduction of real Tubby (肥仔) capture on Timbersaw Chakram:
        //    visitor_stats has Tubby:grow=-4.6, Tubby:shrink=+2.9, Tubby:gold=+4.0
        //    mean = 0.7667 => centered = [-5.4%, +2.1%, +3.2%], pick_idx = Some(2).
        let raw_tubby = Reward {
            npc: "Tubby".to_string(),
            close: false,
            opts: vec![
                advise::Opt {
                    id: "item_dark_carnival_affix_event_npc_tiny_grow".to_string(),
                    name: "长大强化".to_string(),
                    score: -0.3,
                    why: "+25%最大生命值，-15移动速度".to_string(),
                    x: 0.45,
                    y: 0.42,
                    icon: String::new(),
                },
                advise::Opt {
                    id: "item_dark_carnival_affix_event_npc_tiny_shrink".to_string(),
                    name: "缩小强化".to_string(),
                    score: 1.5,
                    why: "+65移动速度，-10%最大生命值".to_string(),
                    x: 0.58,
                    y: 0.42,
                    icon: String::new(),
                },
                advise::Opt {
                    id: "gold".to_string(),
                    name: "拿走金钱".to_string(),
                    score: 0.5,
                    why: "用于你的出装".to_string(),
                    x: 0.71,
                    y: 0.42,
                    icon: String::new(),
                },
            ],
        };
        let mut tubby = reward_to_overlay(&raw_tubby, &place);
        assert_eq!(tubby.cards[0].raw_win_delta, -0.3);
        assert_eq!(tubby.cards[1].raw_win_delta, 1.5);
        assert_eq!(tubby.cards[2].raw_win_delta, 0.5);

        apply_archetype_reward_deltas(
            &db,
            "npc_dota_hero_shredder",
            "shredder_shredder_chakram_damage",
            &mut tubby,
        );
        let expected = [-5.4_f32, 2.1_f32, 3.2_f32];
        for (idx, &exp) in expected.iter().enumerate() {
            assert!(
                (tubby.cards[idx].win_delta - exp).abs() < 0.01,
                "Tubby card {idx} expected {exp:+.1}%, got {:+.1}%",
                tubby.cards[idx].win_delta
            );
        }
        assert_eq!(tubby.pick_idx, Some(2));

        // Repeating apply_archetype_reward_deltas 10x must be bit-for-bit identical (zero drift).
        let snap = tubby.clone();
        for iter in 0..10 {
            apply_archetype_reward_deltas(
                &db,
                "npc_dota_hero_shredder",
                "shredder_shredder_chakram_damage",
                &mut tubby,
            );
            assert_eq!(
                tubby, snap,
                "Tubby reward drifted on repeat call #{iter}: {:?}",
                tubby
            );
        }

        // 2. Partial-key free-pick (DoorPrize with 1 intentionally unmapped relic) must also be 100% idempotent.
        let raw_partial = Reward {
            npc: "Door Prize".to_string(),
            close: false,
            opts: vec![
                advise::Opt {
                    id: "item_dark_carnival_relic_arcane_bolt".to_string(),
                    name: "奥术箭".to_string(),
                    score: 3.4,
                    why: String::new(),
                    x: 0.35,
                    y: 0.40,
                    icon: String::new(),
                },
                advise::Opt {
                    id: "item_dark_carnival_relic_unmapped_test_only".to_string(),
                    name: "未收录测试纪念品".to_string(),
                    score: 0.5,
                    why: String::new(),
                    x: 0.50,
                    y: 0.40,
                    icon: String::new(),
                },
                advise::Opt {
                    id: "item_dark_carnival_relic_deploy_turrets".to_string(),
                    name: "部署炮台".to_string(),
                    score: 8.6,
                    why: String::new(),
                    x: 0.65,
                    y: 0.40,
                    icon: String::new(),
                },
            ],
        };
        let mut partial = reward_to_overlay(&raw_partial, &place);
        apply_archetype_reward_deltas(
            &db,
            "npc_dota_hero_shredder",
            "shredder_shredder_chakram_damage",
            &mut partial,
        );
        let partial_snap = partial.clone();
        for iter in 0..10 {
            apply_archetype_reward_deltas(
                &db,
                "npc_dota_hero_shredder",
                "shredder_shredder_chakram_damage",
                &mut partial,
            );
            assert_eq!(
                partial, partial_snap,
                "Partial-key DoorPrize drifted on repeat call #{iter}: {:?}",
                partial
            );
        }

        // 3. All 4 clown visitors (Tubby, Keeno/Tonko, Bashy, Zappy) + Splashy EventNPC affix IDs
        //    must canonicalize to real `visitor_stats` keys on Timbersaw Chakram.
        let hero = "npc_dota_hero_shredder";
        let arch = "shredder_shredder_chakram_damage";
        let clown_cases: &[(&str, &str, &str)] = &[
            ("Tubby", "item_dark_carnival_affix_event_npc_tiny_grow", "grow"),
            ("Tubby", "item_dark_carnival_affix_event_npc_tiny_shrink", "shrink"),
            ("Keeno", "item_dark_carnival_affix_event_npc_tonko_aoe_bonus", "aoe_bonus"),
            ("Keeno", "item_dark_carnival_affix_event_npc_tonko_cooldown_reduction", "cooldown_reduction"),
            ("Bashy", "item_dark_carnival_affix_event_npc_glass_cannon", "glass_cannon"),
            ("Zappy", "item_dark_carnival_affix_event_npc_zappy_spell_amp", "spell_amp"),
            ("Zappy", "item_dark_carnival_affix_event_npc_zappy_magic_resistance", "magic_resistance"),
            ("Splashy", "item_dark_carnival_affix_event_npc_splashy_plunge_str_agi", "plunge_str_agi"),
            ("Splashy", "item_dark_carnival_affix_event_npc_splashy_splash_int_str", "splash_int_str"),
        ];
        for &(npc_en, card_id, expected_opt) in clown_cases {
            let dialog_npc = dialog_npc_key(npc_en);
            let mapped = visitor_option_key(dialog_npc, card_id)
                .unwrap_or_else(|| panic!("visitor_option_key failed for ({npc_en}, {card_id})"));
            assert_eq!(mapped, expected_opt);
            assert!(
                db.arch_visitor_delta(hero, arch, dialog_npc, mapped).is_some(),
                "Expected arch_visitor_delta({hero}, {arch}, {dialog_npc}, {mapped}) to exist"
            );
        }

        // 4. Exhaustive check: every EventNPC affix in embedded mom_data maps cleanly via visitor_option_key.
        let mom_data = embedded_mom_data_zh();
        let mut checked_affixes = 0usize;
        for affix in mom_data.affixes.iter().filter(|a| a.pool == "EventNPC") {
            let opt = visitor_option_key("", &affix.id)
                .unwrap_or_else(|| panic!("Unmapped EventNPC affix: {}", affix.id));
            assert!(!opt.is_empty());
            checked_affixes += 1;
        }
        assert!(checked_affixes >= 18, "Expected >= 18 EventNPC affixes, got {checked_affixes}");
    }

    #[test]
    fn v035_shredder_t2_chakram_radius_suggests_pin_instead_of_save_gold() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json parses");
        let hero = "npc_dota_hero_shredder";
        let arch = "shredder_shredder_chakram_damage";
        let bag = vec![
            "item_belt_of_strength".to_string(),
            "item_energy_booster".to_string(),
            "item_point_booster".to_string(),
            "item_cloak".to_string(),
        ];
        let starred: HashSet<String> = db
            .arch_kits(hero, arch)
            .first()
            .map(|k| k.items.iter().cloned().collect())
            .unwrap_or_default();
        let board = crate::core::midway::recommend::build_recommendation_board_for_archetype(
            &db,
            hero,
            crate::core::midway::data::Archetype::Magic,
            arch,
            &bag,
            &starred,
            &HashSet::new(),
            &std::collections::HashMap::new(),
        );
        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                offers: vec![crate::core::midway::mom::read::Offer {
                    id: "item_dark_carnival_affix_shredder_chakram_radius".to_string(),
                    price: 1000,
                    was: 0,
                    tier: 2,
                    pen: None,
                    x: 0.734,
                    y: 0.149,
                    lto: false,
                    sure: true,
                }],
                gold: Some(110),
                factor: 1.0,
                aug_pin: Some(false),
                unread: 0,
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            round: Some((10, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let scene = build_mom_overlay_scene_full(
            &analysis, &db, &board, &bag, 110, true, 0, None, 10, 7, &[], Some(3),
        );
        assert!(
            !scene.save_gold_hint,
            "Core T2 shredder_chakram_radius must NOT collapse into save_gold_hint"
        );
        let pin = scene
            .boxes
            .iter()
            .find(|b| b.kind == HighlightKind::SuggestPin)
            .expect("Expected SuggestPin box on right-side T2 shredder_chakram_radius");
        assert_eq!(pin.label_zh, "锁定");
        assert!(
            pin.sub_label_zh.as_deref().is_some_and(|s| s.contains("差 890g")),
            "Expected gold gap '差 890g', got {:?}",
            pin.sub_label_zh
        );
    }

    #[test]
    fn v035_read_short_3char_affixes_and_gyro_homing_missile_damage() {
        let mom_data = embedded_mom_data_zh();
        let tongue = build_zh_tongue(mom_data).expect("zh tongue");
        let make_read = |hero: &str, title_zh: &str, stats: &[&str], tier_zh: &str, price: &str| {
            let mut raw = vec![
                Line { s: "刷新商店 100".into(), x: 0.49, y: 0.82, w: 0.08, h: 0.02, raw: String::new() },
                Line { s: "强化".into(), x: 0.725, y: 0.114, w: 0.016, h: 0.011, raw: String::new() },
                // Test near left edge `h.x - 0.065` (was missed by old `h.x - 0.055`)
                Line { s: title_zh.into(), x: 0.660, y: 0.150, w: 0.030, h: 0.010, raw: String::new() },
            ];
            let mut y = 0.170;
            for &st in stats {
                raw.push(Line { s: st.into(), x: 0.660, y, w: 0.060, h: 0.010, raw: String::new() });
                y += 0.016;
            }
            raw.push(Line { s: tier_zh.into(), x: 0.725, y: y + 0.010, w: 0.015, h: 0.010, raw: String::new() });
            raw.push(Line { s: price.into(), x: 0.720, y: y + 0.032, w: 0.025, h: 0.010, raw: String::new() });
            let sc = Screen { ar: 16.0 / 9.0, lines: tongue.screen(raw), pins: vec![], icons: vec![] };
            crate::core::midway::mom::read::read(mom_data, &sc, hero, &[], 1.0)
        };

        struct Case<'a> {
            hero: &'a str,
            title: &'a str,
            stats: &'a [&'a str],
            tier_zh: &'a str,
            price: &'a str,
            expected_id: &'a str,
        }
        let cases = [
            Case { hero: "npc_dota_hero_shredder", title: "斧王", stats: &["螺旋范围: +50"], tier_zh: "普通", price: "500", expected_id: "item_dark_carnival_affix_relic_counter_helix_radius" },
            Case { hero: "npc_dota_hero_shredder", title: "斧王", stats: &["螺旋伤害: +40%"], tier_zh: "普通", price: "500", expected_id: "item_dark_carnival_affix_relic_counter_helix_damage" },
            Case { hero: "npc_dota_hero_invoker", title: "雷", stats: &["额外等级: +1"], tier_zh: "稀有", price: "1,600", expected_id: "item_dark_carnival_affix_invoker_wex_level" },
            Case { hero: "npc_dota_hero_invoker", title: "电磁脉冲", stats: &["冷却时间: -8%", "魔法消耗: -8%"], tier_zh: "普通", price: "500", expected_id: "item_dark_carnival_affix_invoker_emp_dc_AbilityCooldown_AbilityManaCost" },
            Case { hero: "npc_dota_hero_techies", title: "同归于尽", stats: &["魔法值转为恢复: +0.05%"], tier_zh: "普通", price: "500", expected_id: "item_dark_carnival_affix_techies_mutually_assured_destruction_bonus_mana_as_mana_regen" },
            Case { hero: "npc_dota_hero_gyrocopter", title: "追踪导弹", stats: &["伤害: +100"], tier_zh: "普通", price: "500", expected_id: "item_dark_carnival_affix_gyrocopter_homing_missile_damage" },
        ];
        for c in cases {
            let shop = make_read(c.hero, c.title, c.stats, c.tier_zh, c.price);
            assert_eq!(
                shop.offers.first().map(|o| o.id.as_str()),
                Some(c.expected_id),
                "Failed to parse ({}, {}, {:?}): offers={:?}",
                c.hero,
                c.title,
                c.stats,
                shop.offers
            );
        }
    }

    #[test]
    fn v035_skill_up_cross_31_heroes_unlearned_inactive_innates_and_gift() {
        use crate::core::midway::mom::game::{parse as parse_mom_game, Game as MomGame, Skill};
        use serde_json::json;

        let data = embedded_mom_data_zh();
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");

        // 1) `mom::game::parse` must retain `ability_active: false && level: 0` unlearned core skills.
        let raw_gsi = json!({
            "hero": { "name": "npc_dota_hero_kunkka", "level": 6 },
            "abilities": {
                "ability0": { "name": "kunkka_torrent", "level": 2, "ultimate": false, "passive": false, "ability_active": true },
                "ability1": { "name": "kunkka_tidebringer", "level": 3, "ultimate": false, "passive": false, "ability_active": true },
                "ability2": { "name": "kunkka_x_marks_the_spot", "level": 0, "ultimate": false, "passive": false, "ability_active": false },
                "ability3": { "name": "kunkka_admirals_rum", "level": 1, "ultimate": false, "passive": true, "ability_active": true },
                "ability4": { "name": "kunkka_ghostship", "level": 0, "ultimate": true, "passive": false, "ability_active": false }
            }
        });
        let parsed = parse_mom_game(&raw_gsi);
        assert!(
            parsed.skills.iter().any(|s| s.name == "kunkka_x_marks_the_spot" && !s.active && s.level == 0),
            "parse must keep unlearned inactive core skill kunkka_x_marks_the_spot"
        );
        assert!(
            parsed.skills.iter().any(|s| s.name == "kunkka_ghostship" && !s.active && s.level == 0),
            "parse must keep unlearned inactive ultimate kunkka_ghostship"
        );
        let kunkka_arch_order = db.arch_skill_order("npc_dota_hero_kunkka", "kunkka_magic_ship");
        let kunkka_hint = recommend_skill_up_gsi_for_arch(data, &parsed, &[], kunkka_arch_order)
            .expect("Lv6 Kunkka with inactive E/R and passive Admirals Rum innate must recommend a skill");
        assert!(
            matches!(kunkka_hint.key_label.as_str(), "Q" | "E" | "R"),
            "Lv6 Kunkka (W=3) must recommend Q/E/R, got {:?}",
            kunkka_hint
        );

        // 2) 7.36+ passive innates lacking "innate" substring must never pollute `base` or `spent`.
        let innate_cases = [
            (
                "npc_dota_hero_kunkka",
                "kunkka_admirals_rum",
                ["kunkka_torrent", "kunkka_tidebringer", "kunkka_x_marks_the_spot"],
                "kunkka_ghostship",
            ),
            (
                "npc_dota_hero_oracle",
                "oracle_prognosticate",
                ["oracle_fortunes_end", "oracle_fates_edict", "oracle_purifying_flames"],
                "oracle_false_promise",
            ),
            (
                "npc_dota_hero_lina",
                "lina_combustion",
                ["lina_dragon_slave", "lina_light_strike_array", "lina_fiery_soul"],
                "lina_laguna_blade",
            ),
            (
                "npc_dota_hero_sniper",
                "sniper_keen_scope",
                ["sniper_shrapnel", "sniper_headshot", "sniper_take_aim"],
                "sniper_assassinate",
            ),
        ];
        for (hero, innate, basics, ult) in innate_cases {
            let game = MomGame {
                hero: hero.into(),
                level: 6,
                skills: vec![
                    Skill { name: basics[0].into(), level: 2, ult: false, passive: false, active: true },
                    Skill { name: basics[1].into(), level: 3, ult: false, passive: false, active: true },
                    Skill { name: basics[2].into(), level: 0, ult: false, passive: false, active: false },
                    Skill { name: innate.into(), level: 1, ult: false, passive: true, active: true },
                    Skill { name: ult.into(), level: 0, ult: true, passive: false, active: false },
                ],
                ..MomGame::default()
            };
            assert_eq!(
                compute_skill_gift(data, &game, None),
                0,
                "7.36+ passive innate {innate} must not inflate spent/gift for {hero}"
            );
            let h = recommend_skill_up_gsi_for_arch(data, &game, &[], None)
                .unwrap_or_else(|| panic!("{hero} with 7.36+ innate {innate} must produce skill hint"));
            assert_ne!(
                h.ability_id, innate,
                "{hero} must never recommend passive innate {innate}"
            );
        }

        // 3) Cross-31-hero sweep (explicitly including `lina_magic_fiery` & `invoker_magic_alacrity`).
        let mut checked_lina_fiery = false;
        let mut checked_invoker_alacrity = false;
        assert_eq!(db.raw.heroes.len(), 31, "Midway DB must have all 31 heroes");
        for hero in &db.raw.heroes {
            let order: Vec<String> = data
                .skills
                .get(&hero.npc)
                .and_then(|v| v.get("o"))
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            // Ensure we have 3 synthetic/real basics + 1 ult for every hero in the 31-hero roster.
            let archetypes_to_test: Vec<Option<&str>> = if hero.build_archetypes.is_empty() {
                vec![None]
            } else {
                hero.build_archetypes.iter().map(|a| Some(a.id.as_str())).collect()
            };
            for arch_id in archetypes_to_test {
                if arch_id == Some("lina_magic_fiery") {
                    checked_lina_fiery = true;
                }
                if arch_id == Some("invoker_magic_alacrity") {
                    checked_invoker_alacrity = true;
                }
                let arch_order = arch_id.and_then(|id| db.arch_skill_order(&hero.npc, id));
                let mut unique_order: Vec<String> = Vec::new();
                for s in order.iter().chain(arch_order.into_iter().flatten()) {
                    if !unique_order.contains(s) {
                        unique_order.push(s.clone());
                    }
                }
                let mut skills = Vec::new();
                for (idx, sname) in unique_order.iter().take(3).enumerate() {
                    skills.push(Skill {
                        name: sname.clone(),
                        level: if idx == 0 { 1 } else { 0 },
                        ult: false,
                        passive: false,
                        active: idx == 0,
                    });
                }
                while skills.len() < 3 {
                    let i = skills.len();
                    skills.push(Skill {
                        name: format!("{}_synthetic_basic_{i}", hero.npc.trim_start_matches("npc_dota_hero_")),
                        level: 0,
                        ult: false,
                        passive: false,
                        active: true,
                    });
                }
                // Inject a 7.36+ passive innate without "innate" in its name.
                skills.push(Skill {
                    name: format!("{}_passive_trait", hero.npc.trim_start_matches("npc_dota_hero_")),
                    level: 1,
                    ult: false,
                    passive: true,
                    active: true,
                });
                let ult_name = unique_order
                    .get(3)
                    .cloned()
                    .unwrap_or_else(|| format!("{}_synthetic_ult", hero.npc.trim_start_matches("npc_dota_hero_")));
                skills.push(Skill {
                    name: ult_name,
                    level: 0,
                    ult: true,
                    passive: false,
                    active: false,
                });
                let game = MomGame {
                    hero: hero.npc.clone(),
                    level: 6,
                    skills,
                    ..MomGame::default()
                };
                let hint = recommend_skill_up_gsi_for_arch(data, &game, &[], arch_order);
                assert!(
                    hint.is_some(),
                    "Hero {} (arch {:?}) failed to produce Lv6 skill-up hint",
                    hero.npc,
                    arch_id
                );
            }
        }
        assert!(checked_lina_fiery, "must explicitly cover lina_magic_fiery");
        assert!(checked_invoker_alacrity, "must explicitly cover invoker_magic_alacrity");

        // 4) `skill_gift > 0` compensation when souvenirs/visitors grant bonus skill levels.
        let gifted_lv5 = MomGame {
            hero: "npc_dota_hero_kunkka".into(),
            level: 5,
            skills: vec![
                Skill { name: "kunkka_torrent".into(), level: 3, ult: false, passive: false, active: true },
                Skill { name: "kunkka_tidebringer".into(), level: 3, ult: false, passive: false, active: true },
                Skill { name: "kunkka_x_marks_the_spot".into(), level: 0, ult: false, passive: false, active: false },
                Skill { name: "kunkka_ghostship".into(), level: 0, ult: true, passive: false, active: false },
            ],
            ..MomGame::default()
        };
        let gift = compute_skill_gift(data, &gifted_lv5, kunkka_arch_order);
        assert_eq!(gift, 1, "6 spent at Lv5 must record gift = 1");
        let mut gifted_lv6 = gifted_lv5;
        gifted_lv6.level = 6;
        assert!(
            recommend_skill_up_gsi_for_arch_with_gift(data, &gifted_lv6, &[], kunkka_arch_order, 0).is_none(),
            "without gift compensation, 6 spent at Lv6 undercounts free == 0"
        );
        let hint_with_gift = recommend_skill_up_gsi_for_arch_with_gift(
            data,
            &gifted_lv6,
            &[],
            kunkka_arch_order,
            gift,
        )
        .expect("with gift == 1, Lv6 with 6 spent must recover free == 1 and emit hint");
        assert!(matches!(hint_with_gift.key_label.as_str(), "Q" | "W" | "E" | "R"));
    }

    #[test]
    fn v035_skill_up_live_plus_ground_truth_strictly_matches_visible_slots() {
        use crate::core::midway::mom::game::{Game as MomGame, Skill};

        let data = embedded_mom_data_zh();
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");
        let kunkka_arch_order = db.arch_skill_order("npc_dota_hero_kunkka", "kunkka_magic_ship");

        // 1) Synthetic ground-truth fallback: GSI derives free == 0 (spent=6 at Lv6),
        //    but live HUD shows gold `+` strictly on E (slot 2 of 5-slot HUD).
        let game_zero_free = MomGame {
            hero: "npc_dota_hero_kunkka".into(),
            level: 6,
            skills: vec![
                Skill { name: "kunkka_torrent".into(), level: 3, ult: false, passive: false, active: true },
                Skill { name: "kunkka_tidebringer".into(), level: 3, ult: false, passive: false, active: true },
                Skill { name: "kunkka_x_marks_the_spot".into(), level: 0, ult: false, passive: false, active: false },
                Skill { name: "kunkka_admirals_rum".into(), level: 1, ult: false, passive: true, active: true },
                Skill { name: "kunkka_ghostship".into(), level: 0, ult: true, passive: false, active: false },
            ],
            ..MomGame::default()
        };
        let only_e_plus = vec![NormRect { x: 0.471, y: 0.870, w: 0.012, h: 0.014 }];
        let fb_e = recommend_skill_up_gsi_for_arch_with_live_plus(
            data,
            &game_zero_free,
            &[],
            kunkka_arch_order,
            0,
            &only_e_plus,
            1920,
            1080,
        )
        .expect("live `+` on E must trigger ground-truth fallback and pick E");
        assert_eq!(fb_e.key_label, "E", "must strictly pick the slot with visible `+`");

        // 2) If `+` only aligns to a maxed/unlearnable skill (W=4 at Lv6), strictly return None.
        let mut game_w_maxed = game_zero_free.clone();
        game_w_maxed.skills[1].level = 4;
        let only_w_plus = vec![NormRect { x: 0.440, y: 0.870, w: 0.012, h: 0.014 }];
        assert!(
            recommend_skill_up_gsi_for_arch_with_live_plus(
                data,
                &game_w_maxed,
                &[],
                kunkka_arch_order,
                0,
                &only_w_plus,
                1920,
                1080,
            )
            .is_none(),
            "must never recommend a maxed skill even if `+` appears on its slot"
        );
    }

    #[test]
    fn v035_eldritch_cursed_part_parsing_overlay_and_plan_protection() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::build::Build;
        use crate::core::midway::mom::plan::{plan, Kind};
        use crate::core::midway::mom::read::{Aug, Column, Part as ShopPart};
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::HashMap;

        let mom_data = embedded_mom_data_zh();
        let tongue = build_zh_tongue(mom_data).expect("zh tongue");
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway db");

        // 1) Pure red-bar titleless `邪异` (`ELDRITCH`) parsing in `mom::read::read`:
        //    both `商店物品价格: +2%` and negative stat `移动速度: -8` / `护甲: -6`.
        let raw_shop = vec![
            Line { s: "刷新商店 100".into(), x: 0.49, y: 0.82, w: 0.08, h: 0.02, raw: String::new() },
            Line { s: "回音战刃".into(), x: 0.226, y: 0.115, w: 0.06, h: 0.016, raw: String::new() },
            Line { s: "总计 2,700".into(), x: 0.221, y: 0.220, w: 0.06, h: 0.014, raw: String::new() },
            // Part 1: Ogre Axe with pure `邪异` (`商店物品价格: +2%`)
            Line { s: "食人魔之斧".into(), x: 0.230, y: 0.285, w: 0.06, h: 0.014, raw: String::new() },
            Line { s: "1,000".into(), x: 0.230, y: 0.302, w: 0.03, h: 0.012, raw: String::new() },
            Line { s: "商店物品价格: +2%".into(), x: 0.215, y: 0.348, w: 0.09, h: 0.012, raw: String::new() },
            Line { s: "邪异".into(), x: 0.250, y: 0.382, w: 0.02, h: 0.011, raw: String::new() },
            // Part 2: Broadsword with pure `邪异` (`移动速度: -8`)
            Line { s: "阔剑".into(), x: 0.230, y: 0.440, w: 0.04, h: 0.014, raw: String::new() },
            Line { s: "1,000".into(), x: 0.230, y: 0.458, w: 0.03, h: 0.012, raw: String::new() },
            Line { s: "移动速度: -8".into(), x: 0.215, y: 0.502, w: 0.07, h: 0.012, raw: String::new() },
            Line { s: "邪异".into(), x: 0.250, y: 0.538, w: 0.02, h: 0.011, raw: String::new() },
        ];
        let sc = Screen {
            ar: 16.0 / 9.0,
            lines: tongue.screen(raw_shop),
            pins: vec![],
            icons: vec![],
        };
        let parsed_shop = crate::core::midway::mom::read::read(
            mom_data,
            &sc,
            "npc_dota_hero_kunkka",
            &[],
            1.0,
        );
        let echo_col = parsed_shop
            .cols
            .iter()
            .find(|c| c.id == "item_echo_sabre")
            .expect("echo sabre column parsed");
        let ogre = echo_col
            .parts
            .iter()
            .find(|p| p.id == "item_ogre_axe")
            .expect("ogre axe part parsed");
        let broadsword = echo_col
            .parts
            .iter()
            .find(|p| p.id == "item_broadsword")
            .expect("broadsword part parsed");
        assert!(
            ogre.eldritch.as_deref().is_some_and(|s| s.contains("+2%")),
            "Ogre Axe must parse pure eldritch `+2%` curse, got: {:?}",
            ogre.eldritch
        );
        assert!(ogre.is_cursed(), "pure eldritch part must report is_cursed() == true");
        assert!(
            broadsword.eldritch.as_deref().is_some_and(|s| s.contains("-8")),
            "Broadsword must parse pure eldritch `-8` curse, got: {:?}",
            broadsword.eldritch
        );
        assert!(broadsword.is_cursed());

        // 2) Hybrid cursed part (`aug.pen.is_some()`) also reports `is_cursed() == true`.
        let hybrid_part = ShopPart {
            id: "item_ogre_axe".into(),
            price: 1000,
            owned: false,
            y: 0.28,
            end: 0.38,
            aug: Some(Aug {
                id: "item_extra_charge".into(),
                tier: 2,
                pen: Some("护甲: -6".into()),
            }),
            eldritch: None,
            seen: true,
        };
        assert!(hybrid_part.is_cursed());

        // 3) Overlay protection:
        //    - Column with unowned cursed part MUST suppress whole-column `TargetFinished` & `SuggestPin`
        //    - Clean unowned part in the SAME column STILL emits `TargetPart`
        //    - Cursed part itself emits ZERO `TargetPart`
        let stars: HashSet<String> = ["item_echo_sabre".to_string()].into_iter().collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_kunkka",
            Archetype::Physical,
            &[],
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let mixed_col_analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(3000),
                cols: vec![Column {
                    id: "item_echo_sabre".into(),
                    total: 2500,
                    x: 0.256,
                    pinned: Some(false),
                    sure: true,
                    parts: vec![
                        ShopPart {
                            id: "item_ogre_axe".into(),
                            price: 1000,
                            owned: false,
                            y: 0.28,
                            end: 0.38,
                            aug: None,
                            eldritch: Some("商店物品价格: +2%".into()),
                            seen: true,
                        },
                        ShopPart {
                            id: "item_broadsword".into(),
                            price: 1000,
                            owned: false,
                            y: 0.44,
                            end: 0.50,
                            aug: None,
                            eldritch: None,
                            seen: true,
                        },
                    ],
                    ..Default::default()
                }],
                reroll: Some((100, 0)),
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            round: Some((4, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };
        // 3) Overlay behavior (v0.3.5 owner rule):
        //    - Left-column cursed items are already bright red in Dota 2, so they remain normally
        //      recommended with normal recipe priority borders (no extra red frame/badge).
        //    - `cursed` metadata is still tracked accurately for tests/diagnostics.
        let scene_mixed = build_mom_overlay_scene_full(
            &mixed_col_analysis, &db, &board, &[], 3000, true, 0, None, 4, 6, &[], Some(3),
        );
        let fin_boxes: Vec<&OverlayBox> = scene_mixed
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::TargetFinished)
            .collect();
        assert_eq!(
            fin_boxes.len(),
            1,
            "column with unowned cursed part must still recommend normally; got: {:?}",
            scene_mixed.boxes
        );
        assert!(
            fin_boxes[0].cursed,
            "whole-column buy containing unowned cursed part must set cursed == true"
        );

        // 4) Unaffordable column (1200g < 2500g): cursed part gets `cursed: true`, clean part gets `cursed: false`.
        let scene_parts = build_mom_overlay_scene_full(
            &mixed_col_analysis, &db, &board, &[], 1200, true, 0, None, 4, 6, &[], Some(3),
        );
        let part_boxes: Vec<&OverlayBox> = scene_parts
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::TargetPart)
            .collect();
        assert_eq!(
            part_boxes.len(),
            2,
            "both cursed and clean affordable parts should highlight; got: {:?}",
            scene_parts.boxes
        );
        assert!(
            part_boxes.iter().any(|b| b.cursed && (b.rect.y - (0.28 + 0.014 - 0.028)).abs() < 0.02),
            "cursed ogre_axe part must have cursed == true"
        );
        assert!(
            part_boxes.iter().any(|b| !b.cursed && (b.rect.y - (0.44 + 0.014 - 0.028)).abs() < 0.02),
            "clean broadsword part must have cursed == false"
        );

        // 5) `mom::plan::plan` recommends cursed columns normally instead of silently skipping them.
        let build = Build {
            goals: vec![crate::core::midway::mom::build::Goal {
                id: "item_echo_sabre".into(),
                points: 10.0,
                need: 2500,
                share: 0.0,
                by: 6,
                new: false,
            }],
            ..Build::default()
        };
        let ctx = Ctx {
            hero: "npc_dota_hero_kunkka".into(),
            diff: 6,
            round: 4,
            gold: 3000,
            factor: 1.0,
            cap: 9,
            lives: Some(3),
            ..Ctx::default()
        };
        let steps_mixed = plan(mom_data, &ctx, &build, &mixed_col_analysis.shop, &[]);
        assert!(
            steps_mixed
                .iter()
                .any(|s| matches!(s.kind, Kind::Item | Kind::Finish) && s.id == "item_echo_sabre"),
            "mom::plan should recommend column normally even with eldritch part; got: {steps_mixed:?}"
        );
    }

    #[test]
    fn v035_second_bracer_multi_copy_intermediate_and_priority_tiers() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::build::Build;
        use crate::core::midway::mom::plan::{plan, Kind};
        use crate::core::midway::mom::read::{Column, Part as ShopPart, ShopRead};
        use crate::core::midway::mom_engine::Ctx;
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::{HashMap, HashSet};

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded db");
        let mom_data = embedded_mom_data_zh();

        // 1. Bag already holds 1× `item_bracer`, `item_treads_of_ermacor` (needs 2× Bracer) is starred.
        //    Shop shows `item_bracer` column (total 505g) with parts `item_circlet` + `item_gauntlets`.
        //    Must highlight the WHOLE `item_bracer` column header (`TargetFinished`), NOT split into parts!
        let bag_one_bracer = vec!["item_bracer".to_string()];
        let stars: HashSet<String> = [
            "item_treads_of_ermacor".to_string(),
            "item_greater_crit".to_string(),
        ]
        .into_iter()
        .collect();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_kunkka",
            Archetype::Physical,
            &bag_one_bracer,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let analysis = MomFrameAnalysis {
            shop: ShopRead {
                open: true,
                unread: 0,
                gold: Some(1200),
                cols: vec![
                    Column {
                        id: "item_bracer".into(),
                        total: 505,
                        x: 0.256,
                        pinned: Some(false),
                        sure: true,
                        parts: vec![
                            ShopPart {
                                id: "item_circlet".into(),
                                price: 155,
                                owned: false,
                                y: 0.28,
                                end: 0.34,
                                aug: None,
                                eldritch: None,
                                seen: true,
                            },
                            ShopPart {
                                id: "item_gauntlets".into(),
                                price: 140,
                                owned: false,
                                y: 0.36,
                                end: 0.42,
                                aug: None,
                                eldritch: None,
                                seen: true,
                            },
                        ],
                        ..Default::default()
                    },
                    Column {
                        id: "item_lesser_crit".into(),
                        total: 1950,
                        x: 0.413,
                        pinned: Some(false),
                        sure: true,
                        parts: vec![ShopPart {
                            id: "item_blades_of_attack".into(),
                            price: 450,
                            owned: false,
                            y: 0.28,
                            end: 0.34,
                            aug: None,
                            eldritch: None,
                            seen: true,
                        }],
                        ..Default::default()
                    },
                ],
                reroll: Some((100, 0)),
                ..Default::default()
            },
            raw_reward: None,
            reward: None,
            hero_pick_scan: None,
            perk_modal_scan: None,
            socket_picker_scan: None,
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            round: Some((3, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
            hud_plus_buttons: vec![],
        };

        let scene = build_mom_overlay_scene_full(
            &analysis,
            &db,
            &board,
            &bag_one_bracer,
            1200,
            true,
            0,
            None,
            3,
            6,
            &[],
            Some(3),
        );
        let bracer_header: Vec<&OverlayBox> = scene
            .boxes
            .iter()
            .filter(|b| {
                b.kind == HighlightKind::TargetFinished
                    && b.sub_label_zh.as_deref().is_some_and(|s| s.contains("护腕"))
            })
            .collect();
        assert_eq!(
            bracer_header.len(),
            1,
            "2nd Bracer must highlight whole column header TargetFinished; got: {:?}",
            scene.boxes
        );
        assert!(
            !bracer_header[0].secondary,
            "Ermacor (started/cheaper rem_gold) should be primary (secondary == false); got: {:?}",
            bracer_header[0]
        );
        assert!(
            !scene
                .boxes
                .iter()
                .any(|b| b.kind == HighlightKind::TargetPart && (b.rect.x - (0.256 - 0.068)).abs() < 0.02),
            "2nd Bracer column must NOT fragment into Circlet/Gauntlets TargetPart boxes; got: {:?}",
            scene.boxes
        );

        // 2. Secondary starred target (`item_greater_crit` via `item_broadsword`) stays VISIBLE with `secondary: true`!
        let sec_boxes: Vec<&OverlayBox> = scene
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::TargetPart && b.label_zh.contains("代达罗斯"))
            .collect();
        assert_eq!(
            sec_boxes.len(),
            1,
            "secondary starred target part must remain visible; got: {:?}",
            scene.boxes
        );
        assert!(
            sec_boxes[0].secondary,
            "non-primary starred target part must have secondary == true; got: {:?}",
            sec_boxes[0]
        );

        // 3. `mom::plan::plan` also buys the 2nd Bracer whole column when bag has 1× Bracer!
        let build = Build {
            goals: vec![crate::core::midway::mom::build::Goal {
                id: "item_treads_of_ermacor".into(),
                points: 10.0,
                need: 2000,
                share: 0.0,
                by: 6,
                new: false,
            }],
            ..Build::default()
        };
        let ctx = Ctx {
            hero: "npc_dota_hero_kunkka".into(),
            diff: 6,
            round: 3,
            gold: 1200,
            factor: 1.0,
            cap: 9,
            bag: bag_one_bracer.clone(),
            lives: Some(3),
            ..Ctx::default()
        };
        let steps = plan(mom_data, &ctx, &build, &analysis.shop, &[]);
        assert!(
            steps
                .iter()
                .any(|s| matches!(s.kind, Kind::Item | Kind::Finish) && s.id == "item_bracer"),
            "mom::plan must buy 2nd Bracer whole column when Ermacor needs 2× Bracer; got: {steps:?}"
        );

        // 4. Once bag already holds 2× `item_bracer`, `item_bracer` is NO LONGER highlighted!
        let bag_two_bracers = vec!["item_bracer".to_string(), "item_bracer".to_string()];
        let board_two = build_recommendation_board(
            &db,
            "npc_dota_hero_kunkka",
            Archetype::Physical,
            &bag_two_bracers,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        let scene_two = build_mom_overlay_scene_full(
            &analysis,
            &db,
            &board_two,
            &bag_two_bracers,
            1200,
            true,
            0,
            None,
            3,
            6,
            &[],
            Some(3),
        );
        assert!(
            !scene_two
                .boxes
                .iter()
                .any(|b| b.sub_label_zh.as_deref().is_some_and(|s| s.contains("护腕"))),
            "owning 2× Bracer must turn off Bracer highlight; got: {:?}",
            scene_two.boxes
        );
    }
}
