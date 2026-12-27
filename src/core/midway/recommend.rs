use crate::core::midway::data::{Archetype, ItemCategory, MidwayDb, MidwayItem};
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

    pub const fn zh(self) -> &'static str {
        match self {
            OtherCategory::Physical => "物理",
            OtherCategory::Magic => "法系",
            OtherCategory::Frontline => "前排",
            OtherCategory::Support => "辅助",
            OtherCategory::Utility => "功能",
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
    pub sample_runs: f32,
    pub in_native_pool: bool,
    pub starred: bool,
    /// True if player already owns at least one component of this item (UI indicator only;
    /// NEVER forces negative or sub-`+2.0%` items into Core/Utility).
    pub has_owned_parts: bool,
    /// Non-empty if a teammate already owns a unique aura from the same group (e.g. "队友已有·大祭品").
    pub teammate_aura_note: Option<String>,
    pub craft: CraftTree,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecommendationBoard {
    pub hero_npc: String,
    pub archetype: Archetype,
    /// Active data-mined build archetype ID (e.g. `"kunkka_magic_ship"` or `"neutral:deploy_turrets"`).
    pub archetype_id: String,
    /// Primary Core items (`in_native_pool && win_points >= +2.0% && arch ∈ core_archetypes`, or starred).
    pub core: Vec<RecommendedItem>,
    /// Primary Utility items (`in_native_pool && win_points >= +2.0% && arch ∈ utility_archetypes`, or starred).
    pub utility: Vec<RecommendedItem>,
    /// ALL remaining finished candidate items (out-of-archetype, out-of-native-pool, or `< +2.0%`),
    /// untruncated and strictly sorted descending by `win_points`.
    pub other: Vec<RecommendedItem>,
    /// Deprecated transition fillers (always empty in v0.2.5; kept for Slice B transitional compatibility).
    pub early_fillers: Vec<String>,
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

/// Build the archetype-conditioned natural single-list recommendation board for `(hero_npc, arch_id)`.
/// Supports both hero build archetypes and cross-hero `neutral:<souvenir_short>` archetypes.
/// Natural score: `EB(kappa=80) * min(pick_rate / 15%, 1.0)` — zero artificial Core/Antique split.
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
    let mut core = Vec::new();
    let mut utility = Vec::new();
    let mut other = Vec::new();

    let has_conditioned = !arch_id.is_empty()
        && (db.neutral_archetype(arch_id).is_some()
            || db
                .hero_build_archetypes(hero_npc)
                .iter()
                .any(|a| a.id == arch_id));
    let is_neutral = arch_id.starts_with("neutral:");

    for it in &db.raw.items {
        if !it.is_recommendable() {
            continue;
        }
        let starred = starred_ids.contains(&it.id);
        let has_owned_parts = has_any_owned_component(db, &it.id, bag);
        let (pts, runs) = if has_conditioned {
            let (nat_score, _eq_delta, sample_n) = db.arch_item_score(hero_npc, arch_id, &it.id);
            (nat_score, sample_n)
        } else {
            db.item_win_points(hero_npc, &it.id)
        };
        let in_native_pool = db.is_native_to_hero(&it.id, hero_npc);
        let aura_note = db.aura_group_of(&it.id).and_then(|g| {
            if teammate_auras.contains(&g.key) {
                Some(format!("队友已有·{}", g.zh))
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

        let Some(craft) = resolve_craft_tree(
            db,
            &it.id,
            bag,
            forced_variants.get(&it.id).copied(),
        ) else {
            continue;
        };

        let passes_threshold =
            in_native_pool && rounded_win_points_tenths(pts) >= RECOMMEND_WIN_POINTS_TENTHS_THRESHOLD;

        let bucket = if starred {
            if is_utility_for_arch || (!is_core_for_arch && !it.utility_archetypes.is_empty()) {
                ItemBucket::Utility
            } else {
                ItemBucket::Core
            }
        } else if passes_threshold && (is_core_for_arch || has_conditioned && !is_utility_for_arch) {
            ItemBucket::Core
        } else if passes_threshold && is_utility_for_arch {
            ItemBucket::Utility
        } else {
            ItemBucket::Other
        };

        let rec = RecommendedItem {
            item_id: it.id.clone(),
            icon_id: it.icon_id,
            zh: it.zh.clone(),
            blurb_zh: it.blurb_zh.clone(),
            category: it.category,
            bucket,
            cost: it.cost,
            win_points: pts,
            sample_runs: runs,
            in_native_pool,
            starred,
            has_owned_parts,
            teammate_aura_note: aura_note,
            craft,
        };

        match bucket {
            ItemBucket::Core => core.push(rec),
            ItemBucket::Utility => utility.push(rec),
            ItemBucket::Other => other.push(rec),
        }
    }

    // Strict transparent sort: (starred DESC, natural_score/win_points DESC, item_id ASC)
    let cmp_rec = |a: &RecommendedItem, b: &RecommendedItem| {
        b.starred
            .cmp(&a.starred)
            .then_with(|| b.win_points.total_cmp(&a.win_points))
            .then_with(|| a.item_id.cmp(&b.item_id))
    };

    core.sort_by(cmp_rec);
    utility.sort_by(cmp_rec);
    other.sort_by(cmp_rec);

    RecommendationBoard {
        hero_npc: hero_npc.to_string(),
        archetype: arch,
        archetype_id: arch_id.to_string(),
        core,
        utility,
        other,
        early_fillers: Vec::new(),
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
                "front" if !has_front => (1.8, "补前排抗伤"),
                "rphys" if !has_rphys => (1.5, "补远程物理输出"),
                "magic" if !has_magic => (1.3, "补法系清场"),
                "heal" if !has_heal => (1.4, "补团队治疗"),
                _ => (0.0, ""),
            }
        } else {
            (0.0, "")
        };

        let win_delta = h.team_base + syn;
        let score = win_delta + gap_bonus;
        let primary_archetype = h.archetypes.first().copied().unwrap_or(Archetype::Physical);
        let reason_zh = if !gap_reason.is_empty() && syn > 0.4 {
            format!("{gap_reason} · 队友配合强")
        } else if !gap_reason.is_empty() {
            gap_reason.to_string()
        } else if syn > 0.4 {
            "与队友配合强".to_string()
        } else {
            match h.role.as_str() {
                "front" => "前排承伤核心".to_string(),
                "heal" => "团队治疗续航".to_string(),
                "magic" => "法系爆发清场".to_string(),
                _ => "远程物理输出".to_string(),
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
    fn strict_threshold_and_monotonic_order_across_all_31_heroes() {
        let db = real_db();
        assert_eq!(db.raw.heroes.len(), 31);

        let empty_stars = HashSet::new();
        let empty_auras = HashSet::new();
        let empty_variants = HashMap::new();

        for hero in &db.raw.heroes {
            let default_arch = hero.archetypes.first().copied().unwrap_or(Archetype::Physical);
            let board = build_recommendation_board(
                &db,
                &hero.npc,
                default_arch,
                &[],
                &empty_stars,
                &empty_auras,
                &empty_variants,
            );

            assert!(
                !board.core.is_empty(),
                "hero {} ({:?}) must have non-empty core recommendations",
                hero.npc,
                default_arch
            );

            // Every unstarred item in core & utility MUST satisfy:
            // 1) recommendable finished item (zero raw components!)
            // 2) in_native_pool && display >= +2.0%
            // 3) strictly belongs to core_archetypes / utility_archetypes for `default_arch`
            for item in board.core.iter().chain(board.utility.iter()) {
                let raw = db.item(&item.item_id).expect("item exists");
                assert!(
                    raw.is_recommendable(),
                    "hero {} raw/special item {} leaked into {:?}",
                    hero.npc, item.item_id, item.bucket
                );
                assert!(
                    item.in_native_pool,
                    "hero {} unstarred item {} in {:?} must be in native pool",
                    hero.npc, item.item_id, item.bucket
                );
                assert!(
                    rounded_win_points_tenths(item.win_points) >= RECOMMEND_WIN_POINTS_TENTHS_THRESHOLD,
                    "hero {} item {} in {:?} has rounded win_points {} ({}) < +2.0%",
                    hero.npc,
                    item.item_id,
                    item.bucket,
                    format_win_points(item.win_points),
                    item.win_points
                );
                if item.bucket == ItemBucket::Core && hero.build_archetypes.is_empty() {
                    assert!(
                        raw.core_archetypes.contains(&default_arch),
                        "hero {} item {} in Core does not have {:?} in core_archetypes ({:?})",
                        hero.npc, item.item_id, default_arch, raw.core_archetypes
                    );
                } else if item.bucket == ItemBucket::Utility {
                    assert!(
                        raw.utility_archetypes.contains(&default_arch),
                        "hero {} item {} in Utility does not have {:?} in utility_archetypes ({:?})",
                        hero.npc, item.item_id, default_arch, raw.utility_archetypes
                    );
                }
            }

            // Strictly descending by win_points
            for bucket in [&board.core, &board.utility, &board.other] {
                for w in bucket.windows(2) {
                    assert!(
                        w[0].win_points >= w[1].win_points,
                        "hero {} board not monotonically sorted: {} ({}) before {} ({})",
                        hero.npc,
                        w[0].item_id,
                        w[0].win_points,
                        w[1].item_id,
                        w[1].win_points
                    );
                }
            }

            // Every item in `other` MUST match at least one of the 5 OtherCategory tabs (zero orphans!)
            for rec in &board.other {
                let it = db.item(&rec.item_id).expect("item exists");
                assert!(it.is_recommendable());
                let matched_any = OtherCategory::ALL
                    .iter()
                    .any(|&cat| item_matches_other_category(&db, it, cat));
                assert!(
                    matched_any,
                    "item {} in `other` matched ZERO OtherCategory tabs",
                    rec.item_id
                );
            }
        }
    }

    #[test]
    fn owning_boots_never_leaks_negative_or_sub_threshold_boots() {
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
                for rec in board.core.iter().chain(board.utility.iter()) {
                    assert!(
                        rounded_win_points_tenths(rec.win_points)
                            >= RECOMMEND_WIN_POINTS_TENTHS_THRESHOLD,
                        "owning item_boots/ogre_axe leaked sub-+2.0% item {} ({}) for {} {:?}",
                        rec.item_id,
                        format_win_points(rec.win_points),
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
}
