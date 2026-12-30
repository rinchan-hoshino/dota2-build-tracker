use crate::core::i18n::{tr, Language, UiKey};
use crate::core::midway::data::{
    ArchKit, ArchSkillProfile, ArchTransitionItem, Archetype, ItemCategory, KitTier, MidwayDb,
    MidwayItem,
};
use crate::core::midway::recipe::{has_any_owned_component, resolve_craft_tree, CraftTree};
use std::collections::HashSet;

/// Single authoritative real-data win-rate delta threshold (percentage points, equal-wealth final-boss winrate)
/// for entering the primary recommended `核心装` / `功能装` dual columns (native hero pool only).
pub const RECOMMEND_WIN_POINTS_THRESHOLD: f32 = 2.0;
/// Threshold in rounded tenths of a percentage point (`+2.0%` == `20`), guaranteeing the bucket
/// predicate and displayed `+X.X%` string NEVER disagree on rounding boundaries (e.g. `1.993` -> `+2.0%`).
pub const RECOMMEND_WIN_POINTS_TENTHS_THRESHOLD: i32 = 20;

/// Single source of truth for rounding `win_points` to displayed tenths of a percentage point.
#[inline]
pub fn rounded_win_points_tenths(wp: f32) -> i32 {
    (wp * 10.0).round() as i32
}

/// Format `win_points` consistently with `rounded_win_points_tenths` (`+X.X%` / `-X.X%` / `0.0%`).
pub fn format_win_points(wp: f32) -> String {
    let tenths = rounded_win_points_tenths(wp);
    if tenths > 0 {
        format!("+{:.1}%", (tenths as f32) / 10.0)
    } else if tenths < 0 {
        format!("-{:.1}%", ((-tenths) as f32) / 10.0)
    } else {
        "0.0%".to_string()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemBucket {
    Core,
    Utility,
    /// Item routed to the collapsible `其他` section (out-of-native-pool, out-of-archetype,
    /// or `rounded_win_points_tenths(win_points) < 20`, i.e., displayed `< +2.0%`).
    Other,
}

/// Five explicit categories for the bottom collapsible `其他` section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OtherCategory {
    Physical,  // 物理
    Magic,     // 法系
    Frontline, // 前排
    Support,   // 辅助
    Utility,   // 功能
}

impl OtherCategory {
    pub const ALL: [OtherCategory; 5] = [
        OtherCategory::Physical,
        OtherCategory::Magic,
        OtherCategory::Frontline,
        OtherCategory::Support,
        OtherCategory::Utility,
    ];

    pub fn zh(self) -> &'static str {
        self.label(Language::ZhCn)
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            OtherCategory::Physical => tr(lang, UiKey::CatPhysical),
            OtherCategory::Magic => tr(lang, UiKey::CatMagic),
            OtherCategory::Frontline => tr(lang, UiKey::CatFrontline),
            OtherCategory::Support => tr(lang, UiKey::CatSupport),
            OtherCategory::Utility => tr(lang, UiKey::CatUtility),
        }
    }

    pub const fn from_archetype(arch: Archetype) -> Self {
        match arch {
            Archetype::Physical => OtherCategory::Physical,
            Archetype::Magic => OtherCategory::Magic,
            Archetype::Frontline => OtherCategory::Frontline,
            Archetype::Support => OtherCategory::Support,
        }
    }
}

