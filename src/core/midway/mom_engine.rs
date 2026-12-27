//! Portable Mode 2 vision, reward, skill-up, and combat-state engine.
//! Directly wraps the ported `midway-of-madness-cn` modules (`mom`, `ocr_nn`, `mom_place`, `mom_icons`)
//! so macOS `cargo test` / `xtask verify-real-4k` and Windows runtime execute 100% identical code.
#![allow(dead_code)]

use crate::core::midway::augment::{evaluate_augment, AugmentCtx, AugmentPlacement};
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
    read_souvenir_row, scan_inventory, scan_lives, scan_mates, scan_shop_icons,
};
use crate::core::midway::mom_place::{Part, PixelRect, Place, Shot};
use crate::core::midway::ocr_nn::OcrReader;
use crate::core::midway::recommend::RecommendationBoard;
use crate::core::midway::shop::{
    derive_active_targets, HighlightKind, NormRect, OverlayBox, OverlayScene, StabilityState,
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
    /// Real win-rate delta in percentage points (e.g. `+1.2`, `-0.6`).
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

/// Pure-GSI skill-up recommendation pill shown beside the bottom-center hero portrait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillUpHint {
    pub key_label: String, // "Q", "W", "E", "R"
    pub ability_id: String,
    pub ability_zh: String,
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
    pub factor: f64,
    pub bag: Vec<String>,
    pub bag_updated_at: std::time::Instant,
    pub scepter: bool,
    pub shard: bool,
    pub souvs: Vec<String>,
    pub augs: Vec<OwnAug>,
    pub team: Vec<String>,
    pub mate_items: Vec<String>,
}

impl Default for MidwayCaptureCtx {
    fn default() -> Self {
        Self {
            hero: String::new(),
            diff: 6,
            round: 1,
            gold: 0,
            factor: 1.0,
            bag: Vec::new(),
            bag_updated_at: std::time::Instant::now(),
            scepter: false,
            shard: false,
            souvs: Vec::new(),
            augs: Vec::new(),
            team: Vec::new(),
            mate_items: Vec::new(),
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

/// Full structured output from analyzing a single Dota 2 Midway frame.
#[derive(Debug, Clone)]
pub struct MomFrameAnalysis {
    pub shop: ShopRead,
    pub raw_reward: Option<Reward>,
    pub reward: Option<RewardOverlayState>,
    pub souvenirs: Vec<String>,
    pub mates: Vec<String>,
    pub lives: Option<i32>,
    pub teammate_inv: Vec<String>,
    pub round: Option<(i32, bool)>,
    pub in_combat: bool,
    pub combat_signal: CombatSignal,
    pub hero_from_screen: Option<String>,
    pub screen_lines: Vec<Line>,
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
        "Old Iron" | "Iron" => "老铁",
        "Copycat" => "复印哥",
        "Egg" => "蛋叔",
        "Clown" => "小丑",
        _ => "访客奖励",
    }
}

/// Convert `mom::advise::Reward` into `RewardOverlayState` with 16:9-to-screen normalized coords.
pub fn reward_to_overlay(r: &Reward, place: &Place) -> RewardOverlayState {
    let mut best_idx = None;
    let mut best_score = f64::NEG_INFINITY;
    let mut cards = Vec::with_capacity(r.opts.len());
    for (idx, opt) in r.opts.iter().enumerate() {
        let (nx, ny) = place.mid_norm_to_screen(opt.x, opt.y);
        if opt.score > best_score {
            best_score = opt.score;
            best_idx = Some(idx);
        }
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
            win_delta: opt.score as f32,
            why_zh: clean_why,
        });
    }
    let skip = best_score < -0.15;
    let pick_idx = if skip { None } else { best_idx };
    RewardOverlayState {
        npc_en: r.npc.clone(),
        npc_zh: npc_zh_label(&r.npc).to_string(),
        cards,
        pick_idx,
        skip,
        skip_reason_zh: if skip {
            Some("建议跳过".to_string())
        } else {
            None
        },
    }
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
        let place = Place::of(PixelRect::new(0, 0, full_shot.w, full_shot.h));
        let (sign_open, _wide, _sig) = place.detect_shop_sign(full_shot);
        let part = if sign_open { Part::Shop } else { Part::Run };
        let norm_shot = place.normalize_shot(full_shot, part, self.reader.width());

