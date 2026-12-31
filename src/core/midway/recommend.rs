use crate::core::i18n::{
    affix_name_by_id, item_name, skill_target_display_name, souvenir_name, tr, Language, UiKey,
};
use crate::core::midway::augment::{effective_skill_profile, is_augment_starred};
use crate::core::midway::data::{
    ArchKit, ArchSkillProfile, Archetype, ItemCategory, KitTier, MidwayAffix, MidwayDb, MidwayItem,
    SkillAffinity, CORE_STEPPING_STONES,
};
use crate::core::midway::mom_engine::embedded_mom_data_zh;
use crate::core::midway::recipe::{has_any_owned_component, resolve_craft_tree, CraftTree};
use crate::core::midway::{
    compute_augment_causal_score, compute_item_causal_score, compute_souvenir_causal_score,
    has_early_ult_souvenir, hero_qwer_slots, MidwaySession,
};
use std::collections::{BTreeMap, HashSet};

/// Format signed equal-wealth causal win lift in percentage points (`+7.4%`, `-1.2%`, `0.0%`).
pub fn format_win_lift(lift: f32) -> String {
    if !lift.is_finite() {
        return "--".to_string();
    }
    let r = (lift * 10.0).round() / 10.0;
    if r.abs() < 0.05 {
        "0.0%".to_string()
    } else if r > 0.0 {
        format!("+{r:.1}%")
    } else {
        format!("{r:.1}%")
    }
}

/// Format cleared-run item share (`0.1..=100.0` -> `"XX.X%"`, `clear_count > 0 && pct < 0.1` -> `"<0.1%"`,
/// `clear_count == 0` -> `"--"`). Strictly zero `+/-` signs and zero `"0.0%"`.
pub fn format_clear_share(share: Option<f32>, clear_count: u32) -> String {
    if clear_count == 0 {
        return "--".to_string();
    }
    match share {
        Some(pct) if pct.is_finite() && pct >= 0.1 => format!("{pct:.1}%"),
        Some(pct) if pct.is_finite() && pct >= 0.0 => "<0.1%".to_string(),
        _ => "--".to_string(),
    }
}

/// Format compact integer cleared-run share for 44px kit left columns, archetype capsules,
/// and augment/souvenir chips (`52%`, `<1%`, or `--` when `clear_count == 0`). Zero `+/-` signs.
pub fn format_kit_clear_share(share: f32, clear_count: u32) -> String {
    if clear_count == 0 || !share.is_finite() {
        return "--".to_string();
    }
    if share < 1.0 {
        "<1%".to_string()
    } else {
        format!("{:.0}%", share.clamp(1.0, 100.0))
    }
}

/// Format integer share (`0..=100`) without `+/-` sign (`71%`, `<1%` for `(0, 1)`).
pub fn format_share_int(share: f32) -> String {
    if !share.is_finite() || share <= 0.0 {
        return "--".to_string();
    }
    if share < 1.0 {
        "<1%".to_string()
    } else {
        format!("{:.0}%", share.clamp(1.0, 100.0))
    }
}

