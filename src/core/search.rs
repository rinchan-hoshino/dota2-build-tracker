use crate::core::model::{HeroData, HeroDb};
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub hero_id: u16,
    pub zh: String,
    pub en: String,
    pub score: i32,
}

fn match_score(hero: &HeroData, q: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(100);
    }
    let zh_l = hero.zh.to_lowercase();
    let en_l = hero.en.to_lowercase();

    // 1. Exact alias / name match (highest priority)
    if zh_l == q || en_l == q {
        return Some(1000);
    }
    for alias in &hero.aliases {
        if alias == q {
            return Some(960);
        }
    }

    // 2. Prefix match on zh / en / alias
    if zh_l.starts_with(q) || en_l.starts_with(q) {
        return Some(820 - (hero.zh.len() as i32).min(40));
    }
    for alias in &hero.aliases {
        if alias.starts_with(q) {
            return Some(780 - (alias.len() as i32).min(40));
        }
    }

    // 3. Substring match
    if zh_l.contains(q) || en_l.contains(q) {
        return Some(620);
    }
    for alias in &hero.aliases {
        if alias.contains(q) {
            return Some(560);
        }
    }

    // 4. Ordered subsequence match for ASCII shorthand (e.g. "am" in "antimage", "inv" in "invoker")
    if q.is_ascii() && q.len() >= 2 {
        let q_bytes = q.as_bytes();
        let hay = en_l.as_bytes();
        let mut qi = 0usize;
        for &b in hay {
            if b == q_bytes[qi] {
                qi += 1;
                if qi == q_bytes.len() {
                    return Some(400 - (hay.len() as i32).min(40));
                }
            }
        }
    }

    None
}

pub fn search_heroes(
    db: &HeroDb,
    query: &str,
    exclude: &HashSet<u16>,
    limit: usize,
) -> Vec<SearchHit> {
    let q = query.trim().to_lowercase();
    let mut hits: Vec<SearchHit> = db
        .matrix
        .heroes
        .iter()
        .filter(|h| !exclude.contains(&h.id))
        .filter_map(|h| {
            let mut score = match_score(h, &q)?;
            // Mild tie-break toward popular heroes when query is empty or tied
            score += ((h.picks as f32).ln_1p() * 2.0) as i32;
            Some(SearchHit {
                hero_id: h.id,
                zh: h.zh.clone(),
                en: h.en.clone(),
                score,
            })
        })
        .collect();

    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.hero_id.cmp(&b.hero_id)));
    hits.truncate(limit);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::MetaMatrix;

    fn sample_db() -> HeroDb {
        HeroDb::from_matrix(MetaMatrix {
            schema_version: 1,
            source: "test".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            heroes: vec![
                HeroData {
                    id: 1,
                    npc: "npc_dota_hero_antimage".into(),
                    en: "Anti-Mage".into(),
                    zh: "敌法师".into(),
                    aliases: vec!["antimage".into(), "df".into(), "am".into(), "敌法".into()],
                    roles_w: [1.0, 0.0, 0.0, 0.0, 0.0],
                    dims: [0.1, 0.3, 0.7, 0.4, 0.9, 0.3],
                    winrate: 0.51,
                    picks: 5000,
                    matchups: vec![],
                },
                HeroData {
                    id: 11,
                    npc: "npc_dota_hero_nevermore".into(),
                    en: "Shadow Fiend".into(),
                    zh: "影魔".into(),
                    aliases: vec!["nevermore".into(), "sf".into(), "ym".into()],
                    roles_w: [0.7, 1.0, 0.0, 0.0, 0.0],
                    dims: [0.2, 0.2, 0.8, 0.9, 0.9, 0.8],
                    winrate: 0.52,
                    picks: 6000,
                    matchups: vec![],
                },
                HeroData {
                    id: 74,
                    npc: "npc_dota_hero_invoker".into(),
                    en: "Invoker".into(),
                    zh: "祈求者".into(),
                    aliases: vec!["invoker".into(), "kael".into(), "卡尔".into(), "ke".into()],
                    roles_w: [0.0, 1.0, 0.0, 0.4, 0.0],
                    dims: [0.8, 0.3, 0.6, 0.9, 0.5, 0.7],
                    winrate: 0.50,
                    picks: 7000,
                    matchups: vec![],
                },
            ],
        })
    }

    #[test]
    fn alias_pinyin_and_chinese_search() {
        let db = sample_db();
        let empty = HashSet::new();

        assert_eq!(search_heroes(&db, "df", &empty, 5)[0].hero_id, 1);
        assert_eq!(search_heroes(&db, "am", &empty, 5)[0].hero_id, 1);
        assert_eq!(search_heroes(&db, "sf", &empty, 5)[0].hero_id, 11);
        assert_eq!(search_heroes(&db, "卡尔", &empty, 5)[0].hero_id, 74);
        assert_eq!(search_heroes(&db, "kael", &empty, 5)[0].hero_id, 74);
    }

    #[test]
    fn excludes_picked_heroes() {
        let db = sample_db();
        let mut ex = HashSet::new();
        ex.insert(1);
        let hits = search_heroes(&db, "df", &ex, 5);
        assert!(!hits.iter().any(|h| h.hero_id == 1));
    }
}
