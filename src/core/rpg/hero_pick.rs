//! Opening hero pick recommender (Spec §2.1):
//! - Filters by unlocked heroes minus chosen allies (falls back to all 31 heroes if unlocked set is empty)
//! - Empirical Bayes shrinkage (kappa = 80) on D5 winrate
//! - Ally aura deduplication bonus/penalty
//! - 4D team role gap completion ([前排抗伤, 清兵爆发, 单体输出, 控场保人])

use std::collections::HashSet;

use crate::core::rpg::catalog::RpgCatalogDb;

const EB_KAPPA: f32 = 80.0;
const PRIOR_WR: f32 = 0.42;

const ROLE_GAP_REASONS: [&str; 4] = ["补充前排承伤", "补充清兵爆发", "补充单体输出", "补充控制支援"];

#[derive(Debug, Clone, PartialEq)]
pub struct HeroPickRecommendation {
    pub hero_id: u16,
    pub zh_name: String,
    pub badge: String,
    pub score: f32,
    pub d5_winrate: f32,
    pub short_reason: String,
    pub aura_tags: Vec<String>,
}

/// Recommend top `top_n` heroes for Dark Carnival Act II / Midway of Madness.
pub fn recommend_rpg_heroes(
    db: &RpgCatalogDb,
    unlocked_heroes: &HashSet<u16>,
    chosen_allies: &[u16],
    difficulty_tier: u8,
    top_n: usize,
) -> Vec<HeroPickRecommendation> {
    let chosen_set: HashSet<u16> = chosen_allies.iter().copied().collect();

    // Collect existing ally auras and 4D role coverage
    let mut ally_auras: HashSet<&str> = HashSet::new();
    let mut team_dims = [0.0f32; 4];
    for &aid in chosen_allies {
        if let Some(h) = db.hero(aid) {
            for tag in &h.aura_tags {
                ally_auras.insert(tag.as_str());
            }
            for d in 0..4 {
                team_dims[d] += h.role_dims[d];
            }
        }
    }

    // Find the weakest team role dimension to prioritize gap filling
    let mut weakest_dim = 0usize;
    let mut weakest_val = team_dims[0];
    for d in 1..4 {
        if team_dims[d] < weakest_val {
            weakest_val = team_dims[d];
            weakest_dim = d;
        }
    }

    let use_unlocked_filter = !unlocked_heroes.is_empty();
    let wr_weight = if difficulty_tier >= 5 { 1.0 } else { 0.8 };

    let mut candidates: Vec<(HeroPickRecommendation, f32)> = Vec::new();
    for h in &db.catalog.heroes {
        if chosen_set.contains(&h.hero_id) {
            continue;
        }
        if use_unlocked_filter && !unlocked_heroes.contains(&h.hero_id) {
            continue;
        }

        // 1. Empirical Bayes shrunk winrate
        let g = h.d5_games as f32;
        let wins = h.d5_winrate * g;
        let eb_wr = (wins + PRIOR_WR * EB_KAPPA) / (g + EB_KAPPA);

        // 2. Aura deduplication score
        let mut aura_delta = 0.0f32;
        let mut has_unique_aura = false;
        for tag in &h.aura_tags {
            if ally_auras.contains(tag.as_str()) {
                aura_delta -= 0.045;
            } else {
                aura_delta += 0.025;
                has_unique_aura = true;
            }
        }

        // 3. Concave 4D role gap completion
        let mut role_gain = 0.0f32;
        for d in 0..4 {
            let before = (1.0 + team_dims[d]).ln();
            let after = (1.0 + team_dims[d] + h.role_dims[d]).ln();
            role_gain += (after - before) * 0.06;
        }

        let score = eb_wr * wr_weight + aura_delta + role_gain;

        // Pick a crisp formal reason
        let short_reason = if !chosen_allies.is_empty() && h.role_dims[weakest_dim] >= 0.72 {
            ROLE_GAP_REASONS[weakest_dim].to_string()
        } else if !chosen_allies.is_empty() && has_unique_aura && aura_delta > 0.0 {
            "光环增益互补".to_string()
        } else if !h.short_reason.is_empty() && h.short_reason.chars().count() <= 14 {
            h.short_reason.clone()
        } else if difficulty_tier >= 5 {
            "木偶王难度推荐".to_string()
        } else {
            "开局稳健推荐".to_string()
        };

        candidates.push((
            HeroPickRecommendation {
                hero_id: h.hero_id,
                zh_name: h.zh_name.clone(),
                badge: "可选".to_string(),
                score,
                d5_winrate: eb_wr,
                short_reason,
                aura_tags: h.aura_tags.clone(),
            },
            score,
        ));
    }

    candidates.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.hero_id.cmp(&b.0.hero_id))
    });

    candidates
        .into_iter()
        .take(top_n)
        .enumerate()
        .map(|(i, (mut rec, _))| {
            rec.badge = if i == 0 {
                "推荐".to_string()
            } else {
                "可选".to_string()
            };
            rec
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::rpg::catalog::{RpgCatalog, RpgHeroEntry, RPG_CATALOG_SCHEMA_VERSION};
    use crate::core::rpg::copy_lint::lint_hero_picks;

    #[test]
    fn hero_pick_respects_unlocked_filter_and_aura_dedup() {
        let db = RpgCatalogDb::from_catalog(RpgCatalog {
            schema_version: RPG_CATALOG_SCHEMA_VERSION,
            game_patch: "7.42a".into(),
            updated_at: "2026-12-25".into(),
            attribution: "MIT".into(),
            reroll_base_cost: 150,
            heroes: vec![
                RpgHeroEntry {
                    hero_id: 2,
                    npc_name: "npc_dota_hero_axe".into(),
                    zh_name: "斧王".into(),
                    default_unlocked: true,
                    d5_winrate: 0.54,
                    d5_games: 1200,
                    aura_tags: vec!["护甲".into()],
                    role_dims: [0.95, 0.5, 0.4, 0.8],
                    short_reason: "前排承伤".into(),
                    archetype_ids: vec![],
                    ability_icon_ids: [0; 4],
                },
                RpgHeroEntry {
                    hero_id: 5,
                    npc_name: "npc_dota_hero_crystal_maiden".into(),
                    zh_name: "水晶室女".into(),
                    default_unlocked: true,
                    d5_winrate: 0.55,
                    d5_games: 1200,
                    aura_tags: vec!["回蓝".into()],
                    role_dims: [0.2, 0.8, 0.4, 0.85],
                    short_reason: "回蓝控场".into(),
                    archetype_ids: vec![],
                    ability_icon_ids: [0; 4],
                },
                RpgHeroEntry {
                    hero_id: 35,
                    npc_name: "npc_dota_hero_sniper".into(),
                    zh_name: "狙击手".into(),
                    default_unlocked: false,
                    d5_winrate: 0.62,
                    d5_games: 2000,
                    aura_tags: vec!["攻速".into()],
                    role_dims: [0.1, 0.85, 0.95, 0.2],
                    short_reason: "远程持续输出".into(),
                    archetype_ids: vec![],
                    ability_icon_ids: [0; 4],
                },
            ],
            items: vec![],
            souvenirs: vec![],
            affixes: vec![],
            archetypes: vec![],
        });

        let mut unlocked = HashSet::new();
        unlocked.insert(2);
        unlocked.insert(5);

        // Sniper (35) is locked -> excluded
        let recs = recommend_rpg_heroes(&db, &unlocked, &[5], 5, 3);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].hero_id, 2);
        assert_eq!(recs[0].badge, "推荐");
        assert!(lint_hero_picks(&recs).is_empty());
    }
}
