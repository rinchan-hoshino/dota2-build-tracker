use crate::core::i18n::{tr, Language, UiKey};
use crate::core::midway::data::{Archetype, MidwayDb};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub struct ArchetypeRecommendation {
    pub recommended: Archetype,
    pub available: Vec<Archetype>,
    pub scores: BTreeMap<Archetype, f32>,
    /// Concise plain-Chinese rationale explaining why this archetype is recommended.
    pub reason_zh: String,
    /// True if both teammates and initial souvenirs were missing (partial info note).
    pub partial_info: bool,
}

/// Storage key for per-(hero, role-archetype) legacy Star list.
pub fn star_bucket_key(hero_npc: &str, arch: Archetype) -> String {
    format!("{}|{}", hero_npc.trim().to_ascii_lowercase(), arch.key())
}

/// Storage key for per-(hero, exact build archetype ID) independent Star list.
/// Isolates multiple archetypes that share the same role enum (e.g. Sniper Headshot vs Concussive Grenade).
pub fn star_bucket_key_for_id(hero_npc: &str, arch_id: &str, fallback_arch: Archetype) -> String {
    let trimmed = arch_id.trim();
    if trimmed.is_empty() {
        star_bucket_key(hero_npc, fallback_arch)
    } else {
        format!("{}|{}", hero_npc.trim().to_ascii_lowercase(), trimmed)
    }
}

/// Recommend the best starting archetype for `hero_npc` given known teammates and souvenirs.
/// Invalid archetypes for this hero are excluded.
pub fn recommend_archetype(
    db: &MidwayDb,
    hero_npc: &str,
    teammates: &[String],
    souvenirs: &[String],
) -> ArchetypeRecommendation {
    let Some(hero) = db.hero(hero_npc) else {
        return ArchetypeRecommendation {
            recommended: Archetype::Physical,
            available: vec![Archetype::Physical],
            scores: BTreeMap::from([(Archetype::Physical, 0.0)]),
            reason_zh: tr(Language::ZhCn, UiKey::MidwayArchSelectHero).to_string(),
            partial_info: true,
        };
    };

    let available = if hero.archetypes.is_empty() {
        vec![Archetype::Physical]
    } else {
        hero.archetypes.clone()
    };

    // Analyze teammate roles
    let mut mate_front = 0usize;
    let mut mate_phys = 0usize;
    let mut mate_magic = 0usize;
    let mut mate_heal = 0usize;
    for m in teammates {
        if let Some(mh) = db.hero(m) {
            match mh.role.as_str() {
                "front" => mate_front += 1,
                "rphys" => mate_phys += 1,
                "magic" => mate_magic += 1,
                "heal" => mate_heal += 1,
                _ => {}
            }
        }
    }

    let mut scores = BTreeMap::new();
    let mut best_arch = available[0];
    let mut best_score = f32::NEG_INFINITY;
    let mut best_souv_note: Option<String> = None;
    let mut best_team_note: Option<&'static str> = None;

    for (idx, &arch) in available.iter().enumerate() {
        // 1. Base archetype cleared-run share affinity for this hero
        let mut item_sum = 0.0f32;
        let mut item_w = 0.0f32;
        for (item_id, &(share_pct, runs)) in &hero.item_stats {
            if runs < 15.0 {
                continue;
            }
            if let Some(it) = db.item(item_id) {
                if it.cost >= 2000 && it.archetypes.contains(&arch) {
                    let w = (runs / (runs + 60.0)).min(1.0);
                    item_sum += (share_pct * 0.10).clamp(0.0, 5.0) * w;
                    item_w += w;
                }
            }
        }
        // Slight primary-order tie-breaker (0.4 -> 0.0) so default hero identity wins close ties
        let base_win = if item_w > 0.0 {
            (item_sum / item_w) + (0.4 - 0.15 * idx as f32).max(0.0)
        } else {
            0.4 - 0.15 * idx as f32
        };

        // 2. Teammate composition gap bonus
        let mut team_gap = 0.0f32;
        let mut team_note: Option<&'static str> = None;
        if !teammates.is_empty() {
            match arch {
                Archetype::Frontline => {
                    if mate_front == 0 {
                        team_gap += 2.5;
                        team_note = Some(tr(Language::ZhCn, UiKey::MidwayArchTeamFrontline));
                    } else if mate_front >= 2 {
                        team_gap -= 1.2;
                    }
                }
                Archetype::Physical => {
                    if mate_phys == 0 {
                        team_gap += 1.8;
                        team_note = Some(tr(Language::ZhCn, UiKey::MidwayArchTeamPhysical));
                    } else if mate_phys >= 2 {
                        team_gap -= 1.0;
                    }
                }
                Archetype::Magic => {
                    if mate_magic == 0 {
                        team_gap += 1.8;
                        team_note = Some(tr(Language::ZhCn, UiKey::MidwayArchTeamMagic));
                    } else if mate_phys >= 2 {
                        team_gap += 1.2;
                        team_note = Some(tr(Language::ZhCn, UiKey::MidwayArchTeamMagic));
                    }
                }
                Archetype::Support => {
                    if mate_heal == 0 {
                        team_gap += 2.0;
                        team_note = Some(tr(Language::ZhCn, UiKey::MidwayArchTeamHeal));
                    } else if mate_heal >= 2 {
                        team_gap -= 2.0;
                    }
                }
            }
        }

        // 3. Souvenir affinity bonus
        let mut souv_fit = 0.0f32;
        let mut matched_souv_name: Option<String> = None;
        for sid in souvenirs {
            if let Some(s) = db.souvenir(sid) {
                if s.archetypes.contains(&arch) {
                    let bonus = 1.6 + db.souv_utility(&hero.npc, &s.short).clamp(0.0, 2.0) * 0.5;
                    souv_fit += bonus;
                    if matched_souv_name.is_none() {
                        matched_souv_name = Some(s.zh.clone());
                    }
                }
            }
        }
        souv_fit = souv_fit.min(4.0);

        let total = base_win + team_gap + souv_fit;
        scores.insert(arch, total);
        if total > best_score {
            best_score = total;
            best_arch = arch;
            best_souv_note = matched_souv_name;
            best_team_note = team_note;
        }
    }

    let partial_info = teammates.is_empty() && souvenirs.is_empty();
    let souv_prefix = tr(Language::ZhCn, UiKey::MidwayArchSouvFitPrefix);
    let fill_prefix = tr(Language::ZhCn, UiKey::MidwayArchFillTeamPrefix);
    let reason_zh = match (best_souv_note, best_team_note) {
        (Some(sn), Some(tn)) => format!("{souv_prefix}{sn} · {fill_prefix}{tn}"),
        (Some(sn), None) => format!("{souv_prefix}{sn}"),
        (None, Some(tn)) => format!("{fill_prefix}{tn}"),
        (None, None) => {
            if partial_info {
                tr(Language::ZhCn, UiKey::MidwayArchBestSingleWr).to_string()
            } else {
                tr(Language::ZhCn, UiKey::MidwayArchBestHighDiffWr).to_string()
            }
        }
    };

    ArchetypeRecommendation {
        recommended: best_arch,
        available,
        scores,
        reason_zh,
        partial_info,
    }
}