/// Membership predicate for the 5 `其他` category tabs (aligned to `core_archetypes` + `utility_archetypes`).
/// Guarantees every recommendable item matches at least one tab (zero orphaned items).
pub fn item_matches_other_category(_db: &MidwayDb, item: &MidwayItem, cat: OtherCategory) -> bool {
    match cat {
        OtherCategory::Utility => {
            !item.utility_archetypes.is_empty()
                || (item.core_archetypes.is_empty() && item.archetypes.is_empty())
        }
        OtherCategory::Physical => {
            item.core_archetypes.contains(&Archetype::Physical)
                || item.utility_archetypes.contains(&Archetype::Physical)
        }
        OtherCategory::Magic => {
            item.core_archetypes.contains(&Archetype::Magic)
                || item.utility_archetypes.contains(&Archetype::Magic)
        }
        OtherCategory::Frontline => {
            item.core_archetypes.contains(&Archetype::Frontline)
                || item.utility_archetypes.contains(&Archetype::Frontline)
        }
        OtherCategory::Support => {
            item.core_archetypes.contains(&Archetype::Support)
                || item.utility_archetypes.contains(&Archetype::Support)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecommendedItem {
    pub item_id: String,
    pub icon_id: u16,
    pub zh: String,
    pub blurb_zh: String,
    pub category: ItemCategory,
    pub bucket: ItemBucket,
    pub cost: i32,
    pub win_points: f32,
    /// Real high-difficulty pick rate inside this archetype (`0.0..=1.0`).
    pub pick_rate: f32,
    pub sample_runs: f32,
    pub in_native_pool: bool,
    pub starred: bool,
    /// True if player already owns at least one component of this item (UI indicator only).
    pub has_owned_parts: bool,
    /// Non-empty if a teammate already owns a unique aura from the same group (e.g. "队友已有·大祭品").
    pub teammate_aura_note: Option<String>,
    pub craft: CraftTree,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecommendedKitSlot {
    pub item_id: String,
    pub icon_id: u16,
    pub zh: String,
    pub en: String,
    pub category: ItemCategory,
    pub tier: KitTier,
    pub cost: i32,
    pub starred: bool,
    pub owned: bool,
    pub has_owned_parts: bool,
    pub craft: CraftTree,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecommendedFlexItem {
    pub item_id: String,
    pub icon_id: u16,
    pub zh: String,
    pub en: String,
    pub starred: bool,
    pub owned: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecommendedKit {
    pub kit: ArchKit,
    pub slots: Vec<RecommendedKitSlot>,
    pub flex_items: Vec<RecommendedFlexItem>,
    pub starred_count: usize,
    pub all_starred: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecommendedTransitionItem {
    pub transition: ArchTransitionItem,
    pub icon_id: u16,
    pub zh: String,
    pub en: String,
    pub blurb_zh: String,
    pub category: ItemCategory,
    pub cost: i32,
    pub starred: bool,
    pub owned: bool,
    pub has_owned_parts: bool,
    pub craft: CraftTree,
}

/// An item temporarily held by a 2-round item-custody visitor (e.g. Ditto).
/// Treated as temporarily owned for shop recommendations so neither the item nor its parts are re-bought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldVisitorItem {
    pub item_id: String,
    pub item_zh: String,
    pub taken_round: i32,
    pub expire_round: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecommendationBoard {
    pub hero_npc: String,
    pub archetype: Archetype,
    /// Active data-mined build archetype ID (e.g. `"kunkka_magic_ship"` or `"neutral:deploy_turrets"`).
    pub archetype_id: String,
    /// Diff-5 trap-filtered complete 6-slot kits (`1..=8`, sorted by `win_rate` desc).
    pub kits: Vec<RecommendedKit>,
    /// Diff-5 positive-delta shop-buyable transition items (max 6, default unstarred).
    pub transitions: Vec<RecommendedTransitionItem>,
    /// Primary Core items (`in_native_pool && win_points >= +2.0% && arch ∈ core_archetypes`, or starred).
    pub core: Vec<RecommendedItem>,
    /// Primary Utility items (`in_native_pool && win_points >= +2.0% && arch ∈ utility_archetypes`, or starred).
    pub utility: Vec<RecommendedItem>,
    /// ALL remaining finished candidate items (out-of-archetype, out-of-native-pool, or `< +2.0%`),
    /// untruncated and strictly sorted descending by `win_points`.
    pub other: Vec<RecommendedItem>,
    /// Deprecated transition fillers (always empty in v0.2.5; kept for Slice B transitional compatibility).
    pub early_fillers: Vec<String>,
    /// Clustered skill affinity profile (`CoreSkill` / `SupportSkill` / `OffBuildSkill`) for this archetype.
    pub core_skill_profile: ArchSkillProfile,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HeroPickRec {
    pub hero_npc: String,
    pub hero_id: u16,
    pub zh: String,
    pub primary_archetype: Archetype,
    pub win_delta: f32,
    pub score: f32,
    pub reason_zh: String,
}

/// Build the real-data dual-column recommendation board for `(hero_npc, arch)`.
///
/// Strict v0.2.5 invariants (spec §5):
/// 1. Unified recommendable pool: `it.is_recommendable()` (0 raw components, 0 special items).
/// 2. ONLY `starred` bypasses the `in_native_pool && rounded_win_points_tenths >= 20` (`+2.0%`) gate;
///    owning shared components (`item_boots` etc.) NEVER forces negative or `< +2.0%` items into Core/Utility.
/// 3. Strict role-bound routing:
///    - `arch ∈ it.core_archetypes` => Core
///    - else if `arch ∈ it.utility_archetypes` => Utility
///    - else => Other (zero cross-archetype pollution!).
pub fn build_recommendation_board(
    db: &MidwayDb,
    hero_npc: &str,
    arch: Archetype,
    bag: &[String],
    starred_ids: &HashSet<String>,
    teammate_auras: &HashSet<String>,
    forced_variants: &std::collections::HashMap<String, usize>,
) -> RecommendationBoard {
    let arch_id = db
        .hero_build_archetypes(hero_npc)
        .iter()
        .find(|a| a.role_archetype == arch)
        .or_else(|| db.default_build_archetype(hero_npc))
        .map(|a| a.id.as_str())
        .unwrap_or("");
    build_recommendation_board_for_archetype(
        db,
        hero_npc,
        arch,
        arch_id,
        bag,
        starred_ids,
        teammate_auras,
        forced_variants,
    )
}

/// Unfinished stepping-stone / low-tier early transition items that must NOT clutter the primary
/// Core column (they remain accessible in the collapsible `其他` section).
const CORE_STEPPING_STONES: &[&str] = &[
    "item_lesser_crit",
    "item_maelstrom",
    "item_dragon_lance",
    "item_yasha",
    "item_kaya",
    "item_sange",
    "item_bracer",
    "item_null_talisman",
    "item_wraith_band",
    "item_falcon_blade",
    "item_soul_ring",
    "item_buckler",
    "item_headdress",
    "item_ring_of_basilius",
    "item_pavise",
    "item_vanguard",
    "item_veil_of_discord",
    "item_mekansm",
    "item_ancient_janggo",
    "item_mask_of_madness",
    "item_aether_lens",
    "item_phylactery",
    "item_witch_blade",
    "item_meteor_hammer",
    "item_dagon",
    "item_dagon_2",
    "item_dagon_3",
    "item_dagon_4",
    "item_necronomicon",
    "item_necronomicon_2",
    "item_necronomicon_3",
    "item_specialists_array",
    "item_dc_quickening_charm",
    "item_dc_vambrace",
];

#[inline]
fn is_low_tier_core_noise(it: &MidwayItem) -> bool {
    if it.id == "item_aghanims_shard" {
        return false;
    }
    if it.is_boots && it.cost < 3000 {
        return true;
    }
    if it.cost < 2400 {
        return true;
    }
    CORE_STEPPING_STONES.contains(&it.id.as_str())
}

/// Build the archetype-conditioned dual-column recommendation board for `(hero_npc, arch_id)`.
///
/// v0.2.8 rules:
/// - **Left column (`核心装`)**: NO `+2.0%` hard cutoff. Includes native-pool archetype-relevant core
///   finished items (excluding low-tier stepping stones & cheap boots), paced cleanly at `4..=8` items,
///   and strictly sorted descending by equal-wealth win-rate delta (`win_points`).
/// - **Right column (`功能装`, Plan 1)**: NO `+2.0%` hard cutoff. Selects `3..=4` most-used high-difficulty
///   defensive/mobility/utility staples (filtering extreme outliers `win_points < -12.0`), sorted descending
///   by real high-difficulty `pick_rate` (displayed as `出场 XX%`). Guaranteed `3..=4` items across 31/31 heroes.
/// - **Collapsible `其他`**: Untruncated remainder across all 5 `OtherCategory` tabs, sorted by `win_points`.
#[allow(clippy::too_many_arguments)]
pub fn build_recommendation_board_for_archetype(
    db: &MidwayDb,
    hero_npc: &str,
    arch: Archetype,
    arch_id: &str,
    bag: &[String],
    starred_ids: &HashSet<String>,
    teammate_auras: &HashSet<String>,
    forced_variants: &std::collections::HashMap<String, usize>,
) -> RecommendationBoard {
    let has_conditioned = !arch_id.is_empty()
        && (db.neutral_archetype(arch_id).is_some()
            || db
                .hero_build_archetypes(hero_npc)
                .iter()
                .any(|a| a.id == arch_id));
    let is_neutral = arch_id.starts_with("neutral:");

    // Estimate total archetype sample count for fallback pick_rate when unconditioned
    let arch_total_n: f32 = if is_neutral {
        db.neutral_archetype(arch_id)
            .map(|n| n.sample_n.max(1) as f32)
            .unwrap_or(500.0)
    } else {
        db.build_archetype(hero_npc, arch_id)
            .map(|a| a.sample_n.max(1) as f32)
            .unwrap_or(500.0)
    };

    let mut all_recs: Vec<(RecommendedItem, bool, bool, bool)> = Vec::new();

    for it in &db.raw.items {
        if !it.is_recommendable() {
            continue;
        }
        let starred = starred_ids.contains(&it.id);
        let has_owned_parts = has_any_owned_component(db, &it.id, bag);
        let (pts, pick_rate, runs) = if has_conditioned {
            if let Some(st) = db.arch_item_stat(hero_npc, arch_id, &it.id) {
                (st.score, st.pick_rate, st.sample_n as f32)
            } else {
                (0.0, 0.0, 0.0)
            }
        } else {
            let (wp, r) = db.item_win_points(hero_npc, &it.id);
            (wp, (r / arch_total_n).clamp(0.0, 1.0), r)
        };
        let in_native_pool = db.is_native_to_hero(&it.id, hero_npc);
        let aura_note = db.aura_group_of(&it.id).and_then(|g| {
            if teammate_auras.contains(&g.key) {
                Some(format!(
                    "{}·{}",
                    tr(Language::ZhCn, UiKey::MidwayTeammateHasAura),
                    g.zh
                ))
            } else {
                None
            }
        });

        let is_core_for_arch = if is_neutral {
            !it.utility_archetypes.contains(&arch) || it.core_archetypes.contains(&arch)
        } else {
            it.core_archetypes.contains(&arch)
        };
        let is_utility_for_arch = !is_core_for_arch && it.utility_archetypes.contains(&arch);
        let is_any_utility = !it.utility_archetypes.is_empty();

        let Some(craft) = resolve_craft_tree(
            db,
            &it.id,
            bag,
            forced_variants.get(&it.id).copied(),
        ) else {
            continue;
        };

        let rec = RecommendedItem {
            item_id: it.id.clone(),
            icon_id: it.icon_id,
            zh: it.zh.clone(),
            blurb_zh: it.blurb_zh.clone(),
            category: it.category,
            bucket: ItemBucket::Other,
            cost: it.cost,
            win_points: pts,
            pick_rate,
            sample_runs: runs,
            in_native_pool,
            starred,
            has_owned_parts,
            teammate_aura_note: aura_note,
            craft,
        };
        all_recs.push((rec, is_core_for_arch, is_utility_for_arch, is_any_utility));
    }

    // ---- 1. Select Left Column (`核心装`): NO +2.0% hard gate, 4..=8 natural core items ----
    // Primary core candidates: native pool, core for this archetype (or neutral non-utility),
    // excluding low-tier stepping stones & cheap boots.
    let mut selected_core_ids: HashSet<String> = HashSet::new();
    let mut selected_util_ids: HashSet<String> = HashSet::new();

    // Always include starred items in their natural column
    for (rec, is_core_for_arch, is_util_for_arch, is_any_util) in &all_recs {
        if rec.starred {
            if *is_util_for_arch || (!*is_core_for_arch && *is_any_util) {
                selected_util_ids.insert(rec.item_id.clone());
            } else {
                selected_core_ids.insert(rec.item_id.clone());
            }
        }
    }

    // Score unstarred core candidates by real archetype relevance (pick_rate + positive win_points)
    let mut core_cands: Vec<(usize, f32, bool)> = Vec::new();
    for (idx, (rec, is_core_for_arch, is_util_for_arch, _)) in all_recs.iter().enumerate() {
        if rec.starred || !rec.in_native_pool || *is_util_for_arch {
            continue;
        }
        let Some(raw) = db.item(&rec.item_id) else {
            continue;
        };
        if is_low_tier_core_noise(raw) {
            continue;
        }
        let role_ok = *is_core_for_arch || (has_conditioned && rec.pick_rate >= 0.14);
        if !role_ok {
            continue;
        }
        let strong = rec.sample_runs >= 8.0
            && (rec.pick_rate >= 0.08 || (rec.pick_rate >= 0.03 && rec.win_points >= 1.5));
        // Relevance rank for selecting the 4..=8 core slots (final display order is strictly win_points DESC)
        let relevance = rec.pick_rate * 2.0
            + (rec.win_points.max(0.0) / 18.0)
            + if *is_core_for_arch { 0.15 } else { 0.0 };
        core_cands.push((idx, relevance, strong));
    }
    core_cands.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then_with(|| b.1.total_cmp(&a.1))
            .then_with(|| all_recs[a.0].0.item_id.cmp(&all_recs[b.0].0.item_id))
    });

    let target_core_max = 8usize;
    let target_core_min = 4usize;
    for &(idx, _, strong) in &core_cands {
        let cur = selected_core_ids.len();
        if cur >= target_core_max {
            break;
        }
        if strong || cur < target_core_min {
            selected_core_ids.insert(all_recs[idx].0.item_id.clone());
        }
    }

    // ---- 2. Select Right Column (`功能装`, Plan 1): NO +2.0% hard gate, 3..=4 high-diff staples ----
    // Rank strictly by real high-difficulty pick_rate (filtering extreme outliers < -12.0%).
    let mut util_cands: Vec<(usize, u8, f32, f32)> = Vec::new();
    for (idx, (rec, _, is_util_for_arch, is_any_util)) in all_recs.iter().enumerate() {
        if rec.starred || !rec.in_native_pool || selected_core_ids.contains(&rec.item_id) {
            continue;
        }
        if !*is_util_for_arch && !*is_any_util {
            continue;
        }
        // Exclude raw base blink if upgraded blinks are available unless blink itself has strong pick rate;
        // filter extreme negative outliers (< -12.0%).
        if rec.win_points < -12.0 {
            continue;
        }
        let tier: u8 = if *is_util_for_arch && rec.sample_runs >= 5.0 && rec.pick_rate >= 0.005 {
            3 // Primary: archetype-matched utility with real sample
        } else if *is_any_util && rec.sample_runs >= 5.0 && rec.pick_rate >= 0.01 {
            2 // Secondary: universal/cross-role defensive utility with real sample
        } else if *is_util_for_arch {
            1 // Fallback: archetype-matched utility
        } else {
            0 // Last resort fallback: universal utility
        };
        let fallback_runs = db.item_win_points(hero_npc, &rec.item_id).1;
        util_cands.push((idx, tier, rec.pick_rate, fallback_runs));
    }
    util_cands.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.2.total_cmp(&a.2))
            .then_with(|| b.3.total_cmp(&a.3))
            .then_with(|| all_recs[a.0].0.item_id.cmp(&all_recs[b.0].0.item_id))
    });

    let target_util_max = 4usize;
    let target_util_min = 3usize;
    for &(idx, tier, _, _) in &util_cands {
        let cur = selected_util_ids.len();
        if cur >= target_util_max {
            break;
        }
        if tier >= 3 || cur < target_util_min {
            selected_util_ids.insert(all_recs[idx].0.item_id.clone());
        }
    }

    // ---- 3. Partition into Core / Utility / Other and sort strictly by each column's single metric ----
    let mut core = Vec::new();
    let mut utility = Vec::new();
    let mut other = Vec::new();

    for (mut rec, _, _, _) in all_recs {
        if selected_core_ids.contains(&rec.item_id) {
            rec.bucket = ItemBucket::Core;
            core.push(rec);
        } else if selected_util_ids.contains(&rec.item_id) {
            rec.bucket = ItemBucket::Utility;
            utility.push(rec);
        } else {
            rec.bucket = ItemBucket::Other;
            other.push(rec);
        }
    }

    // Silent Diff-5 per-archetype timing tie-breaker (never shown as round text in UI, never hard-blocks items).
    let timing_tie = |item_id: &str| -> f32 {
        db.arch_item_timing(hero_npc, arch_id, item_id)
            .map(|t| t.early_wr.max(t.mid_wr).max(t.late_wr) - (t.p50_round as f32 * 0.05))
            .unwrap_or(0.0)
    };

    // Left column (`核心装`) & `其他`: strictly sorted by (starred DESC, win_points DESC, silent timing DESC, item_id ASC)
    let cmp_by_wp = |a: &RecommendedItem, b: &RecommendedItem| {
        b.starred
            .cmp(&a.starred)
            .then_with(|| b.win_points.total_cmp(&a.win_points))
            .then_with(|| timing_tie(&b.item_id).total_cmp(&timing_tie(&a.item_id)))
            .then_with(|| a.item_id.cmp(&b.item_id))
    };
    // Right column (`功能装`): strictly sorted by (starred DESC, pick_rate DESC, win_points DESC, silent timing DESC, item_id ASC)
    let cmp_by_pick = |a: &RecommendedItem, b: &RecommendedItem| {
        b.starred
            .cmp(&a.starred)
            .then_with(|| b.pick_rate.total_cmp(&a.pick_rate))
            .then_with(|| b.win_points.total_cmp(&a.win_points))
            .then_with(|| timing_tie(&b.item_id).total_cmp(&timing_tie(&a.item_id)))
            .then_with(|| a.item_id.cmp(&b.item_id))
    };

    core.sort_by(cmp_by_wp);
    utility.sort_by(cmp_by_pick);
    other.sort_by(cmp_by_wp);

    let bag_set: HashSet<&str> = bag.iter().map(|s| s.as_str()).collect();

    // ---- 4. Build Diff-5 complete 6-slot kits ----
    let kits: Vec<RecommendedKit> = db
        .arch_kits(hero_npc, arch_id)
        .iter()
        .map(|k| {
            let kit_tiers = db.compute_kit_tiers(hero_npc, arch_id, &k.items);
            let mut slots = Vec::with_capacity(6);
            let mut starred_count = 0usize;
            for item_id in &k.items {
                let it = db.item(item_id);
                let starred = starred_ids.contains(item_id);
                if starred {
                    starred_count += 1;
                }
                let owned = bag_set.contains(item_id.as_str());
                let forced = forced_variants.get(item_id).copied();
                let Some(craft) = resolve_craft_tree(db, item_id, bag, forced) else {
                    continue;
                };
                let has_owned_parts = has_any_owned_component(db, item_id, bag);
                slots.push(RecommendedKitSlot {
                    item_id: item_id.clone(),
                    icon_id: it.map(|x| x.icon_id).unwrap_or(0),
                    zh: it.map(|x| x.zh.clone()).unwrap_or_else(|| item_id.clone()),
                    en: it.map(|x| x.en.clone()).unwrap_or_else(|| item_id.clone()),
                    category: it.map(|x| x.category).unwrap_or(ItemCategory::Normal),
                    tier: kit_tiers.get(item_id).copied().unwrap_or(KitTier::T2),
                    cost: it.map(|x| x.cost).unwrap_or(0),
                    starred,
                    owned,
                    has_owned_parts,
                    craft,
                });
            }
            let flex_items = k
                .flex_items
                .iter()
                .filter_map(|fid| {
                    let it = db.item(fid)?;
                    Some(RecommendedFlexItem {
                        item_id: it.id.clone(),
                        icon_id: it.icon_id,
                        zh: it.zh.clone(),
                        en: it.en.clone(),
                        starred: starred_ids.contains(&it.id),
                        owned: bag_set.contains(it.id.as_str()),
                    })
                })
                .collect();
            RecommendedKit {
                kit: k.clone(),
                slots,
                flex_items,
                starred_count,
                all_starred: starred_count == 6,
            }
        })
        .collect();

    // ---- 5. Build Diff-5 shop-buyable transition items (default unstarred) ----
    // Exclude any item that is already a target or recursive intermediate/base component
    // of the currently starred build (or top 6-slot kit if nothing is starred yet),
    // so crafting ingredients of the active 6-slot kit never duplicate in `过渡装`.
    let raw_transitions = db.arch_transitions(hero_npc, arch_id);
    let transition_id_set: HashSet<&str> = raw_transitions
        .iter()
        .map(|t| t.item_id.as_str())
        .collect();
    let mut active_kit_tree: HashSet<String> = HashSet::new();
    fn collect_recipe_tree_ids(db: &MidwayDb, item_id: &str, out: &mut HashSet<String>) {
        if !out.insert(item_id.to_string()) {
            return;
        }
        if let Some(it) = db.item(item_id) {
            for recipe in &it.recipes {
                for ing in recipe {
                    collect_recipe_tree_ids(db, ing, out);
                }
            }
        }
    }
    let non_trans_stars: Vec<&str> = starred_ids
        .iter()
        .map(|s| s.as_str())
        .filter(|id| !transition_id_set.contains(id))
        .collect();
    if !non_trans_stars.is_empty() {
        for id in non_trans_stars {
            collect_recipe_tree_ids(db, id, &mut active_kit_tree);
        }
    } else if let Some(top_kit) = kits.first() {
        for slot in &top_kit.slots {
            collect_recipe_tree_ids(db, &slot.item_id, &mut active_kit_tree);
        }
    }

    let transitions: Vec<RecommendedTransitionItem> = raw_transitions
        .iter()
        .filter_map(|t| {
            if active_kit_tree.contains(&t.item_id) {
                return None;
            }
            let it = db.item(&t.item_id)?;
            if it.category == ItemCategory::Special || it.icon_id == 0 {
                return None;
            }
            let forced = forced_variants.get(&it.id).copied();
            let craft = resolve_craft_tree(db, &it.id, bag, forced)?;
            Some(RecommendedTransitionItem {
                transition: t.clone(),
                icon_id: it.icon_id,
                zh: it.zh.clone(),
                en: it.en.clone(),
                blurb_zh: it.blurb_zh.clone(),
                category: it.category,
                cost: it.cost,
                starred: starred_ids.contains(&it.id),
                owned: bag_set.contains(it.id.as_str()),
                has_owned_parts: has_any_owned_component(db, &it.id, bag),
                craft,
            })
        })
        .collect();

    let core_skill_profile = db.classify_arch_skills(hero_npc, arch_id);

    RecommendationBoard {
        hero_npc: hero_npc.to_string(),
        archetype: arch,
        archetype_id: arch_id.to_string(),
        kits,
        transitions,
        core,
        utility,
        other,
        early_fillers: Vec::new(),
        core_skill_profile,
    }
}

/// Recommend Top 5 heroes during Hero Selection using real win-rate & team role balance.
/// Zero boilerplate filler ("高难综合胜率稳健" is banned).
pub fn recommend_hero_picks(
    db: &MidwayDb,
    picked_allies: &[String],
    available_pool: &[String],
) -> Vec<HeroPickRec> {
    recommend_hero_picks_with_ids(db, picked_allies, available_pool, |_| 0)
}

/// Recommend Top 5 heroes with Valve `hero_id` lookup for real 16:9 portrait rendering.
pub fn recommend_hero_picks_with_ids<F>(
    db: &MidwayDb,
    picked_allies: &[String],
    available_pool: &[String],
    hero_id_of: F,
) -> Vec<HeroPickRec>
where
    F: Fn(&str) -> u16,
{
    let mut has_front = false;
    let mut has_rphys = false;
    let mut has_magic = false;
    let mut has_heal = false;
    for a in picked_allies {
        if let Some(h) = db.hero(a) {
            match h.role.as_str() {
                "front" => has_front = true,
                "rphys" => has_rphys = true,
                "magic" => has_magic = true,
                "heal" => has_heal = true,
                _ => {}
            }
        }
    }

    let pool_filter: HashSet<&str> = available_pool.iter().map(|s| s.as_str()).collect();
    let mut out = Vec::new();

    for h in &db.raw.heroes {
        if picked_allies.iter().any(|a| a == &h.npc) {
            continue;
        }
        if !pool_filter.is_empty() && !pool_filter.contains(h.npc.as_str()) {
            continue;
        }
        let syn: f32 = picked_allies
            .iter()
            .map(|a| db.team_pair_synergy(&h.npc, a))
            .sum();

        let (gap_bonus, gap_reason) = if !picked_allies.is_empty() {
            match h.role.as_str() {
                "front" if !has_front => (1.8, tr(Language::ZhCn, UiKey::MidwayHeroPickGapFront)),
                "rphys" if !has_rphys => (1.5, tr(Language::ZhCn, UiKey::MidwayHeroPickGapRphys)),
                "magic" if !has_magic => (1.3, tr(Language::ZhCn, UiKey::MidwayHeroPickGapMagic)),
                "heal" if !has_heal => (1.4, tr(Language::ZhCn, UiKey::MidwayHeroPickGapHeal)),
                _ => (0.0, ""),
            }
        } else {
            (0.0, "")
        };

        let win_delta = h.team_base + syn;
        let score = win_delta + gap_bonus;
        let primary_archetype = h.archetypes.first().copied().unwrap_or(Archetype::Physical);
        let reason_zh = if !gap_reason.is_empty() && syn > 0.4 {
            format!(
                "{gap_reason} · {}",
                tr(Language::ZhCn, UiKey::MidwayHeroPickStrongSynergy)
            )
        } else if !gap_reason.is_empty() {
            gap_reason.to_string()
        } else if syn > 0.4 {
            tr(Language::ZhCn, UiKey::MidwayHeroPickWithAllySynergy).to_string()
        } else {
            match h.role.as_str() {
                "front" => tr(Language::ZhCn, UiKey::MidwayHeroPickRoleFront).to_string(),
                "heal" => tr(Language::ZhCn, UiKey::MidwayHeroPickRoleHeal).to_string(),
                "magic" => tr(Language::ZhCn, UiKey::MidwayHeroPickRoleMagic).to_string(),
                _ => tr(Language::ZhCn, UiKey::MidwayHeroPickRoleRphys).to_string(),
            }
        };

        out.push(HeroPickRec {
            hero_npc: h.npc.clone(),
            hero_id: hero_id_of(&h.npc),
            zh: h.zh.clone(),
            primary_archetype,
            win_delta,
            score,
            reason_zh,
        });
    }

    out.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.hero_npc.cmp(&b.hero_npc)));
    out.truncate(5);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    fn real_db() -> MidwayDb {
        const DATA_BYTES: &[u8] = include_bytes!("../../../assets/midway_data.json");
        MidwayDb::from_json(DATA_BYTES).expect("baked midway_data.json must parse")
    }

    #[test]
    fn v028_dual_column_invariants_across_all_31_heroes_and_all_archetypes() {
        let db = real_db();
        assert_eq!(db.raw.heroes.len(), 31);

        let empty_stars = HashSet::new();
        let empty_auras = HashSet::new();
        let empty_variants = HashMap::new();

        for hero in &db.raw.heroes {
            assert!(
                !hero.build_archetypes.is_empty(),
                "hero {} must have at least 1 data-mined archetype",
                hero.npc
            );
            for arch in &hero.build_archetypes {
                let board = build_recommendation_board_for_archetype(
                    &db,
                    &hero.npc,
                    arch.role_archetype,
                    &arch.id,
                    &[],
                    &empty_stars,
                    &empty_auras,
                    &empty_variants,
                );

                // Left column: 4..=8 core items, NO +2.0% hard gate, strictly descending by win_points
                assert!(
                    (4..=8).contains(&board.core.len()),
                    "hero {} ({}) expected 4..=8 core items, got {}",
                    hero.npc,
                    arch.name_zh,
                    board.core.len()
                );
                for w in board.core.windows(2) {
                    assert!(
                        w[0].win_points >= w[1].win_points,
                        "hero {} ({}) core not sorted by win_points: {} ({}) before {} ({})",
                        hero.npc,
                        arch.name_zh,
                        w[0].item_id,
                        w[0].win_points,
                        w[1].item_id,
                        w[1].win_points
                    );
                }

                // Right column: strictly 3..=4 utility items (0 empty!), sorted descending by pick_rate
                assert!(
                    (3..=4).contains(&board.utility.len()),
                    "hero {} ({}) expected 3..=4 utility items, got {}",
                    hero.npc,
                    arch.name_zh,
                    board.utility.len()
                );
                for w in board.utility.windows(2) {
                    assert!(
                        w[0].pick_rate >= w[1].pick_rate,
                        "hero {} ({}) utility not sorted by pick_rate: {} ({}) before {} ({})",
                        hero.npc,
                        arch.name_zh,
                        w[0].item_id,
                        w[0].pick_rate,
                        w[1].item_id,
                        w[1].pick_rate
                    );
                }

                // Zero raw components, zero special items, zero cheap boots in Core
                for item in board.core.iter().chain(board.utility.iter()) {
                    let raw = db.item(&item.item_id).expect("item exists");
                    assert!(raw.is_recommendable());
                    assert!(item.in_native_pool);
                    if item.bucket == ItemBucket::Core {
                        assert!(
                            !(raw.is_boots && raw.cost < 3000),
                            "cheap boots {} leaked into Core for {}",
                            item.item_id,
                            hero.npc
                        );
                    }
                }

                // `other` strictly descending by win_points and every item matches >= 1 tab
                for w in board.other.windows(2) {
                    assert!(w[0].win_points >= w[1].win_points);
                }
                for rec in &board.other {
                    let it = db.item(&rec.item_id).expect("item exists");
                    assert!(it.is_recommendable());
                    assert!(OtherCategory::ALL
                        .iter()
                        .any(|&cat| item_matches_other_category(&db, it, cat)));
                }
            }
        }
    }

    #[test]
    fn owning_boots_never_leaks_cheap_boots_into_core() {
        let db = real_db();
        let bag = vec!["item_boots".to_string(), "item_ogre_axe".to_string()];
        for hero in &db.raw.heroes {
            for &arch in &hero.archetypes {
                let board = build_recommendation_board(
                    &db,
                    &hero.npc,
                    arch,
                    &bag,
                    &HashSet::new(),
                    &HashSet::new(),
                    &HashMap::new(),
                );
                for rec in &board.core {
                    let raw = db.item(&rec.item_id).unwrap();
                    assert!(
                        !(raw.is_boots && raw.cost < 3000),
                        "owning item_boots/ogre_axe leaked cheap boots {} for {} {:?}",
                        rec.item_id,
                        hero.npc,
                        arch
                    );
                }
            }
        }
    }

    #[test]
    fn spec_section_5_mandatory_locked_item_placements_and_zero_raw_components() {
        let db = real_db();
        use Archetype::*;

        let check = |id: &str, exp_core: &[Archetype], exp_util: &[Archetype]| {
            let it = db.item(id).unwrap_or_else(|| panic!("missing item {id}"));
            let mut c = it.core_archetypes.clone();
            let mut ec = exp_core.to_vec();
            c.sort();
            ec.sort();
            let mut u = it.utility_archetypes.clone();
            let mut eu = exp_util.to_vec();
            u.sort();
            eu.sort();
            assert_eq!(c, ec, "item {id} ({}) core_archetypes mismatch", it.zh);
            assert_eq!(u, eu, "item {id} ({}) utility_archetypes mismatch", it.zh);
        };

        check("item_watchers_gaze", &[Physical, Frontline], &[]);
        check("item_desolator", &[Physical], &[Frontline]);
        check("item_dc_telescope", &[Magic, Support], &[]);
        check("item_dc_trickster_cloak", &[Frontline, Support], &[]);
        for id in [
            "item_vladmir",
            "item_ristuls_devotion",
            "item_solar_crest",
            "item_crimson_guard",
            "item_pipe",
            "item_guardian_greaves",
            "item_dc_boots_of_bearing",
            "item_mekansm",
            "item_ancient_janggo",
            "item_pavise",
            "item_dc_arcanists_armor",
        ] {
            check(id, &[Frontline, Support], &[]);
        }
        check("item_glimmer_cape", &[Support], &[Frontline, Magic]);
        check("item_wand_of_the_brine", &[Support, Frontline], &[Magic]);
        check("item_manta", &[Physical], &[Frontline]);
        check("item_orchid", &[Physical, Magic], &[]);
        check("item_gungir", &[Physical, Magic], &[Support]);
        check("item_dc_princes_knife", &[Physical], &[Magic, Support]);
        check("item_crellas_crozier", &[Magic, Support], &[]);
        check("item_refresher", &[Magic, Frontline, Support], &[Physical]);
        check("item_ultimate_scepter", &[Physical, Magic, Frontline, Support], &[]);
        check("item_aghanims_shard", &[Physical, Magic, Frontline, Support], &[]);
        check("item_satanic", &[], &[Physical, Frontline]);
        check("item_vampire_fangs", &[], &[Physical, Magic]);
        for id in [
            "item_black_king_bar",
            "item_wind_waker",
            "item_dc_force_boots",
            "item_blink",
        ] {
            check(id, &[], &[Physical, Magic, Frontline, Support]);
        }
        check("item_swift_blink", &[], &[Physical]);
        check("item_arcane_blink", &[], &[Magic, Support, Frontline]);
        check("item_overwhelming_blink", &[], &[Frontline]);
        check("item_force_staff", &[], &[Magic, Support, Frontline]);
        check("item_cyclone", &[], &[Magic, Support, Frontline]);
        check("item_hurricane_pike", &[], &[Physical, Magic, Support]);
        check("item_ghost", &[], &[Magic, Support]);
        check("item_rod_of_atos", &[], &[Magic, Support, Physical]);
        check("item_mage_slayer", &[], &[Physical, Frontline]);
        check("item_dc_minotaur_horn", &[Frontline], &[Physical]);
        check("item_caduceus", &[Magic], &[Support]);

        // Zero raw base components in recommendable pool
        for raw_id in [
            "item_ogre_axe",
            "item_staff_of_wizardry",
            "item_boots",
            "item_mithril_hammer",
            "item_demon_edge",
            "item_relic",
        ] {
            if let Some(it) = db.item(raw_id) {
                assert!(!it.is_recommendable(), "raw component {raw_id} must NOT be recommendable");
            }
        }

        // Physical Hoodwink must NEVER see dc_telescope in Core or Utility
        let hw = build_recommendation_board(
            &db,
            "npc_dota_hero_hoodwink",
            Physical,
            &[],
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
        );
        assert!(
            !hw.core.iter().chain(hw.utility.iter()).any(|r| r.item_id == "item_dc_telescope"),
            "dc_telescope MUST NEVER pollute Physical Hoodwink"
        );
    }

    #[test]
    fn other_pool_untruncated_and_contains_below_threshold_and_off_archetype() {
        let db = real_db();
        let board = build_recommendation_board(
            &db,
            "npc_dota_hero_sniper",
            Archetype::Physical,
            &[],
            &HashSet::new(),
            &HashSet::new(),
            &HashMap::new(),
        );

        assert!(
            board.other.len() > 40,
            "expected untruncated `other` pool (>40 items), got {}",
            board.other.len()
        );
        assert!(board.early_fillers.is_empty());

        assert_eq!(rounded_win_points_tenths(1.993), 20);
        assert_eq!(format_win_points(1.993), "+2.0%");
        assert_eq!(format_win_points(-0.04), "0.0%");
        assert_eq!(format_win_points(-1.26), "-1.3%");

        assert_eq!(crate::core::midway::search_midway_heroes(&db, "").len(), 31);
        assert!(crate::core::midway::search_midway_heroes(&db, "贝克斯")
            .iter()
            .any(|h| h.npc == "npc_dota_hero_bex"));

        for cat in OtherCategory::ALL {
            let filtered: Vec<&RecommendedItem> = board
                .other
                .iter()
                .filter(|r| {
                    db.item(&r.item_id)
                        .is_some_and(|it| item_matches_other_category(&db, it, cat))
                })
                .collect();
            assert!(!filtered.is_empty(), "OtherCategory::{cat:?} must be non-empty");
            for w in filtered.windows(2) {
                assert!(w[0].win_points >= w[1].win_points);
            }
        }
    }

    #[test]
    fn diff5_data_pruning_kits_and_transitions_invariants() {
        let db = real_db();
        assert_eq!(db.raw.heroes.len(), 31);
        assert_eq!(db.raw.neutral_archetypes.len(), 5);

        let mut total_kits = 0usize;
        for h in &db.raw.heroes {
            // Hard invariant: all 31 heroes retain >= 1 archetype
            assert!(
                !h.build_archetypes.is_empty(),
                "Hero {} has 0 surviving archetypes",
                h.npc
            );
            // Sorted by Diff-5 win_rate descending
            for w in h.build_archetypes.windows(2) {
                assert!(
                    w[0].win_rate >= w[1].win_rate,
                    "Hero {} archetypes not sorted by WR desc: {} ({}) < {} ({})",
                    h.npc,
                    w[0].id,
                    w[0].win_rate,
                    w[1].id,
                    w[1].win_rate
                );
            }
            for (idx, a) in h.build_archetypes.iter().enumerate() {
                // Any non-top archetype must satisfy Diff 5..=8 weighted pruning rule
                if idx > 0 {
                    assert!(
                        a.win_rate >= 20.0,
                        "Weak non-top archetype {} ({:.1}%) should be hidden",
                        a.id,
                        a.win_rate
                    );
                }
                // Surviving kits: >= 1, <= 8, sorted by WR desc, trap-filtered (unless sole fallback)
                assert!(
                    !a.kits.is_empty() && a.kits.len() <= 8,
                    "Archetype {} kit count out of range: {}",
                    a.id,
                    a.kits.len()
                );
                total_kits += a.kits.len();
                for w in a.kits.windows(2) {
                    assert!(w[0].win_rate >= w[1].win_rate);
                }
                if a.kits.len() > 1 {
                    for k in &a.kits {
                        assert!(
                            k.win_rate >= a.full6_mean_wr - 2.05,
                            "Trap kit survived in {}: {:.1}% < {:.1}% - 2.0%",
                            a.id,
                            k.win_rate,
                            a.full6_mean_wr
                        );
                    }
                }
                for k in &a.kits {
                    for item_id in &k.items {
                        assert!(
                            db.item(item_id).is_some(),
                            "Kit item {item_id} missing from items table"
                        );
                    }
                    for fid in &k.flex_items {
                        let it = db.item(fid).expect("flex item must exist in items table");
                        assert_ne!(it.category, ItemCategory::Special);
                    }
                }
                // Transitions: valid shop equipment only, NO fragile_egg, delta > 0, sample >= 30
                assert!(a.transitions.len() <= 6);
                for t in &a.transitions {
                    assert_ne!(t.item_id, "item_dark_carnival_fragile_egg");
                    let it = db
                        .item(&t.item_id)
                        .expect("transition item must exist in items table");
                    assert_ne!(it.category, ItemCategory::Special);
                    assert!(it.icon_id > 0);
                    assert!(t.delta_pct > 0.0);
                    assert!(t.sample_n >= 30);
                }
            }
        }
        assert!(total_kits >= 200, "Expected rich Diff-5 kit catalog, got {total_kits}");
    }

    #[test]
    fn diff5_whole_kit_star_single_star_and_transition_isolation() {
        use crate::core::midway::shop::{board_has_no_stars, derive_active_targets};
        use crate::core::midway::MidwaySession;
        use std::collections::BTreeMap;

        let db = real_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);
        sess.select_hero(&db, "npc_dota_hero_arc_warden");

        // 0 stars initially -> empty targets, transition items do NOT light up
        assert!(board_has_no_stars(&sess.board));
        let t0 = derive_active_targets(&sess.board, &db, 0);
        assert!(t0.finished.is_empty());
        assert!(t0.missing_parts.is_empty());
        assert!(sess.board.kits.len() >= 2, "arc_warden should have >= 2 kits");

        // Manually star a transition item if present
        let maybe_trans = sess
            .board
            .transitions
            .first()
            .map(|t| t.transition.item_id.clone());
        if let Some(ref tid) = maybe_trans {
            sess.toggle_star(&db, tid);
            assert!(sess.current_stars().contains(tid));
            let t_tr = derive_active_targets(&sess.board, &db, 0);
            assert!(t_tr.finished.contains_key(tid));
        }

        // One-click whole-kit Star on kit #0 -> stars all 6, preserves starred transition item
        let kit0 = sess.board.kits[0].kit.items.clone();
        sess.toggle_kit_star(&db, &kit0);
        assert!(sess.board.kits[0].all_starred);
        for id in &kit0 {
            assert!(sess.current_stars().contains(id));
        }
        if let Some(ref tid) = maybe_trans {
            assert!(
                sess.current_stars().contains(tid),
                "whole-kit star must preserve manually starred transition item"
            );
        }

        // Switch to kit #1 -> replaces kit #0 non-transition items, keeps transition item
        let kit1 = sess.board.kits[1].kit.items.clone();
        sess.toggle_kit_star(&db, &kit1);
        assert!(sess.board.kits[1].all_starred);
        for id in &kit1 {
            assert!(sess.current_stars().contains(id));
        }
        for id in &kit0 {
            if !kit1.contains(id) && maybe_trans.as_deref() != Some(id.as_str()) {
                assert!(
                    !sess.current_stars().contains(id),
                    "old kit item {id} should be replaced on kit switch"
                );
            }
        }
        if let Some(ref tid) = maybe_trans {
            assert!(sess.current_stars().contains(tid));
        }

        // Single-item toggle unstars 1 slot independently
        sess.toggle_star(&db, &kit1[0]);
        assert!(!sess.board.kits[1].all_starred);
        assert_eq!(sess.board.kits[1].starred_count, 5);

        // Clicking whole-kit Star again completes all 6; clicking again unstars all 6
        sess.toggle_kit_star(&db, &kit1);
        assert!(sess.board.kits[1].all_starred);
        sess.toggle_kit_star(&db, &kit1);
        assert_eq!(sess.board.kits[1].starred_count, 0);
    }
}