/// Compact international ASCII sample-size formatter (`n=320`, `n=2.8k`, `n=12k`, max 6 chars)
/// so the 42px kit-row left column never overflows across all 10 UI languages.
pub fn format_compact_sample_n(n: u32) -> String {
    if n < 1000 {
        format!("n={n}")
    } else if n < 10_000 {
        let tenths_k = ((n as f32) / 100.0).round() as u32;
        if tenths_k >= 100 {
            format!("n={}k", tenths_k / 10)
        } else {
            format!("n={:.1}k", (tenths_k as f32) / 10.0)
        }
    } else {
        format!("n={}k", ((n as f32) / 1000.0).round() as u32)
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
    /// `Some(clear_share_pct)` in `[0.0, 100.0]` when backed by cleared samples (`clear_count > 0`),
    /// `None` when unrecorded (sinks to bottom as `--`).
    pub clear_share: Option<f32>,
    /// Cleared-run share as `0.0..=1.0` inside this archetype.
    pub pick_rate: f32,
    /// Cleared-run sample count `C(h,A,it)` inside this archetype.
    pub clear_count: u32,
    /// Equal-wealth causal single-item score `(0.5*EB_WM + 0.5*100*miss_drop) * ArchSupport`.
    pub causal_score: f32,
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

impl RecommendedKitSlot {
    /// Whether this kit item slot should render with the gold starred/focused highlight.
    ///
    /// Offline unstarred slots (including `KitTier::T0` boots in slot #1) MUST NOT masquerade
    /// as starred gold, and starring a full kit (`all_starred`) MUST highlight every starred
    /// slot uniformly across kit `#1` as well as `#2..#8`.
    #[inline]
    pub fn is_gold_highlighted(&self, is_focused: bool) -> bool {
        is_focused || (!self.owned && self.starred)
    }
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
    /// Primary Core items (`in_native_pool && win_points >= +2.0% && arch ∈ core_archetypes`, or starred).
    pub core: Vec<RecommendedItem>,
    /// Primary Utility items (`in_native_pool && win_points >= +2.0% && arch ∈ utility_archetypes`, or starred).
    pub utility: Vec<RecommendedItem>,
    /// ALL remaining finished candidate items (out-of-archetype, out-of-native-pool, or `< +2.0%`),
    /// untruncated and strictly sorted descending by `win_points`.
    pub other: Vec<RecommendedItem>,
    /// Clustered skill affinity profile (`CoreSkill` / `SupportSkill` / `OffBuildSkill`) for this archetype.
    pub core_skill_profile: ArchSkillProfile,
}

impl RecommendationBoard {
    /// Full deduplicated pool of all legal Midway items across `core`, `utility`, and `other`,
    /// ordered by real cleared-run share DESC (`--` zero-sample entries at tail).
    pub fn all_optional_items(&self) -> Vec<&RecommendedItem> {
        let mut seen = HashSet::new();
        let mut all: Vec<&RecommendedItem> = Vec::with_capacity(
            self.core.len() + self.utility.len() + self.other.len(),
        );
        for item in self
            .core
            .iter()
            .chain(self.utility.iter())
            .chain(self.other.iter())
        {
            if seen.insert(item.item_id.as_str()) {
                all.push(item);
            }
        }
        all.sort_by(|a, b| {
            let a_has = a.clear_count > 0;
            let b_has = b.clear_count > 0;
            b_has
                .cmp(&a_has)
                .then_with(|| b.causal_score.total_cmp(&a.causal_score))
                .then_with(|| {
                    b.clear_share
                        .unwrap_or(-1.0)
                        .total_cmp(&a.clear_share.unwrap_or(-1.0))
                })
                .then_with(|| b.clear_count.cmp(&a.clear_count))
                .then_with(|| b.cost.cmp(&a.cost))
                .then_with(|| a.item_id.cmp(&b.item_id))
        });
        all
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HeroPickRec {
    pub hero_npc: String,
    pub hero_id: u16,
    pub zh: String,
    pub primary_archetype: Archetype,
    /// Hero's cleared-run share `S(h) = round1(100 * C(h) / P_clear)`.
    pub clear_share: f32,
    /// Hero's cleared-run count `C(h)`.
    pub clear_count: u32,
    /// Difficulty-stratified Mantel-Haenszel EB winrate residual (pp).
    pub mh_win_delta: f32,
    /// Total D5+ runs (win + loss) backing `mh_win_delta`.
    pub total_runs: u32,
    /// Total decision score (pp): `mh_win_delta + sum pair_delta + role_gap`.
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

    let mut all_recs: Vec<(RecommendedItem, bool, bool, bool)> = Vec::new();

    for it in &db.raw.items {
        if !it.is_recommendable() {
            continue;
        }
        let starred = starred_ids.contains(&it.id);
        let has_owned_parts = has_any_owned_component(db, &it.id, bag);
        let (clear_share, pick_rate, clear_count, miss_drop, miss_eff_n) = if has_conditioned {
            let arch_stat = if is_neutral {
                db.neutral_archetype(arch_id)
                    .and_then(|n| n.item_stats.get(&it.id))
            } else {
                db.build_archetype(hero_npc, arch_id)
                    .and_then(|a| a.item_stats.get(&it.id))
            };
            if let Some(st) = arch_stat.filter(|st| st.sample_n > 0 && st.pick_rate.is_finite()) {
                let pr = st.pick_rate.clamp(0.0, 1.0);
                (
                    Some(((pr * 100.0) * 10.0).round() / 10.0),
                    pr,
                    st.sample_n,
                    st.miss_drop,
                    st.miss_eff_n,
                )
            } else {
                (None, 0.0, 0, 0.0, 0)
            }
        } else if let Some((share_pct, cnt)) = db.hero_item_clear_share(hero_npc, &it.id) {
            (Some(share_pct), (share_pct / 100.0).clamp(0.0, 1.0), cnt, 0.0, 0)
        } else {
            (None, 0.0, 0, 0.0, 0)
        };
        let causal_score = compute_item_causal_score(
            hero_npc,
            &it.id,
            pick_rate,
            clear_count,
            miss_drop,
            miss_eff_n,
        );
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
            clear_share,
            pick_rate,
            clear_count,
            causal_score,
            in_native_pool,
            starred,
            has_owned_parts,
            teammate_aura_note: aura_note,
            craft,
        };
        all_recs.push((rec, is_core_for_arch, is_utility_for_arch, is_any_utility));
    }

    // ---- 1. Select Left Column (`核心装`): 4..=8 native-pool cleared-run core items ----
    let mut selected_core_ids: HashSet<String> = HashSet::new();
    let mut selected_util_ids: HashSet<String> = HashSet::new();

    for (rec, is_core_for_arch, is_util_for_arch, is_any_util) in &all_recs {
        if rec.starred {
            if *is_util_for_arch || (!*is_core_for_arch && *is_any_util) {
                selected_util_ids.insert(rec.item_id.clone());
            } else {
                selected_core_ids.insert(rec.item_id.clone());
            }
        }
    }

    let mut core_cands: Vec<(usize, f32, f32, u32, bool)> = Vec::new();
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
        let strong = rec.clear_count >= 5 && rec.pick_rate >= 0.05;
        let relevance = rec.causal_score + if *is_core_for_arch { 1.5 } else { 0.0 };
        core_cands.push((idx, rec.pick_rate, relevance, rec.clear_count, strong));
    }
    core_cands.sort_by(|a, b| {
        b.4.cmp(&a.4)
            .then_with(|| b.2.total_cmp(&a.2))
            .then_with(|| b.1.total_cmp(&a.1))
            .then_with(|| b.3.cmp(&a.3))
            .then_with(|| all_recs[a.0].0.item_id.cmp(&all_recs[b.0].0.item_id))
    });

    let target_core_max = 8usize;
    let target_core_min = 4usize;
    for &(idx, _, _, _, strong) in &core_cands {
        let cur = selected_core_ids.len();
        if cur >= target_core_max {
            break;
        }
        if strong || cur < target_core_min {
            selected_core_ids.insert(all_recs[idx].0.item_id.clone());
        }
    }

    // ---- 2. Select Right Column (`功能装`): 3..=4 high-diff cleared-run staples ----
    let mut util_cands: Vec<(usize, u8, f32, u32, u32)> = Vec::new();
    for (idx, (rec, _, is_util_for_arch, is_any_util)) in all_recs.iter().enumerate() {
        if rec.starred || !rec.in_native_pool || selected_core_ids.contains(&rec.item_id) {
            continue;
        }
        if !*is_util_for_arch && !*is_any_util {
            continue;
        }
        let tier: u8 = if *is_util_for_arch && rec.clear_count >= 1 && rec.pick_rate >= 0.005 {
            3
        } else if *is_any_util && rec.clear_count >= 1 && rec.pick_rate >= 0.01 {
            2
        } else if *is_util_for_arch {
            1
        } else {
            0
        };
        let fallback_cnt = db
            .hero_item_clear_share(hero_npc, &rec.item_id)
            .map(|(_, c)| c)
            .unwrap_or(0);
        util_cands.push((idx, tier, rec.pick_rate, rec.clear_count, fallback_cnt));
    }
    util_cands.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.2.total_cmp(&a.2))
            .then_with(|| b.3.cmp(&a.3))
            .then_with(|| b.4.cmp(&a.4))
            .then_with(|| all_recs[a.0].0.item_id.cmp(&all_recs[b.0].0.item_id))
    });

    let target_util_max = 4usize;
    let target_util_min = 3usize;
    for &(idx, tier, _, _, _) in &util_cands {
        let cur = selected_util_ids.len();
        if cur >= target_util_max {
            break;
        }
        if tier >= 3 || cur < target_util_min {
            selected_util_ids.insert(all_recs[idx].0.item_id.clone());
        }
    }

    // ---- 3. Partition into Core / Utility / Other and sort strictly by cleared-run count ----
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

    // Silent Diff-5 per-archetype completion timing `p50_round` tie-breaker (ASC; 99 when absent).
    let p50_round_of = |item_id: &str| -> u8 {
        db.arch_item_timing(hero_npc, arch_id, item_id)
            .map(|t| t.p50_round)
            .unwrap_or(99)
    };

    // Equal-wealth causal single-item sort across Core / Utility / Other:
    // (starred DESC, clear_count > 0 DESC, causal_score DESC, pick_rate DESC, clear_count DESC, p50_round ASC, cost DESC, item_id ASC)
    let cmp_by_causal_score = |a: &RecommendedItem, b: &RecommendedItem| {
        b.starred
            .cmp(&a.starred)
            .then_with(|| (b.clear_count > 0).cmp(&(a.clear_count > 0)))
            .then_with(|| b.causal_score.total_cmp(&a.causal_score))
            .then_with(|| b.pick_rate.total_cmp(&a.pick_rate))
            .then_with(|| b.clear_count.cmp(&a.clear_count))
            .then_with(|| p50_round_of(&a.item_id).cmp(&p50_round_of(&b.item_id)))
            .then_with(|| b.cost.cmp(&a.cost))
            .then_with(|| a.item_id.cmp(&b.item_id))
    };

    core.sort_by(cmp_by_causal_score);
    utility.sort_by(cmp_by_causal_score);
    other.sort_by(cmp_by_causal_score);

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

    let core_skill_profile = db.classify_arch_skills(hero_npc, arch_id);

    RecommendationBoard {
        hero_npc: hero_npc.to_string(),
        archetype: arch,
        archetype_id: arch_id.to_string(),
        kits,
        core,
        utility,
        other,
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

    let p_clear = db.total_hero_clears() as f32;
    let pool_filter: HashSet<&str> = available_pool.iter().map(|s| s.as_str()).collect();
    let mom = embedded_mom_data_zh();
    let mut out = Vec::new();

    for h in &db.raw.heroes {
        if picked_allies.iter().any(|a| a == &h.npc) {
            continue;
        }
        if !pool_filter.is_empty() && !pool_filter.contains(h.npc.as_str()) {
            continue;
        }
        // Difficulty-stratified MH EB winrate residual (fallback to embedded win_model team points if unbaked)
        let mh_win_delta = if h.total_runs > 0 && h.mh_win_delta.is_finite() {
            h.mh_win_delta
        } else {
            mom.team_points(&h.npc, &[], 6)
                .map(|(own, _)| own as f32)
                .unwrap_or(0.0)
        };
        let total_runs = if h.total_runs > 0 {
            h.total_runs
        } else {
            h.clear_count
        };

        // Orthogonal teammate synergy residuals (sum of MH+win_model EB pair deltas)
        let pair_delta_sum: f32 = picked_allies
            .iter()
            .map(|a| {
                let baked = db.hero_pair_delta(&h.npc, a);
                if baked != 0.0 || h.total_runs > 0 {
                    baked
                } else {
                    mom.team_points(&h.npc, std::slice::from_ref(a), 6)
                        .and_then(|(_, v)| v.first().copied())
                        .unwrap_or(0.0) as f32
                }
            })
            .sum();

        // Linear team role-gap bonus (aligned with `mom::advise::picks` proven scale)
        let (gap_bonus, gap_reason) = if !picked_allies.is_empty() {
            match h.role.as_str() {
                "front" if !has_front => (2.2f32, tr(Language::ZhCn, UiKey::MidwayHeroPickGapFront)),
                "heal" if !has_heal => (1.8f32, tr(Language::ZhCn, UiKey::MidwayHeroPickGapHeal)),
                "rphys" if !has_rphys => (1.5f32, tr(Language::ZhCn, UiKey::MidwayHeroPickGapRphys)),
                "magic" if !has_magic => (1.2f32, tr(Language::ZhCn, UiKey::MidwayHeroPickGapMagic)),
                _ => (0.0f32, ""),
            }
        } else {
            (0.0f32, "")
        };

        let clear_count = h.clear_count;
        let clear_share = if h.clear_share > 0.0 && h.clear_share.is_finite() {
            h.clear_share
        } else {
            ((100.0 * (clear_count as f32) / p_clear) * 10.0).round() / 10.0
        };
        let raw_score = mh_win_delta + pair_delta_sum + gap_bonus;
        let score = if raw_score.is_finite() {
            (raw_score * 10.0).round() / 10.0
        } else {
            0.0
        };
        let primary_archetype = h.archetypes.first().copied().unwrap_or(Archetype::Physical);
        let strong_syn = !picked_allies.is_empty() && pair_delta_sum >= 0.8;
        let reason_zh = if !gap_reason.is_empty() && strong_syn {
            format!(
                "{gap_reason} · {}",
                tr(Language::ZhCn, UiKey::MidwayHeroPickStrongSynergy)
            )
        } else if !gap_reason.is_empty() {
            gap_reason.to_string()
        } else if strong_syn {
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
            clear_share,
            clear_count,
            mh_win_delta,
            total_runs,
            score,
            reason_zh,
        });
    }

    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.mh_win_delta.total_cmp(&a.mh_win_delta))
            .then_with(|| b.total_runs.cmp(&a.total_runs))
            .then_with(|| a.hero_npc.cmp(&b.hero_npc))
    });
    out.truncate(5);
    out
}

