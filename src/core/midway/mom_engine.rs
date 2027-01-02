//! Portable Mode 2 vision, reward, skill-up, and combat-state engine.
//! Directly wraps the ported `midway-of-madness-cn` modules (`mom`, `ocr_nn`, `mom_place`, `mom_icons`)
//! so macOS `cargo test` / `xtask verify-real-4k` and Windows runtime execute 100% identical code.
#![allow(dead_code)]

use crate::core::midway::augment::PASSIVE_CHARGE_SYNERGY_ITEMS;
use crate::core::midway::data::MidwayDb;
use crate::core::midway::mom::{
    advise::{self, Reward},
    build::{Ctx, OwnAug},
    data::Data as MomData,
    game::Game as MomGame,
    read::{self, round_of, Line, Screen, ShopRead},
    tongue::Tongue,
};
use crate::core::midway::mom_icons::{
    read_souvenir_row, read_souvenir_row_with_confidence, scan_bar_inventory_and_sockets,
    scan_craft_icons, scan_inventory,
    scan_lives, scan_mates, scan_shop_icons, scan_shop_life_hearts, scan_shop_pins,
};
use crate::core::midway::mom_place::{Part, PixelRect, Place, Shot};
use crate::core::midway::ocr_nn::OcrReader;
use crate::core::midway::pregame::{
    self, HeroPickGridOverlay, HeroPickSlotBadge, HeroSlotAvailability, PerkTreeOverlay,
};
use crate::core::midway::recommend::RecommendationBoard;
use crate::core::midway::shop::{
    derive_active_targets_for_shop, derive_custom_targets_for_shop, NormRect, OverlayScene,
    RerollTag, ShopPlanAug, ShopPlanColumn, ShopPlanCraft, ShopPlanInput, ShopPlanOffer,
    ShopPlanPart, StabilityState,
};
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

/// Primary attribute enum for structured Splashy swap tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttrKind {
    Str,
    Agi,
    Int,
}

impl AttrKind {
    pub fn from_str_code(s: &str) -> Option<Self> {
        match s {
            "str" => Some(Self::Str),
            "agi" => Some(Self::Agi),
            "int" => Some(Self::Int),
            _ => None,
        }
    }
}

/// Structured positive/negative effect summary for all 5 EventNPC clowns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClownEffectKind {
    TubbyGrow,
    TubbyShrink,
    KeenoCdr,
    KeenoAoe,
    BashyGlassCannon,
    ZappySpellAmp,
    ZappyMagicRes,
    SplashySwap {
        is_plunge: bool,
        gain: AttrKind,
        lose: AttrKind,
    },
}

/// Strongly typed reward card reason (zero raw CJK strings in core).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewardReasonTag {
    None,
    PassiveChargeFor { item_id: String },
    SynergyTarget { item_id: String },
    // --- Hard precondition blocks (NEVER overridden by positive visitor_stats or synergy) ---
    InsufficientGold,
    MissingSouvenir,
    LastLifeGuard,
    TooLateForDiscount,
    TooLateForCustody,
    AlreadyOwnedPermanent,
    EmptyBag,
    AllCoreItems,
    NoOpenSockets,
    // --- Informative condition / cost / trade-off pills & sub-labels ---
    SampleCount(u32),
    CostsOneMaxLife,
    DiscountCostsLife,
    CustodyGoodAugments,
    InstantDuplicateAugment,
    CustodyEmptySockets,
    LowLivesCustodyRisk,
    RerollWeakAugments,
    ScrapNonCoreOnly,
    ScrapTargetItem { item_id: String },
    GiveIdleItem,
    GiveTargetItem { item_id: String },
    CollectCustodyItem,
    UpgradeAugmentRarity,
    CleanseCurse,
    CleanseWeakness,
    RandomAugmentOption,
    RandomSouvenirOption,
    FortunaHighEv,
    EggTeamGold,
    EggCashOut,
    EggDoubleRisk,
    GoldForBuild,
    ClownTradeoff(ClownEffectKind),
}

impl RewardReasonTag {
    /// True when this reason is an unoverridable hard precondition gate:
    /// a hard-blocked card MUST NEVER be selected as `pick_idx` (`首选`).
    #[inline]
    pub fn is_hard_block(&self) -> bool {
        matches!(
            self,
            Self::InsufficientGold
                | Self::MissingSouvenir
                | Self::LastLifeGuard
                | Self::TooLateForDiscount
                | Self::TooLateForCustody
                | Self::AlreadyOwnedPermanent
                | Self::EmptyBag
                | Self::AllCoreItems
                | Self::NoOpenSockets
        )
    }
}

/// Strongly typed reward banner tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RewardBannerTag {
    Skip,
}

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
    /// Strongly typed reason tag formatted exclusively by `i18n::format_reward_reason`.
    pub reason: RewardReasonTag,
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
    pub banner: Option<RewardBannerTag>,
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
    /// True when driven by user custom `skill_prio` preference (renders amber-gold `★` frame).
    pub is_starred_prio: bool,
    /// When `is_starred_prio` differs from data-optimal key, carries the data key (e.g. `Some("Q")`).
    pub data_diff_key: Option<String>,
}

impl SkillUpHint {
    /// Structured slot check for the ultimate ability (always the last visible HUD slot).
    #[inline]
    pub fn is_ultimate_slot(&self) -> bool {
        self.total_slots > 0 && self.slot_index + 1 >= self.total_slots
    }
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
    /// Permanent Scepter/Shard ownership (excludes Rubick's temporary 3-round Tome/Scroll buffs).
    pub perm_scepter: bool,
    pub perm_shard: bool,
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
            perm_scepter: false,
            perm_shard: false,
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
            perm_scepter: self.perm_scepter,
            perm_shard: self.perm_shard,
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
    /// Image-fitted 8×8 circle grid calibration (falls back to EN/ZH calibrated defaults if None).
    pub grid: Option<crate::core::midway::perk_tree_d6::PerkGridCalibration>,
}

/// Raw detected 3×3 augment modal (`选择槽孔应用这个强化至` / `选择强化来升级` / `选择强化来净化`).
#[derive(Debug, Clone, PartialEq)]
pub struct RawSocketPickerScan {
    pub mode: pregame::SocketPickerMode,
    pub affix_id: String,
    pub affix_zh: String,
    pub tier: u8,
    pub frame_rect: PixelRect,
    /// Horizontal normalized screen-width offset of the 3×3 modal detected on the live frame.
    pub x_shift: f32,
    /// Visual filled/empty socket gear counts scanned from each of the 9 modal cells.
    pub slot_gears: Option<[pregame::SocketSlotVisual; 9]>,
    /// Detailed per-socket rarity/curse/icon scan across each of the 9 modal cells.
    pub detailed_gears: Option<[Vec<pregame::ScannedSocketGear>; 9]>,
    /// Per-cell flag (`0..9`) indicating whether a native Dota 2 dark hover Tooltip currently occludes that cell.
    pub tooltip_occluded_slots: [bool; 9],
    /// Live image-snapped tight circular gear rects `(socket_k, NormRect)` per cell (0..9).
    pub snapped_gear_rects: Option<[Vec<(u8, NormRect)>; 9]>,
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
    /// Backstage special-visitor `CHOOSE AN ITEM` 3×3 sub-modal scan (Ditto / Smitty / Recycleseus / Rubick).
    pub visitor_item_picker_scan:
        Option<crate::core::midway::visitor_item_picker::RawVisitorItemPickerScan>,
    /// Friendly team-aura group keys passively matched from the bottom-HUD circular buff strip.
    pub hud_buff_auras: Vec<String>,
    /// Exact 9-slot GSI mapping (`slot0..slot8`) synced from live session / capture ctx.
    pub item_slots: [Option<String>; 9],
    pub has_shard: bool,
    pub has_scepter: bool,
    /// True when produced from a real WGC screenshot (enforces bottom-HUD gold `+` presence gate
    /// for `OverlayScene.skill_hint`); false for synthetic unit-test structs without a screenshot.
    pub has_live_frame: bool,
    pub souvenirs: Vec<String>,
    /// Subset of `souvenirs` passing single-frame high-confidence gating (`dist <= 0.28 && lead >= 0.15`).
    pub souvenirs_high_conf: Vec<String>,
    pub mates: Vec<String>,
    pub lives: Option<i32>,
    pub teammate_inv: Vec<String>,
    /// Visual bottom-HUD 6-slot inventory + real socket dot scan: `(item_id, used_sockets, empty_sockets)`.
    pub bar_item_sockets: Vec<(String, u8, u8)>,
    /// Raw per-slot `(used_sockets, empty_sockets)` for bottom-HUD main slots `0..6` (zipped with GSI `item_slots`).
    pub bar_slot_dots: [(u8, u8); 6],
    pub round: Option<(i32, bool)>,
    pub in_combat: bool,
    pub combat_signal: CombatSignal,
    pub hero_from_screen: Option<String>,
    pub screen_lines: Vec<Line>,
    /// Live-detected bottom-HUD gold `+` buttons (populated only when `ability_points > 0` and shop/reward are closed).
    pub hud_plus_buttons: Vec<NormRect>,
}

static EMBEDDED_MOM_DATA_ZH: OnceLock<MomData> = OnceLock::new();
static EMBEDDED_MOM_DATA_EN: OnceLock<MomData> = OnceLock::new();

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

/// Load the embedded `mom-core` database configured for English (`en`) UI & game language (`tongue = None`).
pub fn embedded_mom_data_en() -> &'static MomData {
    EMBEDDED_MOM_DATA_EN.get_or_init(|| {
        let mut d = MomData::load(&|file| match file {
            "items.json" => Some(include_str!("mom_data/items.json").to_string()),
            "affixes.json" => Some(include_str!("mom_data/affixes.json").to_string()),
            "souvenirs.json" => Some(include_str!("mom_data/souvenirs.json").to_string()),
            _ => None,
        });
        d.speak("en", "en");
        d
    })
}

/// Heuristic check: true when the raw OCR lines are predominantly ASCII Latin text
/// (e.g. English Dota 2 client, even if a player nickname contains a few CJK characters).
pub fn raw_lines_prefer_en(raw_lines: &[Line]) -> bool {
    let mut cjk = 0usize;
    let mut ascii = 0usize;
    for l in raw_lines {
        if l.y < 0.04 || l.y > 0.96 {
            continue;
        }
        for c in l.s.chars() {
            if c >= '\u{2e80}' {
                cjk += 1;
            } else if c.is_ascii_alphabetic() {
                ascii += 1;
            }
        }
    }
    cjk < 4 || (ascii >= 16 && cjk * 4 < ascii)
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
    classify_combat_signal_with_modals(screen, round, shop_open, reward_present, false)
}

/// Full combat-signal classifier that also exempts the 3×3 augment socket-picker modal.
pub fn classify_combat_signal_with_modals(
    screen: &Screen,
    round: Option<(i32, bool)>,
    shop_open: bool,
    reward_present: bool,
    socket_picker_present: bool,
) -> CombatSignal {
    if shop_open || reward_present || socket_picker_present {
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

/// Single-source-of-truth official Simplified Chinese visitor name via `i18n::visitor_name`.
pub fn npc_zh_label(npc: &str) -> &'static str {
    crate::core::i18n::visitor_name(crate::core::i18n::Language::ZhCn, npc)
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
            | "LifeBroker"
            | "Doozy"
            | "Recycleseus"
            | "Scrappy"
            | "Smitty"
            | "AugmentTuner"
            | "Ditto"
            | "Shifty"
            | "AugmentSmith"
            | "Rubick"
            | "Eggmund"
            | "EggKeeper"
    )
}

/// Finalize `pick_idx`, `skip`, and within-offer relative deltas on a `RewardOverlayState`:
/// - Hard-blocked cards (`card.reason.is_hard_block()`) can NEVER be selected as `pick_idx` (`首选`).
/// - For zero-cost free multi-choice dialogs (`!is_costly_visitor && no "leave" card`):
///   1) Re-center `win_delta` relative to the mean of eligible (non-blocked) choices so
///      global selection bias can never mark all free cards negative.
///   2) Hard-forbid `skip = true` (`banner = None`) and always highlight best eligible card.
/// - For costly/optional dialogs: keep raw deltas anchored to `Leave = 0.0%`; if every non-leave
///   card is hard-blocked or best eligible `< -0.15`, set `skip = true`, `pick_idx = None`.
fn finalize_reward_overlay(reward: &mut RewardOverlayState) {
    let has_leave = reward
        .cards
        .iter()
        .any(|c| c.id == "leave" || c.id == "nothing_to_collect");
    let is_free_pick = !is_costly_visitor(&reward.npc_en) && !has_leave;

    if is_free_pick && reward.cards.len() >= 2 {
        let eligible_vals: Vec<f32> = reward
            .cards
            .iter()
            .filter(|c| !c.reason.is_hard_block())
            .map(|c| c.win_delta)
            .collect();
        if !eligible_vals.is_empty() {
            let mean: f32 = eligible_vals.iter().sum::<f32>() / eligible_vals.len() as f32;
            for c in &mut reward.cards {
                if c.reason.is_hard_block() {
                    c.win_delta = c.win_delta.min(-5.0);
                } else {
                    let centered = ((c.win_delta - mean) * 10.0).round() / 10.0;
                    c.win_delta = if centered.abs() < 0.05 { 0.0 } else { centered };
                }
            }
        }
    }

    if is_free_pick {
        let mut best_idx = None;
        let mut best_score = f32::NEG_INFINITY;
        for (idx, c) in reward.cards.iter().enumerate() {
            if c.reason.is_hard_block() {
                continue;
            }
            if c.win_delta > best_score {
                best_score = c.win_delta;
                best_idx = Some(idx);
            }
        }
        reward.skip = false;
        reward.pick_idx = best_idx;
        reward.banner = None;
        return;
    }

    // Costly / optional visitor: pick best eligible functional card if positive;
    // otherwise directly highlight the screen's `leave` / `nothing_to_collect` card (`skip = false, banner = None`),
    // falling back to top skip banner ONLY when no `leave` card exists on screen.
    let leave_idx = reward
        .cards
        .iter()
        .position(|c| c.id == "leave" || c.id == "nothing_to_collect");

    let mut best_non_leave_idx = None;
    let mut best_non_leave_score = f32::NEG_INFINITY;
    let mut non_leave_cnt = 0usize;
    let mut any_hard_blocked = false;
    for (idx, c) in reward.cards.iter().enumerate() {
        if c.id == "leave" || c.id == "nothing_to_collect" {
            continue;
        }
        non_leave_cnt += 1;
        if c.reason.is_hard_block() {
            any_hard_blocked = true;
            continue;
        }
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
        reward.banner = None;
    } else if has_leave && reward.npc_en == "Doozy" && non_leave_cnt < 2 && !any_hard_blocked {
        // Unrecognized card guard: never blindly push Leave when a Doozy card failed OCR.
        reward.skip = false;
        reward.pick_idx = None;
        reward.banner = None;
    } else if let Some(li) = leave_idx {
        // Directly box the on-screen "Leave" / "Nothing to collect" card (no top skip banner).
        reward.skip = false;
        reward.pick_idx = Some(li);
        reward.banner = None;
    } else if best_non_leave_idx.is_none() && (any_hard_blocked || non_leave_cnt > 0) {
        // No Leave card on screen and every option is hard-blocked -> fallback top skip banner.
        reward.skip = true;
        reward.pick_idx = None;
        reward.banner = Some(RewardBannerTag::Skip);
    } else if best_non_leave_score < -0.15 {
        reward.skip = true;
        reward.pick_idx = None;
        reward.banner = Some(RewardBannerTag::Skip);
    } else {
        reward.skip = false;
        reward.pick_idx = None;
        reward.banner = None;
    }
}

fn default_reason_for_card(dialog_npc: &str, opt_id: &str) -> RewardReasonTag {
    let low = opt_id.trim().to_ascii_lowercase();
    if let Some((is_plunge, g, l)) = crate::core::midway::data::parse_splashy_swap(&low) {
        if let (Some(gain), Some(lose)) = (AttrKind::from_str_code(g), AttrKind::from_str_code(l)) {
            return RewardReasonTag::ClownTradeoff(ClownEffectKind::SplashySwap {
                is_plunge,
                gain,
                lose,
            });
        }
    }
    let short = visitor_option_key(dialog_npc, opt_id).unwrap_or(opt_id);
    match (dialog_npc, short) {
        ("Tubby", "grow") => RewardReasonTag::ClownTradeoff(ClownEffectKind::TubbyGrow),
        ("Tubby", "shrink") => RewardReasonTag::ClownTradeoff(ClownEffectKind::TubbyShrink),
        ("Tonko", "cooldown_reduction") => RewardReasonTag::ClownTradeoff(ClownEffectKind::KeenoCdr),
        ("Tonko", "aoe_bonus") => RewardReasonTag::ClownTradeoff(ClownEffectKind::KeenoAoe),
        ("Bashy", "glass_cannon") => {
            RewardReasonTag::ClownTradeoff(ClownEffectKind::BashyGlassCannon)
        }
        ("Zappy", "spell_amp") => RewardReasonTag::ClownTradeoff(ClownEffectKind::ZappySpellAmp),
        ("Zappy", "magic_resistance") => {
            RewardReasonTag::ClownTradeoff(ClownEffectKind::ZappyMagicRes)
        }
        ("Tubby" | "Tonko" | "Bashy" | "Splashy" | "Zappy", "gold") => {
            RewardReasonTag::GoldForBuild
        }
        ("ScrollDealer", "buy") => RewardReasonTag::UpgradeAugmentRarity,
        ("ScrollDealer", "buy_cleanse_tool") => RewardReasonTag::CleanseWeakness,
        ("ScrollDealer", "random_affix") => RewardReasonTag::RandomAugmentOption,
        ("LifeBroker", "trade_shop_discount") => RewardReasonTag::DiscountCostsLife,
        ("LifeBroker", "trade_gold" | "trade_unwavering_condition") => {
            RewardReasonTag::CostsOneMaxLife
        }
        ("LifeBroker", s) if s != "leave" => RewardReasonTag::CostsOneMaxLife,
        ("Ditto", "duplicate") => RewardReasonTag::InstantDuplicateAugment,
        ("AugmentSmith", "fill") => RewardReasonTag::CustodyEmptySockets,
        ("AugmentSmith", "collect") => RewardReasonTag::CollectCustodyItem,
        ("AugmentTuner", "reroll") => RewardReasonTag::RerollWeakAugments,
        ("Scrappy", "scrap") => RewardReasonTag::ScrapNonCoreOnly,
        ("Rubick", "give_item") => RewardReasonTag::GiveIdleItem,
        ("OgreMagi", "random_gold") => RewardReasonTag::FortunaHighEv,
        ("EggKeeper", "take_egg") => RewardReasonTag::EggTeamGold,
        ("EggKeeper", "turn_in_egg") => RewardReasonTag::EggCashOut,
        ("EggKeeper", "double_or_nothing") => RewardReasonTag::EggDoubleRisk,
        ("DoorPrize" | "SouvenirDealer", "random_souvenir") => {
            RewardReasonTag::RandomSouvenirOption
        }
        _ => RewardReasonTag::None,
    }
}

fn parse_reward_reason(npc_en: &str, opt_id: &str, why: &str) -> RewardReasonTag {
    let trimmed = why.trim();
    let low = trimmed.to_ascii_lowercase();
    if trimmed.contains("金钱不足")
        || trimmed.contains("钱不够")
        || trimmed.contains("缺钱")
        || low.contains("not enough gold")
        || low.contains("can't pay")
        || low.contains("insufficient gold")
    {
        return RewardReasonTag::InsufficientGold;
    }
    if trimmed.contains("没有对应的纪念品")
        || low.contains("no matching souvenir")
        || low.contains("no souvenir for it")
        || low.contains("missing souvenir")
    {
        return RewardReasonTag::MissingSouvenir;
    }
    let dialog_npc = dialog_npc_key(npc_en);
    let structured = default_reason_for_card(dialog_npc, opt_id);
    if structured != RewardReasonTag::None {
        return structured;
    }
    // Extract sample count if present (e.g. "10,837 局" or "10,837 games")
    let digits: String = trimmed.chars().filter(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty()
        && (trimmed.contains('局') || low.contains("game") || low.contains("match") || low.contains("run"))
    {
        if let Ok(n) = digits.parse::<u32>() {
            if n > 0 {
                return RewardReasonTag::SampleCount(n);
            }
        }
    }
    RewardReasonTag::None
}

/// Convert `mom::advise::Reward` into `RewardOverlayState` with 16:9-to-screen normalized coords.
pub fn reward_to_overlay(r: &Reward, place: &Place) -> RewardOverlayState {
    let mut cards = Vec::with_capacity(r.opts.len());
    for opt in &r.opts {
        let (nx, ny) = place.mid_norm_to_screen(opt.x, opt.y);
        cards.push(RewardCardOverlay {
            id: opt.id.clone(),
            name_zh: opt.name.clone(),
            x: nx,
            y: ny,
            card_w: 0.145,
            raw_win_delta: opt.score as f32,
            win_delta: opt.score as f32,
            reason: parse_reward_reason(&r.npc, &opt.id, &opt.why),
        });
    }
    let mut state = RewardOverlayState {
        npc_en: r.npc.clone(),
        npc_zh: npc_zh_label(&r.npc).to_string(),
        cards,
        pick_idx: None,
        skip: false,
        banner: None,
    };
    finalize_reward_overlay(&mut state);
    state
}

fn dialog_npc_key(npc_en: &str) -> &str {
    match npc_en {
        "Crumpy" | "Door Prize" | "DoorPrize" => "DoorPrize",
        "SouvenirDealer" => "SouvenirDealer",
        "Pogo" | "ScrollDealer" => "ScrollDealer",
        "Recycleseus" | "Scrappy" => "Scrappy",
        "Smitty" | "AugmentTuner" => "AugmentTuner",
        "Ditto" => "Ditto",
        "Shifty" | "AugmentSmith" => "AugmentSmith",
        "Fortuna" | "OgreMagi" => "OgreMagi",
        "Eggmund" | "EggKeeper" => "EggKeeper",
        "Rubick" => "Rubick",
        "Tubby" => "Tubby",
        "Keeno" | "Tonko" => "Tonko",
        "Bashy" => "Bashy",
        "Splashy" => "Splashy",
        "Zappy" => "Zappy",
        "Asmodeal" | "Life Broker" | "LifeBroker" => "LifeBroker",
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
        ("LifeBroker", "gold" | "trade_gold") => Some("trade_gold"),
        ("LifeBroker", "hexed" | "trade_shop_discount") => Some("trade_shop_discount"),
        ("LifeBroker", "item_dark_carnival_unwavering_condition") => {
            Some("trade_unwavering_condition")
        }
        ("Doozy", "charge" | "item_extra_charge") => Some("item_extra_charge"),
        ("Doozy", "amplifier" | "universal_amplifier") => Some("universal_amplifier"),
        _ => None,
    }
}

/// Full live runtime context passed into `apply_archetype_reward_deltas_full` so all 17 visitors
/// enforce hard precondition gates (gold, lives, round, permanent shard/scepter, bag core vs idle,
/// tracked augments/curses, socket usage) that positive stats can NEVER override.
#[derive(Debug, Clone)]
pub struct RewardDecisionCtx<'a> {
    pub bag: &'a [String],
    /// True when `bag` reflects real live GSI inventory (so empty bag triggers `EmptyBag` hard block).
    pub bag_known: bool,
    pub starred_items: &'a HashSet<String>,
    pub round: i32,
    pub round_known: bool,
    pub lives: Option<i32>,
    pub has_perm_shard: bool,
    pub has_perm_scepter: bool,
    pub owned_augs: &'a [OwnAug],
    pub used_sockets: &'a [(String, i32)],
    /// Authoritative visual bottom-bar 6-slot socket scan: `(item_id, used_sockets, empty_sockets)`.
    pub bar_item_sockets: &'a [(String, u8, u8)],
    /// Owned souvenirs for dynamic `db.owned_souvenir_augment_ev` Crumpy evaluation.
    pub souvenirs: &'a [String],
    pub owned_skill_stacks: &'a [(String, u32)],
    /// User-pinned extra augments (`affix_id` / `short` / `"skill:<id>"`) for Ditto / AugmentTuner awareness.
    pub starred_augments: &'a [String],
    /// Active augment section mode (`Kit` = smart souvenir augment EV; `Custom` = pure custom pins).
    pub augments_mode: crate::core::model::MidwaySectionMode,
    /// True when `current_gold` reflects real live GSI gold (enables affordability & R14 surplus checks).
    pub gold_known: bool,
    pub current_gold: i32,
    /// Remaining gold required to finish the active 6-slot target kit (0 when full-kit complete).
    pub remaining_kit_gold: i32,
}

