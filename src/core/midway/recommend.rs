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

/// Membership predicate for the 5 `其他` category tabs.
/// Guarantees every item matches at least one tab (zero orphaned items).
pub fn item_matches_other_category(db: &MidwayDb, item: &MidwayItem, cat: OtherCategory) -> bool {
    match cat {
        OtherCategory::Utility => {
            item.is_utility_base
                || db.aura_group_of(&item.id).is_some()
                || item.is_boots
                || item.archetypes.is_empty()
        }
        OtherCategory::Physical => item.archetypes.contains(&Archetype::Physical),
        OtherCategory::Magic => item.archetypes.contains(&Archetype::Magic),
        OtherCategory::Frontline => item.archetypes.contains(&Archetype::Frontline),
        OtherCategory::Support => item.archetypes.contains(&Archetype::Support),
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
    /// True if player already owns at least one component of this item (preserved reminder across archetype switch).
    pub has_owned_parts: bool,
    /// Non-empty if a teammate already owns a unique aura from the same group (e.g. "队友已有·大祭品").
    pub teammate_aura_note: Option<String>,
    pub craft: CraftTree,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecommendationBoard {
    pub hero_npc: String,
    pub archetype: Archetype,
    /// Primary Core items (`win_points >= 2.0`, or starred / owned parts), strictly sorted descending by `win_points`.
    pub core: Vec<RecommendedItem>,
    /// Primary Utility items (`win_points >= 2.0`, or starred / owned parts), strictly sorted descending by `win_points`.
    pub utility: Vec<RecommendedItem>,
    /// ALL remaining candidate items (both out-of-archetype AND below `+2.0%` threshold, untruncated),
    /// strictly sorted descending by `win_points`.
    pub other: Vec<RecommendedItem>,
    /// Low-cost transition filler items (`400..=1999` gold, `win_points >= 0.5`), strictly sorted descending by `win_points`.
    pub early_fillers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HeroPickRec {
    pub hero_npc: String,
    pub zh: String,
    pub score: f32,
    pub reason_zh: String,
}

/// Build the real-data dual-column recommendation board for `(hero_npc, arch)`.
/// Primary Core/Utility require `in_native_pool && rounded_win_points_tenths(win_points) >= 20` (`+2.0%`),
/// zero hidden boosts/penalties, zero fixed item-count caps, zero negative-winrate promotion.
pub fn build_recommendation_board(
    db: &MidwayDb,
    hero_npc: &str,
    arch: Archetype,
    bag: &[String],
    starred_ids: &HashSet<String>,
    teammate_auras: &HashSet<String>,
    forced_variants: &std::collections::HashMap<String, usize>,
) -> RecommendationBoard {
    let mut core = Vec::new();
    let mut utility = Vec::new();
    let mut other = Vec::new();

    for it in &db.raw.items {
        if it.category == ItemCategory::Special {
            continue;
        }
        let starred = starred_ids.contains(&it.id);
        let has_owned_parts = has_any_owned_component(db, &it.id, bag);
        let is_target_tier = it.category == ItemCategory::Antique
            || it.cost >= 2000
            || (it.is_boots && it.cost >= 900)
            || starred
            || has_owned_parts;
        if !is_target_tier {
            continue;
        }
        // Exclude raw single base components with no recipe (unless Antique).
        if it.recipes.is_empty() && it.category != ItemCategory::Antique {
            continue;
        }

        let (pts, runs) = db.item_win_points(hero_npc, &it.id);
        let in_native_pool = db.is_native_to_hero(&it.id, hero_npc);
        let aura_note = db.aura_group_of(&it.id).and_then(|g| {
            if teammate_auras.contains(&g.key) {
                Some(format!("队友已有·{}", g.zh))
            } else {
                None
            }
        });

        let arch_match = it.archetypes.is_empty() || it.archetypes.contains(&arch);
        let is_utility = (db.aura_group_of(&it.id).is_some()
            && !matches!(arch, Archetype::Support | Archetype::Frontline))
            || it.is_utility_base
            || (it.is_boots && !arch_match);
        let is_core_match = !is_utility && arch_match;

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
        let force_surface = starred || has_owned_parts;

        let bucket = if force_surface {
            if is_utility {
                ItemBucket::Utility
            } else {
                ItemBucket::Core
            }
        } else if passes_threshold && is_core_match {
            ItemBucket::Core
        } else if passes_threshold && is_utility {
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

    // Strict transparent sort: (starred DESC, win_points DESC, item_id ASC)
    // ZERO hidden boosts or penalties — displayed `+X.X%` is 100% consistent with visual order.
    let cmp_rec = |a: &RecommendedItem, b: &RecommendedItem| {
        b.starred
            .cmp(&a.starred)
            .then_with(|| b.win_points.total_cmp(&a.win_points))
            .then_with(|| a.item_id.cmp(&b.item_id))
    };

    core.sort_by(cmp_rec);
    utility.sort_by(cmp_rec);
    other.sort_by(cmp_rec);

    // Early transition fillers (400..=1999 gold, n >= 100, win_points >= 0.5, not boots/special).
    let mut fillers: Vec<(&str, f32)> = db
        .raw
        .items
        .iter()
        .filter(|it| {
            it.category == ItemCategory::Normal
                && it.cost >= 400
                && it.cost < 2000
                && !it.is_boots
                && it.id != "item_aghanims_shard"
        })
        .filter_map(|it| {
            let (pts, runs) = db.item_win_points(hero_npc, &it.id);
            if runs >= 100.0 && pts >= 0.5 {
                Some((it.id.as_str(), pts))
            } else {
                None
            }
        })
        .collect();
    fillers.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let early_fillers = fillers
        .into_iter()
        .take(10)
        .map(|(id, _)| id.to_string())
        .collect();

    RecommendationBoard {
        hero_npc: hero_npc.to_string(),
        archetype: arch,
        core,
        utility,
        other,
        early_fillers,
    }
}

/// Recommend Top 3 heroes during Hero Selection based on picked allies & 448 hero pair synergies.
pub fn recommend_hero_picks(
    db: &MidwayDb,
    picked_allies: &[String],
    available_pool: &[String],
) -> Vec<HeroPickRec> {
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
                "magic" if !has_magic => (1.3, "补法系AOE清场"),
                "heal" if !has_heal => (1.4, "补团队续航保人"),
                _ => (0.0, ""),
            }
        } else {
            (0.0, "")
        };

        let score = h.team_base + syn + gap_bonus;
        let reason_zh = if !gap_reason.is_empty() && syn > 0.4 {
            format!("{gap_reason} + 队友高协同")
        } else if !gap_reason.is_empty() {
            gap_reason.to_string()
        } else if syn > 0.5 {
            "与当前队友高胜率配合".to_string()
        } else {
            "高难综合胜率稳健".to_string()
        };

        out.push(HeroPickRec {
            hero_npc: h.npc.clone(),
            zh: h.zh.clone(),
            score,
            reason_zh,
        });
    }

    out.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.hero_npc.cmp(&b.hero_npc)));
    out.truncate(3);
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
            assert!(
                !board.utility.is_empty(),
                "hero {} ({:?}) must have non-empty utility recommendations",
                hero.npc,
                default_arch
            );

            // Every unstarred item in core & utility MUST satisfy in_native_pool && display >= +2.0%
            for item in board.core.iter().chain(board.utility.iter()) {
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
            }

            // ZERO native-pool items that match the active archetype or utility role with display >= +2.0%
            // may ever land in `Other` (eliminates 1.993 -> "+2.0%" boundary disagreement!).
            for rec in &board.other {
                if rec.in_native_pool
                    && rounded_win_points_tenths(rec.win_points)
                        >= RECOMMEND_WIN_POINTS_TENTHS_THRESHOLD
                {
                    let it = db.item(&rec.item_id).expect("item exists");
                    let arch_match = it.archetypes.is_empty() || it.archetypes.contains(&default_arch);
                    let is_utility = (db.aura_group_of(&it.id).is_some()
                        && !matches!(default_arch, Archetype::Support | Archetype::Frontline))
                        || it.is_utility_base
                        || (it.is_boots && !arch_match);
                    assert!(
                        !arch_match && !is_utility,
                        "hero {} native item {} ({}) with {} landed in `other` despite matching core/utility",
                        hero.npc,
                        rec.item_id,
                        rec.zh,
                        format_win_points(rec.win_points)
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

        // No 40-item truncation: real DB has >40 remaining finished items in `other`
        assert!(
            board.other.len() > 40,
            "expected untruncated `other` pool (>40 items), got {}",
            board.other.len()
        );

        // Contains below-threshold items (< 2.0%)
        assert!(
            board
                .other
                .iter()
                .any(|r| rounded_win_points_tenths(r.win_points)
                    < RECOMMEND_WIN_POINTS_TENTHS_THRESHOLD),
            "`other` must contain below-threshold items"
        );

        // Verify rounding boundary consistency (1.993 -> +2.0% enters primary board if native)
        assert_eq!(rounded_win_points_tenths(1.993), 20);
        assert_eq!(format_win_points(1.993), "+2.0%");
        assert_eq!(format_win_points(-0.04), "0.0%");
        assert_eq!(format_win_points(-1.26), "-1.3%");

        // Verify 31-hero search filter helper (empty -> 31, Chinese, English, Bex)
        assert_eq!(crate::core::midway::search_midway_heroes(&db, "").len(), 31);
        assert!(crate::core::midway::search_midway_heroes(&db, "贝克斯")
            .iter()
            .any(|h| h.npc == "npc_dota_hero_bex"));
        assert!(crate::core::midway::search_midway_heroes(&db, "bex")
            .iter()
            .any(|h| h.npc == "npc_dota_hero_bex"));
        assert!(crate::core::midway::search_midway_heroes(&db, "狙击")
            .iter()
            .any(|h| h.npc == "npc_dota_hero_sniper"));

        // All 5 OtherCategory tabs produce non-empty strictly descending lists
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