// ============================================================================
// Mode 2 Five-Section Collapsible Architecture & Decoupled View-Model Projections
// (`DIVERGE_DESIGN.md` §3.1 & §3.3 — pure UI projection, zero underlying win-rate changes)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MidwaySectionId {
    Kits,       // 1. Complete 6-Item Kits (default open)
    Augments,   // 2. Augment Recommendations (default collapsed)
    SkillRoute, // 3. Skill Route (default collapsed)
    Souvenirs,  // 4. Souvenir Recommendations (default collapsed, read-only)
    OtherPool,  // Sub-drawer nested inside Kits (default collapsed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AugmentGroupTab {
    #[default]
    CoreArchetype, // Core build hero-skill affixes
    NeutralPool,   // Item-socket / universal / souvenir neutral affixes
    AllAndAvoid,   // Support skill affixes + off-build avoid affixes
}

/// Single consolidated ephemeral UI interaction state for Mode 2 (Midway of Madness).
/// Atomically reset on hero switch (`reset_for_hero`) or archetype switch (`reset_for_archetype`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidwayViewTransientState {
    pub kits_open: bool,
    pub show_all_kits: bool,
    pub augments_open: bool,
    pub show_all_augments: bool,
    pub skill_route_open: bool,
    pub souvenirs_open: bool,
    pub show_all_souvenirs: bool,
    pub other_pool_open: bool,
    pub focused_slot_idx: usize,
    pub preview_flex_item_id: Option<String>,
    pub recipe_drill_item_id: Option<String>,
    pub hero_picker_open: bool,
    pub hero_query: String,
}

/// Compatibility alias for architectural tests and call sites.
pub type MidwayFoldState = MidwayViewTransientState;

impl Default for MidwayViewTransientState {
    fn default() -> Self {
        Self {
            kits_open: true,
            show_all_kits: false,
            augments_open: true,
            show_all_augments: false,
            skill_route_open: false,
            souvenirs_open: false,
            show_all_souvenirs: false,
            other_pool_open: false,
            focused_slot_idx: 0,
            preview_flex_item_id: None,
            recipe_drill_item_id: None,
            hero_picker_open: false,
            hero_query: String::new(),
        }
    }
}

impl MidwayViewTransientState {
    /// Atomic full reset when switching to another hero or resetting current-match overrides.
    pub fn reset_for_hero(&mut self) {
        *self = Self::default();
    }

    /// Atomic clear of ephemeral drill/preview/expand/picker states when switching archetype.
    pub fn reset_for_archetype(&mut self) {
        self.show_all_kits = false;
        self.show_all_augments = false;
        self.show_all_souvenirs = false;
        self.other_pool_open = false;
        self.focused_slot_idx = 0;
        self.preview_flex_item_id = None;
        self.recipe_drill_item_id = None;
        self.hero_picker_open = false;
        self.hero_query.clear();
    }

    pub fn is_open(&self, id: MidwaySectionId) -> bool {
        match id {
            MidwaySectionId::Kits => self.kits_open,
            MidwaySectionId::Augments => self.augments_open,
            MidwaySectionId::SkillRoute => self.skill_route_open,
            MidwaySectionId::Souvenirs => self.souvenirs_open,
            MidwaySectionId::OtherPool => self.other_pool_open,
        }
    }