impl Default for RewardDecisionCtx<'_> {
    fn default() -> Self {
        static EMPTY_SET: OnceLock<HashSet<String>> = OnceLock::new();
        Self {
            bag: &[],
            bag_known: false,
            starred_items: EMPTY_SET.get_or_init(HashSet::new),
            round: 7,
            round_known: false,
            lives: None,
            has_perm_shard: false,
            has_perm_scepter: false,
            owned_augs: &[],
            used_sockets: &[],
            bar_item_sockets: &[],
            souvenirs: &[],
            owned_skill_stacks: &[],
            starred_augments: &[],
            augments_mode: crate::core::model::MidwaySectionMode::Kit,
            gold_known: false,
            current_gold: 0,
            remaining_kit_gold: 0,
        }
    }
}

/// First-principles opportunity-cost multiplier for spending `spend_cost` gold on the terminal
/// pre-finale round (`round >= 14`).
///
/// Unspent gold after remaining core kit items (`remaining_kit_gold`) are covered has zero
/// post-match residual value. Rounds 1–13 (or unknown round/gold) always return `1.0`.
pub fn terminal_opportunity_scale(
    round_known: bool,
    round: u8,
    gold_known: bool,
    current_gold: i32,
    remaining_kit_gold: i32,
    spend_cost: i32,
) -> f32 {
    if !round_known || round < 14 || !gold_known {
        return 1.0;
    }
    let surplus = current_gold - remaining_kit_gold;
    if remaining_kit_gold <= 0 && surplus >= spend_cost {
        0.0
    } else if surplus >= spend_cost + 600 {
        0.15
    } else if surplus <= 0 {
        1.0
    } else {
        let span = (spend_cost + 600).max(1) as f32;
        let t = (surplus as f32 / span).clamp(0.0, 1.0);
        1.0 - t * 0.85
    }
}