        let mut lines = self.reader.lines(&norm_shot)?;
        if let Some(st) = self.reader.stage_line(&norm_shot) {
            lines.push(st);
        }
        let hero_from_screen = self.reader.hero_name_line(&norm_shot).map(|l| {
            let s = l.s.clone();
            lines.push(l);
            s
        });

        let icons = scan_shop_icons(&norm_shot, &lines);
        let screen = Screen {
            ar: norm_shot.w as f64 / norm_shot.h.max(1) as f64,
            lines: lines.clone(),
            pins: vec![],
            icons,
        };

        let shop = read::read(self.data, &screen, &ctx.hero, &ctx.bag, last_factor);
        let round = round_of(&screen);

        let raw_reward = if !shop.open {
            advise::reward(self.data, &screen, ctx)
        } else {
            None
        };
        let reward = raw_reward.as_ref().map(|r| reward_to_overlay(r, &place));

        // Bottom-right owned souvenirs row (measured on full-resolution shot for crisp 48px icons)
        let souv_shot = full_shot.crop_rect(place.souvenirs());
        let souvenirs = read_souvenir_row(&souv_shot);

        let mates = scan_mates(&norm_shot);
        let lives = scan_lives(&norm_shot);
        let teammate_inv = if !shop.open {
            scan_inventory(&norm_shot)
        } else {
            vec![]
        };

        let combat_signal = classify_combat_signal(&screen, round, shop.open, reward.is_some());
        let in_combat = matches!(combat_signal, CombatSignal::ActiveCombat);

        Ok(MomFrameAnalysis {
            shop,
            raw_reward,
            reward,
            souvenirs,
            mates,
            lives,
            teammate_inv,
            round,
            in_combat,
            combat_signal,
            hero_from_screen,
            screen_lines: lines,
        })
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
        unread_elapsed_ms: u64,
        skill_hint: Option<SkillUpHint>,
    ) -> OverlayScene {
        build_mom_overlay_scene(analysis, db, board, bag, gold, unread_elapsed_ms, skill_hint)
    }
}

/// Pure-GSI skill-up recommendation (`advise::skills` + `skills.json`), usable without loading OCR models.
pub fn recommend_skill_up_gsi(
    data: &MomData,
    game: &MomGame,
    owned_souvenirs: &[String],
) -> Option<SkillUpHint> {
    let base: Vec<String> = game.skills.iter().map(|s| s.name.clone()).collect();
    let early_ult = if owned_souvenirs
        .iter()
        .any(|s| s.contains("scepter") || s.contains("ult"))
    {
        Some(1)
    } else {
        None
    };
    let sk = advise::skills(data, game, &base, 0, early_ult);
    if sk.free <= 0 {
        return None;
    }
    let next_name = sk.next?;
    let idx = game
        .skills
        .iter()
        .position(|s| s.name == next_name)
        .unwrap_or(0);
    let key_label = match idx {
        0 => "Q",
        1 => "W",
        2 => "E",
        _ => "R",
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
    })
}