    pub fn toggle(&mut self, id: MidwaySectionId) -> bool {
        match id {
            MidwaySectionId::Kits => {
                self.kits_open = !self.kits_open;
                self.kits_open
            }
            MidwaySectionId::Augments => {
                self.augments_open = !self.augments_open;
                self.augments_open
            }
            MidwaySectionId::SkillRoute => {
                self.skill_route_open = !self.skill_route_open;
                self.skill_route_open
            }
            MidwaySectionId::Souvenirs => {
                self.souvenirs_open = !self.souvenirs_open;
                self.souvenirs_open
            }
            MidwaySectionId::OtherPool => {
                self.other_pool_open = !self.other_pool_open;
                self.other_pool_open
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AugmentRarityTier {
    Common,
    Uncommon,
    Rare,
    Legendary,
    /// When current baked DB has no rarity tier injected, hide the badge (zero fabricated data).
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecommendedAugmentRow {
    pub affix_id: String,
    pub group: AugmentGroupTab,
    /// Official circular ability / item-affix / souvenir icon ID in `midway_aug_icons.bin`.
    pub icon_id: Option<u16>,
    /// Hero skill short name (e.g. "炽魂") or item-socket compatibility badge ("主动装孔" / "通用装孔" / "最佳: 雷神之锤").
    pub carrier_badge: String,
    pub display_name: String,
    pub rarity: AugmentRarityTier,
    pub affinity: SkillAffinity,
    pub clear_share_pct: Option<f32>,
    pub clear_count: Option<u32>,
    /// Archetype-conditioned EB equal-wealth causal win lift (percentage points).
    pub win_lift_pp: Option<f32>,
    /// Ranking score `win_lift_pp * ArchFit(A, a)` (strictly descending in UI).
    pub aug_score: f32,
    /// True when backed by positive build-compatible causal win lift; false for negative / off-build /
    /// zero-carrier optional pool entries appended below so the UI can let players star ANY legal augment.
    pub is_recommended: bool,
    pub starred: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecommendedSkillChip {
    pub skill_key: String,
    pub display_name: String,
    pub affinity: SkillAffinity,
    pub starred: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecommendedSkillStep {
    pub rank: usize,
    pub key_cap: String,
    pub skill_id: String,
    pub icon_id: Option<u16>,
    pub display_name: String,
    pub is_ultimate: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecommendedSouvenirRow {
    pub souvenir_short: String,
    pub icon_id: Option<u16>,
    pub display_name: String,
    pub clear_share_pct: f32,
    pub clear_count: Option<u32>,
    /// Fused causal win lift (percentage points): `win_model` + `DoorPrize/SouvenirDealer` A/B.
    pub win_lift_pp: f32,
    pub owned_in_match: bool,
    pub triggers_neutral_arch: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MidwaySectionVms {
    pub augments: Vec<RecommendedAugmentRow>,
    pub skill_chips: Vec<RecommendedSkillChip>,
    pub skill_steps: Vec<RecommendedSkillStep>,
    pub opening_three_levels: [String; 3],
    pub skill_custom: bool,
    pub souvenirs: Vec<RecommendedSouvenirRow>,
    pub owned_souvenir_count: usize,
}

fn active_aug_stats_map<'a>(
    db: &'a MidwayDb,
    session: &MidwaySession,
) -> Option<&'a BTreeMap<String, f32>> {
    if session.selected_archetype_id.starts_with("neutral:") {
        db.neutral_archetype(&session.selected_archetype_id)
            .map(|n| &n.aug_stats)
    } else {
        db.build_archetype(&session.hero_npc, &session.selected_archetype_id)
            .map(|a| &a.aug_stats)
    }
}

fn active_souv_stats_map<'a>(
    db: &'a MidwayDb,
    session: &MidwaySession,
) -> Option<&'a BTreeMap<String, f32>> {
    if session.selected_archetype_id.starts_with("neutral:") {
        db.neutral_archetype(&session.selected_archetype_id)
            .map(|n| &n.souv_stats)
    } else {
        db.build_archetype(&session.hero_npc, &session.selected_archetype_id)
            .map(|a| &a.souv_stats)
    }
}

fn infer_item_socket_badge(db: &MidwayDb, affix_short: &str, lang: Language) -> String {
    if let Some(syns) = db.raw.augment_item_synergy.get(affix_short) {
        if let Some(top) = syns.first() {
            if top.pick_pct >= 35.0 {
                if let Some(it) = db.item(&top.item_id) {
                    return format!(
                        "{} {}",
                        tr(lang, UiKey::MidwayAugBestPrefix),
                        item_name(lang, &it.id, &it.zh, &it.en)
                    );
                }
            }
            let top_slice = &syns[..syns.len().min(3)];
            let all_active = !top_slice.is_empty()
                && top_slice
                    .iter()
                    .all(|s| db.item(&s.item_id).is_some_and(|it| it.active));
            if all_active {
                return tr(lang, UiKey::MidwayAugActiveSlot).to_string();
            }
        }
    }
    if affix_short.contains("active") {
        tr(lang, UiKey::MidwayAugActiveSlot).to_string()
    } else {
        tr(lang, UiKey::MidwayAugAnySlot).to_string()
    }
}

fn strip_redundant_carrier_prefix(display_name: &str, carrier: &str) -> String {
    if carrier.is_empty() {
        return display_name.to_string();
    }
    let mut cur = display_name.trim();
    loop {
        let mut stripped = false;
        for sep in ["·", " · ", ": ", "：", " - "] {
            let prefix = format!("{carrier}{sep}");
            if let Some(rest) = cur.strip_prefix(&prefix) {
                let trimmed = rest.trim();
                if !trimmed.is_empty() {
                    cur = trimmed;
                    stripped = true;
                    break;
                }
            }
        }
        if !stripped {
            break;
        }
    }
    cur.to_string()
}

/// Build decoupled read-only view models for all collapsible Mode 2 sections (`Augments`,
/// `SkillRoute`, `Souvenirs`) without altering underlying recommendation win-rate scoring.
pub fn build_midway_section_vms(
    db: &MidwayDb,
    session: &MidwaySession,
    _board: &RecommendationBoard,
    lang: Language,
) -> MidwaySectionVms {
    let eff_starred_augs = session.effective_starred_augments(db);
    let starred_augs = eff_starred_augs.as_slice();
    let eff_profile = effective_skill_profile(
        db,
        &session.hero_npc,
        &session.selected_archetype_id,
        starred_augs,
    );

    // 1. Skill snowball target chips (CoreSkill -> SupportSkill -> OffBuildSkill)
    let mut skill_chips: Vec<RecommendedSkillChip> = Vec::new();
    let mut seen_skills: HashSet<String> = HashSet::new();
    for (sk, _) in &eff_profile.core_skills {
        if seen_skills.insert(sk.clone()) {
            let key_id = format!("skill:{sk}");
            skill_chips.push(RecommendedSkillChip {
                skill_key: sk.clone(),
                display_name: skill_target_display_name(lang, db, sk),
                affinity: SkillAffinity::CoreSkill,
                starred: starred_augs.iter().any(|x| x == &key_id),
            });
        }
    }
    for sk in &eff_profile.support_skills {
        if seen_skills.insert(sk.clone()) {
            let key_id = format!("skill:{sk}");
            skill_chips.push(RecommendedSkillChip {
                skill_key: sk.clone(),
                display_name: skill_target_display_name(lang, db, sk),
                affinity: SkillAffinity::SupportSkill,
                starred: starred_augs.iter().any(|x| x == &key_id),
            });
        }
    }
    for sk in &eff_profile.off_build_skills {
        if seen_skills.insert(sk.clone()) {
            let key_id = format!("skill:{sk}");
            skill_chips.push(RecommendedSkillChip {
                skill_key: sk.clone(),
                display_name: skill_target_display_name(lang, db, sk),
                affinity: SkillAffinity::OffBuildSkill,
                starred: starred_augs.iter().any(|x| x == &key_id),
            });
        }
    }

    // 2. Augment rows: unified single-pool list sorted strictly by real data strength (zero CoreSkill > SupportSkill
    // caste suppression!), PLUS full legal optional pool (all hero skill affixes + all legal generic Item affixes +
    // bound neutral/held souvenir affixes) so the player can scroll/expand and star ANY legal augment freely.
    let hero_rec = db.hero(&session.hero_npc);
    let starred_items = session.current_stars();
    let bound_neutral_relic = session
        .selected_archetype_id
        .strip_prefix("neutral:")
        .map(|s| format!("item_dark_carnival_relic_{s}"));
    let owned_relic_targets: HashSet<String> = session
        .souvenirs
        .iter()
        .map(|s| {
            if s.starts_with("item_dark_carnival_relic_") {
                s.clone()
            } else {
                format!("item_dark_carnival_relic_{s}")
            }
        })
        .collect();
    let kit_has_legal_carrier = |short: &str| -> bool {
        if starred_items.is_empty() {
            return true;
        }
        starred_items
            .iter()
            .filter_map(|id| db.item(id))
            .any(|it| it.is_legal_for_affix(short))
    };

    let mut augments: Vec<RecommendedAugmentRow> = Vec::new();
    let mut seen_affix_shorts: HashSet<String> = HashSet::new();

    let push_affix_row = |augments: &mut Vec<RecommendedAugmentRow>,
                          seen: &mut HashSet<String>,
                          af: &MidwayAffix,
                          share_opt: Option<f32>,
                          is_recommended: bool| {
        if matches!(af.pool.as_str(), "Eldritch" | "EventNPC") {
            return;
        }
        if !seen.insert(af.short.clone()) {
            return;
        }
        let (affinity, _) = db.classify_affix_affinity(
            &session.hero_npc,
            &session.selected_archetype_id,
            &eff_profile,
            &af.short,
        );
        let group = if af.pool == "Item" || af.pool == "Souvenir" {
            if bound_neutral_relic.as_deref() == Some(af.target.trim()) {
                AugmentGroupTab::CoreArchetype
            } else {
                AugmentGroupTab::NeutralPool
            }
        } else if affinity == SkillAffinity::CoreSkill {
            AugmentGroupTab::CoreArchetype
        } else {
            AugmentGroupTab::AllAndAvoid
        };

        let rarity = af
            .starting_tier_idx()
            .map(|t| match t {
                0 => AugmentRarityTier::Common,
                1 => AugmentRarityTier::Uncommon,
                2 => AugmentRarityTier::Rare,
                3 => AugmentRarityTier::Legendary,
                _ => AugmentRarityTier::Unknown,
            })
            .unwrap_or(AugmentRarityTier::Unknown);

        let icon_id = db
            .aug_icon_id(&af.id, &af.target)
            .or_else(|| db.aug_icon_id(&af.short, ""));

        let carrier_badge = if af.pool == "Item" {
            infer_item_socket_badge(db, &af.short, lang)
        } else if af.pool == "Souvenir" {
            if let Some(sv) = db.souvenir(&af.target) {
                souvenir_name(lang, &sv.short, &sv.zh, &sv.en)
            } else {
                tr(lang, UiKey::MidwayAugAnySlot).to_string()
            }
        } else {
            skill_target_display_name(lang, db, &af.target)
        };

        let raw_name = affix_name_by_id(lang, &af.id);
        let display_name = if !carrier_badge.is_empty() {
            strip_redundant_carrier_prefix(&raw_name, &carrier_badge)
        } else {
            raw_name
        };
        let clear_share_pct = share_opt.filter(|s| s.is_finite() && *s > 0.0);
        let clear_count = hero_rec
            .and_then(|h| {
                h.aug_stats
                    .get(&af.short)
                    .or_else(|| h.aug_stats.get(&af.id))
            })
            .map(|&(_, c)| c.round().max(0.0) as u32)
            .filter(|&c| c > 0);
        let (eb_lift, aug_score) = compute_augment_causal_score(
            db,
            &session.hero_npc,
            &session.selected_archetype_id,
            af,
            share_opt.unwrap_or(0.0),
        );
        let win_lift_pp = eb_lift.is_finite().then_some(eb_lift);
        let starred = is_augment_starred(db, &af.short, starred_augs);

        augments.push(RecommendedAugmentRow {
            affix_id: af.short.clone(),
            group,
            icon_id,
            carrier_badge,
            display_name,
            rarity,
            affinity,
            clear_share_pct,
            clear_count,
            win_lift_pp,
            aug_score,
            is_recommended,
            starred,
        });
    };

    // Pass A: Archetype-backed affixes scored by archetype-conditioned EB causal win lift
    let active_aug_map = active_aug_stats_map(db, session);
    if let Some(aug_map) = active_aug_map {
        for (aug_id, &share) in aug_map {
            let Some(af) = db.affix(aug_id) else { continue };
            if matches!(af.pool.as_str(), "Eldritch" | "EventNPC") {
                continue;
            }
            if !af.hero.is_empty() && af.hero != session.hero_npc {
                continue;
            }
            if af.pool == "Souvenir" {
                let is_bound = bound_neutral_relic.as_deref() == Some(af.target.trim());
                let is_owned = owned_relic_targets.contains(af.target.trim());
                if !is_bound && !is_owned {
                    continue;
                }
            }
            let (affinity, _) = db.classify_affix_affinity(
                &session.hero_npc,
                &session.selected_archetype_id,
                &eff_profile,
                &af.short,
            );
            let (eb_lift, aug_score) = compute_augment_causal_score(
                db,
                &session.hero_npc,
                &session.selected_archetype_id,
                af,
                share,
            );
            let item_legal = af.pool != "Item" || kit_has_legal_carrier(&af.short);
            let ability_ok =
                af.pool != "Ability" || (affinity != SkillAffinity::OffBuildSkill && share >= 1.5);
            let is_bound_souv =
                af.pool == "Souvenir" && bound_neutral_relic.as_deref() == Some(af.target.trim());
            let is_rec = is_bound_souv || (eb_lift > 0.0 && aug_score > 0.0 && item_legal && ability_ok);
            push_affix_row(
                &mut augments,
                &mut seen_affix_shorts,
                af,
                Some(share),
                is_rec,
            );
        }
    }

    // Pass B: Guarantee ALL remaining legal hero skill affixes, bound/owned souvenir affixes, and ALL generic
    // Item-pool affixes are present in the full optional pool (never truncated to 6!).
    for af in &db.raw.affixes {
        if matches!(af.pool.as_str(), "Eldritch" | "EventNPC") {
            continue;
        }
        if seen_affix_shorts.contains(&af.short) {
            continue;
        }
        let include = match af.pool.as_str() {
            "Item" => true,
            "Souvenir" => {
                bound_neutral_relic.as_deref() == Some(af.target.trim())
                    || owned_relic_targets.contains(af.target.trim())
            }
            _ => !af.hero.is_empty() && af.hero == session.hero_npc,
        };
        if !include {
            continue;
        }
        let share_opt = active_aug_map.and_then(|m| m.get(&af.short).copied());
        let share_val = share_opt.unwrap_or(0.0);
        let (affinity, _) = db.classify_affix_affinity(
            &session.hero_npc,
            &session.selected_archetype_id,
            &eff_profile,
            &af.short,
        );
        let (eb_lift, aug_score) = compute_augment_causal_score(
            db,
            &session.hero_npc,
            &session.selected_archetype_id,
            af,
            share_val,
        );
        let is_bound_souv =
            af.pool == "Souvenir" && bound_neutral_relic.as_deref() == Some(af.target.trim());
        let item_legal = af.pool != "Item" || kit_has_legal_carrier(&af.short);
        let ability_ok =
            af.pool != "Ability" || (affinity != SkillAffinity::OffBuildSkill && share_val >= 1.5);
        let is_rec = is_bound_souv || (eb_lift > 0.0 && aug_score > 0.0 && item_legal && ability_ok);
        push_affix_row(&mut augments, &mut seen_affix_shorts, af, share_opt, is_rec);
    }

    // Scientific causal ordering: build-compatible positive entries first, strictly DESC by
    // archetype-conditioned EB win lift (`aug_score`), followed by negative/off-build optional pool.
    augments.sort_by(|a, b| {
        b.is_recommended
            .cmp(&a.is_recommended)
            .then_with(|| b.aug_score.total_cmp(&a.aug_score))
            .then_with(|| {
                b.win_lift_pp
                    .unwrap_or(-99.0)
                    .total_cmp(&a.win_lift_pp.unwrap_or(-99.0))
            })
            .then_with(|| {
                b.clear_share_pct
                    .unwrap_or(-1.0)
                    .total_cmp(&a.clear_share_pct.unwrap_or(-1.0))
            })
            .then_with(|| a.affix_id.cmp(&b.affix_id))
    });

    // 3. Skill Route steps + Lv 1..3 opening sequence (with Lv1-ult souvenir hard override)
    let early_ult_active = has_early_ult_souvenir(&session.souvenirs);
    let skill_custom = !session.current_skill_prio().is_empty();
    let mut effective_order = session.effective_skill_prio(db);
    if early_ult_active && !skill_custom {
        if let Some(pos) = effective_order.iter().position(|k| k == "R") {
            if pos > 0 {
                let r = effective_order.remove(pos);
                effective_order.insert(0, r);
            }
        }
    }
    let qwer_slots = hero_qwer_slots(&session.hero_npc);
    let mut skill_steps: Vec<RecommendedSkillStep> = Vec::with_capacity(effective_order.len());
    for (idx, key_cap) in effective_order.iter().enumerate() {
        let slot_i = match key_cap.as_str() {
            "Q" => Some(0usize),
            "W" => Some(1usize),
            "E" => Some(2usize),
            "R" => Some(3usize),
            _ => None,
        };
        let skill_id = slot_i
            .and_then(|si| qwer_slots.map(|arr| arr[si]))
            .unwrap_or("")
            .to_string();
        let display_name = if !skill_id.is_empty() {
            skill_target_display_name(lang, db, &skill_id)
        } else {
            key_cap.clone()
        };
        let icon_id = if !skill_id.is_empty() {
            db.aug_icon_id(&skill_id, &skill_id)
        } else {
            None
        };
        skill_steps.push(RecommendedSkillStep {
            rank: idx + 1,
            key_cap: key_cap.clone(),
            skill_id,
            icon_id,
            display_name,
            is_ultimate: key_cap == "R",
        });
    }

    let opening_three_levels = {
        let mut from_db: Vec<String> = Vec::with_capacity(3);
        if let (Some(slots), Some(order_slice)) = (
            qwer_slots,
            db.arch_skill_order(&session.hero_npc, &session.selected_archetype_id),
        ) {
            const LABELS: [&str; 4] = ["Q", "W", "E", "R"];
            for raw in order_slice {
                let bare = raw.strip_suffix("_dc").unwrap_or(raw);
                for (si, &canon) in slots.iter().enumerate() {
                    if !canon.is_empty() && (bare == canon || raw == canon) {
                        from_db.push(LABELS[si].to_string());
                        break;
                    }
                }
                if from_db.len() >= 3 {
                    break;
                }
            }
        }
        let mut open3 = if from_db.len() == 3 {
            [from_db[0].clone(), from_db[1].clone(), from_db[2].clone()]
        } else {
            let basics: Vec<&str> = effective_order
                .iter()
                .map(|s| s.as_str())
                .filter(|&k| k != "R")
                .collect();
            let first = basics
                .first()
                .copied()
                .or_else(|| effective_order.first().map(|s| s.as_str()))
                .unwrap_or("Q")
                .to_string();
            let second = basics
                .get(1)
                .copied()
                .or_else(|| effective_order.get(1).map(|s| s.as_str()))
                .unwrap_or("W")
                .to_string();
            [first.clone(), second, first]
        };
        if early_ult_active && qwer_slots.is_some_and(|s| !s[3].is_empty()) && open3[0] != "R" {
            open3 = ["R".to_string(), open3[0].clone(), open3[1].clone()];
        }
        open3
    };

    // 4. Read-only Souvenir Rankings (fused causal win_model + DoorPrize/SouvenirDealer A/B lift;
    //    auto-excludes neutral archetype's own premise souvenir)
    let neutral_self_souv = session.selected_archetype_id.strip_prefix("neutral:");
    let mut raw_souvs: Vec<(String, f32, f32)> = active_souv_stats_map(db, session)
        .map(|m| {
            m.iter()
                .filter(|(k, &v)| v.is_finite() && v > 0.0 && neutral_self_souv != Some(k.as_str()))
                .map(|(k, &v)| {
                    let lift = compute_souvenir_causal_score(&session.hero_npc, k);
                    (k.clone(), v, lift)
                })
                .collect()
        })
        .unwrap_or_default();
    raw_souvs.sort_by(|a, b| {
        b.2.total_cmp(&a.2)
            .then_with(|| b.1.total_cmp(&a.1))
            .then_with(|| a.0.cmp(&b.0))
    });

    let mut souvenirs: Vec<RecommendedSouvenirRow> = Vec::with_capacity(raw_souvs.len());
    let mut owned_souvenir_count = 0usize;
    for (short, share, win_lift_pp) in raw_souvs {
        let sv = db.souvenir(&short);
        let fallback_zh = sv.map(|s| s.zh.as_str()).unwrap_or(short.as_str());
        let fallback_en = sv.map(|s| s.en.as_str()).unwrap_or(short.as_str());
        let display_name = souvenir_name(lang, &short, fallback_zh, fallback_en);
        let clear_count = hero_rec
            .and_then(|h| h.souv_stats.get(&short))
            .map(|&(_, c)| c.round().max(0.0) as u32)
            .filter(|&c| c > 0);
        let owned_in_match = session
            .souvenirs
            .iter()
            .any(|s| s == &short || s.ends_with(&short));
        if owned_in_match {
            owned_souvenir_count += 1;
        }
        let triggers_neutral_arch = db.match_neutral_souvenir_archetype(&short).is_some();
        let icon_id = sv
            .and_then(|s| db.souvenir_icon_id(&s.id))
            .or_else(|| db.souvenir_icon_id(&short));
        souvenirs.push(RecommendedSouvenirRow {
            souvenir_short: short,
            icon_id,
            display_name,
            clear_share_pct: share,
            clear_count,
            win_lift_pp,
            owned_in_match,
            triggers_neutral_arch,
        });
    }

    MidwaySectionVms {
        augments,
        skill_chips,
        skill_steps,
        opening_three_levels,
        skill_custom,
        souvenirs,
        owned_souvenir_count,
    }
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

                // Left column: 4..=8 core items, strictly descending by equal-wealth causal_score
                assert!(
                    (4..=8).contains(&board.core.len()),
                    "hero {} ({}) expected 4..=8 core items, got {}",
                    hero.npc,
                    arch.name_zh,
                    board.core.len()
                );
                for w in board.core.windows(2) {
                    assert!(
                        (w[0].clear_count > 0) > (w[1].clear_count > 0)
                            || ((w[0].clear_count > 0) == (w[1].clear_count > 0)
                                && w[0].causal_score >= w[1].causal_score - 1e-4),
                        "hero {} ({}) core not sorted by causal_score: {} ({:.4}) before {} ({:.4})",
                        hero.npc,
                        arch.name_zh,
                        w[0].item_id,
                        w[0].causal_score,
                        w[1].item_id,
                        w[1].causal_score
                    );
                }

                // Right column: strictly 3..=4 utility items, sorted descending by causal_score
                assert!(
                    (3..=4).contains(&board.utility.len()),
                    "hero {} ({}) expected 3..=4 utility items, got {}",
                    hero.npc,
                    arch.name_zh,
                    board.utility.len()
                );
                for w in board.utility.windows(2) {
                    assert!(
                        (w[0].clear_count > 0) > (w[1].clear_count > 0)
                            || ((w[0].clear_count > 0) == (w[1].clear_count > 0)
                                && w[0].causal_score >= w[1].causal_score - 1e-4),
                        "hero {} ({}) utility not sorted by causal_score: {} ({:.4}) before {} ({:.4})",
                        hero.npc,
                        arch.name_zh,
                        w[0].item_id,
                        w[0].causal_score,
                        w[1].item_id,
                        w[1].causal_score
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

                // `other` strictly descending by (clear_count > 0 DESC, causal_score DESC) and every item matches >= 1 tab
                for w in board.other.windows(2) {
                    assert!(
                        (w[0].clear_count > 0) > (w[1].clear_count > 0)
                            || ((w[0].clear_count > 0) == (w[1].clear_count > 0)
                                && w[0].causal_score >= w[1].causal_score - 1e-4),
                        "hero {} ({}) other not sorted by causal_score: {} ({:.4}, n={}) before {} ({:.4}, n={})",
                        hero.npc,
                        arch.name_zh,
                        w[0].item_id,
                        w[0].causal_score,
                        w[0].clear_count,
                        w[1].item_id,
                        w[1].causal_score,
                        w[1].clear_count
                    );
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

        assert_eq!(format_clear_share(Some(21.84), 100), "21.8%");
        assert_eq!(format_clear_share(Some(0.05), 1), "<0.1%");
        assert_eq!(format_clear_share(Some(0.0), 1), "<0.1%");
        assert_eq!(format_clear_share(None, 0), "--");
        assert_eq!(format_clear_share(Some(10.0), 0), "--");
        assert_eq!(format_kit_clear_share(51.5, 1499), "52%");
        assert_eq!(format_kit_clear_share(0.4, 2), "<1%");
        assert_eq!(format_kit_clear_share(0.0, 0), "--");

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
                assert!(
                    (w[0].clear_count > 0) > (w[1].clear_count > 0)
                        || ((w[0].clear_count > 0) == (w[1].clear_count > 0)
                            && w[0].causal_score >= w[1].causal_score - 1e-4)
                );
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
            assert!(
                !h.build_archetypes.is_empty(),
                "Hero {} has 0 surviving archetypes",
                h.npc
            );
            // Sorted by eco-weighted clear_share descending (tie-break sample_n DESC, id ASC)
            for w in h.build_archetypes.windows(2) {
                assert!(
                    w[0].clear_share >= w[1].clear_share,
                    "Hero {} archetypes not sorted by clear_share desc: {} ({:.1}%) < {} ({:.1}%)",
                    h.npc,
                    w[0].id,
                    w[0].clear_share,
                    w[1].id,
                    w[1].clear_share
                );
            }
            for a in &h.build_archetypes {
                assert!(
                    !a.kits.is_empty() && a.kits.len() <= 8,
                    "Archetype {} kit count out of range: {}",
                    a.id,
                    a.kits.len()
                );
                total_kits += a.kits.len();
                for w in a.kits.windows(2) {
                    assert!(
                        w[0].pick_pct >= w[1].pick_pct,
                        "Archetype {} kits not sorted by pick_pct desc: {:.1}% < {:.1}%",
                        a.id,
                        w[0].pick_pct,
                        w[1].pick_pct
                    );
                }
                for k in &a.kits {
                    assert!(k.pick_pct.is_finite() && k.pick_pct >= 0.0 && k.pick_pct <= 100.0);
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
                assert!(a.transitions.len() <= 6);
                for t in &a.transitions {
                    assert_ne!(t.item_id, "item_dark_carnival_fragile_egg");
                    let it = db
                        .item(&t.item_id)
                        .expect("transition item must exist in items table");
                    assert_ne!(it.category, ItemCategory::Special);
                    assert!(it.icon_id > 0);
                }
            }
        }
        assert!(total_kits >= 150, "Expected rich Diff-5 kit catalog, got {total_kits}");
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

        // One-click whole-kit Star on kit #0 -> stars all 6
        let kit0 = sess.board.kits[0].kit.items.clone();
        sess.toggle_kit_star(&db, &kit0);
        assert!(sess.board.kits[0].all_starred);
        for id in &kit0 {
            assert!(sess.current_stars().contains(id));
        }

        // Switch to kit #1 -> replaces kit #0 items
        let kit1 = sess.board.kits[1].kit.items.clone();
        sess.toggle_kit_star(&db, &kit1);
        assert!(sess.board.kits[1].all_starred);
        for id in &kit1 {
            assert!(sess.current_stars().contains(id));
        }
        for id in &kit0 {
            if !kit1.contains(id) {
                assert!(
                    !sess.current_stars().contains(id),
                    "old kit item {id} should be replaced on kit switch"
                );
            }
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

    #[test]
    fn v052_cleared_run_full_db_zero_nan_monotonicity_other_sink_and_zero_signed_pct() {
        let db = real_db();
        assert_eq!(db.raw.schema_version, 4);
        assert_eq!(db.raw.heroes.len(), 31);
        assert_eq!(db.raw.neutral_archetypes.len(), 5);

        // 1. Heroes strictly monotonic by (clear_share DESC, clear_count DESC, npc ASC) and clear_share sum ≈ 100%
        let sum_share: f32 = db.raw.heroes.iter().map(|h| h.clear_share).sum();
        assert!(
            (99.0..=101.0).contains(&sum_share),
            "Hero clear_share sum must be ~100%, got {sum_share}"
        );
        for w in db.raw.heroes.windows(2) {
            assert!(
                w[0].clear_share > w[1].clear_share
                    || (w[0].clear_share == w[1].clear_share && w[0].clear_count > w[1].clear_count)
                    || (w[0].clear_share == w[1].clear_share
                        && w[0].clear_count == w[1].clear_count
                        && w[0].npc < w[1].npc),
                "Heroes not ordered by (clear_share DESC, clear_count DESC, npc ASC)"
            );
        }

        // 2. Bounded utility projections strictly monotone & finite
        let mut prev_aug = f32::NEG_INFINITY;
        let mut prev_souv = f32::NEG_INFINITY;
        for pct in 0..=100 {
            let ua = MidwayDb::project_aug_utility(Some(pct as f32));
            let us = MidwayDb::project_souv_utility(Some(pct as f32));
            assert!(ua.is_finite() && (-3.0..=7.0).contains(&ua));
            assert!(us.is_finite() && (-2.0..=6.0).contains(&us));
            assert!(ua >= prev_aug && us >= prev_souv);
            prev_aug = ua;
            prev_souv = us;
        }
        assert_eq!(MidwayDb::project_aug_utility(None), 0.0);
        assert_eq!(MidwayDb::project_souv_utility(None), 0.0);

        // 3. Full-DB audit: zero NaN, zero 0.0%, zero +/-%, zero fabricated 55.0/500, Other `--` sunk to bottom
        let empty_stars = HashSet::new();
        let empty_auras = HashSet::new();
        let empty_vars = HashMap::new();
        for h in &db.raw.heroes {
            assert!(h.clear_share.is_finite() && h.clear_count > 0);
            for ally in &db.raw.heroes {
                let lift = db.hero_co_lift(&h.npc, &ally.npc);
                assert!(lift.is_finite() && lift > 0.0);
            }
            for arch in &h.build_archetypes {
                assert!(arch.clear_share.is_finite());
                for (iid, st) in &arch.item_stats {
                    assert!(st.pick_rate.is_finite() && st.miss_drop.is_finite());
                    assert!(
                        !(st.sample_n == 500 && (st.pick_rate - 0.55).abs() < 1e-4),
                        "fabricated 55.0/500 leaked in {}/{}/{iid}",
                        h.npc,
                        arch.id
                    );
                }
                for &s in arch.aug_stats.values() {
                    assert!(s.is_finite() && (0.0..=100.0).contains(&s));
                }
                for &s in arch.souv_stats.values() {
                    assert!(s.is_finite() && (0.0..=100.0).contains(&s));
                }
                for kit in &arch.kits {
                    assert!(kit.pick_pct.is_finite() && kit.pick_pct <= 100.0);
                    let ks = format_kit_clear_share(kit.pick_pct, kit.sample_n);
                    assert!(!ks.contains('+') && !ks.contains('-') && ks != "0%" && ks != "0.0%");
                    for &mdrop in &kit.slot_miss_drop {
                        assert!(mdrop.is_finite());
                    }
                }
                let board = build_recommendation_board_for_archetype(
                    &db,
                    &h.npc,
                    arch.role_archetype,
                    &arch.id,
                    &[],
                    &empty_stars,
                    &empty_auras,
                    &empty_vars,
                );
                let mut seen_zero_other = false;
                for item in &board.other {
                    let s = format_clear_share(item.clear_share, item.clear_count);
                    assert_ne!(s, "0.0%", "0.0% forbidden for {}/{}/{}", h.npc, arch.id, item.item_id);
                    assert!(!s.contains('+'), "+% forbidden: {s}");
                    if item.clear_count == 0 {
                        seen_zero_other = true;
                        assert_eq!(s, "--");
                    } else {
                        assert!(
                            !seen_zero_other,
                            "non-zero item {} appeared after `--` in {}/{}",
                            item.item_id,
                            h.npc,
                            arch.id
                        );
                        assert!(!s.contains('-'), "-% forbidden: {s}");
                    }
                }
            }
        }

        // 4. v0.5.3 eco-weighted + antique-medoid + supply-calibrated invariants (DIVERGE_DESIGN §5.3)
        // 4a. Graduate purity (0 stepping stones, <= 1 boots) & single-source closure across ALL archetypes
        for h in &db.raw.heroes {
            let mut all_archs: Vec<&crate::core::midway::data::HeroBuildArchetype> =
                h.build_archetypes.iter().collect();
            if let Some(ag) = h.aghanim_archetype.as_ref() {
                all_archs.push(ag);
            }
            for arch in all_archs {
                assert!(arch.sample_n > 0 && !arch.kits.is_empty(), "{}/{} empty", h.npc, arch.id);
                for (iid, st) in &arch.item_stats {
                    assert!(
                        st.sample_n <= arch.sample_n,
                        "single-source closure violated: {}/{}/{iid} sample_n={} > arch.sample_n={}",
                        h.npc,
                        arch.id,
                        st.sample_n,
                        arch.sample_n
                    );
                }
                for w in arch.kits.windows(2) {
                    assert!(
                        w[0].pick_pct >= w[1].pick_pct,
                        "{}/{} kit pick_pct inversion: {} < {}",
                        h.npc,
                        arch.id,
                        w[0].pick_pct,
                        w[1].pick_pct
                    );
                }
                for k in &arch.kits {
                    assert!(
                        k.sample_n <= arch.full6_n,
                        "single-source kit closure violated: {}/{} kit.sample_n={} > full6_n={}",
                        h.npc,
                        arch.id,
                        k.sample_n,
                        arch.full6_n
                    );
                    let boots_cnt = k
                        .items
                        .iter()
                        .filter(|id| db.item(id).is_some_and(|it| it.is_boots))
                        .count();
                    assert!(boots_cnt <= 1, "{}/{} kit has >1 boots: {:?}", h.npc, arch.id, k.items);
                    for id in &k.items {
                        assert!(
                            !CORE_STEPPING_STONES.contains(&id.as_str()),
                            "{}/{} kit leaked stepping stone {id}: {:?}",
                            h.npc,
                            arch.id,
                            k.items
                        );
                    }
                }
            }
        }
        for narch in &db.raw.neutral_archetypes {
            assert!(narch.sample_n > 0 && !narch.kits.is_empty(), "{} empty", narch.id);
            for w in narch.kits.windows(2) {
                assert!(w[0].pick_pct >= w[1].pick_pct);
            }
            for k in &narch.kits {
                assert!(k.sample_n <= narch.full6_n);
                for id in &k.items {
                    assert!(!CORE_STEPPING_STONES.contains(&id.as_str()));
                }
            }
        }

        // 4b. Core shooter Ballista Kit #1 / #1..=#2 (Hoodwink Kit #1 MUST contain Ballista!)
        for (hero, arch, max_rank) in [
            ("npc_dota_hero_hoodwink", "hoodwink_phys_acorn", 1usize),
            ("npc_dota_hero_windrunner", "windrunner_windrunner_focusfire_dc", 1),
            ("npc_dota_hero_muerta", "muerta_muerta_gunslinger_double", 1),
            ("npc_dota_hero_snapfire", "snapfire_phys_shredder", 2),
            ("npc_dota_hero_sniper", "sniper_sniper_headshot_damage", 2),
        ] {
            let kits = db.arch_kits(hero, arch);
            assert!(
                kits.iter()
                    .take(max_rank)
                    .any(|k| k.items.iter().any(|x| x == "item_dc_ballista")),
                "{hero}/{arch} must contain item_dc_ballista in Kit #1..=#{max_rank}, got {:?}",
                kits.iter().take(max_rank).map(|k| &k.items).collect::<Vec<_>>()
            );
            assert!(
                !kits[0]
                    .items
                    .iter()
                    .any(|x| x == "item_octarine_core"),
                "{hero}/{arch} Kit #1 must NOT contain cheese Octarine: {:?}",
                kits[0].items
            );
        }

        // 4c. v0.6.1 5-dimensional data-science regression invariants
        // (1) Mode 2 Hero Picks: Sniper leaves top-5; Oracle & Marci surface in top-5
        let top_picks = recommend_hero_picks(&db, &[], &[]);
        assert_eq!(top_picks.len(), 5);
        assert!(
            !top_picks.iter().any(|p| p.hero_npc == "npc_dota_hero_sniper"),
            "Sniper (-5.6pp) must NOT appear in Mode 2 top-5 picks: {:?}",
            top_picks.iter().map(|p| (&p.hero_npc, p.score)).collect::<Vec<_>>()
        );
        assert!(
            top_picks.iter().any(|p| p.hero_npc == "npc_dota_hero_oracle")
                && top_picks.iter().any(|p| p.hero_npc == "npc_dota_hero_marci"),
            "Oracle & Marci must surface in Mode 2 top-5 picks: {:?}",
            top_picks.iter().map(|p| (&p.hero_npc, p.score)).collect::<Vec<_>>()
        );

        // (2) Hoodwink single-item pool: Daedalus & Ballista occupy Core top-2
        let hw_board = build_recommendation_board_for_archetype(
            &db,
            "npc_dota_hero_hoodwink",
            Archetype::Physical,
            "hoodwink_phys_acorn",
            &[],
            &empty_stars,
            &empty_auras,
            &empty_vars,
        );
        let hw_top2: Vec<&str> = hw_board.core.iter().take(2).map(|r| r.item_id.as_str()).collect();
        assert!(
            hw_top2.contains(&"item_greater_crit") && hw_top2.contains(&"item_dc_ballista"),
            "Hoodwink Core top-2 must be Daedalus & Ballista, got {:?}",
            hw_board.core.iter().take(5).map(|r| (&r.item_id, r.causal_score)).collect::<Vec<_>>()
        );

        // (3) Default Top-8 augments across ALL 31 heroes: 0% negative lift, >= 50 *_level, Hoodwink acorn_shot_level in Top-8
        let mut total_neg_augs = 0usize;
        let mut total_level_augs = 0usize;
        for h in &db.raw.heroes {
            let a = &h.build_archetypes[0];
            let kit_items: HashSet<String> = a
                .kits
                .first()
                .map(|k| k.items.iter().cloned().collect())
                .unwrap_or_default();
            let starred = crate::core::midway::compute_default_starred_augments(
                &db, &h.npc, &a.id, &kit_items, &[],
            );
            assert!(starred.len() <= 8);
            for s in &starred {
                let af = db.affix(s).expect("affix exists");
                let sh = a.aug_stats.get(s).copied().unwrap_or(0.0);
                let (lift, _) =
                    crate::core::midway::compute_augment_causal_score(&db, &h.npc, &a.id, af, sh);
                if lift <= 0.0 {
                    total_neg_augs += 1;
                }
                if s.ends_with("_level") {
                    total_level_augs += 1;
                }
            }
            if h.npc == "npc_dota_hero_hoodwink" {
                assert!(
                    starred.iter().any(|s| s == "hoodwink_acorn_shot_level"),
                    "Hoodwink default Top-8 augments must include hoodwink_acorn_shot_level, got {:?}",
                    starred
                );
            }
        }
        assert_eq!(total_neg_augs, 0, "Default Top-8 augments must have 0% negative-lift entries");
        assert!(
            total_level_augs >= 50,
            "Default Top-8 augments across 31 heroes must recover *_level affixes (>=50), got {total_level_augs}"
        );

        // (4) Skill order regression: Muerta maxes the_calling, Techies maxes reactive_tazer,
        //     Ursa maxes fury_swipes, Crystal Maiden maxes frostbite
        let check_primary = |hero: &str, expected_key: &str| {
            let a = db.default_build_archetype(hero).expect("default arch");
            let prio = crate::core::midway::default_arch_skill_prio_keys(&db, hero, &a.id);
            let primary = prio.iter().find(|k| k.as_str() != "R").map(|s| s.as_str()).unwrap_or("");
            assert_eq!(primary, expected_key, "{hero} primary skill mismatch: {prio:?}");
        };
        check_primary("npc_dota_hero_muerta", "W"); // the_calling
        check_primary("npc_dota_hero_techies", "W"); // reactive_tazer
        check_primary("npc_dota_hero_ursa", "E"); // fury_swipes
        check_primary("npc_dota_hero_crystal_maiden", "W"); // frostbite

        // (5) Souvenirs regression: Hoodwink top-2 includes Yurnero's Katana (blade_dance); Bandit's Net demoted
        let mut hw_sess = MidwaySession::new(&db, std::collections::BTreeMap::new(), false);
        hw_sess.select_hero(&db, "npc_dota_hero_hoodwink");
        let hw_vms = build_midway_section_vms(&db, &hw_sess, &hw_sess.board, Language::ZhCn);
        assert!(
            hw_vms.souvenirs.iter().take(2).any(|s| s.souvenir_short == "blade_dance" || s.display_name.contains("太刀")),
            "Hoodwink Top-2 souvenirs must include Yurnero's Katana (blade_dance), got {:?}",
            hw_vms.souvenirs.iter().take(5).map(|s| (&s.souvenir_short, &s.display_name, s.win_lift_pp)).collect::<Vec<_>>()
        );
        assert!(
            !hw_vms.souvenirs.iter().take(5).any(|s| s.display_name.contains("强盗之网")),
            "Negative-lift Bandit's Net must drop out of Hoodwink Top-5 souvenirs"
        );

        // (6) Lina Magic Core top-3 stays pure magic
        let lina_m = build_recommendation_board_for_archetype(
            &db,
            "npc_dota_hero_lina",
            Archetype::Magic,
            "lina_magic_fiery",
            &[],
            &empty_stars,
            &empty_auras,
            &empty_vars,
        );
        for rec in lina_m.core.iter().take(3) {
            let it = db.item(&rec.item_id).expect("item exists");
            assert!(
                it.core_archetypes.contains(&Archetype::Magic),
                "Lina Magic Core top-3 must stay pure magic, got {}",
                rec.item_id
            );
        }
    }

    #[test]
    fn v06_build_midway_section_vms_and_move_skill_prio_across_all_31_heroes() {
        use std::collections::BTreeMap;

        let db = real_db();
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), false);

        for hero in &db.raw.heroes {
            sess.select_hero(&db, &hero.npc);
            let vms = build_midway_section_vms(&db, &sess, &sess.board, Language::ZhCn);
            assert!(
                !vms.skill_steps.is_empty(),
                "hero {} must have skill_steps",
                hero.npc
            );
            for step in &vms.skill_steps {
                assert!(
                    !step.display_name.is_empty(),
                    "hero {} skill {} must resolve a localized display name",
                    hero.npc,
                    step.key_cap
                );
                if !step.skill_id.is_empty() {
                    let has_cjk = step
                        .display_name
                        .chars()
                        .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
                    assert!(
                        has_cjk,
                        "hero {} skill {} ({}) leaked non-CJK fallback '{}'",
                        hero.npc,
                        step.key_cap,
                        step.skill_id,
                        step.display_name
                    );
                }
            }
            for w in vms.souvenirs.windows(2) {
                assert!(
                    w[0].win_lift_pp >= w[1].win_lift_pp - 1e-4,
                    "souvenirs must be sorted descending by causal win_lift_pp"
                );
            }
            for row in &vms.augments {
                assert!(!row.display_name.is_empty());
                assert!(!row.display_name.contains("affix_"));
                if !row.carrier_badge.is_empty() {
                    let dup_prefix = format!("{}·", row.carrier_badge);
                    assert!(
                        !row.display_name.starts_with(&dup_prefix),
                        "hero {} augment '{}' repeats carrier prefix '{}'",
                        hero.npc,
                        row.display_name,
                        dup_prefix
                    );
                }
            }
        }

        // Verify adjacent ±1 skill priority reorder (`MoveSkillPrio`)
        sess.select_hero(&db, "npc_dota_hero_lina");
        let orig = sess.effective_skill_prio(&db);
        assert!(orig.len() >= 3);
        let second = orig[1].clone();
        sess.move_skill_prio(&db, &second, -1);
        let after_up = sess.effective_skill_prio(&db);
        assert_eq!(after_up[0], second);
        assert_eq!(after_up[1], orig[0]);
        sess.move_skill_prio(&db, &second, 1);
        let after_dn = sess.effective_skill_prio(&db);
        assert_eq!(after_dn, orig);
    }

    #[test]
    fn slice2b_transient_state_and_full_optional_pools_invariants() {
        let db = real_db();

        // 1. MidwayViewTransientState defaults & atomic resets
        let mut st = MidwayViewTransientState::default();
        assert!(st.kits_open && st.augments_open);
        assert!(!st.show_all_kits && !st.show_all_augments && !st.show_all_souvenirs && !st.other_pool_open);
        st.show_all_kits = true;
        st.show_all_augments = true;
        st.show_all_souvenirs = true;
        st.other_pool_open = true;
        st.focused_slot_idx = 3;
        st.preview_flex_item_id = Some("item_satanic".into());
        st.recipe_drill_item_id = Some("item_reaver".into());
        st.hero_picker_open = true;
        st.hero_query = "lina".into();

        st.reset_for_archetype();
        assert!(!st.show_all_kits && !st.show_all_augments && !st.show_all_souvenirs && !st.other_pool_open);
        assert_eq!(st.focused_slot_idx, 0);
        assert!(st.preview_flex_item_id.is_none());
        assert!(st.recipe_drill_item_id.is_none());
        assert!(!st.hero_picker_open && st.hero_query.is_empty());

        st.skill_route_open = true;
        st.reset_for_hero();
        assert_eq!(st, MidwayViewTransientState::default());

        // 2. Full optional item pool, untruncated legal augment pool, official skill icons & neutral souvenir self-filter
        let mut sess = MidwaySession::new(&db, BTreeMap::new(), true);
        sess.select_hero(&db, "npc_dota_hero_lina");
        let all_items = sess.board.all_optional_items();
        assert!(
            all_items.len() > 60,
            "all_optional_items must expose full legal item catalog (>60), got {}",
            all_items.len()
        );
        let vms = build_midway_section_vms(&db, &sess, &sess.board, Language::ZhCn);
        assert!(
            vms.augments.len() > 15,
            "vms.augments must include full legal hero+generic pool (>15), got {}",
            vms.augments.len()
        );
        assert!(
            vms.augments.iter().any(|r| r.display_name.contains("属性和被动加成") || r.display_name.contains("强化威力")),
            "vms.augments must contain official VPK item-affix names"
        );
        assert!(
            vms.skill_steps.len() == 4 && vms.skill_steps.iter().all(|s| s.icon_id.is_some()),
            "all 4 Lina skill steps must resolve official ability icon_ids: {:?}",
            vms.skill_steps
        );
        assert!(
            vms.souvenirs.len() >= 4,
            "Lina must have full ranked souvenir list, got {}",
            vms.souvenirs.len()
        );

        // Neutral souvenir archetype must auto-filter its own premise souvenir
        if let Some(neutral) = db.raw.neutral_archetypes.first() {
            let self_short = neutral.id.trim_start_matches("neutral:");
            sess.souvenirs.push(self_short.to_string());
            sess.selected_archetype_id = neutral.id.clone();
            sess.recompute(&db, 0);
            let nvms = build_midway_section_vms(&db, &sess, &sess.board, Language::ZhCn);
            assert!(
                nvms.souvenirs.iter().all(|s| s.souvenir_short != self_short),
                "neutral archetype {} must filter out premise souvenir {}",
                neutral.id,
                self_short
            );
        }
    }

    #[test]
    fn kit_slot_gold_highlight_matches_star_state_uniformly() {
        let raw = include_bytes!("../../../assets/midway_data.json");
        let db = MidwayDb::from_json(raw).expect("load midway_data.json");
        let mut sess = MidwaySession::new(&db, Default::default(), false);
        sess.select_hero(&db, "npc_dota_hero_hoodwink");

        let kit1 = sess.board.kits.first().expect("Hoodwink must have kit #1");
        assert!(
            kit1.slots.len() >= 6,
            "kit #1 must have 6 slots, got {}",
            kit1.slots.len()
        );
        // 1. Offline unstarred state: NO slot (not even T0 boots in slot #0) may show gold highlight.
        assert!(!kit1.all_starred);
        for (i, slot) in kit1.slots.iter().enumerate() {
            assert!(
                !slot.is_gold_highlighted(false),
                "unstarred kit #1 slot {i} ({}) must not highlight gold",
                slot.item_id
            );
        }

        // 2. After starring kit #1: ALL 6 slots in kit #1 AND every matching starred slot in #2..#8
        // must highlight gold uniformly (kit #1 slots 2..6 must never fall back to dim grey).
        let kit1_items = kit1.kit.items.clone();
        sess.toggle_kit_star(&db, &kit1_items);
        let kit1_starred = sess.board.kits.first().expect("kit #1 after star");
        assert!(kit1_starred.all_starred);
        for (i, slot) in kit1_starred.slots.iter().enumerate() {
            assert!(
                slot.starred && slot.is_gold_highlighted(false),
                "starred kit #1 slot {i} ({}) must highlight gold",
                slot.item_id
            );
        }
        for (k_idx, kit) in sess.board.kits.iter().enumerate().skip(1) {
            for slot in &kit.slots {
                assert_eq!(
                    slot.is_gold_highlighted(false),
                    slot.starred && !slot.owned,
                    "kit #{} slot {} gold highlight must match starred state",
                    k_idx + 1,
                    slot.item_id
                );
            }
        }

        // 3. Owned slot uses emerald (not gold) unless explicitly focused.
        let mut owned_slot = kit1_starred.slots[0].clone();
        owned_slot.owned = true;
        assert!(!owned_slot.is_gold_highlighted(false));
        assert!(owned_slot.is_gold_highlighted(true));
    }
}