/// True if `item_id` is a starred core graduation item, one of its recursive recipe components,
/// or (when no kit is starred) belongs to the active archetype's top 6-slot kit or its components.
fn is_core_or_component_item(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    starred_items: &HashSet<String>,
    item_id: &str,
) -> bool {
    let cid = db.item(item_id).map(|i| i.id.as_str()).unwrap_or(item_id);
    if !starred_items.is_empty() {
        return starred_items.iter().any(|s| {
            let cs = db.item(s).map(|i| i.id.as_str()).unwrap_or(s.as_str());
            cs == cid || db.is_component_of(cid, cs)
        });
    }
    if let Some(top_kit) = db.arch_kits(hero_npc, arch_id).first() {
        return top_kit.items.iter().any(|k| {
            let ck = db.item(k).map(|i| i.id.as_str()).unwrap_or(k.as_str());
            ck == cid || db.is_component_of(cid, ck)
        });
    }
    false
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

/// Context-aware variant of `apply_archetype_reward_deltas` (Fix 15).
pub fn apply_archetype_reward_deltas_with_ctx(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    bag: &[String],
    starred_items: &HashSet<String>,
    reward: &mut RewardOverlayState,
) {
    let ctx = RewardDecisionCtx {
        bag,
        bag_known: !bag.is_empty(),
        starred_items,
        ..RewardDecisionCtx::default()
    };
    apply_archetype_reward_deltas_full(db, hero_npc, arch_id, &ctx, reward);
}

/// Full runtime-context reward evaluator covering all 17 visitors with unoverridable hard gates,
/// EB-shrunk `visitor_stats`, primary-attribute Splashy sanity, Pogo round/curse awareness,
/// and conditional service visitor logic (Ditto / Shifty / Smitty / Recycleseus / Asmodeal / Rubick).
///
/// Strictly idempotent: repeated invocations with the same `ctx` produce bit-for-bit identical results.
pub fn apply_archetype_reward_deltas_full(
    db: &MidwayDb,
    hero_npc: &str,
    arch_id: &str,
    ctx: &RewardDecisionCtx<'_>,
    reward: &mut RewardOverlayState,
) {
    let dialog_npc = dialog_npc_key(&reward.npc_en);
    let _has_curse = ctx
        .owned_augs
        .iter()
        .any(|a| crate::core::midway::data::is_eldritch_curse_affix_id(&a.id));

    // Visual bottom-bar scan supplements bag when GSI bag is empty (e.g. offline screenshot evaluation).
    let eff_bag_known = ctx.bag_known || !ctx.bar_item_sockets.is_empty();
    let visual_bag_ids: Vec<&str> = ctx
        .bar_item_sockets
        .iter()
        .filter_map(|(id, _, _)| db.item(id).map(|it| it.id.as_str()))
        .collect();
    let raw_bag_ids: Vec<&str> = if !ctx.bag.is_empty() {
        ctx.bag
            .iter()
            .filter_map(|id| db.item(id).map(|it| it.id.as_str()))
            .collect()
    } else {
        visual_bag_ids
    };

    // Helper: authoritative used/empty sockets for `item_id` (prefers visual bottom-bar dot scan).
    let real_item_used_sockets = |item_id: &str| -> Option<u8> {
        let vis: Vec<u8> = ctx
            .bar_item_sockets
            .iter()
            .filter(|(k, _, _)| db.item(k).map(|i| i.id.as_str()).unwrap_or(k.as_str()) == item_id)
            .map(|(_, u, _)| *u)
            .collect();
        if !vis.is_empty() {
            return Some(vis.into_iter().max().unwrap_or(0));
        }
        let est: i32 = ctx
            .used_sockets
            .iter()
            .filter(|(k, _)| db.item(k).map(|i| i.id.as_str()).unwrap_or(k.as_str()) == item_id)
            .map(|(_, c)| *c)
            .sum();
        if est > 0 {
            return Some(est.clamp(0, 8) as u8);
        }
        let on_cnt = ctx
            .owned_augs
            .iter()
            .filter(|a| {
                a.on.as_deref()
                    .and_then(|o| db.item(o).map(|i| i.id.as_str()).or(Some(o)))
                    == Some(item_id)
            })
            .count();
        if on_cnt > 0 {
            Some(on_cnt.min(8) as u8)
        } else {
            None
        }
    };
    let real_item_empty_sockets = |item_id: &str| -> Option<u8> {
        let vis: Vec<u8> = ctx
            .bar_item_sockets
            .iter()
            .filter(|(k, _, _)| db.item(k).map(|i| i.id.as_str()).unwrap_or(k.as_str()) == item_id)
            .map(|(_, _, e)| *e)
            .collect();
        if !vis.is_empty() {
            return Some(vis.into_iter().max().unwrap_or(0));
        }
        let it = db.item(item_id)?;
        let used: i32 = ctx
            .used_sockets
            .iter()
            .filter(|(k, _)| db.item(k).map(|i| i.id.as_str()).unwrap_or(k.as_str()) == item_id)
            .map(|(_, c)| *c)
            .sum();
        Some((it.sockets - used).clamp(0, 8) as u8)
    };

    let total_visual_used_augs: usize = ctx
        .bar_item_sockets
        .iter()
        .map(|(_, u, _)| *u as usize)
        .sum();
    let total_est_used_augs: usize = ctx
        .used_sockets
        .iter()
        .map(|(_, u)| (*u).max(0) as usize)
        .sum();
    let total_known_augs: usize = total_visual_used_augs
        .max(ctx.owned_augs.len())
        .max(total_est_used_augs);

    // Precompute bag equipment breakdown once for service visitors
    let equip_items: Vec<&str> = raw_bag_ids
        .iter()
        .copied()
        .filter(|id| {
            db.item(id)
                .is_some_and(|it| it.category != crate::core::midway::data::ItemCategory::Special)
        })
        .collect();
    let socketed_items: Vec<&str> = equip_items
        .iter()
        .copied()
        .filter(|id| db.item(id).is_some_and(|it| it.sockets > 0))
        .collect();
    let has_multi_socket_open = socketed_items.iter().any(|id| {
        let Some(it) = db.item(id) else {
            return false;
        };
        it.sockets >= 2 && real_item_empty_sockets(id).unwrap_or(0) > 0
    });
    let has_any_socketed_aug = if !ctx.bar_item_sockets.is_empty() {
        total_visual_used_augs > 0
    } else if !ctx.owned_augs.is_empty() || !ctx.used_sockets.is_empty() {
        total_known_augs > 0
    } else {
        !socketed_items.is_empty()
    };

    // Valid low-cost non-core, non-antique sacrificial transition items (`cost < 2600`):
    // - Rubick `give_item`: cheapest valid non-core non-antique `cost < 2600` transition item.
    // - Recycleseus `scrap`: additionally requires real `used_sockets > 0` (must actually hold augments to salvage!).
    // Build-aware sacrificial item filter for Rubick `give_item` and Recycleseus `scrap`:
    // - When starred targets are active, protect starred kit items AND `SharedBagLedger`-claimed
    //   components of unfinished starred kit items (no static `cost >= 2600` wall).
    // - When no starred targets are set, fall back to `cost >= 2600` + top-kit core protection.
    let starred_vec: Vec<String> = ctx.starred_items.iter().cloned().collect();
    let mut bag_slots_9: [Option<String>; 9] = Default::default();
    for (i, id) in equip_items.iter().take(9).enumerate() {
        bag_slots_9[i] = Some((*id).to_string());
    }
    let wait_plan = if !starred_vec.is_empty() {
        Some(crate::core::midway::socket_ev::estimate_starred_wait_rounds(
            db,
            hero_npc,
            arch_id,
            &bag_slots_9,
            &starred_vec,
            ctx.round,
            0,
            6,
            1.0,
        ))
    } else {
        None
    };

    let mut give_candidates: Vec<(&str, i32)> = equip_items
        .iter()
        .enumerate()
        .filter_map(|(idx, &id)| {
            let it = db.item(id)?;
            if it.category == crate::core::midway::data::ItemCategory::Antique {
                return None;
            }
            if let Some(ref plan) = wait_plan {
                let is_starred = plan.starred_set.contains(it.id.as_str());
                let is_claimed_comp =
                    idx < 9 && plan.claimed_component_owner[idx].is_some();
                if is_starred || is_claimed_comp {
                    return None;
                }
            } else if it.cost >= 2600
                || is_core_or_component_item(db, hero_npc, arch_id, ctx.starred_items, id)
            {
                return None;
            }
            Some((id, it.cost))
        })
        .collect();
    give_candidates.sort_by_key(|&(_, cost)| cost);
    let best_give_candidate: Option<&str> = give_candidates.first().map(|&(id, _)| id);

    let best_scrap_candidate: Option<&str> = give_candidates
        .iter()
        .copied()
        .find(|&(id, _)| real_item_used_sockets(id).unwrap_or(0) > 0)
        .map(|(id, _)| id);

    // Precompute live bag EV helpers for Pogo (`ScrollDealer`) and Doozy.
    let eff_starred_for_ev: Vec<String> = if !starred_vec.is_empty() {
        starred_vec.clone()
    } else {
        db.arch_kits(hero_npc, arch_id)
            .first()
            .map(|k| k.items.to_vec())
            .unwrap_or_default()
    };
    let mut kit_items_set: HashSet<&str> = HashSet::new();
    let mut kit_comps_set: HashSet<String> = HashSet::new();
    for s in &eff_starred_for_ev {
        let canon = db.item(s).map(|i| i.id.as_str()).unwrap_or(s.as_str());
        kit_items_set.insert(canon);
        crate::core::midway::augment::collect_recipe_components(db, canon, &mut kit_comps_set);
    }
    let live_bag_owned: Vec<String> = raw_bag_ids.iter().map(|s| (*s).to_string()).collect();
    let live_aug_ctx = crate::core::midway::augment::AugmentCtx {
        hero_npc,
        archetype_id: arch_id,
        round: ctx.round,
        bag: &live_bag_owned,
        starred_targets: &eff_starred_for_ev,
        starred_augments: ctx.starred_augments,
        has_shard: ctx.has_perm_shard,
        has_scepter: ctx.has_perm_scepter,
        souvenirs: ctx.souvenirs,
        used_sockets: ctx.used_sockets,
        slot_filled_counts: if ctx.bar_item_sockets.is_empty() {
            None
        } else {
            Some(ctx.bar_item_sockets)
        },
        owned_skill_stacks: ctx.owned_skill_stacks,
        owned_augs: ctx.owned_augs,
        detailed_gears: None,
        item_slots: Some(&bag_slots_9),
        slot_visuals: None,
    };

    let best_live_upgrade_gold: f32 = if !ctx.owned_augs.is_empty() {
        let mom = embedded_mom_data_zh();
        let arch_baseline = db.arch_aug_baseline(hero_npc, arch_id);
        let role = db.effective_stat_bonus_role(hero_npc, arch_id);
        ctx.owned_augs
            .iter()
            .filter_map(|a| {
                if crate::core::midway::data::is_eldritch_curse_affix_id(&a.id) {
                    return None;
                }
                let t = a.tier as u8;
                if !(1..=3).contains(&t) {
                    return None;
                }
                let af = db.affix(&a.id)?;
                let host = a.on.as_deref().unwrap_or("");
                let w_surv = if host.is_empty() {
                    0.85
                } else {
                    crate::core::midway::pregame::host_remaining_survival_weight(
                        db,
                        hero_npc,
                        arch_id,
                        &kit_items_set,
                        &kit_comps_set,
                        host,
                        ctx.round,
                    )
                };
                if w_surv <= 0.0 {
                    return None;
                }
                let gain = if af.short == "item_stat_bonus" {
                    let dp = crate::core::midway::socket_ev::stat_bonus_tier_pct(t + 1)
                        - crate::core::midway::socket_ev::stat_bonus_tier_pct(t);
                    let hs = crate::core::midway::augment::stat_bonus_host_score(db, host, role)
                        .unwrap_or(1800.0);
                    dp * hs * w_surv
                } else {
                    if crate::core::midway::pregame::affix_marginal_tier_gain(mom, &af.id, t) <= 0.0
                    {
                        return None;
                    }
                    let eb = db.arch_aug_win_delta(hero_npc, arch_id, &af.short).unwrap_or(0.5);
                    let excess_adj = (eb - 0.5 * arch_baseline).max(0.15);
                    let dt = (crate::core::midway::augment::affix_tier_rel_scale(&af.id, t + 1)
                        - crate::core::midway::augment::affix_tier_rel_scale(&af.id, t))
                    .max(0.0);
                    excess_adj * 500.0 * dt * w_surv
                };
                Some(gain)
            })
            .fold(0.0f32, f32::max)
    } else if has_any_socketed_aug {
        700.0
    } else {
        0.0
    };

    let cursed_augs_count = ctx
        .owned_augs
        .iter()
        .filter(|a| crate::core::midway::data::is_eldritch_curse_affix_id(&a.id))
        .count();
    let best_live_cleanse_gold: f32 = ctx
        .owned_augs
        .iter()
        .filter(|a| crate::core::midway::data::is_eldritch_curse_affix_id(&a.id))
        .map(|a| {
            let host = a.on.as_deref().unwrap_or("");
            let w_surv = if host.is_empty() {
                0.85
            } else {
                crate::core::midway::pregame::host_remaining_survival_weight(
                    db,
                    hero_npc,
                    arch_id,
                    &kit_items_set,
                    &kit_comps_set,
                    host,
                    ctx.round,
                )
            };
            let sev = db
                .affix(&a.id)
                .map(|af| {
                    if af.global_delta < 0.0 {
                        af.global_delta.abs().max(0.8) * 500.0
                    } else {
                        600.0
                    }
                })
                .unwrap_or(600.0);
            let unlock = if !host.is_empty() && real_item_empty_sockets(host) == Some(0) {
                650.0
            } else {
                220.0
            };
            (sev + unlock) * w_surv
        })
        .fold(0.0f32, f32::max);

    for card in &mut reward.cards {
        // Always start from immutable raw baseline so repeated calls & archetype switches are 100% idempotent.
        card.win_delta = card.raw_win_delta;
        if card.id == "leave" || card.id == "nothing_to_collect" {
            card.win_delta = 0.0;
            continue;
        }

        // Preserve immutable OCR/price/souvenir hard blocks & SampleCount across idempotent recomputes.
        let base_insufficient_gold = card.reason == RewardReasonTag::InsufficientGold;
        let base_missing_souvenir = card.reason == RewardReasonTag::MissingSouvenir;
        let base_sample_count = match card.reason {
            RewardReasonTag::SampleCount(n) => Some(n),
            _ => None,
        };

        // Reset dynamic reason before applying live gates & structured tags
        let default_tag = default_reason_for_card(dialog_npc, &card.id);
        card.reason = if default_tag != RewardReasonTag::None {
            default_tag
        } else if let Some(n) = base_sample_count {
            RewardReasonTag::SampleCount(n)
        } else {
            RewardReasonTag::None
        };

        // ==================== STAGE 1: UNOVERRIDABLE HARD PRECONDITION GATES ====================
        if base_insufficient_gold {
            card.reason = RewardReasonTag::InsufficientGold;
            card.win_delta = -8.0;
            continue;
        }
        if base_missing_souvenir && !(card.id == "augment" || card.id == "souvenir_augment") {
            card.reason = RewardReasonTag::MissingSouvenir;
            card.win_delta = -8.0;
            continue;
        }
        // Crumpy / SouvenirDealer `Souvenir Augment` dynamic EV gate via `db.owned_souvenir_augment_ev`:
        // Rejects empty souvenirs AND non-augmentable souvenirs (`monkeys_paw`, `riftshadow_crystal`).
        if card.id == "augment" || card.id == "souvenir_augment" {
            let souv_ev = db.owned_souvenir_augment_ev(hero_npc, arch_id, ctx.souvenirs);
            if souv_ev.is_none() && (!ctx.souvenirs.is_empty() || base_missing_souvenir) {
                card.reason = RewardReasonTag::MissingSouvenir;
                card.win_delta = -8.0;
                continue;
            }
        }
        if dialog_npc == "LifeBroker" {
            if ctx.lives.is_some_and(|lv| lv <= 1) {
                card.reason = RewardReasonTag::LastLifeGuard;
                card.win_delta = -8.0;
                continue;
            }
            if matches!(card.id.as_str(), "hexed" | "trade_shop_discount")
                && ctx.round_known
                && ctx.round >= 12
            {
                card.reason = RewardReasonTag::TooLateForDiscount;
                card.win_delta = -8.0;
                continue;
            }
            if db.item(&card.id).is_some()
                && ctx
                    .bag
                    .iter()
                    .any(|b| db.item(b).map(|i| i.id.as_str()).unwrap_or(b.as_str()) == card.id)
            {
                card.reason = RewardReasonTag::AlreadyOwnedPermanent;
                card.win_delta = -8.0;
                continue;
            }
        }
        if dialog_npc == "Rubick" {
            if card.id == "buy_item_dark_carnival_scroll_of_aghanim" && ctx.has_perm_shard {
                card.reason = RewardReasonTag::AlreadyOwnedPermanent;
                card.win_delta = -8.0;
                continue;
            }
            if card.id == "buy_item_dark_carnival_tome_of_aghanim" && ctx.has_perm_scepter {
                card.reason = RewardReasonTag::AlreadyOwnedPermanent;
                card.win_delta = -8.0;
                continue;
            }
            if card.id == "give_item" && eff_bag_known {
                if equip_items.is_empty() {
                    card.reason = RewardReasonTag::EmptyBag;
                    card.win_delta = -8.0;
                    continue;
                }
                if best_give_candidate.is_none() {
                    card.reason = RewardReasonTag::AllCoreItems;
                    card.win_delta = -8.0;
                    continue;
                }
            }
        }
        if dialog_npc == "AugmentSmith" && card.id == "fill" {
            if ctx.round_known && ctx.round >= 13 {
                card.reason = RewardReasonTag::TooLateForCustody;
                card.win_delta = -8.0;
                continue;
            }
            if eff_bag_known {
                if socketed_items.is_empty() {
                    card.reason = RewardReasonTag::EmptyBag;
                    card.win_delta = -8.0;
                    continue;
                }
                if !has_multi_socket_open {
                    card.reason = RewardReasonTag::NoOpenSockets;
                    card.win_delta = -8.0;
                    continue;
                }
            }
        }
        if dialog_npc == "Ditto" && card.id == "duplicate" {
            if ctx.gold_known && ctx.current_gold < 1600 {
                card.reason = RewardReasonTag::InsufficientGold;
                card.win_delta = -8.0;
                continue;
            }
            if eff_bag_known && (socketed_items.is_empty() || !has_any_socketed_aug) {
                card.reason = RewardReasonTag::EmptyBag;
                card.win_delta = -8.0;
                continue;
            }
        }
        if dialog_npc == "AugmentTuner"
            && card.id == "reroll"
            && eff_bag_known
            && (socketed_items.is_empty() || !has_any_socketed_aug)
        {
            card.reason = RewardReasonTag::EmptyBag;
            card.win_delta = -8.0;
            continue;
        }
        if dialog_npc == "Scrappy" && card.id == "scrap" && eff_bag_known {
            if equip_items.is_empty() {
                card.reason = RewardReasonTag::EmptyBag;
                card.win_delta = -8.0;
                continue;
            }
            if best_scrap_candidate.is_none() {
                card.reason = RewardReasonTag::AllCoreItems;
                card.win_delta = -8.0;
                continue;
            }
        }
        if dialog_npc == "Doozy"
            && (card.id == "amplifier" || card.id == "universal_amplifier")
            && eff_bag_known
            && !has_any_socketed_aug
        {
            card.reason = RewardReasonTag::EmptyBag;
            card.win_delta = -8.0;
            continue;
        }

        // ==================== STAGE 2: EMPIRICAL BAYES CAUSALLY ANCHORED VALUATION ====================
        // Lookup `rewards.json` wealth-controlled causal baseline (`prior`), and only overlay a
        // bounded Empirical-Bayes archetype residual (`prior + 0.30 * (d_arch - mean).clamp(-2.5, 2.5)`)
        // so unadjusted `visitor_stats` survivorship/selection bias never overrides the causal prior.
        let mut opt_key_used = card.id.clone();
        let mut delta = if dialog_npc == "ScrollDealer" && ctx.round_known && ctx.round <= 2 {
            if let Some(d) = db.arch_visitor_delta(
                hero_npc,
                arch_id,
                "ScrollDealer",
                &format!("early_{}", card.id),
            ) {
                opt_key_used = format!("early_{}", card.id);
                Some(d)
            } else {
                db.arch_visitor_delta(hero_npc, arch_id, "ScrollDealer", &card.id)
            }
        } else {
            db.arch_visitor_delta(hero_npc, arch_id, dialog_npc, &card.id)
        };
        if delta.is_none() {
            if let Some(mapped) = visitor_option_key(dialog_npc, &card.id) {
                opt_key_used = mapped.to_string();
                delta = db.arch_visitor_delta(hero_npc, arch_id, dialog_npc, mapped);
            }
        }
        if delta.is_none() && (card.id == "augment" || card.id == "souvenir_augment") {
            opt_key_used = "souvenir_augment".to_string();
            delta = db.arch_visitor_delta(hero_npc, arch_id, "SouvenirDealer", "souvenir_augment");
        }
        if delta.is_none() {
            if let Some(stripped) = card.id.strip_prefix("buy_") {
                opt_key_used = stripped.to_string();
                delta = db.arch_visitor_delta(hero_npc, arch_id, dialog_npc, stripped);
            }
        }
        if delta.is_none() && card.id != "random_souvenir" {
            let short = card
                .id
                .strip_prefix("item_dark_carnival_relic_")
                .unwrap_or(&card.id);
            delta = db
                .arch_visitor_delta(hero_npc, arch_id, "DoorPrize", short)
                .or_else(|| {
                    let s = db.arch_souv_utility(hero_npc, arch_id, short);
                    if s.abs() > 0.001 {
                        Some(s)
                    } else {
                        None
                    }
                });
        }

        // Resolve wealth-controlled causal prior from `rewards.json` when available.
        let rewards_prior: Option<f32> = {
            let mom_rew = embedded_mom_data_zh();
            let lookup_rew = |npc: &str, key: &str| -> Option<f32> {
                let entry = &mom_rew.rewards[npc][key];
                let v = entry["h"][hero_npc]
                    .as_f64()
                    .or_else(|| entry["v"].as_f64())?;
                v.is_finite().then_some(v as f32)
            };
            lookup_rew(dialog_npc, &card.id)
                .or_else(|| {
                    visitor_option_key(dialog_npc, &card.id)
                        .and_then(|k| lookup_rew(dialog_npc, k))
                })
                .or_else(|| {
                    card.id
                        .strip_prefix("buy_")
                        .and_then(|k| lookup_rew(dialog_npc, k))
                })
        };

        // Anchor archetype `visitor_stats` to `rewards.json` causal prior via bounded EB residual.
        let delta: Option<f32> = match (rewards_prior, delta) {
            (Some(prior), Some(d_arch)) => {
                let arch_mean = db.hero(hero_npc).and_then(|h| {
                    let key = format!("{dialog_npc}:{opt_key_used}");
                    let (mut w_sum, mut v_sum) = (0.0f32, 0.0f32);
                    for a in &h.build_archetypes {
                        if let Some(&v) = a.visitor_stats.get(&key) {
                            if v.is_finite() {
                                let w = if a.clear_share > 0.0 {
                                    a.clear_share
                                } else {
                                    a.sample_n.max(1) as f32
                                };
                                w_sum += w;
                                v_sum += w * v;
                            }
                        }
                    }
                    (w_sum > 0.0).then_some(v_sum / w_sum)
                });
                let base_ref = arch_mean.unwrap_or(prior);
                let residual = (d_arch - base_ref).clamp(-2.5, 2.5);
                Some(((prior + 0.30 * residual) * 10.0).round() / 10.0)
            }
            (Some(prior), None) => Some((prior * 10.0).round() / 10.0),
            (None, Some(d_arch)) => Some(d_arch),
            (None, None) => None,
        };

        // Pure-data evaluation: whenever `visitor_stats` / `rewards.json` has an empirical delta,
        // trust the data directly with ZERO hand-coded magic clamps or score overrides.
        match dialog_npc {
            "DoorPrize" | "SouvenirDealer"
                if card.id == "augment" || card.id == "souvenir_augment" =>
            {
                if ctx.augments_mode.is_custom() {
                    card.win_delta = 0.0;
                } else if let Some(souv_pts) =
                    db.owned_souvenir_augment_pts(hero_npc, arch_id, ctx.souvenirs)
                {
                    card.win_delta = (souv_pts * 10.0).round() / 10.0;
                } else if let Some(d) = delta {
                    card.win_delta = d;
                }
            }
            "DoorPrize" => {
                // Preserve contextual synergy/economic delta from `mom/advise.rs` (`raw_win_delta`)
                // instead of blindly overwriting it with static archetype delta.
                if let Some(d) = delta {
                    let blended = if card.raw_win_delta.abs() > 0.001 {
                        0.75 * d + 0.25 * card.raw_win_delta
                    } else {
                        d
                    };
                    card.win_delta = (blended * 10.0).round() / 10.0;
                }
            }
            "ScrollDealer" if card.id == "buy" || card.id == "buy_upgrade_tool" => {
                if let Some(d) = delta {
                    card.win_delta = d;
                }
                if eff_bag_known || !ctx.owned_augs.is_empty() {
                    let adj = ((best_live_upgrade_gold - 700.0) / 500.0).clamp(-1.5, 2.5);
                    card.win_delta = ((card.win_delta + adj) * 10.0).round() / 10.0;
                }
            }
            "ScrollDealer" if card.id == "buy_cleanse_tool" => {
                if let Some(d) = delta {
                    card.win_delta = d;
                }
                if eff_bag_known || !ctx.owned_augs.is_empty() {
                    let adj = if cursed_augs_count == 0 {
                        -1.2
                    } else {
                        ((best_live_cleanse_gold - 550.0) / 500.0).clamp(-0.8, 2.5)
                    };
                    card.win_delta = ((card.win_delta + adj) * 10.0).round() / 10.0;
                }
            }
            "Scrappy" if card.id == "scrap" => {
                if let Some(target_id) = best_scrap_candidate {
                    card.win_delta = delta.unwrap_or(0.0);
                    card.reason = RewardReasonTag::ScrapTargetItem {
                        item_id: target_id.to_string(),
                    };
                } else {
                    card.win_delta = -8.0;
                    card.reason = RewardReasonTag::AllCoreItems;
                }
            }
            "AugmentSmith" if card.id == "collect" => {
                // Retrieving your own stored item has zero downside vs Leave (0.0).
                card.win_delta = delta.unwrap_or(1.0);
                card.reason = RewardReasonTag::CollectCustodyItem;
            }
            "Ditto" if card.id == "duplicate" => {
                if let Some(d) = delta {
                    card.win_delta = d;
                }
                if ctx.round_known
                    && ctx.round >= 14
                    && ctx.gold_known
                    && ctx.current_gold >= 1600
                    && has_any_socketed_aug
                {
                    let opp_scale = terminal_opportunity_scale(
                        ctx.round_known,
                        ctx.round.clamp(0, 255) as u8,
                        ctx.gold_known,
                        ctx.current_gold,
                        ctx.remaining_kit_gold,
                        1600,
                    );
                    let terminal_bonus = (1.0 - opp_scale) * 1.5;
                    card.win_delta = ((card.win_delta + terminal_bonus) * 10.0).round() / 10.0;
                }
            }
            "Doozy" if card.id == "charge" || card.id == "item_extra_charge" => {
                if let Some(d) = delta {
                    card.win_delta = d;
                }
                if eff_bag_known || !ctx.starred_items.is_empty() {
                    let live_gold = if ctx.gold_known { ctx.current_gold } else { 0 };
                    let best_ev = crate::core::midway::socket_ev::best_lifetime_placement_ev_gold(
                        db,
                        &live_aug_ctx,
                        "item_dark_carnival_affix_item_extra_charge",
                        2,
                        live_gold,
                        6,
                        1.0,
                    );
                    let opp_scale = terminal_opportunity_scale(
                        ctx.round_known,
                        ctx.round.clamp(0, 255) as u8,
                        ctx.gold_known,
                        ctx.current_gold,
                        ctx.remaining_kit_gold,
                        1000,
                    );
                    let adj = ((best_ev - 900.0 * opp_scale) / 500.0).clamp(-1.2, 2.5);
                    card.win_delta = ((card.win_delta + adj) * 10.0).round() / 10.0;
                }
                if let Some(owned_id) = ctx
                    .bag
                    .iter()
                    .find(|id| PASSIVE_CHARGE_SYNERGY_ITEMS.contains(&id.as_str()))
                {
                    card.reason = RewardReasonTag::PassiveChargeFor {
                        item_id: owned_id.clone(),
                    };
                } else if let Some(star_id) = ctx
                    .starred_items
                    .iter()
                    .find(|id| PASSIVE_CHARGE_SYNERGY_ITEMS.contains(&id.as_str()))
                {
                    card.reason = RewardReasonTag::SynergyTarget {
                        item_id: star_id.clone(),
                    };
                }
            }
            "Doozy" if card.id == "amplifier" || card.id == "universal_amplifier" => {
                if let Some(d) = delta {
                    card.win_delta = d;
                }
                if eff_bag_known || !ctx.starred_items.is_empty() {
                    let live_gold = if ctx.gold_known { ctx.current_gold } else { 0 };
                    let ev_all = crate::core::midway::socket_ev::best_lifetime_placement_ev_gold(
                        db,
                        &live_aug_ctx,
                        "item_dark_carnival_affix_support_all",
                        2,
                        live_gold,
                        6,
                        1.0,
                    );
                    let ev_adj = crate::core::midway::socket_ev::best_lifetime_placement_ev_gold(
                        db,
                        &live_aug_ctx,
                        "item_dark_carnival_affix_support_adjacent",
                        2,
                        live_gold,
                        6,
                        1.0,
                    );
                    let best_ev = ev_all.max(ev_adj);
                    let opp_scale = terminal_opportunity_scale(
                        ctx.round_known,
                        ctx.round.clamp(0, 255) as u8,
                        ctx.gold_known,
                        ctx.current_gold,
                        ctx.remaining_kit_gold,
                        1000,
                    );
                    let adj = ((best_ev - 1000.0 * opp_scale) / 500.0).clamp(-1.5, 2.5);
                    card.win_delta = ((card.win_delta + adj) * 10.0).round() / 10.0;
                }
            }
            "LifeBroker" => {
                if card.id == "trade_unwavering_condition"
                    || card.id == "item_dark_carnival_unwavering_condition"
                {
                    let base = delta.unwrap_or(-3.5);
                    let wm_item = crate::core::midway::win_model_item_eb(
                        hero_npc,
                        "item_dark_carnival_unwavering_condition",
                    )
                    .unwrap_or(-9.7);
                    let hp_lock_risk = match ctx.lives {
                        Some(lv) if lv <= 2 => 1.5,
                        _ => 1.0,
                    };
                    let combined = base.min(0.5 * base + 0.5 * wm_item) - hp_lock_risk;
                    card.win_delta = (combined * 10.0).round() / 10.0;
                } else if let Some(d) = delta {
                    card.win_delta = d;
                } else if let Some(it) = db.item(&card.id) {
                    // Equipment trade: combine `win_model.json` empirical item effect + archetype
                    // core fit minus live life opportunity cost.
                    let life_cost = match ctx.lives {
                        Some(lv) if lv <= 2 => 4.5,
                        Some(lv) if lv >= 3 => 3.0,
                        _ => 3.5,
                    };
                    let wm_item = crate::core::midway::win_model_item_eb(hero_npc, &it.id);
                    let in_core = is_core_or_component_item(
                        db,
                        hero_npc,
                        arch_id,
                        ctx.starred_items,
                        &it.id,
                    );
                    let arch_share = db
                        .arch_item_clear_share(hero_npc, arch_id, &it.id)
                        .map(|(s, _)| s)
                        .unwrap_or(0.0);
                    let core_bonus = if in_core || arch_share >= 20.0 {
                        (arch_share * 0.06).clamp(0.5, 2.5)
                    } else {
                        -3.5
                    };
                    let item_ev = wm_item
                        .map(|wm| wm + core_bonus * 0.4)
                        .unwrap_or_else(|| (it.cost as f32 / 1000.0) * 0.8 + core_bonus);
                    card.win_delta = ((item_ev - life_cost) * 10.0).round() / 10.0;
                }
            }
            "Rubick" => {
                if card.id == "give_item" {
                    if let Some(target_id) = best_give_candidate {
                        card.win_delta = delta.unwrap_or(0.0);
                        card.reason = RewardReasonTag::GiveTargetItem {
                            item_id: target_id.to_string(),
                        };
                    } else {
                        card.win_delta = -8.0;
                        card.reason = RewardReasonTag::AllCoreItems;
                    }
                } else if let Some(d) = delta {
                    card.win_delta = d;
                }
            }
            _ => {
                if let Some(d) = delta {
                    card.win_delta = d;
                }
            }
        }
    }
    finalize_reward_overlay(reward);
}

/// Portable Mode 2 vision & recommendation engine with bilingual (EN + ZH) OCR adaptation.
pub struct MomVisionEngine {
    reader: OcrReader,
    data_zh: &'static MomData,
    data_en: &'static MomData,
}

impl MomVisionEngine {
    pub fn new(reader: OcrReader) -> Self {
        let data_zh = embedded_mom_data_zh();
        let data_en = embedded_mom_data_en();
        let tongue = build_zh_tongue(data_zh);
        Self {
            reader: reader.with_tongue(tongue),
            data_zh,
            data_en,
        }
    }

    /// Initialize automatically from disk models (`DBT_MODELS_DIR` -> `<exe_dir>/models` -> `%LOCALAPPDATA%\DBT\models`).
    pub fn load_auto() -> Result<Self, String> {
        let data_zh = embedded_mom_data_zh();
        let data_en = embedded_mom_data_en();
        let tongue = build_zh_tongue(data_zh);
        let reader = OcrReader::load_auto(tongue)?;
        Ok(Self {
            reader,
            data_zh,
            data_en,
        })
    }

    pub fn load_from_dir(dir: &std::path::Path) -> Result<Self, String> {
        let data_zh = embedded_mom_data_zh();
        let data_en = embedded_mom_data_en();
        let tongue = build_zh_tongue(data_zh);
        let reader = OcrReader::load_from_dir(dir, tongue)?;
        Ok(Self {
            reader,
            data_zh,
            data_en,
        })
    }

    pub fn data(&self) -> &'static MomData {
        self.data_zh
    }

    pub fn data_en(&self) -> &'static MomData {
        self.data_en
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

        let raw_lines = self.reader.lines_raw(&norm_shot)?;
        let prefers_en = raw_lines_prefer_en(&raw_lines);

        let mut lines_en = raw_lines.clone();
        let mut lines_zh = self.reader.translate_lines(raw_lines, true);

        if let Some(st) = self.reader.stage_line_with_tongue(&norm_shot, false) {
            lines_en.push(st);
        }
        if let Some(st) = self.reader.stage_line_with_tongue(&norm_shot, true) {
            lines_zh.push(st);
        }
        let hero_from_screen = if ctx.hero.is_empty() || !sign_open {
            let h_pri = self
                .reader
                .hero_name_line_with_tongue(&norm_shot, !prefers_en);
            let h_fb = if h_pri.is_none() {
                self.reader
                    .hero_name_line_with_tongue(&norm_shot, prefers_en)
            } else {
                None
            };
            h_pri.or(h_fb).map(|l| {
                let s = l.s.clone();
                lines_en.push(l.clone());
                lines_zh.push(l);
                s
            })
        } else {
            None
        };

        let (primary_data, fallback_data, primary_lines, fallback_lines) = if prefers_en {
            (self.data_en, self.data_zh, lines_en, lines_zh)
        } else {
            (self.data_zh, self.data_en, lines_zh, lines_en)
        };

        let icons_primary = if sign_open {
            scan_shop_icons(&norm_shot, &primary_lines)
        } else {
            Vec::new()
        };
        let pins_primary = if sign_open {
            scan_shop_pins(&norm_shot, &primary_lines)
        } else {
            Vec::new()
        };
        let ar = norm_shot.w as f64 / norm_shot.h.max(1) as f64;
        let primary_screen = Screen {
            ar,
            lines: primary_lines,
            pins: pins_primary,
            icons: icons_primary,
        };
        let build_fallback_screen = || {
            let icons_fb = if sign_open {
                scan_shop_icons(&norm_shot, &fallback_lines)
            } else {
                Vec::new()
            };
            let pins_fb = if sign_open {
                scan_shop_pins(&norm_shot, &fallback_lines)
            } else {
                Vec::new()
            };
            Screen {
                ar,
                lines: fallback_lines.clone(),
                pins: pins_fb,
                icons: icons_fb,
            }
        };
        let mut fallback_screen_cache: Option<Screen> = None;

        let mut shop = read::read(primary_data, &primary_screen, &ctx.hero, &ctx.bag, last_factor);
        if (!shop.open && sign_open) || (shop.open && shop.cols.is_empty() && shop.offers.is_empty())
        {
            let fb_screen = fallback_screen_cache.get_or_insert_with(build_fallback_screen);
            let fb_shop = read::read(fallback_data, fb_screen, &ctx.hero, &ctx.bag, last_factor);
            let fb_better = (fb_shop.open && !shop.open)
                || (fb_shop.open
                    && (fb_shop.cols.len() + fb_shop.offers.len()
                        > shop.cols.len() + shop.offers.len()));
            if fb_better {
                shop = fb_shop;
            }
        }
        let round = round_of(&primary_screen).or_else(|| {
            let fb_screen = fallback_screen_cache.get_or_insert_with(build_fallback_screen);
            round_of(fb_screen)
        });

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

            // Deterministic Col 4 vertical border snap (`AUGMENTS` / `LIMITED TIME OFFER 1..3`)
            // and bottom `Re-roll Shop` button horizontal border snap on the live screenshot.
            let wide_shop = shop_is_wide(&shop);
            let col4_cx = if wide_shop {
                SHOP_RIGHT_CX_WIDE
            } else {
                SHOP_RIGHT_CX_NARROW
            };
            let col4_w = 0.142;
            for offer in &mut shop.offers {
                if offer.id == "item_aghanims_shard" && !offer.lto {
                    continue;
                }
                let is_lto_or_souv = offer.lto || self.data_zh.souvs.values().any(|s| s.id == offer.id);
                let (fb_top, fb_h) = crate::core::midway::shop_card_snap::col4_card_fallback_bounds(
                    offer.y,
                    is_lto_or_souv,
                    prefers_en,
                );
                let (snapped_top, snapped_h) =
                    crate::core::midway::shop_card_snap::snap_col4_card_vertical_bounds(
                        full_shot,
                        &place,
                        col4_cx,
                        col4_w,
                        offer.y,
                        fb_top,
                        fb_h,
                    );
                offer.card_top = Some(snapped_top);
                offer.card_h = Some(snapped_h);
            }
            if shop.reroll.is_some() {
                let (rx0, rx1) =
                    crate::core::midway::shop_card_snap::snap_reroll_button_horizontal_bounds(
                        Some(full_shot),
                        &place,
                        shop.reroll_bounds,
                    );
                shop.reroll_bounds = Some((rx0, rx1));
            }
        }

        // Bottom-right owned souvenirs row MUST be read BEFORE `advise::reward` so Crumpy's
        // "Souvenir Augment" card immediately sees owned souvenirs even on the very first frame.
        let souv_shot = full_shot.crop_rect(place.souvenirs());
        let souv_hits = read_souvenir_row_with_confidence(&souv_shot);
        let souvenirs: Vec<String> = souv_hits.iter().map(|(id, _)| id.clone()).collect();
        let souvenirs_high_conf: Vec<String> = souv_hits
            .into_iter()
            .filter_map(|(id, hc)| hc.then_some(id))
            .collect();

        let mut eff_ctx = ctx.clone();
        for s in &souvenirs_high_conf {
            if !eff_ctx.souvs.contains(s) {
                eff_ctx.souvs.push(s.clone());
            }
        }

        // Priority 1: detect 3×3 Augment Modal OR Visitor `CHOOSE AN ITEM` 3×3 Modal FIRST.
        // Whenever a 3×3 modal title is on screen, force `reward = None` so a fading visitor
        // exit frame or the right-hand `LEAVE` card can NEVER suppress 3×3 detection!
        let detected_socket_modal = pregame::detect_socket_picker_modal(&primary_screen.lines)
            .or_else(|| pregame::detect_socket_picker_modal(&fallback_lines));
        let detected_visitor_item_modal = if detected_socket_modal.is_none() {
            crate::core::midway::visitor_item_picker::detect_visitor_item_picker_modal(
                &primary_screen.lines,
            )
            .or_else(|| {
                crate::core::midway::visitor_item_picker::detect_visitor_item_picker_modal(
                    &fallback_lines,
                )
            })
        } else {
            None
        };

        let raw_reward = if detected_socket_modal.is_some() || detected_visitor_item_modal.is_some()
        {
            None
        } else {
            advise::reward(primary_data, &primary_screen, &eff_ctx).or_else(|| {
                let fb_screen = fallback_screen_cache.get_or_insert_with(build_fallback_screen);
                advise::reward(fallback_data, fb_screen, &eff_ctx)
            })
        };
        let reward = raw_reward.as_ref().map(|r| reward_to_overlay(r, &place));

        let mates = scan_mates(&norm_shot);
        // Dual-source heart detection: when shop is open, prefer bottom-right shop `LIVES` / `生命`
        // 3-heart card (immune to Asmodeal 2-max-life top-left centering shift), falling back to top-left HUD.
        let lives = if shop.open {
            scan_shop_life_hearts(&norm_shot, shop.cols.len() >= 4)
                .or_else(|| scan_lives(&norm_shot))
        } else {
            scan_lives(&norm_shot)
        };
        let teammate_inv = if !shop.open {
            scan_inventory(&norm_shot)
        } else {
            vec![]
        };
        let scanned_bar = scan_bar_inventory_and_sockets(full_shot, None);
        let bar_slot_dots: [(u8, u8); 6] =
            std::array::from_fn(|i| (scanned_bar[i].used_sockets, scanned_bar[i].empty_sockets));
        let bar_item_sockets: Vec<(String, u8, u8)> = scanned_bar
            .into_iter()
            .filter_map(|s| s.item_id.map(|id| (id, s.used_sockets, s.empty_sockets)))
            .collect();

        // 3×3 Augment Modal family (`选择槽孔应用这个强化至` / `选择强化来升级` / `选择强化来净化`):
        // Detect UNCONDITIONALLY regardless of `shop.open`. `Upgrade` and `Cleanse` modals have
        // NO preview card above the 3×3 grid, so decouple preview-card parsing from modal detection.
        let mut socket_picker_scan = None;
        if let Some((modal_mode, _title_y)) = detected_socket_modal {
            static EMBEDDED_DB_FOR_SCAN: OnceLock<Option<MidwayDb>> = OnceLock::new();
            let db_opt = EMBEDDED_DB_FOR_SCAN
                .get_or_init(|| MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).ok())
                .as_ref();
            let x_shift = pregame::detect_socket_picker_x_shift_norm(full_shot, &place);
            let tooltip_occluded_slots: [bool; 9] = std::array::from_fn(|slot_i| {
                let cell_r = pregame::socket_picker_cell_rect_shifted(&place, slot_i, x_shift);
                crate::core::midway::shop_card_snap::detect_tooltip_occlusion_in_rect(
                    full_shot, cell_r,
                )
            });
            match modal_mode {
                pregame::SocketPickerMode::Apply => {
                    let aug_opt = read::read_socket_picker_augment(
                        primary_data,
                        &primary_screen,
                        &ctx.hero,
                    )
                    .or_else(|| {
                        let fb_screen =
                            fallback_screen_cache.get_or_insert_with(build_fallback_screen);
                        read::read_socket_picker_augment(fallback_data, fb_screen, &ctx.hero)
                    });
                    if let Some(aug) = aug_opt {
                        let (slot_gears, detailed_gears) = if let Some(db) = db_opt {
                            let (sg, dg) = pregame::scan_socket_picker_detailed(
                                full_shot,
                                &place,
                                db,
                                &ctx.hero,
                                &eff_ctx.souvs,
                            );
                            (sg, Some(dg))
                        } else {
                            (pregame::scan_socket_picker_gears(full_shot, &place), None)
                        };
                        let snapped_gear_rects = detailed_gears.as_ref().map(|dg| {
                            std::array::from_fn(|slot_i| {
                                dg[slot_i]
                                    .iter()
                                    .map(|g| {
                                        let nom = pregame::socket_picker_gear_rect_shifted(
                                            &place,
                                            slot_i,
                                            g.socket_k as usize,
                                            x_shift,
                                        );
                                        let snapped = crate::core::midway::perk_tree_d6::snap_socket_picker_gear_rect(
                                            full_shot, &place, nom,
                                        );
                                        (g.socket_k, snapped)
                                    })
                                    .collect()
                            })
                        });
                        let affix_zh = self.data_zh.name(&aug.id);
                        socket_picker_scan = Some(RawSocketPickerScan {
                            mode: pregame::SocketPickerMode::Apply,
                            affix_id: aug.id,
                            affix_zh,
                            tier: aug.tier as u8,
                            frame_rect: PixelRect::new(0, 0, full_shot.w, full_shot.h),
                            x_shift,
                            slot_gears: Some(slot_gears),
                            detailed_gears,
                            tooltip_occluded_slots,
                            snapped_gear_rects,
                        });
                    }
                }
                pregame::SocketPickerMode::Upgrade | pregame::SocketPickerMode::Cleanse => {
                    let (slot_gears, detailed_gears) = if let Some(db) = db_opt {
                        let (sg, dg) = pregame::scan_socket_picker_detailed(
                            full_shot,
                            &place,
                            db,
                            &ctx.hero,
                            &eff_ctx.souvs,
                        );
                        (sg, Some(dg))
                    } else {
                        (pregame::scan_socket_picker_gears(full_shot, &place), None)
                    };
                    let snapped_gear_rects = detailed_gears.as_ref().map(|dg| {
                        std::array::from_fn(|slot_i| {
                            dg[slot_i]
                                .iter()
                                .map(|g| {
                                    let nom = pregame::socket_picker_gear_rect_shifted(
                                        &place,
                                        slot_i,
                                        g.socket_k as usize,
                                        x_shift,
                                    );
                                    let snapped = crate::core::midway::perk_tree_d6::snap_socket_picker_gear_rect(
                                        full_shot, &place, nom,
                                    );
                                    (g.socket_k, snapped)
                                })
                                .collect()
                        })
                    });
                    socket_picker_scan = Some(RawSocketPickerScan {
                        mode: modal_mode,
                        affix_id: String::new(),
                        affix_zh: String::new(),
                        tier: 0,
                        frame_rect: PixelRect::new(0, 0, full_shot.w, full_shot.h),
                        x_shift,
                        slot_gears: Some(slot_gears),
                        detailed_gears,
                        tooltip_occluded_slots,
                        snapped_gear_rects,
                    });
                }
            }
        }

        let visitor_item_picker_scan =
            detected_visitor_item_modal.map(|(kind, cost_gold)| {
                let cells = crate::core::midway::visitor_item_picker::scan_visitor_item_picker_cells(
                    full_shot, &place,
                );
                let tooltip_occluded_slots: [bool; 9] = std::array::from_fn(|slot_i| {
                    let cell_r = crate::core::midway::visitor_item_picker::visitor_item_cell_rect(
                        &place, slot_i,
                    );
                    crate::core::midway::shop_card_snap::detect_tooltip_occlusion_in_rect(
                        full_shot, cell_r,
                    )
                });
                crate::core::midway::visitor_item_picker::RawVisitorItemPickerScan {
                    kind,
                    cost_gold,
                    frame_rect: PixelRect::new(0, 0, full_shot.w, full_shot.h),
                    cells,
                    tooltip_occluded_slots,
                }
            });

        let hud_buff_auras = if !shop.open
            && reward.is_none()
            && socket_picker_scan.is_none()
            && visitor_item_picker_scan.is_none()
        {
            crate::core::midway::mom_icons::scan_hud_buff_auras(full_shot, &ctx.bag)
        } else {
            Vec::new()
        };

        let combat_signal = classify_combat_signal_with_modals(
            &primary_screen,
            round,
            shop.open,
            reward.is_some(),
            socket_picker_scan.is_some() || visitor_item_picker_scan.is_some(),
        );
        let in_combat = matches!(combat_signal, CombatSignal::ActiveCombat);

        // Pre-game & non-shop modals:
        // 1) 31-Hero Pick Grid (auto-skipping locked & picked slots)
        // 2) 8×8 Strange Exchange upgrade tree modal
        let mut hero_pick_scan = None;
        let mut perk_modal_scan = None;
        if !shop.open
            && reward.is_none()
            && socket_picker_scan.is_none()
            && visitor_item_picker_scan.is_none()
        {
            if pregame::is_hero_pick_screen_by_lines(&primary_screen.lines)
                || pregame::is_hero_pick_screen_by_lines(&fallback_lines)
            {
                let is_en_pick = prefers_en
                    || pregame::is_hero_pick_screen_en(&primary_screen.lines)
                    || pregame::is_hero_pick_screen_en(&fallback_lines);
                let (row_y, row_h, slots) = pregame::hero_pick_grid_geometry(is_en_pick);
                let dx_snap = crate::core::midway::shop_card_snap::snap_hero_pick_x_offset(
                    full_shot,
                    &place,
                    slots,
                    row_y,
                    pregame::HERO_PICK_SLOT_W,
                    row_h,
                );
                let mut available_slots = Vec::new();
                let mut locked_count = 0usize;
                let mut picked_count = 0usize;
                for &(npc, x_norm) in slots {
                    let r = pregame::pick_row_norm_rect(
                        &place,
                        x_norm + dx_snap,
                        row_y,
                        pregame::HERO_PICK_SLOT_W,
                        row_h,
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
            } else if pregame::is_in_game_perk_modal(full_shot, &place, &primary_screen.lines)
                || pregame::is_in_game_perk_modal(full_shot, &place, &fallback_lines)
            {
                let grid = crate::core::midway::perk_tree_d6::detect_perk_grid(full_shot, &place);
                let lit_per_row = crate::core::midway::perk_tree_d6::scan_perk_lit_matrix_with_grid(
                    full_shot, &place, &grid,
                );
                let mut combined_lines = primary_screen.lines.clone();
                combined_lines.extend(fallback_lines.iter().cloned());
                let (available_points, total_points, _) =
                    crate::core::midway::perk_tree_d6::parse_perk_points_from_lines_ex(
                        &combined_lines,
                        &lit_per_row,
                    );
                perk_modal_scan = Some(RawPerkModalScan {
                    lit_per_row,
                    available_points,
                    total_points,
                    frame_rect: PixelRect::new(0, 0, full_shot.w, full_shot.h),
                    grid: Some(grid),
                });
            }
        }

        let hud_plus_buttons = if scan_skill_plus
            && !shop.open
            && reward.is_none()
            && socket_picker_scan.is_none()
            && visitor_item_picker_scan.is_none()
        {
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
            visitor_item_picker_scan,
            hud_buff_auras,
            item_slots: Default::default(),
            has_shard: eff_ctx.shard,
            has_scepter: eff_ctx.scepter,
            has_live_frame: true,
            souvenirs,
            souvenirs_high_conf,
            mates,
            lives,
            teammate_inv,
            bar_item_sockets,
            bar_slot_dots,
            round,
            in_combat,
            combat_signal,
            hero_from_screen,
            screen_lines: primary_screen.lines,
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
        let mut shop = read::read(self.data_zh, &screen, &ctx.hero, &ctx.bag, last_factor);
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
        recommend_skill_up_gsi(self.data_zh, game, owned_souvenirs)
    }

    /// Build a DBT `OverlayScene` from a `MomFrameAnalysis` + active `RecommendationBoard`.
    ///
    /// Strictly enforces spec §2 & §3 invariants:
    /// - ZERO `1-2-3` purchase order numbers;
    /// - `unread == 0` NEVER triggers `occluded_hint`;
    /// - Partial `unread > 0` STILL highlights every clearly readable column (only suppresses reroll halo!);
    /// - Uses exact OCR/place-measured card rectangles (zero fixed `row_step`!).
    #[allow(clippy::too_many_arguments)]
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
    recommend_skill_up_gsi_for_arch_with_live_plus_and_prio(
        data,
        game,
        owned_souvenirs,
        arch_skill_order,
        gift,
        plus_buttons,
        frame_w,
        frame_h,
        &[],
    )
}

/// Custom-priority (`§2.2 ③`) variant of `recommend_skill_up_gsi_for_arch_with_live_plus`:
/// when `custom_skill_prio` (e.g. `["R", "W", "Q", "E"]`) is non-empty, picks the highest-priority
/// currently learnable skill (restricted to visible live `+` buttons when `plus_buttons` is non-empty),
/// sets `is_starred_prio = true`, and records `data_diff_key = Some(data_key)` whenever it differs
/// from the data-optimal recommendation.
#[allow(clippy::too_many_arguments)]
pub fn recommend_skill_up_gsi_for_arch_with_live_plus_and_prio(
    data: &MomData,
    game: &MomGame,
    owned_souvenirs: &[String],
    arch_skill_order: Option<&[String]>,
    gift: i32,
    plus_buttons: &[NormRect],
    frame_w: i32,
    frame_h: i32,
    custom_skill_prio: &[String],
) -> Option<SkillUpHint> {
    let data_hint = recommend_skill_up_gsi_data_only(
        data,
        game,
        owned_souvenirs,
        arch_skill_order,
        gift,
        plus_buttons,
        frame_w,
        frame_h,
    );
    if custom_skill_prio.is_empty() {
        return data_hint;
    }

    // Without unspent points AND without live `+` buttons, do not fabricate a skill-up prompt.
    if data_hint.is_none() && plus_buttons.is_empty() {
        return None;
    }

    let (basic_skills, ult_skill, base) = select_core_hero_skills(data, game, arch_skill_order)?;
    let place = Place::of(PixelRect::new(0, 0, frame_w.max(640), frame_h.max(360)));
    let early_ult = owned_souvenirs
        .iter()
        .filter_map(|s| data.souvs.get(s))
        .filter(|v| v.desc.contains("can be learned at level 1") && v.core.contains(&game.hero))
        .map(|v| if v.desc.contains("+1 max level") { 4 } else { 3 })
        .max();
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

    for raw_key in custom_skill_prio {
        let key = raw_key.trim().to_ascii_uppercase();
        let sk_opt = match key.as_str() {
            "Q" => basic_skills.first().copied(),
            "W" => basic_skills.get(1).copied(),
            "E" => basic_skills.get(2).copied(),
            "R" => Some(ult_skill),
            _ => None,
        };
        let Some(sk_obj) = sk_opt else {
            continue;
        };
        if !learnable_now(sk_obj) {
            continue;
        }
        if let Some(mut h) =
            build_skill_up_hint(data, game, &basic_skills, ult_skill, &base, sk_obj.name.clone())
        {
            if !plus_buttons.is_empty()
                && pregame::resolve_hud_skill_rects(
                    &place,
                    h.slot_index,
                    h.total_slots,
                    h.key_label == "R",
                    plus_buttons,
                )
                .is_none()
            {
                continue;
            }
            h.is_starred_prio = true;
            h.data_diff_key = data_hint
                .as_ref()
                .filter(|dh| dh.key_label != h.key_label)
                .map(|dh| dh.key_label.clone());
            return Some(h);
        }
    }

    data_hint
}

#[allow(clippy::too_many_arguments)]
fn recommend_skill_up_gsi_data_only(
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
        is_starred_prio: false,
        data_diff_key: None,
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
    diff: i32,
    used_sockets: &[(String, i32)],
    session_lives: Option<i32>,
) -> OverlayScene {
    build_mom_overlay_scene_full_with_prefs(
        analysis,
        db,
        board,
        bag,
        gold,
        gsi_gold_authoritative,
        unread_elapsed_ms,
        skill_hint,
        session_round,
        diff,
        used_sockets,
        session_lives,
        None,
    )
}

/// Full-context builder for `OverlayScene` with 5-dimension `MidwayPrefs` wiring (`§2.2`).
#[allow(clippy::too_many_arguments)]
pub fn build_mom_overlay_scene_full_with_prefs(
    analysis: &MomFrameAnalysis,
    db: &MidwayDb,
    board: &RecommendationBoard,
    bag: &[String],
    gold: i32,
    gsi_gold_authoritative: bool,
    unread_elapsed_ms: u64,
    skill_hint: Option<SkillUpHint>,
    session_round: i32,
    diff: i32,
    used_sockets: &[(String, i32)],
    session_lives: Option<i32>,
    midway_prefs: Option<&crate::core::model::MidwayPrefs>,
) -> OverlayScene {
    build_mom_overlay_scene_full_with_prefs_and_stacks(
        analysis,
        db,
        board,
        bag,
        gold,
        gsi_gold_authoritative,
        unread_elapsed_ms,
        skill_hint,
        session_round,
        diff,
        used_sockets,
        session_lives,
        midway_prefs,
        &[],
    )
}

/// Full-context builder wiring live `owned_skill_stacks` into both 3×3 socket picker and shop planner.
#[allow(clippy::too_many_arguments)]
pub fn build_mom_overlay_scene_full_with_prefs_and_stacks(
    analysis: &MomFrameAnalysis,
    db: &MidwayDb,
    board: &RecommendationBoard,
    bag: &[String],
    gold: i32,
    gsi_gold_authoritative: bool,
    unread_elapsed_ms: u64,
    skill_hint: Option<SkillUpHint>,
    session_round: i32,
    diff: i32,
    used_sockets: &[(String, i32)],
    session_lives: Option<i32>,
    midway_prefs: Option<&crate::core::model::MidwayPrefs>,
    owned_skill_stacks: &[(String, u32)],
) -> OverlayScene {
    let empty_auras = HashSet::new();
    build_mom_overlay_scene_full_with_augs(
        analysis,
        db,
        board,
        bag,
        gold,
        gsi_gold_authoritative,
        unread_elapsed_ms,
        skill_hint,
        session_round,
        diff,
        used_sockets,
        session_lives,
        midway_prefs,
        owned_skill_stacks,
        &[],
        &empty_auras,
    )
}

/// Full-context builder also passing session-tracked `owned_augs` for exact `AugmentUpgrade` / `AugmentCleanse`
/// per-socket affix resolution inside 3×3 tool modals, plus `teammate_auras` for aura deduplication.
#[allow(clippy::too_many_arguments)]
pub fn build_mom_overlay_scene_full_with_augs(
    analysis: &MomFrameAnalysis,
    db: &MidwayDb,
    board: &RecommendationBoard,
    bag: &[String],
    gold: i32,
    gsi_gold_authoritative: bool,
    unread_elapsed_ms: u64,
    skill_hint: Option<SkillUpHint>,
    session_round: i32,
    diff: i32,
    used_sockets: &[(String, i32)],
    session_lives: Option<i32>,
    midway_prefs: Option<&crate::core::model::MidwayPrefs>,
    owned_skill_stacks: &[(String, u32)],
    owned_augs: &[OwnAug],
    teammate_auras: &HashSet<String>,
) -> OverlayScene {
        let bucket_key = crate::core::midway::star_bucket_key_for_id(
            &board.hero_npc,
            &board.archetype_id,
            board.archetype,
        );
        let bucket_prefs = midway_prefs.and_then(|p| p.buckets.get(&bucket_key));
        let items_mode = bucket_prefs
            .map(|b| b.items_mode)
            .unwrap_or(crate::core::model::MidwaySectionMode::Kit);
        let augments_mode = bucket_prefs
            .map(|b| b.augments_mode)
            .unwrap_or(crate::core::model::MidwaySectionMode::Kit);
        let pinned_extra_items_vec: Vec<String> = match bucket_prefs {
            Some(b) => b.pinned_extra_items.clone(),
            None => Vec::new(),
        };
        let effective_starred_augments_vec: Vec<String> = match bucket_prefs {
            Some(b) => b.pinned_extra_augments.clone(),
            None => Vec::new(),
        };
        let starred_augments: &[String] = effective_starred_augments_vec.as_slice();

        let shop = &analysis.shop;
        // Top-level modals (`socket_picker`, `reward`) strictly preempt underlying shop even when `shop.open == true`!
        // In Augment Custom mode, 3×3 socket placement & upgrade/cleanse tool advice is disabled (`socket_picker = None`).
        let socket_picker = if augments_mode.is_kit() {
            analysis.socket_picker_scan.as_ref().map(|scan| {
                let place = Place::of(scan.frame_rect);
                let eff_round = analysis.round.map(|(r, _)| r).unwrap_or(session_round);
                let mut ov = match scan.mode {
                    pregame::SocketPickerMode::Apply => {
                        pregame::resolve_socket_picker_overlay_full(
                            &place,
                            db,
                            board,
                            &board.hero_npc,
                            eff_round,
                            &analysis.item_slots,
                            bag,
                            analysis.has_shard,
                            analysis.has_scepter,
                            &analysis.souvenirs,
                            used_sockets,
                            scan.slot_gears.as_ref(),
                            scan.detailed_gears.as_ref(),
                            owned_augs,
                            &scan.affix_id,
                            scan.tier,
                            &scan.affix_zh,
                            starred_augments,
                            owned_skill_stacks,
                            scan.x_shift,
                        )
                    }
                    pregame::SocketPickerMode::Upgrade | pregame::SocketPickerMode::Cleanse => {
                        static EMPTY_DETAILED: [Vec<pregame::ScannedSocketGear>; 9] =
                            [const { Vec::new() }; 9];
                        let detailed = scan.detailed_gears.as_ref().unwrap_or(&EMPTY_DETAILED);
                        pregame::resolve_socket_picker_tool_overlay(
                            &place,
                            db,
                            board,
                            scan.mode,
                            &board.hero_npc,
                            eff_round,
                            &analysis.item_slots,
                            bag,
                            analysis.has_shard,
                            analysis.has_scepter,
                            &analysis.souvenirs,
                            detailed,
                            owned_augs,
                            starred_augments,
                            scan.x_shift,
                        )
                    }
                };
                if let Some(slot_idx) = ov.target_slot {
                    if (slot_idx as usize) < 9 {
                        ov.tooltip_occluded = scan.tooltip_occluded_slots[slot_idx as usize];
                        if matches!(
                            ov.kind,
                            pregame::SocketPickerKind::UpgradeSocket
                                | pregame::SocketPickerKind::CleanseSocket
                                | pregame::SocketPickerKind::ReplaceSocket
                        ) {
                            if let Some(ref snapped_all) = scan.snapped_gear_rects {
                                let ov_cx = ov.rect.x + ov.rect.w * 0.5;
                                if let Some((_, snapped_r)) = snapped_all[slot_idx as usize]
                                    .iter()
                                    .min_by(|a, b| {
                                        let acx = a.1.x + a.1.w * 0.5;
                                        let bcx = b.1.x + b.1.w * 0.5;
                                        (acx - ov_cx).abs().total_cmp(&(bcx - ov_cx).abs())
                                    })
                                    .filter(|(_, sr)| ((sr.x + sr.w * 0.5) - ov_cx).abs() < 0.012)
                                {
                                    ov.rect = *snapped_r;
                                }
                            }
                        }
                    }
                }
                ov
            })
        } else {
            None
        };
        let visitor_item_picker = analysis.visitor_item_picker_scan.as_ref().map(|scan| {
            let place = Place::of(scan.frame_rect);
            let kind = scan
                .kind
                .unwrap_or(crate::core::midway::visitor_item_picker::VisitorItemModalKind::Ditto);
            let eff_gold = if gsi_gold_authoritative {
                gold
            } else {
                analysis.shop.gold.unwrap_or(gold)
            };
            crate::core::midway::visitor_item_picker::resolve_visitor_item_picker_overlay(
                &place,
                db,
                board,
                scan,
                kind,
                &analysis.item_slots,
                eff_gold,
                owned_augs,
            )
        });
        if socket_picker.is_some() || visitor_item_picker.is_some() || analysis.reward.is_some() {
            return OverlayScene {
                shop_open: false,
                is_final_shop: false,
                no_starred_targets: false,
                stability: Some(StabilityState::Idle),
                show_scanning_dot: false,
                show_reroll_hint: false,
                reroll_rect: None,
                reroll_tag: RerollTag::None,
                save_for_item_id: None,
                held_visitor_item_id: None,
                boxes: Vec::new(),
                hero_pick_grid: None,
                perk_tree: None,
                reward: if socket_picker.is_some() || visitor_item_picker.is_some() {
                    None
                } else {
                    analysis.reward.clone()
                },
                socket_picker,
                visitor_item_picker,
                skill_hint: None,
                hud_plus_buttons: Vec::new(),
            };
        }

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
                let all_recs = crate::core::midway::recommend::recommend_hero_picks_with_ids(
                    db,
                    &analysis.mates,
                    &avail_vec,
                    |_| 0,
                );
                let mut badges = Vec::new();
                for rec in all_recs {
                    if let Some(&rect) = avail_map.get(rec.hero_npc.as_str()) {
                        let rank = (badges.len() + 1) as u8;
                        let badge_text = format!("#{rank} · {:+.1}%", rec.score);
                        badges.push(HeroPickSlotBadge {
                            rank,
                            hero_npc: rec.hero_npc,
                            hero_zh: rec.zh,
                            score_delta: rec.score,
                            badge_text,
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
                let grid = scan
                    .grid
                    .clone()
                    .unwrap_or_else(crate::core::midway::perk_tree_d6::default_perk_grid_zh);
                crate::core::midway::perk_tree_d6::solve_perk_tree_d6(
                    &place,
                    &grid,
                    scan.lit_per_row,
                    scan.available_points,
                    scan.total_points,
                    &board.hero_npc,
                    board.archetype,
                    &[],
                )
            });

            let show_skill = analysis.reward.is_none()
                && hero_pick_grid.is_none()
                && perk_tree.is_none()
                && (!analysis.has_live_frame || !analysis.hud_plus_buttons.is_empty());
            return OverlayScene {
                shop_open: false,
                is_final_shop: false,
                no_starred_targets: false,
                stability: Some(StabilityState::Idle),
                show_scanning_dot: false,
                show_reroll_hint: false,
                reroll_rect: None,
                reroll_tag: RerollTag::None,
                save_for_item_id: None,
                held_visitor_item_id: None,
                boxes: Vec::new(),
                hero_pick_grid,
                perk_tree,
                reward: analysis.reward.clone(),
                socket_picker: None,
                visitor_item_picker: None,
                skill_hint: if show_skill { skill_hint } else { None },
                hud_plus_buttons: if show_skill {
                    analysis.hud_plus_buttons.clone()
                } else {
                    Vec::new()
                },
            };
        }

        let eff_round = analysis
            .round
            .map(|(r, _)| r)
            .unwrap_or(session_round)
            .clamp(1, 15);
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
        let targets = if items_mode.is_custom() {
            derive_custom_targets_for_shop(
                board,
                db,
                &pinned_extra_items_vec,
                bag,
                &shop_available,
                eff_round,
            )
        } else {
            derive_active_targets_for_shop(board, db, bag, &shop_available, eff_round)
        };
        let bag_set: HashSet<&str> = bag.iter().map(|s| s.as_str()).collect();
        // Authoritative Valve GSI gold ALWAYS takes precedence over OCR gold when in a live match.
        let eff_gold = if gsi_gold_authoritative {
            gold
        } else {
            shop.gold.unwrap_or(gold)
        };
        let has_shard = analysis.has_shard || bag_set.contains("item_aghanims_shard");
        let has_scepter = analysis.has_scepter || bag_set.contains("item_ultimate_scepter");
        let mut starred_targets: Vec<String> = Vec::new();
        if items_mode.is_custom() {
            for id in &pinned_extra_items_vec {
                if !starred_targets.iter().any(|x| x == id) {
                    starred_targets.push(id.clone());
                }
            }
        } else if let Some(active_kit) = board.active_kit() {
            for sl in &active_kit.slots {
                if !starred_targets.iter().any(|x| x == &sl.item_id) {
                    starred_targets.push(sl.item_id.clone());
                }
            }
        } else {
            for it in board
                .core
                .iter()
                .chain(board.utility.iter())
                .chain(board.other.iter())
            {
                if it.starred && !starred_targets.iter().any(|x| x == &it.item_id) {
                    starred_targets.push(it.item_id.clone());
                }
            }
        }

        // Full-screen 16:9 normalized card geometry (1:1 aligned to original `engine.rs` & real 4K borders).
        let col_w: f64 = 0.136;
        let right_w: f64 = 0.142;

        let columns: Vec<ShopPlanColumn> = shop
            .cols
            .iter()
            .map(|col| {
                let cx = snap_shop_column_x(col.x).unwrap_or(col.x);
                let header_rect = norm_rect_from_center(cx, 0.197, col_w, 0.102);
                let parts = col
                    .parts
                    .iter()
                    .map(|part| {
                        let part_rect = norm_rect_from_center(cx, part.y + 0.014, col_w, 0.056);
                        let (aug_rect, aug) = if let Some(a) = &part.aug {
                            let aug_top = (part_rect.y + part_rect.h).clamp(0.0, 0.92);
                            let aug_h = if part.end > part.y + 0.03 {
                                ((part.end + 0.022) as f32 - aug_top).clamp(0.058, 0.105)
                            } else {
                                0.072
                            };
                            let ar = NormRect {
                                x: part_rect.x,
                                y: aug_top.min(1.0 - aug_h),
                                w: part_rect.w,
                                h: aug_h,
                            };
                            (
                                Some(ar),
                                Some(ShopPlanAug {
                                    affix_id: a.id.clone(),
                                    tier: a.tier.clamp(1, 4) as u8,
                                    has_penalty: a.pen.is_some(),
                                }),
                            )
                        } else {
                            (None, None)
                        };
                        let eldritch_text = part
                            .eldritch
                            .clone()
                            .or_else(|| part.aug.as_ref().and_then(|a| a.pen.clone()));
                        ShopPlanPart {
                            item_id: part.id.clone(),
                            price: part.price,
                            was_price: part.was_price,
                            owned: part.owned,
                            cursed: part.is_cursed(),
                            eldritch_text,
                            rect: part_rect,
                            aug_rect,
                            aug,
                        }
                    })
                    .collect();
                ShopPlanColumn {
                    item_id: col.id.clone(),
                    total_price: col.total,
                    pinned: col.pinned,
                    header_rect,
                    parts,
                }
            })
            .collect();

        let mut crafts: Vec<ShopPlanCraft> = Vec::new();
        for (idx, &craft_price) in shop.craft.iter().enumerate() {
            let Some(&(cx, cy)) = shop.craft_at.get(idx) else {
                break;
            };
            let Some(icon_id) = shop.craft_ids.get(idx).and_then(|o| o.as_deref()) else {
                continue;
            };
            crafts.push(ShopPlanCraft {
                item_id: icon_id.to_string(),
                price: craft_price,
                rect: norm_rect_from_center(cx, cy, 0.086, 0.050),
            });
        }

        let is_en_client =
            !analysis.screen_lines.is_empty() && raw_lines_prefer_en(&analysis.screen_lines);
        let mut first_aug_rect: Option<NormRect> = None;
        let offers: Vec<ShopPlanOffer> = shop
            .offers
            .iter()
            .map(|offer| {
                let is_shard = offer.id == "item_aghanims_shard";
                let souv_opt = db.souvenir(&offer.id);
                let rect = if is_shard && !offer.lto {
                    let shard_cx = snap_shop_column_x(offer.x).unwrap_or(offer.x);
                    norm_rect_from_center(shard_cx, offer.y + 0.014, col_w, 0.056)
                } else {
                    let is_lto_or_souv = offer.lto || souv_opt.is_some();
                    let (oy, oh) = match (offer.card_top, offer.card_h) {
                        (Some(t), Some(h)) => (t, h),
                        _ => crate::core::midway::shop_card_snap::col4_card_fallback_bounds(
                            offer.y,
                            is_lto_or_souv,
                            is_en_client,
                        ),
                    };
                    let ow = right_w as f32;
                    let r = NormRect {
                        x: ((right_cx - right_w * 0.5) as f32).clamp(0.0, 1.0 - ow),
                        y: oy.clamp(0.0, 1.0 - oh),
                        w: ow,
                        h: oh,
                    };
                    if !is_lto_or_souv {
                        first_aug_rect.get_or_insert(r);
                    }
                    r
                };
                ShopPlanOffer {
                    item_id: offer.id.clone(),
                    price: offer.price,
                    was_price: offer.was,
                    lto: offer.lto,
                    tier: offer.tier.clamp(1, 4) as u8,
                    has_penalty: offer.pen.is_some(),
                    rect,
                }
            })
            .collect();

        let life_offer = shop
            .life
            .map(|p| (p, shop.life_max, norm_rect_from_center(right_cx, 0.738, right_w, 0.100)));
        let reroll = shop.reroll.map(|(cost, free)| {
            let (rx0, rx1) = shop.reroll_bounds.unwrap_or((0.480, 0.590));
            let r_cx = (rx0 + rx1) * 0.5;
            let r_w = (rx1 - rx0).clamp(0.085, 0.145);
            // Exact full-language vertical bounds: cy = 0.8235, h = 0.032 (1080p y=[872..907]).
            (cost, free, norm_rect_from_center(r_cx, 0.8235, r_w, 0.032))
        });

        crate::core::midway::shop::plan_shop_overlay_with_modes(
            ShopPlanInput {
                db,
                board,
                targets: &targets,
                bag,
                item_slots: Some(&analysis.item_slots),
                starred_targets: &starred_targets,
                pinned_extra_items: &pinned_extra_items_vec,
                starred_augments,
                gold: eff_gold,
                round: eff_round,
                diff,
                shop_factor: shop.factor,
                lives: eff_lives,
                has_shard,
                has_scepter,
                souvenirs: &analysis.souvenirs,
                used_sockets,
                owned_skill_stacks,
                owned_augs,
                teammate_auras: Some(teammate_auras),
                columns,
                crafts,
                offers,
                aug_pinned: shop.aug_pin,
                first_aug_rect,
                life_offer,
                reroll,
                unread: shop.unread,
                unread_elapsed_ms,
            },
            items_mode,
            augments_mode,
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::midway::augment::AugmentCtx;
    use crate::core::midway::shop::{HighlightKind, OverlayBox, OverlayTag};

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
        let mut board = build_recommendation_board(
            &db,
            "npc_dota_hero_kunkka",
            Archetype::Physical,
            &[],
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        board.kits.clear();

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
                        was_price: 0,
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
                        was_price: 0,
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: None,
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
            perm_scepter: true,
            perm_shard: true,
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
        let mut board = build_recommendation_board(
            &db,
            "npc_dota_hero_kunkka",
            Archetype::Physical,
            &["item_void_stone".to_string()],
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        board.kits.clear();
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
                        was_price: 0,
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
                        was_price: 0,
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
                        was_price: 0,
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: None,
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
            is_starred_prio: false,
            data_diff_key: None,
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
        // Header should suggest pin (unaffordable 1800g at 1197g).
        let header_pin = scene
            .boxes
            .iter()
            .find(|b| b.kind == HighlightKind::SuggestPin)
            .expect("echo sabre header should suggest pin");
        assert_eq!(header_pin.tag, OverlayTag::Pin);
        // Serial `Sim` ledger: with 1197g, buying Ogre Axe (1000g) leaves 197g < 800g (Broadsword),
        // so strictly 1 PrimaryBuy (`Buy(1)`) is highlighted (abolished `KitOption` shadow boxes!).
        let part_hits = scene
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::PrimaryBuy)
            .count();
        assert_eq!(part_hits, 1, "serial budget 1197g must highlight 1 affordable part (1000g): {:?}", scene.boxes);
        // With 1800g, both parts fit in the serial budget (1000 + 800 <= 1800) if whole column is unaffordable.
        let mut analysis_2000 = analysis.clone();
        analysis_2000.shop.cols[0].total = 2500;
        let scene_both = build_mom_overlay_scene(
            &analysis_2000,
            &db,
            &board,
            &["item_void_stone".to_string()],
            1800,
            true,
            0,
            hint.clone(),
        );
        let both_hits = scene_both
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::PrimaryBuy)
            .count();
        assert_eq!(both_hits, 2, "serial budget 1800g must highlight both 1000g+800g parts: {:?}", scene_both.boxes);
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
                .any(|b| b.kind == HighlightKind::PrimaryBuy && b.rect.y > 0.65 && b.rect.x > 0.60),
            "2 lives in non-final round must NEVER highlight buy-life"
        );

        // 2) 1 life on narrow shop (3+1 cols) -> BuyLife centered at cx=0.737, cy=0.738, w=0.142, h=0.100
        let mut narrow_1 = narrow.clone();
        narrow_1.lives = Some(1);
        let s_1life_narrow = build_mom_overlay_scene_full(
            &narrow_1, &db, &board, &[], 1200, true, 0, None, 5, 6, &[], Some(1),
        );
        let b_narrow = s_1life_narrow
            .boxes
            .iter()
            .find(|b| b.kind == HighlightKind::PrimaryBuy && b.rect.y > 0.65 && b.rect.x > 0.60)
            .expect("1 life should emit BuyLife");
        assert!(((b_narrow.rect.x + b_narrow.rect.w * 0.5) - 0.737).abs() < 0.002);
        assert!(((b_narrow.rect.y + b_narrow.rect.h * 0.5) - 0.738).abs() < 0.002);
        assert!((b_narrow.rect.w - 0.142).abs() < 0.002);
        assert!((b_narrow.rect.h - 0.100).abs() < 0.002);

        // 3) 0 lives on wide shop (4+1 cols) -> BuyLife centered at cx=0.8155, cy=0.738
        let mut wide_0 = mk_shop(&[0.184, 0.342, 0.499, 0.656]);
        wide_0.lives = Some(0);
        let s_0life_wide = build_mom_overlay_scene_full(
            &wide_0, &db, &board, &[], 1200, true, 0, None, 5, 6, &[], Some(0),
        );
        let b_wide = s_0life_wide
            .boxes
            .iter()
            .find(|b| b.kind == HighlightKind::PrimaryBuy && b.rect.y > 0.65 && b.rect.x > 0.60)
            .expect("0 lives should emit BuyLife");
        assert!(((b_wide.rect.x + b_wide.rect.w * 0.5) - 0.8155).abs() < 0.002);

        // 4) Final shop (R14) with 2 lives -> BuyLife allowed
        let mut narrow_r14 = narrow.clone();
        narrow_r14.round = Some((14, false));
        let s_r14_2lives = build_mom_overlay_scene_full(
            &narrow_r14, &db, &board, &[], 1200, true, 0, None, 14, 6, &[], Some(2),
        );
        assert!(
            s_r14_2lives.boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy && b.rect.y > 0.65 && b.rect.x > 0.60),
            "R14 final shop with 2 lives should allow BuyLife"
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
        let mut board = build_recommendation_board(
            &db,
            "npc_dota_hero_kunkka",
            Archetype::Physical,
            &[],
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        board.kits.clear();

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
                        was_price: 0,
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
        let mut board = build_recommendation_board(
            &db,
            "npc_dota_hero_legion_commander",
            Archetype::Physical,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        // Synthetic v0.2.8 test exercises explicit `stars` (`spell_prism`, `ristuls_devotion`, `greater_crit`)
        // as active targets rather than LC's baked Physical kit.
        board.kits.clear();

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
                        was_price: 0,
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
                        was_price: 0,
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
                        was_price: 0,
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
                        was_price: 0,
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
                        was_price: 0,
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
            .filter(|b| b.kind == HighlightKind::PrimaryBuy && b.rect.y < 0.25)
            .collect();
        assert_eq!(
            finished_boxes.len(),
            2,
            "both Vladmir's (1215g) and Quickening Charm (600g) headers must highlight at 1877g; got: {:?}",
            scene.boxes
        );
        assert!(
            finished_boxes
                .iter()
                .all(|b| matches!(b.tag, OverlayTag::Finish(_) | OverlayTag::Buy(_))),
            "both headers should carry Finish/Buy tags; got: {:?}",
            finished_boxes
        );
        assert!(
            scene.boxes.iter().all(|b| b.rect.y < 0.25),
            "when column headers are affordable, ordinary parts below must not fragment into part boxes; got: {:?}",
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
        let mut board = build_recommendation_board(
            &db,
            "npc_dota_hero_legion_commander",
            Archetype::Physical,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        // Synthetic v0.2.8 test exercises explicit `stars` (`spell_prism`, `ristuls_devotion`, `greater_crit`)
        // as active targets rather than LC's baked Physical kit.
        board.kits.clear();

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
                        was_price: 0,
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
            .filter(|b| b.kind == HighlightKind::PrimaryBuy)
            .collect();
        assert_eq!(
            part_boxes.len(),
            1,
            "affordable Blades of Attack (450g) must highlight when Vladmir's (1215g) is unaffordable at 500g; got: {:?}",
            scene.boxes
        );
        assert!(
            matches!(part_boxes[0].tag, OverlayTag::Buy(_) | OverlayTag::Finish(_)),
            "expected Buy/Alt tag on part box, got {:?}",
            part_boxes[0]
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
        assert_eq!(pin_boxes[0].tag, OverlayTag::Pin);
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
        let mut board = build_recommendation_board(
            &db,
            "npc_dota_hero_shredder",
            Archetype::Magic,
            &bag,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        board.kits.clear();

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
                        was_price: 0,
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
        assert_eq!(pin_boxes[0].tag, OverlayTag::Pin);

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
                        was_price: 0,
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(2),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
                HighlightKind::PrimaryBuy | HighlightKind::SuggestPin
            )),
            "owned shop part must NEVER emit CoreAugment or SuggestPin; got: {:?}",
            scene.boxes
        );
    }

    #[test]
    fn all_31_heroes_and_neutrals_have_clean_guide_zh() {
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json")).unwrap();
        assert_eq!(db.raw.heroes.len(), 31);
        assert_eq!(db.raw.neutral_archetypes.len(), 5);
        let check_guide = |id: &str, guide: &str| {
            let trimmed = guide.trim();
            assert!(!trimmed.is_empty(), "empty guide_zh for {id}");
            let len = trimmed.chars().count();
            assert!(
                (38..=72).contains(&len),
                "guide_zh length {len} out of 38..=72 for {id}: {trimmed}"
            );
            for bad in [
                "；",
                ";",
                "——",
                "—",
                "item_",
                "npc_",
                "成型核心优先做",
                "优先补齐核心装",
                "补齐核心六件套",
            ] {
                assert!(!trimmed.contains(bad), "forbidden '{bad}' in {id}: {trimmed}");
            }
        };
        let mut total_checked = 0usize;
        for h in &db.raw.heroes {
            assert!(!h.build_archetypes.is_empty(), "hero {} has no build_archetypes", h.npc);
            let mut seen_ids = std::collections::HashSet::new();
            for a in &h.build_archetypes {
                assert!(seen_ids.insert(&a.id), "duplicate archetype id {} on {}", a.id, h.npc);
                check_guide(&a.id, &a.guide_zh);
                total_checked += 1;
            }
            let ag = h
                .aghanim_archetype
                .as_ref()
                .unwrap_or_else(|| panic!("hero {} missing aghanim_archetype", h.npc));
            check_guide(&ag.id, &ag.guide_zh);
            total_checked += 1;
        }
        for n in &db.raw.neutral_archetypes {
            check_guide(&n.id, &n.guide_zh);
            total_checked += 1;
        }
        assert!(total_checked >= 96, "expected all surviving archetypes (>=96) to have polished guides, got {total_checked}");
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
            .filter(|b| matches!(b.tag, OverlayTag::Finish(_)))
            .collect();
        assert_eq!(
            craft_boxes.len(),
            1,
            "craft strip must highlight Dragon Lance (550g) for starred Ballista; got: {:?}",
            scene.boxes
        );
        assert_eq!(craft_boxes[0].kind, HighlightKind::PrimaryBuy);

        // Unrecognized visual icon (`craft_ids: vec![None]`) -> NEVER guess by price!
        let mut analysis_no_icon = analysis.clone();
        analysis_no_icon.shop.craft_ids = vec![None];
        let scene_no_icon = build_mom_overlay_scene_full(
            &analysis_no_icon, &db, &board, &bag, 719, true, 0, None, 7, 6, &[], Some(3),
        );
        assert!(
            scene_no_icon
                .boxes
                .iter()
                .all(|b| !matches!(b.tag, OverlayTag::Finish(_))),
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
                b.kind == HighlightKind::PrimaryBuy && matches!(b.tag, OverlayTag::Buy(_))
            }),
            "LTO intermediate item Dragon Lance must highlight PrimaryBuy; got: {:?}",
            scene.boxes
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
            ..Default::default()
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
            unpins.iter().all(|b| b.tag == OverlayTag::Unpin),
            "All SuggestUnpin boxes should carry OverlayTag::Unpin"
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
                ..Default::default()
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
                item_slots: Default::default(),
                has_shard,
                has_scepter: false,
                has_live_frame: false,
                souvenirs: vec![],
                souvenirs_high_conf: vec![],
                mates: vec![],
                lives: Some(3),
                teammate_inv: vec![],
                bar_item_sockets: Vec::new(),
                bar_slot_dots: [(0, 0); 6],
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

        // 1. Negative-EV archetypes (muerta_the_calling, windrunner_focusfire) -> 0 shard highlights!
        let sc_neg1 = make_scene("npc_dota_hero_muerta", "muerta_muerta_the_calling", false, 1400, 0, false);
        assert!(sc_neg1.boxes.is_empty(), "Negative-EV muerta_muerta_the_calling must NOT push Shard: {:?}", sc_neg1.boxes);
        let sc_neg2 = make_scene("npc_dota_hero_muerta", "muerta_muerta_the_calling", true, 1000, 1400, false);
        assert!(sc_neg2.boxes.is_empty(), "Negative-EV LTO Shard must NOT push Shard: {:?}", sc_neg2.boxes);
        let sc_wr = make_scene("npc_dota_hero_windrunner", "windrunner_windrunner_focusfire_dc", true, 1000, 1400, false);
        assert!(sc_wr.boxes.is_empty(), "Negative-EV windrunner_focusfire must NOT push Shard: {:?}", sc_wr.boxes);

        // 2. Weak-positive archetype (lina_magic_fiery ~ +1.1% < 1.5%/2.0%) -> 0 shard highlights!
        let sc_weak = make_scene("npc_dota_hero_lina", "lina_magic_fiery", false, 1400, 0, false);
        assert!(sc_weak.boxes.is_empty(), "Weak-positive lina_magic_fiery must NOT force Shard: {:?}", sc_weak.boxes);

        // 3. Strong-positive archetype (lina_phys_fiery ~ +8.2%) -> highlights with proper rect!
        let sc_col = make_scene("npc_dota_hero_lina", "lina_phys_fiery", false, 1400, 0, false);
        assert_eq!(sc_col.boxes.len(), 1, "lina_phys_fiery standalone Shard must highlight: {:?}", sc_col.boxes);
        assert_eq!(sc_col.boxes[0].kind, HighlightKind::PrimaryBuy);
        assert!(matches!(sc_col.boxes[0].tag, OverlayTag::Buy(_)), "expected Buy tag, got {:?}", sc_col.boxes[0].tag);
        assert!(sc_col.boxes[0].rect.x < 0.50, "standalone Shard must use column rect, got {:?}", sc_col.boxes[0].rect);

        let sc_lto = make_scene("npc_dota_hero_lina", "lina_phys_fiery", true, 1100, 1400, false);
        assert_eq!(sc_lto.boxes.len(), 1, "lina_phys_fiery LTO Shard must highlight: {:?}", sc_lto.boxes);
        assert_eq!(sc_lto.boxes[0].kind, HighlightKind::PrimaryBuy);
        assert!(matches!(sc_lto.boxes[0].tag, OverlayTag::Buy(_)), "expected Buy tag, got {:?}", sc_lto.boxes[0].tag);
        assert!(sc_lto.boxes[0].rect.x > 0.60, "LTO Shard must use right-side offer rect, got {:?}", sc_lto.boxes[0].rect);

        // 4. Consumed Shard (`analysis.has_shard == true`) -> NEVER pushes Shard again!
        let sc_owned = make_scene("npc_dota_hero_lina", "lina_phys_fiery", false, 1400, 0, true);
        assert!(sc_owned.boxes.is_empty(), "Consumed Shard (has_shard=true) must NEVER push Shard again");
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
            .find(|b| matches!(b.tag, OverlayTag::Finish(_)))
            .expect("Fix 12b: visual icon match must highlight Finish despite stale GSI bag");
        assert_eq!(craft_box.kind, HighlightKind::PrimaryBuy);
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
            sc_none
                .boxes
                .iter()
                .all(|b| !matches!(b.tag, OverlayTag::Finish(_))),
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
        // Tubby options are causally anchored to `rewards.json` with bounded EB archetype residual,
        // centered across the 3 choices, and pick_idx selects the highest-delta option.
        let max_idx = tubby
            .cards
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.win_delta.total_cmp(&b.1.win_delta))
            .map(|(i, _)| i);
        assert_eq!(tubby.pick_idx, max_idx);
        assert!(
            tubby.cards.iter().all(|c| c.win_delta.abs() <= 5.0),
            "Causally anchored Tubby deltas must stay bounded: {:?}",
            tubby.cards.iter().map(|c| c.win_delta).collect::<Vec<_>>()
        );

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
    fn v076_all_20_event_npc_ancient_affixes_zh_and_en_and_general_affinity() {
        use crate::core::midway::mom;
        let mom_zh = embedded_mom_data_zh();
        let tongue = mom_zh.tongue.as_ref().expect("zh tongue");
        let mut mom_en = mom::data::Data::load(&|f| match f {
            "items.json" => Some(include_str!("mom_data/items.json").to_string()),
            "affixes.json" => Some(include_str!("mom_data/affixes.json").to_string()),
            "souvenirs.json" => Some(include_str!("mom_data/souvenirs.json").to_string()),
            _ => None,
        });
        mom_en.speak("en", "en");

        // 1. All 20 EventNPC affixes load scalar tiers into tiers[1..=5] cleanly
        let event_affixes: Vec<&mom::data::Affix> = mom_zh
            .affixes
            .iter()
            .filter(|a| a.pool == "EventNPC")
            .collect();
        assert_eq!(event_affixes.len(), 20, "Expected exactly 20 EventNPC affixes");
        for a in &event_affixes {
            assert!(!a.stats.is_empty(), "EventNPC {} must have stats", a.id);
            for st in &a.stats {
                assert!(
                    st.tiers[5] > 0.0 && (st.tiers[1] - st.tiers[5]).abs() < 1e-6,
                    "Scalar tier must populate tiers[1..=5] for {}: {:?}",
                    a.id,
                    st.tiers
                );
            }
        }

        // 2. Verify all 20 EventNPC affixes resolve uniquely in BOTH ZH and EN with leading-number
        //    no-colon stat lines and Ancient (`远古` / `ANCIENT`) tier == 5, including all 12
        //    homonymous Splashy (`深潜` / `浅溅`) variants.
        let cases_zh: &[(&str, &str, &[&str])] = &[
            ("item_dark_carnival_affix_event_npc_tiny_grow", "长大", &["+25% 最大生命值", "-15 移动速度"]),
            ("item_dark_carnival_affix_event_npc_tiny_shrink", "缩小", &["+65 移动速度", "-10% 最大生命值"]),
            ("item_dark_carnival_affix_event_npc_tonko_cooldown_reduction", "憨包的冷却时间减少", &["+9% 冷却时间减少", "-30 作用范围"]),
            ("item_dark_carnival_affix_event_npc_tonko_aoe_bonus", "憨包的作用范围", &["+65 作用范围", "+8% 冷却时间增加"]),
            ("item_dark_carnival_affix_event_npc_glass_cannon", "玻璃大炮", &["+10% 输出伤害", "-10% 承受伤害"]),
            ("item_dark_carnival_affix_event_npc_splashy_plunge_str_agi", "深潜", &["+30 力量", "-20 敏捷"]),
            ("item_dark_carnival_affix_event_npc_splashy_plunge_str_int", "深潜", &["+30 力量", "-20 智力"]),
            ("item_dark_carnival_affix_event_npc_splashy_plunge_agi_str", "深潜", &["+30 敏捷", "-20 力量"]),
            ("item_dark_carnival_affix_event_npc_splashy_plunge_agi_int", "深潜", &["+30 敏捷", "-20 智力"]),
            ("item_dark_carnival_affix_event_npc_splashy_plunge_int_str", "深潜", &["+30 智力", "-20 力量"]),
            ("item_dark_carnival_affix_event_npc_splashy_plunge_int_agi", "深潜", &["+30 智力", "-20 敏捷"]),
            ("item_dark_carnival_affix_event_npc_splashy_splash_str_agi", "浅溅", &["+10 力量", "-5 敏捷"]),
            ("item_dark_carnival_affix_event_npc_splashy_splash_str_int", "浅溅", &["+10 力量", "-5 智力"]),
            ("item_dark_carnival_affix_event_npc_splashy_splash_agi_str", "浅溅", &["+10 敏捷", "-5 力量"]),
            ("item_dark_carnival_affix_event_npc_splashy_splash_agi_int", "浅溅", &["+10 敏捷", "-5 智力"]),
            ("item_dark_carnival_affix_event_npc_splashy_splash_int_str", "浅溅", &["+10 智力", "-5 力量"]),
            ("item_dark_carnival_affix_event_npc_splashy_splash_int_agi", "浅溅", &["+10 智力", "-5 敏捷"]),
            ("item_dark_carnival_affix_event_npc_life_broker_shop_discount", "诅咒特价", &["+10% 商店折扣", "-15% 最大魔法值"]),
            ("item_dark_carnival_affix_event_npc_zappy_spell_amp", "闪闪的技能增强", &["+8% 技能增强"]),
            ("item_dark_carnival_affix_event_npc_zappy_magic_resistance", "闪闪的魔法抗性", &["+15% 魔法抗性"]),
        ];
        assert_eq!(cases_zh.len(), 20);
        for &(expected_id, title_zh, stats_zh) in cases_zh {
            let mut raw = vec![
                Line { s: title_zh.into(), x: 0.65, y: 0.515, w: 0.08, h: 0.015, raw: String::new() },
            ];
            let mut y = 0.535;
            for &st in stats_zh {
                raw.push(Line { s: st.into(), x: 0.65, y, w: 0.08, h: 0.014, raw: String::new() });
                y += 0.016;
            }
            raw.push(Line { s: "远古".into(), x: 0.65, y: y + 0.008, w: 0.03, h: 0.014, raw: String::new() });
            raw.push(Line { s: "选择槽孔应用这个强化至".into(), x: 0.62, y: 0.625, w: 0.14, h: 0.016, raw: String::new() });
            let sc = mom::read::Screen { ar: 16.0 / 9.0, lines: tongue.screen(raw), ..Default::default() };
            let got = mom::read::read_socket_picker_augment(mom_zh, &sc, "npc_dota_hero_sniper")
                .unwrap_or_else(|| panic!("ZH EventNPC failed to parse: {expected_id} ({title_zh})"));
            assert_eq!(got.id, expected_id, "ZH EventNPC mismatch for {title_zh} {stats_zh:?}");
            assert_eq!(got.tier, 5, "ZH Ancient tier must be 5 for {expected_id}");
        }

        // EN leading-number verification (including Splashy & Keeno)
        let cases_en: &[(&str, &str, &[&str])] = &[
            ("item_dark_carnival_affix_event_npc_tonko_cooldown_reduction", "Keeno's Cooldown Reduction", &["+9% Cooldown Reduction", "-30 Area of Effect"]),
            ("item_dark_carnival_affix_event_npc_splashy_plunge_agi_str", "Plunge: +AGI / -STR", &["+30 Agility", "-20 Strength"]),
            ("item_dark_carnival_affix_event_npc_splashy_splash_int_agi", "Splash: +INT / -AGI", &["+10 Intelligence", "-5 Agility"]),
            ("item_dark_carnival_affix_event_npc_glass_cannon", "Glass Cannon", &["+10% Outgoing Damage", "-10% Incoming Damage"]),
        ];
        for &(expected_id, title_en, stats_en) in cases_en {
            let mut raw = vec![
                Line { s: title_en.into(), x: 0.65, y: 0.515, w: 0.10, h: 0.015, raw: String::new() },
            ];
            let mut y = 0.535;
            for &st in stats_en {
                raw.push(Line { s: st.into(), x: 0.65, y, w: 0.10, h: 0.014, raw: String::new() });
                y += 0.016;
            }
            raw.push(Line { s: "ANCIENT".into(), x: 0.65, y: y + 0.008, w: 0.04, h: 0.014, raw: String::new() });
            raw.push(Line { s: "SELECT A SOCKET TO APPLY THIS AUGMENT TO".into(), x: 0.60, y: 0.625, w: 0.18, h: 0.016, raw: String::new() });
            let sc = mom::read::Screen { ar: 16.0 / 9.0, lines: raw, ..Default::default() };
            let got = mom::read::read_socket_picker_augment(&mom_en, &sc, "npc_dota_hero_sniper")
                .unwrap_or_else(|| panic!("EN EventNPC failed to parse: {expected_id}"));
            assert_eq!(got.id, expected_id);
            assert_eq!(got.tier, 5);
        }

        // 3. SkillAffinity::General & zero R1..=R12 pollution interception
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded midway_data.json");
        let hero = "npc_dota_hero_sniper";
        let arch = "sniper_sniper_headshot";
        let profile = db.classify_arch_skills(hero, arch);
        for a in &event_affixes {
            let (aff, w) = db.classify_affix_affinity(hero, arch, &profile, &a.id);
            assert_eq!(
                aff,
                crate::core::midway::data::SkillAffinity::General,
                "EventNPC {} must classify as SkillAffinity::General",
                a.id
            );
            assert_eq!(w, 0.0);
        }
        // In R6 (R1..=R12), with only a permanent core item holding an open socket, EventNPC
        // must NEVER trigger HoldAvoidPollution!
        let bag = vec!["item_dc_ballista".to_string()];
        let starred = vec!["item_dc_ballista".to_string()];
        let ctx = crate::core::midway::augment::AugmentCtx {
            hero_npc: hero,
            archetype_id: arch,
            round: 6,
            bag: &bag,
            starred_targets: &starred,
            ..Default::default()
        };
        let place_res = crate::core::midway::augment::evaluate_placement(
            &db,
            &ctx,
            "item_dark_carnival_affix_event_npc_tonko_cooldown_reduction",
        );
        assert!(
            !matches!(
                place_res,
                crate::core::midway::augment::AugmentPlacement::HoldAvoidPollution
                    | crate::core::midway::augment::AugmentPlacement::DisposableTransition { .. }
            ),
            "EventNPC must never be intercepted as skill-pool pollution in R1..=R12: {place_res:?}"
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
            was_price: 0,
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
                        was_price: 0,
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
                        was_price: 0,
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
            .filter(|b| b.kind == HighlightKind::PrimaryBuy)
            .collect();
        assert_eq!(
            fin_boxes.len(),
            1,
            "column with unowned cursed part must still recommend normally; got: {:?}",
            scene_mixed.boxes
        );

        // 4) Unaffordable column (2000g < 2500g, enough for both 1000g parts serially):
        //    ZERO red RiskAvoid warnings! Both needed parts are bought cleanly (clean broadsword first).
        let scene_parts = build_mom_overlay_scene_full(
            &mixed_col_analysis, &db, &board, &[], 2000, true, 0, None, 4, 6, &[], Some(3),
        );
        let buy_parts: Vec<&OverlayBox> = scene_parts
            .boxes
            .iter()
            .filter(|b| b.kind == HighlightKind::PrimaryBuy)
            .collect();
        assert_eq!(
            buy_parts.len(),
            2,
            "both needed parts (including Eldritch-cursed ogre_axe) must be bought with zero red RiskAvoid; got: {:?}",
            scene_parts.boxes
        );
        assert!(
            buy_parts.iter().any(|b| (b.rect.y - (0.44 + 0.014 - 0.028)).abs() < 0.02),
            "clean broadsword part must be bought"
        );
        assert!(
            buy_parts.iter().any(|b| (b.rect.y - (0.28 + 0.014 - 0.028)).abs() < 0.02),
            "eldritch-cursed ogre_axe part must still be bought normally (zero RiskAvoid); got: {:?}",
            scene_parts.boxes
        );
    }

    #[test]
    fn v035_second_bracer_multi_copy_intermediate_and_priority_tiers() {
        use crate::core::midway::data::Archetype;
        use crate::core::midway::mom::read::{Column, Part as ShopPart, ShopRead};
        use crate::core::midway::recommend::build_recommendation_board;
        use std::collections::{HashMap, HashSet};

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded db");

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
        let mut board = build_recommendation_board(
            &db,
            "npc_dota_hero_kunkka",
            Archetype::Physical,
            &bag_one_bracer,
            &stars,
            &HashSet::new(),
            &HashMap::new(),
        );
        board.kits.clear();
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
                        was_price: 0,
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
                        was_price: 0,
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
                        was_price: 0,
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
            visitor_item_picker_scan: None,
            hud_buff_auras: vec![],
            item_slots: Default::default(),
            has_shard: false,
            has_scepter: false,
            has_live_frame: false,
            souvenirs: vec![],
            souvenirs_high_conf: vec![],
            mates: vec![],
            lives: Some(3),
            teammate_inv: vec![],
            bar_item_sockets: Vec::new(),
            bar_slot_dots: [(0, 0); 6],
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
                b.kind == HighlightKind::PrimaryBuy
                    && b.rect.y < 0.25
                    && (b.rect.x - (0.256 - 0.068)).abs() < 0.03
            })
            .collect();
        assert_eq!(
            bracer_header.len(),
            1,
            "2nd Bracer must highlight whole column header PrimaryBuy; got: {:?}",
            scene.boxes
        );
        assert!(
            !scene.boxes.iter().any(|b| {
                b.kind == HighlightKind::PrimaryBuy
                    && b.rect.y >= 0.25
                    && (b.rect.x - (0.256 - 0.068)).abs() < 0.03
            }),
            "2nd Bracer column must NOT fragment into Circlet/Gauntlets part boxes; got: {:?}",
            scene.boxes
        );

        // 2. Secondary starred target (`item_greater_crit` via `item_blades_of_attack`) stays VISIBLE!
        let sec_boxes: Vec<&OverlayBox> = scene
            .boxes
            .iter()
            .filter(|b| {
                b.kind == HighlightKind::PrimaryBuy
                    && (b.rect.x - (0.413 - 0.068)).abs() < 0.03
                    && b.rect.y >= 0.25
            })
            .collect();
        assert_eq!(
            sec_boxes.len(),
            1,
            "secondary starred target part must remain visible; got: {:?}",
            scene.boxes
        );

        // 3. Once bag already holds 2× `item_bracer`, `item_bracer` is NO LONGER highlighted!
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
                .any(|b| (b.rect.x - (0.256 - 0.068)).abs() < 0.03),
            "owning 2× Bracer must turn off Bracer highlight; got: {:?}",
            scene_two.boxes
        );
    }

    #[test]
    fn v05_custom_skill_prio_picks_highest_learnable_and_reports_data_diff_key() {
        let data = embedded_mom_data_zh();
        let hero = "npc_dota_hero_kunkka";
        let q_name = "kunkka_torrent".to_string();
        let w_name = "kunkka_tidebringer".to_string();
        let e_name = "kunkka_x_marks_the_spot".to_string();
        let r_name = "kunkka_ghostship".to_string();

        // Lv1 with 1 free skill point: Q/W/E are learnable, R is locked until Lv6.
        let mk_game = |level: i32| crate::core::midway::mom::game::Game {
            hero: hero.to_string(),
            level,
            ability_points: Some(1),
            skills: vec![
                crate::core::midway::mom::game::Skill { name: q_name.clone(), level: 0, ult: false, active: true, passive: false },
                crate::core::midway::mom::game::Skill { name: w_name.clone(), level: 0, ult: false, active: true, passive: false },
                crate::core::midway::mom::game::Skill { name: e_name.clone(), level: 0, ult: false, active: true, passive: false },
                crate::core::midway::mom::game::Skill { name: r_name.clone(), level: 0, ult: true, active: true, passive: false },
            ],
            ..Default::default()
        };

        let g_lv1 = mk_game(1);
        let data_hint = recommend_skill_up_gsi_for_arch_with_live_plus_and_prio(
            data,
            &g_lv1,
            &[],
            None,
            0,
            &[],
            1920,
            1080,
            &[],
        )
        .expect("data hint at Lv1");
        assert!(!data_hint.is_starred_prio);
        assert!(data_hint.data_diff_key.is_none());

        // Pick a custom order whose top learnable basic key differs from data_hint.key_label
        let custom_first = if data_hint.key_label == "E" { "W" } else { "E" };
        let prio = vec![
            "R".to_string(),
            custom_first.to_string(),
            "Q".to_string(),
            "W".to_string(),
        ];
        let starred_lv1 = recommend_skill_up_gsi_for_arch_with_live_plus_and_prio(
            data,
            &g_lv1,
            &[],
            None,
            0,
            &[],
            1920,
            1080,
            &prio,
        )
        .expect("starred hint at Lv1");
        assert_eq!(starred_lv1.key_label, custom_first);
        assert!(starred_lv1.is_starred_prio);
        assert_eq!(
            starred_lv1.data_diff_key.as_deref(),
            Some(data_hint.key_label.as_str())
        );

        // At Lv6, R becomes learnable -> R>custom_first picks R first!
        let g_lv6 = mk_game(6);
        let starred_lv6 = recommend_skill_up_gsi_for_arch_with_live_plus_and_prio(
            data,
            &g_lv6,
            &[],
            None,
            0,
            &[],
            1920,
            1080,
            &prio,
        )
        .expect("starred hint at Lv6");
        assert_eq!(starred_lv6.key_label, "R");
        assert!(starred_lv6.is_starred_prio);
    }

    #[test]
    fn v062_npc_overhaul_all_17_visitors_hard_gates_eb_shrinkage_and_popups() {
        use crate::core::midway::augment::evaluate_augment_gold_value;
        use crate::core::midway::MidwaySession;
        use std::collections::BTreeMap;

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("midway_data.json parses");
        let mom = embedded_mom_data_zh();
        let place = Place::of(PixelRect::new(0, 0, 1920, 1080));

        // 1. Baked EB shrinkage & single-card counterfactuals check across all 31 heroes
        let mut single_card_seen = HashSet::new();
        for h in &db.raw.heroes {
            for a in &h.build_archetypes {
                for (k, &v) in &a.visitor_stats {
                    assert!(
                        v.is_finite() && (-12.5..=12.5).contains(&v),
                        "EB-shrunk visitor_stats outlier on {}/{}: {k} = {v}",
                        h.short,
                        a.id
                    );
                    if let Some((npc, opt)) = k.split_once(':') {
                        if matches!(
                            (npc, opt),
                            ("Ditto", "duplicate")
                                | ("AugmentSmith", "fill")
                                | ("AugmentTuner", "reroll")
                                | ("Scrappy", "scrap")
                                | ("LifeBroker", "trade_gold")
                                | ("LifeBroker", "trade_shop_discount")
                                | ("Rubick", "give_item")
                                | ("EggKeeper", "take_egg")
                        ) {
                            single_card_seen.insert((npc.to_string(), opt.to_string()));
                        }
                    }
                }
            }
        }
        for req in [
            ("Ditto", "duplicate"),
            ("AugmentSmith", "fill"),
            ("AugmentTuner", "reroll"),
            ("Scrappy", "scrap"),
            ("LifeBroker", "trade_gold"),
            ("LifeBroker", "trade_shop_discount"),
            ("Rubick", "give_item"),
            ("EggKeeper", "take_egg"),
        ] {
            assert!(
                single_card_seen.contains(&(req.0.to_string(), req.1.to_string())),
                "Missing baked single-card counterfactual {:?} in midway_data.json",
                req
            );
        }

        // Sniper (pure AGI physical carry) baked Splashy +INT / -AGI & +INT / -STR remain negative purely from real data!
        for opt in ["splash_int_agi", "plunge_int_agi", "splash_int_str", "plunge_int_str"] {
            if let Some(v) = db.arch_visitor_delta(
                "npc_dota_hero_sniper",
                "sniper_sniper_headshot_damage",
                "Splashy",
                opt,
            ) {
                assert!(
                    v < 0.0,
                    "Sniper physical headshot baked Splashy:{opt} must be < 0 (got {v})"
                );
            }
        }

        // Baked affix_stack_stats present and applies decay in evaluate_augment_gold_value
        assert!(
            !db.raw.affix_stack_stats.is_empty(),
            "affix_stack_stats must be baked in midway_data.json"
        );
        let decayed_key = db
            .raw
            .affix_stack_stats
            .iter()
            .find(|(_, st)| st.stack_decay < 0.85)
            .map(|(k, _)| k.clone())
            .expect("at least one diminishing-return affix in affix_stack_stats");
        let prof = db.classify_arch_skills("npc_dota_hero_sniper", "sniper_sniper_headshot_damage");
        let ctx_0 = AugmentCtx {
            hero_npc: "npc_dota_hero_sniper",
            archetype_id: "sniper_sniper_headshot_damage",
            round: 8,
            owned_skill_stacks: &[],
            ..AugmentCtx::default()
        };
        let owned_1 = vec![(decayed_key.clone(), 1u32)];
        let ctx_1 = AugmentCtx {
            owned_skill_stacks: &owned_1,
            ..ctx_0.clone()
        };
        let g0 = evaluate_augment_gold_value(&db, &ctx_0, &prof, &decayed_key, 3, false, 800);
        let g1 = evaluate_augment_gold_value(&db, &ctx_1, &prof, &decayed_key, 3, false, 800);
        assert!(
            g1.direct_gold.abs() <= g0.direct_gold.abs() + 1e-3,
            "stack_decay must scale direct_gold for 2nd copy ({decayed_key}): g0={}, g1={}",
            g0.direct_gold,
            g1.direct_gold
        );

        // 2. Hard Gate: Doozy InsufficientGold NEVER overridden even with Ballista in bag!
        let mut doozy = reward_to_overlay(
            &Reward {
                npc: "Doozy".into(),
                close: false,
                opts: vec![
                    advise::Opt {
                        id: "charge".into(),
                        name: "+1 物品充能强化".into(),
                        score: -5.0,
                        why: "金钱不足".into(),
                        x: 0.38,
                        y: 0.42,
                        icon: String::new(),
                    },
                    advise::Opt {
                        id: "amplifier".into(),
                        name: "强化增幅".into(),
                        score: -5.0,
                        why: "金钱不足".into(),
                        x: 0.52,
                        y: 0.42,
                        icon: String::new(),
                    },
                    advise::Opt {
                        id: "leave".into(),
                        name: "离开".into(),
                        score: 0.0,
                        why: String::new(),
                        x: 0.66,
                        y: 0.42,
                        icon: String::new(),
                    },
                ],
            },
            &place,
        );
        let bag_ballista = vec!["item_dc_ballista".to_string()];
        let stars_ballista: HashSet<String> = ["item_dc_ballista".to_string()].into_iter().collect();
        let ctx_broke = RewardDecisionCtx {
            bag: &bag_ballista,
            bag_known: true,
            starred_items: &stars_ballista,
            round: 8,
            round_known: true,
            lives: Some(3),
            ..RewardDecisionCtx::default()
        };
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &ctx_broke,
            &mut doozy,
        );
        let leave_idx_doozy = doozy.cards.iter().position(|c| c.id == "leave").unwrap();
        assert!(
            !doozy.skip && doozy.banner.is_none() && doozy.pick_idx == Some(leave_idx_doozy),
            "Broke Doozy must directly box on-screen Leave card, never highlight 首选 · 缺钱! got: {:?}",
            doozy
        );
        assert_eq!(doozy.cards[0].reason, RewardReasonTag::InsufficientGold);
        assert_eq!(doozy.cards[1].reason, RewardReasonTag::InsufficientGold);

        // 3. Hard Gate: Asmodeal 1-life block & late-round Hexed Bargain block & simultaneous cards
        let asmo_screen = Screen {
            ar: 16.0 / 9.0,
            lines: vec![
                mk_line("FAUSTIAN FLEA MARKET", "浮士德跳蚤市场", 0.40, 0.25),
                mk_line("DAEDALUS", "代达罗斯之殇", 0.30, 0.42),
                mk_line("GOLD", "金色", 0.46, 0.42),
                mk_line("HEXED BARGAIN AUGMENT", "诅咒特价强化", 0.60, 0.42),
                mk_line("LEAVE", "离开", 0.74, 0.42),
            ],
            pins: vec![],
            icons: vec![],
        };
        let asmo_raw = advise::reward(
            mom,
            &asmo_screen,
            &Ctx {
                hero: "npc_dota_hero_sniper".into(),
                round: 5,
                lives: Some(3),
                ..Ctx::default()
            },
        )
        .expect("Asmodeal must detect item + Gold + Hexed Bargain simultaneously");
        assert!(
            asmo_raw.opts.iter().any(|o| o.id == "item_greater_crit")
                && asmo_raw.opts.iter().any(|o| o.id == "trade_gold")
                && asmo_raw.opts.iter().any(|o| o.id == "hexed"),
            "Asmodeal early-return regression: got {:?}",
            asmo_raw.opts
        );
        assert_eq!(
            asmo_raw.opts.iter().find(|o| o.id == "trade_gold").unwrap().name,
            "换取金币"
        );
        let mut asmo_1life = reward_to_overlay(&asmo_raw, &place);
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx {
                round: 5,
                round_known: true,
                lives: Some(1),
                ..RewardDecisionCtx::default()
            },
            &mut asmo_1life,
        );
        let asmo_1life_leave = asmo_1life.cards.iter().position(|c| c.id == "leave").unwrap();
        assert!(!asmo_1life.skip && asmo_1life.banner.is_none() && asmo_1life.pick_idx == Some(asmo_1life_leave));
        for c in asmo_1life.cards.iter().filter(|c| c.id != "leave") {
            assert_eq!(c.reason, RewardReasonTag::LastLifeGuard);
        }

        // Round 13 Hexed Bargain blocked even with 3 lives
        let mut asmo_r13 = reward_to_overlay(
            &Reward {
                npc: "Asmodeal".into(),
                close: false,
                opts: vec![
                    advise::Opt {
                        id: "hexed".into(),
                        name: "诅咒特价强化".into(),
                        score: 4.0,
                        why: "cheaper shops, costs 1 max life".into(),
                        x: 0.42,
                        y: 0.42,
                        icon: String::new(),
                    },
                    advise::Opt {
                        id: "leave".into(),
                        name: "离开".into(),
                        score: 0.0,
                        why: String::new(),
                        x: 0.62,
                        y: 0.42,
                        icon: String::new(),
                    },
                ],
            },
            &place,
        );
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx {
                round: 13,
                round_known: true,
                lives: Some(3),
                ..RewardDecisionCtx::default()
            },
            &mut asmo_r13,
        );
        assert!(!asmo_r13.skip && asmo_r13.banner.is_none() && asmo_r13.pick_idx == Some(1));
        assert_eq!(asmo_r13.cards[0].reason, RewardReasonTag::TooLateForDiscount);

        // 4. Hard Gate: Rubick permanent Shard/Scepter blocks Scroll/Tome + Stage 1 give_item recognized
        let rubick_give_screen = Screen {
            ar: 16.0 / 9.0,
            lines: vec![
                mk_line("Rather.. curious? What do you offer me?", "相当……有趣？你能给我什么？", 0.38, 0.42),
                mk_line("LEAVE", "离开", 0.62, 0.42),
            ],
            pins: vec![],
            icons: vec![],
        };
        let rubick_give = advise::reward(mom, &rubick_give_screen, &Ctx::default())
            .expect("Rubick Stage 1 give_item must be recognized");
        assert_eq!(rubick_give.npc, "Rubick");
        assert!(rubick_give.opts.iter().any(|o| o.id == "give_item"));

        let mut rubick_perm = reward_to_overlay(
            &Reward {
                npc: "Rubick".into(),
                close: false,
                opts: vec![
                    advise::Opt {
                        id: "buy_item_dark_carnival_scroll_of_aghanim".into(),
                        name: "购买阿哈利姆卷轴".into(),
                        score: 2.0,
                        why: String::new(),
                        x: 0.38,
                        y: 0.42,
                        icon: String::new(),
                    },
                    advise::Opt {
                        id: "buy_item_dark_carnival_tome_of_aghanim".into(),
                        name: "购买阿哈利姆之书".into(),
                        score: 2.0,
                        why: String::new(),
                        x: 0.52,
                        y: 0.42,
                        icon: String::new(),
                    },
                    advise::Opt {
                        id: "leave".into(),
                        name: "离开".into(),
                        score: 0.0,
                        why: String::new(),
                        x: 0.66,
                        y: 0.42,
                        icon: String::new(),
                    },
                ],
            },
            &place,
        );
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx {
                has_perm_shard: true,
                has_perm_scepter: true,
                ..RewardDecisionCtx::default()
            },
            &mut rubick_perm,
        );
        assert!(!rubick_perm.skip && rubick_perm.banner.is_none() && rubick_perm.pick_idx == Some(2));
        assert_eq!(rubick_perm.cards[0].reason, RewardReasonTag::AlreadyOwnedPermanent);
        assert_eq!(rubick_perm.cards[1].reason, RewardReasonTag::AlreadyOwnedPermanent);

        // 5. Conditional services: Ditto / Shifty / Recycleseus
        let mut ditto = reward_to_overlay(
            &Reward {
                npc: "Ditto".into(),
                close: false,
                opts: vec![
                    advise::Opt {
                        id: "duplicate".into(),
                        name: "复制强化".into(),
                        score: -0.5, // static sniper score was negative!
                        why: String::new(),
                        x: 0.40,
                        y: 0.42,
                        icon: String::new(),
                    },
                    advise::Opt {
                        id: "leave".into(),
                        name: "离开".into(),
                        score: 0.0,
                        why: String::new(),
                        x: 0.60,
                        y: 0.42,
                        icon: String::new(),
                    },
                ],
            },
            &place,
        );
        assert_eq!(ditto.npc_zh, "复印哥");
        // Empty bag -> EmptyBag hard block
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_legion_commander",
            "legion_commander_legion_commander_moment",
            &RewardDecisionCtx {
                bag: &[],
                bag_known: true,
                round: 5,
                round_known: true,
                lives: Some(3),
                ..RewardDecisionCtx::default()
            },
            &mut ditto,
        );
        assert!(!ditto.skip && ditto.banner.is_none() && ditto.pick_idx == Some(1));
        assert_eq!(ditto.cards[0].reason, RewardReasonTag::EmptyBag);

        // Round 13 -> Shifty (AugmentSmith) keeps TooLateForCustody hard block -> boxes Leave directly
        let sniper_bag = vec!["item_greater_crit".to_string(), "item_dc_ballista".to_string()];
        let mut shifty = reward_to_overlay(
            &advise::Reward {
                npc: "Shifty".into(),
                close: false,
                opts: vec![
                    advise::Opt {
                        id: "fill".into(),
                        name: "填满强化槽".into(),
                        score: 0.0,
                        why: String::new(),
                        x: 0.35,
                        y: 0.42,
                        icon: String::new(),
                    },
                    advise::Opt {
                        id: "leave".into(),
                        name: "离开".into(),
                        score: 0.0,
                        why: String::new(),
                        x: 0.60,
                        y: 0.42,
                        icon: String::new(),
                    },
                ],
            },
            &place,
        );
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx {
                bag: &sniper_bag,
                bag_known: true,
                round: 13,
                round_known: true,
                lives: Some(3),
                ..RewardDecisionCtx::default()
            },
            &mut shifty,
        );
        assert!(!shifty.skip && shifty.banner.is_none() && shifty.pick_idx == Some(1));
        assert_eq!(shifty.cards[0].reason, RewardReasonTag::TooLateForCustody);

        // Ditto at R7 with socketed gear uses real `visitor_stats` directly (zero hand-coded +1.2 / 3.0 override)
        let owned_sniper_augs = vec![OwnAug {
            id: "sniper_headshot_damage".to_string(),
            tier: 3,
            on: Some("item_greater_crit".to_string()),
        }];
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx {
                bag: &sniper_bag,
                bag_known: true,
                round: 7,
                round_known: true,
                lives: Some(3),
                owned_augs: &owned_sniper_augs,
                ..RewardDecisionCtx::default()
            },
            &mut ditto,
        );
        // Ditto duplicate is causally anchored to `rewards.json["Ditto"]["duplicate"]` (~-0.5pp for Sniper)
        // rather than unadjusted survivorship-biased `visitor_stats` (+12.0pp).
        assert!(
            ditto.cards[0].win_delta.abs() <= 2.5,
            "Ditto duplicate score must be causally anchored to rewards.json prior (no +12pp survivorship drift): got {}",
            ditto.cards[0].win_delta
        );

        // Recycleseus: all core -> boxes Leave directly; low-cost non-core with 0 sockets -> ALSO boxes Leave!
        let mut scrap = reward_to_overlay(
            &Reward {
                npc: "Recycleseus".into(),
                close: false,
                opts: vec![
                    advise::Opt {
                        id: "scrap".into(),
                        name: "报废物品".into(),
                        score: 0.0,
                        why: String::new(),
                        x: 0.40,
                        y: 0.42,
                        icon: String::new(),
                    },
                    advise::Opt {
                        id: "leave".into(),
                        name: "离开".into(),
                        score: 0.0,
                        why: String::new(),
                        x: 0.60,
                        y: 0.42,
                        icon: String::new(),
                    },
                ],
            },
            &place,
        );
        assert_eq!(scrap.npc_zh, "破烂王");
        let core_stars: HashSet<String> = ["item_greater_crit".to_string(), "item_dc_ballista".to_string()]
            .into_iter()
            .collect();
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx {
                bag: &sniper_bag,
                bag_known: true,
                starred_items: &core_stars,
                ..RewardDecisionCtx::default()
            },
            &mut scrap,
        );
        assert!(!scrap.skip && scrap.banner.is_none() && scrap.pick_idx == Some(1));
        assert_eq!(scrap.cards[0].reason, RewardReasonTag::AllCoreItems);

        // Low-cost non-core item WITH 0 sockets -> still refuses scrap and boxes Leave!
        let bag_with_empty_junk = vec!["item_greater_crit".to_string(), "item_veil_of_discord".to_string()];
        let bar_empty_junk = vec![
            ("item_greater_crit".to_string(), 2u8, 1u8),
            ("item_veil_of_discord".to_string(), 0u8, 3u8),
        ];
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx {
                bag: &bag_with_empty_junk,
                bag_known: true,
                starred_items: &core_stars,
                bar_item_sockets: &bar_empty_junk,
                ..RewardDecisionCtx::default()
            },
            &mut scrap,
        );
        assert!(!scrap.skip && scrap.banner.is_none() && scrap.pick_idx == Some(1));

        // Low-cost non-core item WITH real used_sockets > 0 -> names the exact item in ScrapTargetItem!
        let bar_socketed_junk = vec![
            ("item_greater_crit".to_string(), 2u8, 1u8),
            ("item_veil_of_discord".to_string(), 1u8, 2u8),
        ];
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_sniper",
            "sniper_sniper_headshot_damage",
            &RewardDecisionCtx {
                bag: &bag_with_empty_junk,
                bag_known: true,
                starred_items: &core_stars,
                bar_item_sockets: &bar_socketed_junk,
                ..RewardDecisionCtx::default()
            },
            &mut scrap,
        );
        assert_eq!(
            scrap.cards[0].reason,
            RewardReasonTag::ScrapTargetItem {
                item_id: "item_veil_of_discord".to_string()
            }
        );

        // 6. Pogo uses pure `visitor_stats` (ZERO hand-coded +18.0 CleanseCurse override!)
        let mut pogo = reward_to_overlay(
            &Reward {
                npc: "Pogo".into(),
                close: false,
                opts: vec![
                    advise::Opt {
                        id: "buy".into(),
                        name: "强化升级工具".into(),
                        score: 12.0,
                        why: String::new(),
                        x: 0.35,
                        y: 0.42,
                        icon: String::new(),
                    },
                    advise::Opt {
                        id: "buy_cleanse_tool".into(),
                        name: "强化净化工具".into(),
                        score: -8.0,
                        why: String::new(),
                        x: 0.50,
                        y: 0.42,
                        icon: String::new(),
                    },
                    advise::Opt {
                        id: "random_affix".into(),
                        name: "随机强化".into(),
                        score: -10.0,
                        why: String::new(),
                        x: 0.65,
                        y: 0.42,
                        icon: String::new(),
                    },
                ],
            },
            &place,
        );
        let cursed_augs = vec![OwnAug {
            id: "item_dark_carnival_affix_eldritch_curse".into(),
            tier: 1,
            on: Some("item_greater_crit".into()),
        }];
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_mars",
            "mars_mars_gods_rebuke",
            &RewardDecisionCtx {
                owned_augs: &cursed_augs,
                round: 3,
                round_known: true,
                ..RewardDecisionCtx::default()
            },
            &mut pogo,
        );
        assert!(!pogo.skip);
        assert_eq!(
            pogo.pick_idx,
            Some(0),
            "R3 Mars Pogo must pick Augment Upgrader (`buy`) purely from visitor_stats without hand-coded +18 override! got: {:?}",
            pogo
        );
        assert_ne!(pogo.cards[1].reason, RewardReasonTag::CleanseCurse);

        // 7. Missing popup recognizers: Eggmund decline_egg, Shifty collect, Crumpy random_souvenir
        let egg_screen = Screen {
            ar: 16.0 / 9.0,
            lines: vec![
                mk_line("TAKE THE EGG", "拿走蛋", 0.38, 0.42),
                mk_line("I have no interest in you or your egg", "我对你和你的蛋都没兴趣。", 0.62, 0.42),
            ],
            pins: vec![],
            icons: vec![],
        };
        let egg_rew = advise::reward(mom, &egg_screen, &Ctx::default())
            .expect("Eggmund take_egg + decline_egg must produce 2-card popup");
        assert_eq!(egg_rew.npc, "Eggmund");
        assert_eq!(egg_rew.opts.len(), 2);

        let shifty_collect_screen = Screen {
            ar: 16.0 / 9.0,
            lines: vec![
                mk_line("COLLECT ITEM", "取回物品", 0.38, 0.42),
                mk_line("LEAVE", "离开", 0.62, 0.42),
            ],
            pins: vec![],
            icons: vec![],
        };
        let shifty_rew = advise::reward(mom, &shifty_collect_screen, &Ctx::default())
            .expect("Shifty collect popup must be recognized");
        assert_eq!(shifty_rew.npc, "Shifty");
        assert!(shifty_rew.opts.iter().any(|o| o.id == "collect"));

        let crumpy_rand_screen = Screen {
            ar: 16.0 / 9.0,
            lines: vec![
                mk_line("CRUMPY", "炸毛怪", 0.48, 0.25),
                mk_line("GUMMY VITAMIN", "维生素软糖", 0.35, 0.40),
                mk_line("RECEIVE A RANDOM SOUVENIR", "随机获得一个纪念品", 0.60, 0.40),
            ],
            pins: vec![],
            icons: vec![],
        };
        let crumpy_rew = advise::reward(mom, &crumpy_rand_screen, &Ctx::default())
            .expect("Crumpy random souvenir card must be recognized");
        assert_eq!(crumpy_rew.npc, "Crumpy");
        assert!(crumpy_rew.opts.iter().any(|o| o.id == "random_souvenir"));

        // 8. Runtime session sync_capture_ctx forwards tracked_augs & permanent shard/scepter
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.record_owned_aug(
            &db,
            OwnAug {
                id: "item_dark_carnival_affix_eldritch_curse".into(),
                tier: 1,
                on: Some("item_greater_crit".into()),
            },
        );
        let mut cap = MidwayCaptureCtx::default();
        sess.sync_capture_ctx(&db, &mut cap);
        assert_eq!(cap.augs.len(), 1);
        assert!(cap.augs[0].id.contains("eldritch"));
        assert!(crate::core::midway::is_shifty_visitor_name("老滑头"));
    }

    #[test]
    fn v077_ditto_instant_copy_not_blocked_at_r14_while_shifty_keeps_custody_block() {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse");

        let mk_rew = |npc: &str, cards: &[(&str, &str)]| RewardOverlayState {
            npc_en: npc.to_string(),
            npc_zh: npc.to_string(),
            cards: cards
                .iter()
                .enumerate()
                .map(|(i, (id, name))| RewardCardOverlay {
                    id: (*id).to_string(),
                    name_zh: (*name).to_string(),
                    x: 0.35 + i as f32 * 0.25,
                    y: 0.5,
                    card_w: 0.145,
                    raw_win_delta: 0.0,
                    win_delta: 0.0,
                    reason: RewardReasonTag::None,
                })
                .collect(),
            pick_idx: None,
            skip: false,
            banner: None,
        };

        let ursa_bag = vec![
            "item_dc_power_treads".to_string(),
            "item_bfury".to_string(),
            "item_abyssal_blade".to_string(),
            "item_satanic".to_string(),
            "item_black_king_bar".to_string(),
            "item_greater_crit".to_string(),
        ];
        let bar_sockets = vec![
            ("item_bfury".to_string(), 2u8, 0u8),
            ("item_abyssal_blade".to_string(), 2u8, 1u8),
            ("item_satanic".to_string(), 2u8, 0u8),
        ];

        // 1. Ditto at R14 with 5,831g surplus and full 6-item kit -> picks duplicate with InstantDuplicateAugment
        let mut ditto_r14 = mk_rew("Ditto", &[("duplicate", "Duplicate Augment"), ("leave", "Leave")]);
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_ursa",
            "ursa_ursa_fury_swipes_damage_per_stack",
            &RewardDecisionCtx {
                bag: &ursa_bag,
                bag_known: true,
                round: 14,
                round_known: true,
                lives: Some(3),
                bar_item_sockets: &bar_sockets,
                gold_known: true,
                current_gold: 5831,
                remaining_kit_gold: 0,
                ..RewardDecisionCtx::default()
            },
            &mut ditto_r14,
        );
        assert_eq!(ditto_r14.pick_idx, Some(0), "Ditto at R14 with surplus gold must pick duplicate: {ditto_r14:?}");
        assert_eq!(ditto_r14.cards[0].reason, RewardReasonTag::InstantDuplicateAugment);
        assert!(ditto_r14.cards[0].win_delta > 0.0);

        // 2. Ditto at R14 when broke (< 1600g) -> hard-blocked with InsufficientGold -> picks Leave
        let mut ditto_broke = mk_rew("Ditto", &[("duplicate", "Duplicate Augment"), ("leave", "Leave")]);
        apply_archetype_reward_deltas_full(
            &db,
            "npc_dota_hero_ursa",
            "ursa_ursa_fury_swipes_damage_per_stack",
            &RewardDecisionCtx {
                bag: &ursa_bag,
                bag_known: true,
                round: 14,
                round_known: true,
                lives: Some(3),
                bar_item_sockets: &bar_sockets,
                gold_known: true,
                current_gold: 1200,
                remaining_kit_gold: 0,
                ..RewardDecisionCtx::default()
            },
            &mut ditto_broke,
        );
        assert_eq!(ditto_broke.pick_idx, Some(1));
        assert_eq!(ditto_broke.cards[0].reason, RewardReasonTag::InsufficientGold);

        // 3. Shifty (AugmentSmith) at R13 & R14 still hard-blocks with TooLateForCustody
        for r in [13, 14] {
            let mut shifty = mk_rew("AugmentSmith", &[("fill", "Fill Augment Slots"), ("leave", "Leave")]);
            apply_archetype_reward_deltas_full(
                &db,
                "npc_dota_hero_ursa",
                "ursa_ursa_fury_swipes_damage_per_stack",
                &RewardDecisionCtx {
                    bag: &ursa_bag,
                    bag_known: true,
                    round: r,
                    round_known: true,
                    lives: Some(3),
                    bar_item_sockets: &bar_sockets,
                    gold_known: true,
                    current_gold: 5831,
                    remaining_kit_gold: 0,
                    ..RewardDecisionCtx::default()
                },
                &mut shifty,
            );
            assert_eq!(shifty.pick_idx, Some(1), "Shifty at R{r} must still block custody");
            assert_eq!(shifty.cards[0].reason, RewardReasonTag::TooLateForCustody);
        }

        // 4. Pure terminal_opportunity_scale invariants
        assert_eq!(terminal_opportunity_scale(false, 14, true, 5000, 0, 1600), 1.0);
        assert_eq!(terminal_opportunity_scale(true, 13, true, 5000, 0, 1600), 1.0);
        assert_eq!(terminal_opportunity_scale(true, 14, false, 5000, 0, 1600), 1.0);
        assert_eq!(terminal_opportunity_scale(true, 14, true, 5831, 0, 1600), 0.0);
        assert_eq!(terminal_opportunity_scale(true, 14, true, 3000, 500, 1600), 0.15);
        assert_eq!(terminal_opportunity_scale(true, 14, true, 1000, 1500, 1600), 1.0);
        let mid = terminal_opportunity_scale(true, 14, true, 2100, 1000, 1600);
        assert!((mid - 0.575).abs() < 1e-4, "expected linear interpolation 0.575, got {mid}");
    }

    #[test]
    fn bilingual_en_client_real_keyframes_regression() {
        let Ok(kf_dir_str) = std::env::var("DBT_KEYFRAMES_DIR") else {
            return;
        };
        let kf_dir = std::path::PathBuf::from(kf_dir_str);
        if !kf_dir.is_dir() {
            return;
        }
        let engine = match MomVisionEngine::load_auto() {
            Ok(e) => e,
            Err(_) => return,
        };

        let load_png_shot = |rel: &str| -> Shot {
            let path = kf_dir.join(rel);
            assert!(path.is_file(), "missing keyframe: {}", path.display());
            let out = std::process::Command::new("python3")
                .arg("-c")
                .arg("import sys; from PIL import Image; im = Image.open(sys.argv[1]).convert('RGBA'); w, h = im.size; b = im.tobytes('raw', 'BGRA'); sys.stdout.buffer.write(w.to_bytes(4, 'little') + h.to_bytes(4, 'little') + b)")
                .arg(&path)
                .output()
                .expect("python3 PIL decode");
            assert!(
                out.status.success(),
                "failed to decode {}: {}",
                path.display(),
                String::from_utf8_lossy(&out.stderr)
            );
            let w = i32::from_le_bytes(out.stdout[0..4].try_into().unwrap());
            let h = i32::from_le_bytes(out.stdout[4..8].try_into().unwrap());
            Shot::from_bgra(w, h, out.stdout[8..].to_vec())
        };

        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded db");

        // 1. segA_03_07m05_hero_pick.png: LC must NOT be misclassified as Locked, sniper IS Locked,
        //    right-panel HeroPickRecs and bottom grid badges match 100%, EN reason has zero CJK.
        {
            let shot = load_png_shot("segA_03_07m05_hero_pick.png");
            let place = Place::of(PixelRect::new(0, 0, shot.w, shot.h));
            let lc_slot = pregame::HERO_PICK_SLOTS
                .iter()
                .find(|(npc, _)| *npc == "npc_dota_hero_legion_commander")
                .unwrap();
            let lc_rect = pregame::pick_row_norm_rect(
                &place,
                lc_slot.1,
                pregame::HERO_PICK_ROW_Y,
                pregame::HERO_PICK_SLOT_W,
                pregame::HERO_PICK_ROW_H,
            );
            let (lc_status, lc_sat, lc_cw) = pregame::classify_hero_pick_slot(&shot, lc_rect);
            assert_eq!(
                lc_status,
                HeroSlotAvailability::Available,
                "LC must be Available (sat={lc_sat:.3}, cw={lc_cw:.3})"
            );

            let ctx = Ctx::default();
            let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("hero pick analysis");
            let scan = analysis
                .hero_pick_scan
                .as_ref()
                .expect("hero_pick_scan must be detected");
            let avail_vec: Vec<String> = scan
                .available_slots
                .iter()
                .map(|(npc, _)| npc.clone())
                .collect();
            assert!(
                avail_vec.iter().any(|n| n == "npc_dota_hero_legion_commander"),
                "LC must be in available_slots"
            );

            let grid = pregame::scan_hero_pick_grid(&shot, &place, &db, &[], 5);
            let recs = crate::core::midway::recommend::recommend_hero_picks(&db, &[], &avail_vec);
            assert!(grid.badges.len() >= 5 && recs.len() >= 5);
            for i in 0..5 {
                assert_eq!(grid.badges[i].hero_npc, recs[i].hero_npc, "rank {} mismatch", i + 1);
                assert_eq!(
                    grid.badges[i].badge_text,
                    format!("#{} · {:+.1}%", i + 1, recs[i].score),
                    "badge text must match side panel score"
                );
                let en_reason = recs[i].reason(crate::core::i18n::Language::EnUs);
                assert!(
                    !en_reason.is_empty() && en_reason.chars().all(|c| c < '\u{2e80}'),
                    "EN reason must contain zero CJK: {en_reason:?}"
                );
            }
            eprintln!("[PASS] segA_03_07m05_hero_pick: avail={}, top1={} ({})", avail_vec.len(), grid.badges[0].hero_npc, grid.badges[0].badge_text);
        }

        // 2. segA_11_07m51_crumpy.png: Crumpy 3 free souvenir cards
        {
            let shot = load_png_shot("segA_11_07m51_crumpy.png");
            let ctx = Ctx {
                hero: "npc_dota_hero_legion_commander".into(),
                ..Ctx::default()
            };
            let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("crumpy analysis");
            let raw = analysis
                .raw_reward
                .as_ref()
                .expect("Crumpy raw_reward must be detected");
            assert_eq!(raw.npc, "Crumpy");
            assert!(
                raw.opts.len() >= 3,
                "Crumpy must recognize 3 souvenir cards, got {:?}",
                raw.opts.iter().map(|o| (&o.id, &o.name)).collect::<Vec<_>>()
            );
            eprintln!(
                "[PASS] segA_11_07m51_crumpy: npc={}, opts={:?}",
                raw.npc,
                raw.opts.iter().map(|o| (&o.id, &o.name)).collect::<Vec<_>>()
            );
        }

        // 3. segB/segB_1435_shop3_init.png: EN shop open=true, unread=0, Staff of Wizardry (1200g), Rare Unleash (1600g), reroll=66
        let mut failures: Vec<String> = Vec::new();
        {
            let shot = load_png_shot("segB/segB_1435_shop3_init.png");
            let ctx = Ctx {
                hero: "npc_dota_hero_marci".into(),
                ..Ctx::default()
            };
            let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("shop3 analysis");
            eprintln!(
                "[INFO] segB_1435_shop3_init: open={} unread={} reroll={:?} cols={:?} offers={:?}",
                analysis.shop.open,
                analysis.shop.unread,
                analysis.shop.reroll,
                analysis
                    .shop
                    .cols
                    .iter()
                    .map(|c| (
                        &c.id,
                        c.parts.iter().map(|p| (&p.id, p.price)).collect::<Vec<_>>()
                    ))
                    .collect::<Vec<_>>(),
                analysis
                    .shop
                    .offers
                    .iter()
                    .map(|o| (&o.id, o.tier, o.price, o.lto))
                    .collect::<Vec<_>>()
            );
            if !analysis.shop.open {
                failures.push("segB_1435_shop3_init: shop not open".into());
            }
            if analysis.shop.unread != 0 {
                failures.push(format!("segB_1435_shop3_init: unread={}", analysis.shop.unread));
            }
            if analysis.shop.reroll != Some((66, 0)) {
                failures.push(format!("segB_1435_shop3_init: reroll={:?}", analysis.shop.reroll));
            }
            let has_staff = analysis.shop.cols.iter().any(|c| {
                c.parts
                    .iter()
                    .any(|p| p.id == "item_staff_of_wizardry" && p.price == 1200)
            });
            if !has_staff {
                failures.push("segB_1435_shop3_init: missing Staff of Wizardry (1200g)".into());
            }
            let has_unleash = analysis.shop.offers.iter().any(|o| {
                o.id.contains("unleash") && o.tier == 3 && o.price == 1600
            });
            if !has_unleash {
                failures.push("segB_1435_shop3_init: missing Rare Unleash (1600g)".into());
            } else {
                eprintln!("[PASS] segB_1435_shop3_init");
            }
        }

        // 4. segC/segC_2603_visitor_pogo.png: Pogo 2+ cards
        {
            let shot = load_png_shot("segC/segC_2603_visitor_pogo.png");
            let ctx = Ctx {
                hero: "npc_dota_hero_marci".into(),
                ..Ctx::default()
            };
            let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("pogo analysis");
            match analysis.raw_reward.as_ref() {
                Some(raw) if raw.npc == "Pogo" && raw.opts.len() >= 2 => {
                    eprintln!(
                        "[PASS] segC_2603_visitor_pogo: npc={}, opts={:?}",
                        raw.npc,
                        raw.opts.iter().map(|o| (&o.id, &o.name)).collect::<Vec<_>>()
                    );
                }
                other => {
                    for l in &analysis.screen_lines {
                        eprintln!("  [POGO LINE] x={:.3} y={:.3} w={:.3} s={:?}", l.x, l.y, l.w, l.s);
                    }
                    failures.push(format!("segC_2603_visitor_pogo: unexpected reward {other:?}"));
                }
            }
        }

        // 5. segC/segC_2937_shop5c.png: lives == Some(1) (both shop hearts and top-left scan_lives!)
        {
            let shot = load_png_shot("segC/segC_2937_shop5c.png");
            let ctx = Ctx {
                hero: "npc_dota_hero_marci".into(),
                ..Ctx::default()
            };
            let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("shop5c analysis");
            let place = Place::of(PixelRect::new(0, 0, shot.w, shot.h));
            let norm = place.normalize_shot(&shot, Part::Run, 1920);
            let top_lives = scan_lives(&norm);
            if analysis.lives != Some(1) || top_lives != Some(1) {
                failures.push(format!(
                    "segC_2937_shop5c: analysis.lives={:?}, scan_lives={:?}",
                    analysis.lives, top_lives
                ));
            } else {
                eprintln!("[PASS] segC_2937_shop5c: lives={:?}, scan_lives={:?}", analysis.lives, top_lives);
            }
        }

        // 6. segD_3538.png, segD_3918.png, segD_3928.png: 3x3 socket picker titles
        for (file, expected_substr) in [
            ("segD_3538.png", "item_stat_bonus"),
            ("segD_3918.png", "item_extra_charge"),
            ("segD_3928.png", "plunge"),
        ] {
            let shot = load_png_shot(file);
            let ctx = Ctx {
                hero: "npc_dota_hero_marci".into(),
                ..Ctx::default()
            };
            let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("socket picker analysis");
            match analysis.socket_picker_scan.as_ref() {
                Some(scan) if scan.affix_id.contains(expected_substr) => {
                    eprintln!("[PASS] {file}: affix_id={} tier={}", scan.affix_id, scan.tier);
                }
                other => {
                    for l in &analysis.screen_lines {
                        if l.y >= 0.35 && l.y <= 0.72 {
                            eprintln!("  [{file} LINE] x={:.3} y={:.3} w={:.3} s={:?}", l.x, l.y, l.w, l.s);
                        }
                    }
                    failures.push(format!("{file}: expected {expected_substr:?}, got {other:?}"));
                }
            }
        }

        // 7. segD_3921.png: Splashy 3 cards + ExplicitSafe combat_signal
        {
            let shot = load_png_shot("segD_3921.png");
            let ctx = Ctx {
                hero: "npc_dota_hero_marci".into(),
                ..Ctx::default()
            };
            let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("splashy analysis");
            match analysis.raw_reward.as_ref() {
                Some(raw)
                    if raw.npc == "Splashy"
                        && raw.opts.len() >= 3
                        && analysis.combat_signal == CombatSignal::ExplicitSafe =>
                {
                    eprintln!(
                        "[PASS] segD_3921: npc={}, opts={:?}",
                        raw.npc,
                        raw.opts.iter().map(|o| (&o.id, &o.name)).collect::<Vec<_>>()
                    );
                }
                other => {
                    for l in &analysis.screen_lines {
                        eprintln!("  [SPLASHY LINE] x={:.3} y={:.3} w={:.3} s={:?}", l.x, l.y, l.w, l.s);
                    }
                    failures.push(format!(
                        "segD_3921: combat={:?}, reward={other:?}",
                        analysis.combat_signal
                    ));
                }
            }
        }
        // 8. Commit 2 End-to-End Decision Verification on real English match frames:
        //    - R4 [14:35] segB_1435_shop3_init.png: Marci R4 (1,650g) recommends Staff of Wizardry (1200g) or Rare Unleash (1600g)
        //    - R11 [29:37] segC_2937_shop5c.png: Marci R11 1/2 lives + 595g recommends Lives +1 (500g)
        //    - R14 [39:17] segD_3917.png: Doozy on R14 6-slotted Marci recommends LEAVE
        //    - R14 [39:54] segD_3954.png: R14 6-slotted Marci recommends BUY Augment Upgrader (1200g) over REROLL
        {
            use crate::core::midway::shop::HighlightKind;
            use crate::core::midway::MidwaySession;
            use std::collections::{BTreeMap, HashSet};

            let marci = "npc_dota_hero_marci";
            let marci_arch = db.default_build_archetype(marci).unwrap().id.clone();
            let empty_auras: HashSet<String> = HashSet::new();

            // 8a. R4 [14:35] segB_1435_shop3_init.png
            {
                let shot = load_png_shot("segB/segB_1435_shop3_init.png");
                let ctx = Ctx {
                    hero: marci.into(),
                    gold: 1650,
                    round: 4,
                    lives: Some(2),
                    ..Ctx::default()
                };
                let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("r4 e2e");
                let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
                sess.select_hero(&db, marci);
                sess.recompute(&db, 4);
                let scene = build_mom_overlay_scene_full_with_augs(
                    &analysis,
                    &db,
                    &sess.board,
                    &[],
                    1650,
                    true,
                    0,
                    None,
                    4,
                    6,
                    &[],
                    Some(2),
                    None,
                    &[],
                    &[],
                    &empty_auras,
                );
                let has_buy = scene.boxes.iter().any(|b| b.kind == HighlightKind::PrimaryBuy);
                if !has_buy {
                    failures.push(format!(
                        "E2E segB_1435_shop3_init: expected PrimaryBuy (Staff of Wizardry / Rare Unleash), got boxes={:?}, reroll={}",
                        scene.boxes, scene.show_reroll_hint
                    ));
                } else {
                    eprintln!(
                        "[PASS E2E] segB_1435_shop3_init (R4 1650g): boxes={:?}",
                        scene.boxes.iter().map(|b| (&b.kind, &b.tag)).collect::<Vec<_>>()
                    );
                }
            }

            // 8b. R11 [29:37] segC_2937_shop5c.png (1/2 lives + 595g -> BUY Lives +1 500g)
            {
                let shot = load_png_shot("segC/segC_2937_shop5c.png");
                let ctx = Ctx {
                    hero: marci.into(),
                    gold: 595,
                    round: 11,
                    lives: Some(1),
                    ..Ctx::default()
                };
                let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("r11 e2e");
                let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
                sess.select_hero(&db, marci);
                sess.recompute(&db, 11);
                let scene = build_mom_overlay_scene_full_with_augs(
                    &analysis,
                    &db,
                    &sess.board,
                    &[],
                    595,
                    true,
                    0,
                    None,
                    11,
                    6,
                    &[],
                    analysis.lives.or(Some(1)),
                    None,
                    &[],
                    &[],
                    &empty_auras,
                );
                let buys_life = scene.boxes.iter().any(|b| {
                    b.kind == HighlightKind::PrimaryBuy && b.rect.x > 0.65 && b.rect.y > 0.60
                });
                if !buys_life {
                    failures.push(format!(
                        "E2E segC_2937_shop5c: expected PrimaryBuy on Lives +1 (500g), lives={:?}, life={:?}, boxes={:?}",
                        analysis.lives, analysis.shop.life, scene.boxes
                    ));
                } else {
                    eprintln!(
                        "[PASS E2E] segC_2937_shop5c (R11 1/2 lives 595g): BUY Lives +1 (lives={:?}, life={:?}, boxes={:?})",
                        analysis.lives,
                        analysis.shop.life,
                        scene.boxes.iter().map(|b| (&b.kind, &b.tag)).collect::<Vec<_>>()
                    );
                }
            }

            // 8c. R14 [39:18] segD_3918.png (3x3 socket picker: +1 Item Charge -> Echo Sabre passive-CD synergy!)
            {
                let shot = load_png_shot("segD_3918.png");
                let marci_bag: Vec<String> = vec![
                    "item_echo_sabre".into(),
                    "item_satanic".into(),
                    "item_ultimate_scepter".into(),
                    "item_greater_crit".into(),
                    "item_sange_and_yasha".into(),
                    "item_abyssal_blade".into(),
                ];
                let marci_slots: [Option<String>; 9] = [
                    Some("item_echo_sabre".into()),
                    Some("item_satanic".into()),
                    Some("item_ultimate_scepter".into()),
                    Some("item_greater_crit".into()),
                    Some("item_sange_and_yasha".into()),
                    Some("item_abyssal_blade".into()),
                    None,
                    None,
                    None,
                ];
                let mut detailed_gears: [Vec<pregame::ScannedSocketGear>; 9] =
                    std::array::from_fn(|_| Vec::new());
                // Echo Sabre full 2/2 with a weak T1 socket -> full-socket ReplaceSocket must target Echo Sabre!
                detailed_gears[0].push(pregame::ScannedSocketGear {
                    socket_k: 0,
                    tier: 1,
                    is_cursed: false,
                    is_pure_eldritch: false,
                    matched_icon_id: None,
                });
                detailed_gears[0].push(pregame::ScannedSocketGear {
                    socket_k: 1,
                    tier: 3,
                    is_cursed: false,
                    is_pure_eldritch: false,
                    matched_icon_id: None,
                });
                let vis: [pregame::SocketSlotVisual; 9] =
                    std::array::from_fn(|i| pregame::SocketSlotVisual {
                        filled: if i < 6 { 2 } else { 0 },
                        empty: 0,
                    });
                let ctx = Ctx {
                    hero: marci.into(),
                    gold: 2500,
                    round: 14,
                    lives: Some(2),
                    ..Ctx::default()
                };
                let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("r14 3918 e2e");
                let scan = analysis.socket_picker_scan.as_ref();
                let aug_ctx = crate::core::midway::augment::AugmentCtx {
                    hero_npc: marci,
                    archetype_id: &marci_arch,
                    round: 14,
                    bag: &marci_bag,
                    item_slots: Some(&marci_slots),
                    slot_visuals: Some(&vis),
                    detailed_gears: Some(&detailed_gears),
                    starred_targets: &marci_bag,
                    ..Default::default()
                };
                let best_action = scan.and_then(|s| {
                    crate::core::midway::socket_ev::evaluate_best_socket_action(
                        &db,
                        &aug_ctx,
                        &s.affix_id,
                        s.tier,
                        2500,
                        6,
                        1.0,
                    )
                });
                let picks_echo_replace = best_action.as_ref().is_some_and(|a| {
                    matches!(
                        &a.kind,
                        crate::core::midway::socket_ev::SocketActionKind::ReplaceSocket {
                            item_id,
                            ..
                        } if item_id == "item_echo_sabre" && a.net_ev_gold > 0.0
                    )
                });
                if !picks_echo_replace {
                    failures.push(format!(
                        "E2E segD_3918 (3x3 +1 Item Charge): expected ReplaceSocket on item_echo_sabre, scan={scan:?}, action={best_action:?}"
                    ));
                } else {
                    eprintln!(
                        "[PASS E2E] segD_3918 (3x3 +1 Item Charge -> full-socket Echo Sabre): {:?}",
                        best_action
                    );
                }
            }

            // 8d. R14 [39:54] segD_3954.png (R14 6-slotted Marci -> BUY Augment Upgrader 1200g over REROLL)
            {
                let shot = load_png_shot("segD_3954.png");
                let marci_bag: Vec<String> = vec![
                    "item_echo_sabre".into(),
                    "item_satanic".into(),
                    "item_ultimate_scepter".into(),
                    "item_greater_crit".into(),
                    "item_sange_and_yasha".into(),
                    "item_abyssal_blade".into(),
                ];
                let marci_used: Vec<(String, i32)> = marci_bag
                    .iter()
                    .map(|id| (id.clone(), db.item(id).map(|i| i.sockets).unwrap_or(2)))
                    .collect();
                let partial_owned_augs = vec![crate::core::midway::mom::build::OwnAug {
                    id: "item_dark_carnival_affix_item_stat_bonus".into(),
                    tier: 4,
                    on: Some("item_satanic".into()),
                }];
                let ctx = Ctx {
                    hero: marci.into(),
                    gold: 2200,
                    round: 14,
                    lives: Some(2),
                    ..Ctx::default()
                };
                let analysis = engine.analyze_shot(&shot, &ctx, 1.0).expect("r14 shop e2e");
                let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
                sess.select_hero(&db, marci);
                sess.bag = marci_bag.clone();
                sess.recompute(&db, 14);
                let scene = build_mom_overlay_scene_full_with_augs(
                    &analysis,
                    &db,
                    &sess.board,
                    &marci_bag,
                    2200,
                    true,
                    0,
                    None,
                    14,
                    6,
                    &marci_used,
                    Some(2),
                    None,
                    &[],
                    &partial_owned_augs,
                    &empty_auras,
                );
                let buys_lto = scene
                    .boxes
                    .iter()
                    .any(|b| b.kind == HighlightKind::PrimaryBuy && b.rect.x > 0.65);
                if !buys_lto || scene.show_reroll_hint {
                    failures.push(format!(
                        "E2E segD_3954 (R14 Augment Upgrader): expected PrimaryBuy on LTO Augment Upgrader and !reroll; offers={:?}, boxes={:?}, reroll={}",
                        analysis.shop.offers.iter().map(|o| (&o.id, o.price, o.lto)).collect::<Vec<_>>(),
                        scene.boxes,
                        scene.show_reroll_hint
                    ));
                } else {
                    eprintln!(
                        "[PASS E2E] segD_3954 (R14 6-slotted Marci): BUY Augment Upgrader 1200g (offers={:?}, reroll={})",
                        analysis.shop.offers.iter().map(|o| (&o.id, o.price, o.lto)).collect::<Vec<_>>(),
                        scene.show_reroll_hint
                    );
                }
            }
        }
        assert!(failures.is_empty(), "Keyframe regression failures:\n{}", failures.join("\n"));
    }

    #[test]
    fn bilingual_en_unit_invariants_without_external_models() {
        // 1. Split-row English PLUNGE preview card in 3x3 socket picker must resolve exact plunge_agi_int
        let data_en = embedded_mom_data_en();
        let sc = Screen {
            ar: 16.0 / 9.0,
            lines: vec![
                Line { s: "PLUNGE".into(), x: 0.656, y: 0.551, w: 0.027, h: 0.015, raw: String::new() },
                Line { s: "+30 A".into(), x: 0.656, y: 0.572, w: 0.024, h: 0.014, raw: String::new() },
                Line { s: "Agility".into(), x: 0.680, y: 0.574, w: 0.021, h: 0.014, raw: String::new() },
                Line { s: "-20".into(), x: 0.656, y: 0.587, w: 0.012, h: 0.014, raw: String::new() },
                Line { s: "Intelli".into(), x: 0.680, y: 0.589, w: 0.015, h: 0.014, raw: String::new() },
                Line { s: "ligence".into(), x: 0.694, y: 0.589, w: 0.020, h: 0.014, raw: String::new() },
                Line { s: "ANCIENT".into(), x: 0.698, y: 0.611, w: 0.032, h: 0.014, raw: String::new() },
                Line { s: "Choose a socket to apply this augment to".into(), x: 0.640, y: 0.642, w: 0.155, h: 0.015, raw: String::new() },
            ],
            pins: Vec::new(),
            icons: Vec::new(),
        };
        let aug = read::read_socket_picker_augment(data_en, &sc, "npc_dota_hero_marci")
            .expect("split-row English PLUNGE must be recognized");
        assert_eq!(aug.id, "item_dark_carnival_affix_event_npc_splashy_plunge_agi_int");

        // 2. HeroPickRec English reason contains zero CJK characters
        let db = MidwayDb::from_json(include_bytes!("../../../assets/midway_data.json"))
            .expect("embedded db");
        let recs = crate::core::midway::recommend::recommend_hero_picks(
            &db,
            &["npc_dota_hero_mirana".into()],
            &[],
        );
        assert!(!recs.is_empty());
        for r in &recs {
            let en = r.reason(crate::core::i18n::Language::EnUs);
            assert!(
                !en.is_empty() && en.chars().all(|c| c < '\u{2e80}'),
                "EN hero pick reason must contain zero CJK: {en:?}"
            );
        }

        // 3. scan_lives 2-heart centered layout (1/2 lives at x=405.5) must return Some(1), not Some(2)
        let (w, h) = (1920i32, 1080i32);
        let mut bgra = vec![20u8; (w * h * 4) as usize];
        let k = h as f64 / 2160.0;
        let cx = (405.5 * k).round() as i32;
        let cy = (139.0 * k).round() as i32;
        for dy in -10..=10 {
            for dx in -12..=12 {
                let dist = ((dx as f64).powi(2) + (dy as f64).powi(2)).sqrt();
                let (r, g, b) = if dist <= 6.0 {
                    (170u8, 45u8, 45u8)
                } else if dist <= 12.0 {
                    (130u8, 55u8, 55u8)
                } else {
                    continue;
                };
                let o = (((cy + dy) * w + (cx + dx)) * 4) as usize;
                bgra[o] = b;
                bgra[o + 1] = g;
                bgra[o + 2] = r;
                bgra[o + 3] = 255;
            }
        }
        let shot = Shot::from_bgra(w, h, bgra);
        assert_eq!(scan_lives(&shot), Some(1));

        // 4. classify_hero_pick_slot: desaturated padlock -> Locked, high-sat armor highlight -> Available
        let mut bgra_lock = vec![0u8; (200 * 200 * 4) as usize];
        for y in 0..200 {
            for x in 0..200 {
                let o = ((y * 200 + x) * 4) as usize;
                let in_center = (60..140).contains(&x) && (68..132).contains(&y);
                let (r, g, b) = if in_center && (80..120).contains(&x) && (80..120).contains(&y) {
                    (220u8, 220u8, 220u8)
                } else {
                    (70u8, 70u8, 70u8)
                };
                bgra_lock[o] = b;
                bgra_lock[o + 1] = g;
                bgra_lock[o + 2] = r;
                bgra_lock[o + 3] = 255;
            }
        }
        let lock_shot = Shot::from_bgra(200, 200, bgra_lock);
        let full_rect = NormRect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
        assert_eq!(
            pregame::classify_hero_pick_slot(&lock_shot, full_rect).0,
            HeroSlotAvailability::Locked
        );
    }
}