/// Pure free-function builder for `OverlayScene` from `MomFrameAnalysis` + `RecommendationBoard`.
pub fn build_mom_overlay_scene(
    analysis: &MomFrameAnalysis,
    db: &MidwayDb,
    board: &RecommendationBoard,
    bag: &[String],
    gold: i32,
    unread_elapsed_ms: u64,
    skill_hint: Option<SkillUpHint>,
) -> OverlayScene {
        let shop = &analysis.shop;
        if !shop.open {
            return OverlayScene {
                shop_open: false,
                stability: Some(StabilityState::Idle),
                show_scanning_dot: false,
                show_reroll_hint: false,
                reroll_rect: None,
                reroll_label_zh: String::new(),
                occluded_hint: false,
                boxes: Vec::new(),
                hero_pick_recs: Vec::new(),
                reward: analysis.reward.clone(),
                skill_hint: if analysis.reward.is_none() {
                    skill_hint
                } else {
                    None
                },
            };
        }

        let targets = derive_active_targets(board, 4);
        let bag_set: HashSet<&str> = bag.iter().map(|s| s.as_str()).collect();
        let eff_gold = shop.gold.unwrap_or(gold);
        let aug_ctx = AugmentCtx {
            hero_npc: &board.hero_npc,
            round: analysis.round.map(|(r, _)| r).unwrap_or(1),
            bag,
            has_shard: bag_set.contains("item_aghanims_shard"),
            has_scepter: bag_set.contains("item_ultimate_scepter"),
            souvenirs: &analysis.souvenirs,
            used_sockets: &[],
        };

        let col_w: f32 = 0.145;
        let header_h: f32 = 0.068;
        let part_h: f32 = 0.072;
        let aug_h: f32 = 0.062;

        let mut boxes = Vec::new();
        let mut any_hit = false;

        for col in &shop.cols {
            let cx = col.x as f32;
            let hy: f32 = 0.210;
            let header_rect = NormRect {
                x: (cx - col_w * 0.5).clamp(0.0, 1.0 - col_w),
                y: (hy - 0.012).clamp(0.0, 1.0 - header_h),
                w: col_w,
                h: header_h,
            };
            // At most ONE `SuggestPin` (`锁定此列`) box per shop column (and skip part pin when header already
            // emits `TargetFinished` or `SuggestPin`) so labels never stack/overlap on the same column.
            let mut col_pin_emitted = false;

            if let Some((zh, is_antique)) = targets.finished.get(&col.id) {
                if !bag_set.contains(col.id.as_str()) {
                    any_hit = true;
                    let can_buy = eff_gold >= col.total || col.total <= 0;
                    if can_buy {
                        col_pin_emitted = true;
                        boxes.push(OverlayBox {
                            rect: header_rect,
                            kind: HighlightKind::TargetFinished,
                            is_antique: *is_antique,
                            label_zh: if *is_antique {
                                "古董目标".to_string()
                            } else {
                                "核心目标".to_string()
                            },
                            sub_label_zh: Some(zh.clone()),
                        });
                    } else if col.pinned != Some(true) {
                        col_pin_emitted = true;
                        boxes.push(OverlayBox {
                            rect: header_rect,
                            kind: HighlightKind::SuggestPin,
                            is_antique: *is_antique,
                            label_zh: "锁定此列".to_string(),
                            sub_label_zh: Some(format!("{zh} · 差 {}g", col.total - eff_gold)),
                        });
                    }
                }
            }

            for part in &col.parts {
                let py = part.y as f32;
                let part_rect = NormRect {
                    x: (cx - col_w * 0.5).clamp(0.0, 1.0 - col_w),
                    y: (py - 0.010).clamp(0.0, 1.0 - part_h),
                    w: col_w,
                    h: part_h,
                };

                if !part.owned {
                    if let Some(parents) = targets.missing_parts.get(&part.id) {
                        any_hit = true;
                        let parent_hint = parents.first().cloned().unwrap_or_default();
                        if eff_gold >= part.price || part.price <= 0 {
                            boxes.push(OverlayBox {
                                rect: part_rect,
                                kind: HighlightKind::TargetPart,
                                is_antique: false,
                                label_zh: format!("→ {parent_hint}"),
                                sub_label_zh: None,
                            });
                        } else if col.pinned != Some(true) && !col_pin_emitted {
                            col_pin_emitted = true;
                            boxes.push(OverlayBox {
                                rect: part_rect,
                                kind: HighlightKind::SuggestPin,
                                is_antique: false,
                                label_zh: "锁定此列".to_string(),
                                sub_label_zh: Some(format!("→ {parent_hint}")),
                            });
                        }
                    }
                }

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
                        any_hit = true;
                        let aug_rect = NormRect {
                            x: part_rect.x,
                            y: (part_rect.y + part_rect.h * 0.65).clamp(0.0, 1.0 - aug_h),
                            w: col_w,
                            h: aug_h,
                        };
                        let label = match &eval.placement {
                            AugmentPlacement::BestItem { item_zh, .. } => {
                                format!("装入 {item_zh}")
                            }
                            _ => format!("高价值强化 +{:.1}%", eval.points),
                        };
                        boxes.push(OverlayBox {
                            rect: aug_rect,
                            kind: HighlightKind::HighValueAugment,
                            is_antique: false,
                            label_zh: label,
                            sub_label_zh: Some(eval.affix_zh),
                        });
                    }
                }
            }
        }

        // Right-side column 4 offers (standalone augments & limited-time item deals)
        for offer in &shop.offers {
            let ox = (offer.x as f32 - col_w * 0.5).clamp(0.0, 1.0 - col_w);
            let oy = (offer.y as f32 - 0.012).clamp(0.0, 1.0 - aug_h);
            let rect = NormRect {
                x: ox,
                y: oy,
                w: col_w,
                h: aug_h,
            };

            if offer.lto {
                if let Some((zh, is_antique)) = targets.finished.get(&offer.id) {
                    if !bag_set.contains(offer.id.as_str()) {
                        any_hit = true;
                        boxes.push(OverlayBox {
                            rect,
                            kind: HighlightKind::TargetFinished,
                            is_antique: *is_antique,
                            label_zh: "特惠目标".to_string(),
                            sub_label_zh: Some(zh.clone()),
                        });
                    }
                } else if let Some(parents) = targets.missing_parts.get(&offer.id) {
                    any_hit = true;
                    let parent_hint = parents.first().cloned().unwrap_or_default();
                    boxes.push(OverlayBox {
                        rect,
                        kind: HighlightKind::TargetPart,
                        is_antique: false,
                        label_zh: format!("特惠 → {parent_hint}"),
                        sub_label_zh: None,
                    });
                }
            } else {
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
                if eval.is_high_value {
                    any_hit = true;
                    let label = match &eval.placement {
                        AugmentPlacement::BestItem { item_zh, .. } => {
                            format!("装入 {item_zh}")
                        }
                        _ => format!("高价值强化 +{:.1}%", eval.points),
                    };
                    boxes.push(OverlayBox {
                        rect,
                        kind: HighlightKind::HighValueAugment,
                        is_antique: false,
                        label_zh: label,
                        sub_label_zh: Some(eval.affix_zh),
                    });
                }
            }
        }

        // Strict occlusion & reroll safety invariants:
        // - unread == 0 NEVER triggers occluded_hint
        // - unread > 0 suppresses reroll halo
        let occluded_hint = shop.unread > 0 && unread_elapsed_ms >= 1500;
        let reroll_rect = shop.reroll.map(|_| NormRect {
            x: 0.445,
            y: 0.775,
            w: 0.11,
            h: 0.042,
        });
        let show_reroll_hint = shop.unread == 0
            && !any_hit
            && shop.reroll.is_some_and(|(cost, free)| free > 0 || eff_gold >= cost);
        let reroll_label_zh = match shop.reroll {
            Some((_, free)) if free > 0 => format!("免费刷新 ({free})"),
            Some((cost, _)) => format!("刷新商店 {cost}g"),
            None => "刷新商店".to_string(),
        };

        OverlayScene {
            shop_open: true,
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
            boxes,
            hero_pick_recs: Vec::new(),
            reward: None,
            skill_hint: None,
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
                            aug: None,
                            seen: true,
                        },
                        ShopPart {
                            id: "item_mithril_hammer".to_string(),
                            price: 1600,
                            owned: false,
                            y: 0.42,
                            aug: None,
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
            souvenirs: vec![],
            mates: vec![],
            lives: None,
            teammate_inv: vec![],
            round: Some((2, true)),
            in_combat: false,
            combat_signal: CombatSignal::ExplicitSafe,
            hero_from_screen: None,
            screen_lines: vec![],
        };

        let scene = build_mom_overlay_scene(&analysis, &db, &board, &[], 947, 0, None);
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
            factor: 1.04,
            bag: vec!["item_power_treads".to_string()],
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
}
