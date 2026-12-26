use crate::core::midway::data::{Archetype, ItemCategory, MidwayDb};
use crate::core::midway::recipe::{has_any_owned_component, resolve_craft_tree, CraftTree};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemBucket {
    Core,
    Utility,
    /// Pure offensive/non-utility item whose archetype does not match the active build
    /// (routed to the collapsible off-pool / 整活 section unless starred or already started).
    OffArchetype,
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
    /// Core items (including promoted high-winrate antiques), strictly stable order (NO R11+ boss reorder).
    pub core: Vec<RecommendedItem>,
    /// Utility / situational / aura items, strictly stable order.
    pub utility: Vec<RecommendedItem>,
    /// Cross-pool "整活" items (outside hero's native shop pool), shown in collapsible bottom section.
    pub off_pool: Vec<RecommendedItem>,
    /// R1..=R10 low-cost transition filler items (400..=1999 gold, positive win delta).
    pub early_fillers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HeroPickRec {
    pub hero_npc: String,
    pub zh: String,
    pub score: f32,
    pub reason_zh: String,
}

/// Classify a finished item / antique into Core vs Utility vs OffArchetype for `(hero_npc, arch)`.
/// Purely data-driven and deterministic (zero round-dependent dynamic reordering!).
/// Guarantee: `ItemBucket::Utility` ONLY accepts genuine situational/defensive/mobility/control/aura/
/// compatible-boots items — NEVER mismatched pure-DPS items or antiques.
pub fn classify_bucket(
    db: &MidwayDb,
    _hero_npc: &str,
    arch: Archetype,
    item_id: &str,
    win_points: f32,
    runs: f32,
    is_top_antique: bool,
) -> ItemBucket {
    let Some(it) = db.item(item_id) else {
        return ItemBucket::Utility;
    };

    let arch_match = it.archetypes.is_empty() || it.archetypes.contains(&arch);

    // Unique team aura items belong in Utility unless playing Support/Frontline core aura
    if db.aura_group_of(item_id).is_some() {
        if matches!(arch, Archetype::Support | Archetype::Frontline)
            && (arch == Archetype::Support || arch_match)
        {
            return ItemBucket::Core;
        }
        return ItemBucket::Utility;
    }

    // Genuine utility / survival / mobility / control / support tools always live in Utility
    if it.is_utility_base {
        return ItemBucket::Utility;
    }

    // Non-utility, non-aura items that do NOT match the active archetype (e.g. physical Ballista
    // under Magic, or pure spell-amp antiques under Physical) must NEVER pollute Utility.
    if !arch_match {
        return ItemBucket::OffArchetype;
    }

    // Compatible non-utility antiques belong in Core (sorted stably by win_points)
    if it.category == ItemCategory::Antique {
        let _ = (is_top_antique, win_points);
        return ItemBucket::Core;
    }

    // Compatible boots upgrades: primary offensive/tank boots enter Core, secondary compatible boots stay Utility
    if it.is_boots {
        if win_points >= 0.3 {
            return ItemBucket::Core;
        }
        return ItemBucket::Utility;
    }

    if win_points >= 0.2 || runs >= 150.0 {
        ItemBucket::Core
    } else {
        ItemBucket::OffArchetype
    }
}

/// Build the full dual-bucket recommendation board for `(hero_npc, arch)`.
/// Note: ordering NEVER shifts by round (R11+ boss dynamic reorder is strictly forbidden per SPEC).
pub fn build_recommendation_board(
    db: &MidwayDb,
    hero_npc: &str,
    arch: Archetype,
    bag: &[String],
    starred_ids: &HashSet<String>,
    teammate_auras: &HashSet<String>,
    forced_variants: &std::collections::HashMap<String, usize>,
) -> RecommendationBoard {
    // Identify top-8 antiques for this hero so high-winrate antiques are guaranteed promotion to Core.
    let mut antique_scores: Vec<(&str, f32)> = db
        .raw
        .items
        .iter()
        .filter(|it| it.category == ItemCategory::Antique && db.is_native_to_hero(&it.id, hero_npc))
        .map(|it| {
            let (pts, _) = db.item_win_points(hero_npc, &it.id);
            (it.id.as_str(), pts)
        })
        .collect();
    antique_scores.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let top_antiques: HashSet<&str> = antique_scores
        .iter()
        .take(8)
        .filter(|(_, p)| *p >= 0.5)
        .map(|(id, _)| *id)
        .collect();

    let mut core = Vec::new();
    let mut utility = Vec::new();
    let mut off_pool = Vec::new();

    for it in &db.raw.items {
        if it.category == ItemCategory::Special {
            continue;
        }
        // Only finished items (cost >= 2000, boots upgrades, or antiques) appear on main build boards.
        let is_target_tier =
            it.category == ItemCategory::Antique || it.cost >= 2000 || (it.is_boots && it.cost >= 900);
        if !is_target_tier {
            continue;
        }
        // Exclude raw single base components with no recipe (e.g. Sacred Relic, Reaver, Eaglesong, Mystic Staff, Demon Edge, Hyperstone, Ultimate Orb)
        if it.recipes.is_empty() && it.category != ItemCategory::Antique {
            continue;
        }

        let (pts, runs) = db.item_win_points(hero_npc, &it.id);
        let in_native_pool = db.is_native_to_hero(&it.id, hero_npc);
        let starred = starred_ids.contains(&it.id);
        let has_owned_parts = has_any_owned_component(db, &it.id, bag);
        let aura_note = db.aura_group_of(&it.id).and_then(|g| {
            if teammate_auras.contains(&g.key) {
                Some(format!("队友已有·{}", g.zh))
            } else {
                None
            }
        });

        let bucket = classify_bucket(
            db,
            hero_npc,
            arch,
            &it.id,
            pts,
            runs,
            top_antiques.contains(it.id.as_str()),
        );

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

        if starred || has_owned_parts {
            // Starred or already-started items surface directly into Core/Utility (never lost).
            match bucket {
                ItemBucket::Utility => utility.push(rec),
                ItemBucket::Core | ItemBucket::OffArchetype => core.push(rec),
            }
        } else if in_native_pool {
            match bucket {
                ItemBucket::Core => core.push(rec),
                ItemBucket::Utility => utility.push(rec),
                ItemBucket::OffArchetype => off_pool.push(rec),
            }
        } else {
            off_pool.push(rec);
        }
    }

    // Strictly stable sort:
    // 1. Native pool before off-pool (except starred stays visible at top of bucket)
    // 2. Archetype match bonus + shrunk win_points (NEVER depends on round!)
    // 3. Deterministic item_id tie-break
    let rank_key = |r: &RecommendedItem| -> (bool, i32) {
        let aura_penalty = if r.teammate_aura_note.is_some() { -3.0 } else { 0.0 };
        let antique_boost = if r.category == ItemCategory::Antique && r.win_points > 0.5 {
            0.4
        } else {
            0.0
        };
        let score = r.win_points + aura_penalty + antique_boost;
        (r.starred, (score * 100.0).round() as i32)
    };

    let cmp_rec = |a: &RecommendedItem, b: &RecommendedItem| {
        let ka = rank_key(a);
        let kb = rank_key(b);
        kb.0.cmp(&ka.0)
            .then_with(|| kb.1.cmp(&ka.1))
            .then_with(|| a.item_id.cmp(&b.item_id))
    };

    core.sort_by(cmp_rec);
    utility.sort_by(cmp_rec);
    off_pool.sort_by(cmp_rec);

    // Keep clean top-10 core & top-10 utility (always keeping any starred/started items beyond 10).
    let trim_bucket = |v: &mut Vec<RecommendedItem>, max_unstarred: usize| {
        let mut kept_unstarred = 0usize;
        v.retain(|r| {
            if r.starred || r.has_owned_parts {
                return true;
            }
            if kept_unstarred < max_unstarred {
                kept_unstarred += 1;
                true
            } else {
                false
            }
        });
    };
    trim_bucket(&mut core, 10);
    trim_bucket(&mut utility, 10);
    off_pool.truncate(40);

    // Early transition fillers (R1..=R10, 400..=1999 gold, n >= 100, positive win delta, not boots/special).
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
            if runs >= 100.0 && pts > 0.0 {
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
        off_pool,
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
