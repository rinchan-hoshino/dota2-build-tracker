use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use flate2::read::GzDecoder;
use dbt::core::midway::data::{
    ArchItemStat, Archetype, HeroBuildArchetype, ItemCategory, MidwayAffix, MidwayHero, MidwayItem,
    MidwaySouvenir, NeutralBuildArchetype,
};
use serde::Deserialize;

pub const DEFAULT_HIGH_DIFF_LEAN_PATH: &str = "data/high_diff_lean.jsonl.gz";

const UNIVERSAL_NOISE_ITEMS: &[&str] = &[
    "item_power_treads",
    "item_phase_boots",
    "item_arcane_boots",
    "item_tranquil_boots",
    "item_travel_boots",
    "item_guardian_greaves",
    "item_boots_of_bearing",
    "item_boots",
    "item_black_king_bar",
    "item_blink",
    "item_aegis",
    "item_ultimate_scepter",
    // Unfinished stepping stones
    "item_lesser_crit",
    "item_maelstrom",
    "item_dragon_lance",
    "item_yasha",
    "item_kaya",
    "item_sange",
    "item_hyperstone",
    "item_demon_edge",
    "item_mithril_hammer",
    "item_ultimate_orb",
    "item_mystic_staff",
    "item_reaver",
    "item_eagle",
    "item_sacred_relic",
    "item_specialist_array",
    "item_specialists_array",
];

#[derive(Deserialize)]
struct LeanMatch {
    #[allow(dead_code)]
    id: String,
    #[allow(dead_code)]
    d: i32,
    w: u8,
    mr: i32,
    p: Vec<LeanPlayer>,
}

#[derive(Deserialize)]
struct LeanPlayer {
    h: String,
    fi: Vec<String>,
    #[serde(default)]
    fr: HashMap<String, i32>,
    #[serde(default)]
    a: HashMap<String, u32>,
    #[serde(default)]
    s: Vec<String>,
    #[serde(default)]
    dp: Option<String>,
    #[serde(default)]
    so: Vec<String>,
    #[serde(default)]
    ps: String,
    #[serde(default)]
    nw: i32,
}

struct PlayerRec {
    hero: String,
    win: bool,
    mr: i32,
    fi: Vec<String>,
    fr: HashMap<String, i32>,
    augs: HashMap<String, u32>,
    souvs: Vec<String>,
    dp: Option<String>,
    so: Vec<String>,
    ps: String,
    nw: i32,
}

struct XorShift64(u64);
impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        (self.next_u64() as usize) % bound
    }
    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

fn is_noise_item(id: &str) -> bool {
    UNIVERSAL_NOISE_ITEMS.contains(&id)
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

fn norm(a: &[f32]) -> f32 {
    dot(a, a).sqrt()
}

fn normalize_rows(rows: &[Vec<f32>]) -> Vec<Vec<f32>> {
    rows.iter()
        .map(|r| {
            let n = norm(r).max(1e-9);
            r.iter().map(|v| v / n).collect()
        })
        .collect()
}

fn cosine_kmeans(xn: &[Vec<f32>], k: usize, n_init: usize, max_iter: usize) -> (Vec<usize>, Vec<Vec<f32>>) {
    let n = xn.len();
    let d = xn.first().map(|r| r.len()).unwrap_or(0);
    let mut rng = XorShift64(0x9E37_79B9_7F4A_7C15 ^ (k as u64 * 1337));
    let mut best_inertia = f64::NEG_INFINITY;
    let mut best_labels = vec![0usize; n];
    let mut best_centers = vec![vec![0.0f32; d]; k];

    for _ in 0..n_init {
        let mut c_idx = Vec::with_capacity(k);
        c_idx.push(rng.next_usize(n));
        while c_idx.len() < k {
            let mut dists = vec![0.0f64; n];
            let mut sum = 0.0f64;
            for i in 0..n {
                let mut max_sim = -1.0f32;
                for &ci in &c_idx {
                    let s = dot(&xn[i], &xn[ci]);
                    if s > max_sim {
                        max_sim = s;
                    }
                }
                let dist = (1.0 - max_sim).max(0.0) as f64;
                let w = dist * dist;
                dists[i] = w;
                sum += w;
            }
            if sum <= 1e-12 {
                c_idx.push(rng.next_usize(n));
            } else {
                let target = rng.next_f64() * sum;
                let mut acc = 0.0;
                let mut picked = n - 1;
                for (i, &w) in dists.iter().enumerate() {
                    acc += w;
                    if acc >= target {
                        picked = i;
                        break;
                    }
                }
                c_idx.push(picked);
            }
        }

        let mut centers: Vec<Vec<f32>> = c_idx.iter().map(|&i| xn[i].clone()).collect();
        let mut labels = vec![0usize; n];

        for _ in 0..max_iter {
            let mut changed = false;
            for i in 0..n {
                let mut best_c = 0;
                let mut best_s = f32::NEG_INFINITY;
                for c in 0..k {
                    let s = dot(&xn[i], &centers[c]);
                    if s > best_s {
                        best_s = s;
                        best_c = c;
                    }
                }
                if labels[i] != best_c {
                    labels[i] = best_c;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
            let mut sums = vec![vec![0.0f32; d]; k];
            let mut cnts = vec![0usize; k];
            for (i, &lb) in labels.iter().enumerate() {
                cnts[lb] += 1;
                for j in 0..d {
                    sums[lb][j] += xn[i][j];
                }
            }
            for c in 0..k {
                if cnts[c] > 0 {
                    let inv = 1.0 / (cnts[c] as f32);
                    for j in 0..d {
                        sums[c][j] *= inv;
                    }
                    let cn = norm(&sums[c]).max(1e-9);
                    for j in 0..d {
                        centers[c][j] = sums[c][j] / cn;
                    }
                }
            }
        }

        let inertia: f64 = labels
            .iter()
            .enumerate()
            .map(|(i, &lb)| dot(&xn[i], &centers[lb]) as f64)
            .sum();
        if inertia > best_inertia {
            best_inertia = inertia;
            best_labels = labels;
            best_centers = centers;
        }
    }

    (best_labels, best_centers)
}

fn approx_cosine_silhouette(xn: &[Vec<f32>], labels: &[usize], max_sample: usize) -> f32 {
    let n = xn.len();
    let step = (n / max_sample).max(1);
    let sample: Vec<usize> = (0..n).step_by(step).take(max_sample).collect();
    let m = sample.len();
    if m < 4 {
        return 0.0;
    }
    let uniq: Vec<usize> = {
        let mut s: Vec<usize> = sample.iter().map(|&i| labels[i]).collect();
        s.sort_unstable();
        s.dedup();
        s
    };
    if uniq.len() < 2 {
        return 0.0;
    }

    let mut sil_sum = 0.0f64;
    let mut sil_cnt = 0usize;
    for &i in &sample {
        let ci = labels[i];
        let mut a_sum = 0.0f64;
        let mut a_cnt = 0usize;
        let mut b_sums: HashMap<usize, (f64, usize)> = HashMap::new();
        for &j in &sample {
            if i == j {
                continue;
            }
            let dist = (1.0 - dot(&xn[i], &xn[j])).clamp(0.0, 2.0) as f64;
            let cj = labels[j];
            if cj == ci {
                a_sum += dist;
                a_cnt += 1;
            } else {
                let e = b_sums.entry(cj).or_insert((0.0, 0));
                e.0 += dist;
                e.1 += 1;
            }
        }
        if a_cnt == 0 || b_sums.is_empty() {
            continue;
        }
        let a = a_sum / a_cnt as f64;
        let b = b_sums
            .values()
            .map(|&(s, c)| s / c.max(1) as f64)
            .fold(f64::INFINITY, f64::min);
        sil_sum += (b - a) / a.max(b).max(1e-9);
        sil_cnt += 1;
    }
    if sil_cnt == 0 {
        0.0
    } else {
        (sil_sum / sil_cnt as f64) as f32
    }
}

fn infer_role_archetype(
    hero: &MidwayHero,
    top_items: &[String],
    items_map: &HashMap<String, &MidwayItem>,
) -> Archetype {
    let mut scores: HashMap<Archetype, f32> = HashMap::new();
    for (rank, iid) in top_items.iter().take(6).enumerate() {
        let w = 1.0 / (1.0 + rank as f32 * 0.25);
        if let Some(it) = items_map.get(iid) {
            for &a in &it.core_archetypes {
                *scores.entry(a).or_insert(0.0) += w * 1.5;
            }
            for &a in &it.utility_archetypes {
                *scores.entry(a).or_insert(0.0) += w * 0.5;
            }
        }
    }
    let mut best = hero.archetypes.first().copied().unwrap_or(Archetype::Physical);
    let mut best_s = f32::NEG_INFINITY;
    for &a in &Archetype::ALL {
        let mut s = scores.get(&a).copied().unwrap_or(0.0);
        if hero.archetypes.contains(&a) {
            s += 0.35;
        }
        if s > best_s {
            best_s = s;
            best = a;
        }
    }
    best
}

fn ability_prefix_zh(affix_zh: &str) -> String {
    let raw = affix_zh.split('·').next().unwrap_or(affix_zh).trim();
    let base: String = raw
        .chars()
        .filter(|c| {
            !c.is_whitespace()
                && !c.is_ascii_digit()
                && !matches!(
                    *c,
                    '！' | '!' | '？' | '?' | '：' | ':' | '，' | ',' | '。' | '.' | '（' | '）' | '(' | ')'
                )
        })
        .collect();
    // Natural semantic 2-4 char short names for abilities > 4 chars (NEVER blind char truncation)
    let mapped = match base.as_str() {
        "狂战士之吼" => "狂战怒吼",
        "狂战士之怒" => "狂战之怒",
        "舒格斯尖啸" => "法系尖啸",
        "压倒性优势" => "压倒优势",
        "格斗士集结" => "格斗集结",
        "热血竞技场" => "热血擂台",
        "天光现世" => "天光前排",
        "神灭斩" => "法系神灭",
        "炽魂" => "物理炽魂",
        "暗影冲刺" => "暗影冲刺",
        "集中火力" => "集中火力",
        "感应地雷" => "感应地雷",
        "热血战魂" => "热血战魂",
        "风暴双雄" => "风暴双雄",
        "闪光幽魂" => "闪光幽魂",
        "反击螺旋" => "反击螺旋",
        "寰宇魔物" => "寰宇魔物",
        "极寒领域" => "极寒领域",
        "离子外壳" => "离子外壳",
        "战神迅矛" => "战神迅矛",
        "神之谴戒" => "神之谴戒",
        "神枪在手" => "神枪在手",
        "天命之雨" => "天命之雨",
        "涤罪之焰" => "涤罪之焰",
        "虚妄之诺" => "虚妄之诺",
        "死亡旋风" => "死亡旋风",
        "锯齿飞轮" => "锯齿飞轮",
        "怒意狂击" => "怒意狂击",
        "震撼大地" => "震撼大地",
        "恶性瘟疫" => "恶性瘟疫",
        "瘟疫守卫" => "瘟疫守卫",
        "内在优势" => "内在优势",
        "太虚之径" => "太虚之径",
        "巨腹闪电" | "巨腹闪电战" => "巨腹闪电",
        "大屿灵药" => "大屿灵药",
        "查克拉魔法" => "查克拉",
        "霹雳铁手" => "霹雳铁手",
        "旋风飞斧近战" | "旋风飞斧远程" | "旋风飞斧" => "旋风飞斧",
        "战斗专注" => "战斗专注",
        "蛙力千钧" => "蛙力千钧",
        "动人之舐" => "动人之舐",
        "致盲之光" => "致盲之光",
        "回音重斩" => "回音重斩",
        "弹无虚发" => "弹无虚发",
        other => other,
    };
    let mut cleaned = mapped.to_string();
    if cleaned.chars().count() > 4 {
        // Remove structural particles (`之`/`的`/`性`) before shortening instead of leaving dangling words
        let compact: String = cleaned
            .chars()
            .filter(|c| *c != '之' && *c != '的' && *c != '性')
            .collect();
        if (2..=4).contains(&compact.chars().count()) {
            cleaned = compact;
        } else {
            // Take the last 4 chars (usually the noun phrase) rather than cutting mid-word at front
            let chars: Vec<char> = compact.chars().collect();
            let start = chars.len().saturating_sub(4);
            cleaned = chars[start..].iter().collect();
        }
    }
    while cleaned.ends_with('之') || cleaned.ends_with('的') {
        cleaned.pop();
    }
    cleaned
}

fn has_repeated_bigram(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() < 4 {
        return false;
    }
    for i in 0..=(chars.len() - 4) {
        if chars[i] == chars[i + 2] && chars[i + 1] == chars[i + 3] {
            return true;
        }
    }
    false
}

fn disambiguate_archetype_name(
    base_name: &str,
    role: Archetype,
    ranked_hero_augs: &[(String, String, f32)],
    top_items: &[String],
    used_names: &mut HashSet<String>,
) -> String {
    if used_names.insert(base_name.to_string()) {
        return base_name.to_string();
    }

    // 1. Prefer the cluster's next distinct complete official hero skill name (ZERO char slicing!)
    for (_, aug_zh, _) in ranked_hero_augs {
        let cand = ability_prefix_zh(aug_zh);
        let len = cand.chars().count();
        if (2..=4).contains(&len)
            && !has_repeated_bigram(&cand)
            && !cand.ends_with('之')
            && !cand.ends_with('的')
            && used_names.insert(cand.clone())
        {
            return cand;
        }
    }

    // 2. If all hero skills are already taken, fall back to complete 4-char playstyle names (never slice `base_name`).
    let mut fallbacks: Vec<&str> = Vec::new();
    if top_items
        .iter()
        .take(3)
        .any(|i| i == "item_octarine_core" || i == "item_refresher" || i == "item_dc_spell_prism")
    {
        fallbacks.push("冷却法核");
    }
    if top_items
        .iter()
        .take(3)
        .any(|i| i == "item_greater_crit" || i == "item_revenants_brooch" || i == "item_echo_sabre")
    {
        fallbacks.push("连击暴击");
    }
    if top_items
        .iter()
        .take(3)
        .any(|i| i == "item_mjollnir" || i == "item_moon_shard" || i == "item_butterfly")
    {
        fallbacks.push("攻速爆发");
    }
    if top_items
        .iter()
        .take(3)
        .any(|i| i == "item_heart" || i == "item_shivas_guard" || i == "item_blade_mail")
    {
        fallbacks.push("前排承伤");
    }
    match role {
        Archetype::Physical => fallbacks.extend(["物理输出", "爆发核心", "持续输出", "攻速核心"]),
        Archetype::Magic => fallbacks.extend(["法系输出", "法核爆发", "技能冷却", "法伤核心"]),
        Archetype::Frontline => fallbacks.extend(["前排核心", "承伤反打", "团队前排", "续航承伤"]),
        Archetype::Support => fallbacks.extend(["团队辅助", "功能辅助", "光环辅助", "辅助核心"]),
    }
    for cand in fallbacks {
        if used_names.insert(cand.to_string()) {
            return cand.to_string();
        }
    }
    base_name.to_string()
}

fn clean_archetype_name(
    hero_short: &str,
    role: Archetype,
    top_aug_id: &str,
    top_aug_zh: &str,
    top_items: &[String],
) -> (String, String) {
    // Explicit high-clarity names for well-known heroes & signature playstyles
    let explicit: Option<(&str, &str)> = match hero_short {
        "kunkka" => {
            if top_aug_id.contains("tidebringer") || top_items.iter().take(3).any(|i| i == "item_echo_sabre" || i == "item_greater_crit") {
                Some(("phys_tidebringer", "物理水刀"))
            } else {
                Some(("magic_ghostship", "法系鬼船"))
            }
        }
        "hoodwink" => {
            if top_aug_id.contains("sharpshooter") {
                Some(("magic_sharpshooter", "一箭穿心"))
            } else if top_aug_id.contains("bushwhack") || top_aug_id.contains("bushwack") {
                Some(("ctrl_bushwhack", "野地奇袭"))
            } else {
                Some(("phys_acorn", "物理爆栗"))
            }
        }
        "lina" => {
            if top_aug_id.contains("fiery_soul") || role == Archetype::Physical {
                Some(("phys_fiery", "物理炽魂"))
            } else {
                Some(("magic_laguna", "法系神灭"))
            }
        }
        "mirana" => {
            if top_aug_id.contains("starfall") || role == Archetype::Magic {
                Some(("magic_starfall", "法系群星"))
            } else {
                Some(("phys_leap", "物理跳跃"))
            }
        }
        "gyrocopter" => {
            if top_aug_id.contains("call_down") || top_aug_id.contains("homing") || role == Archetype::Magic {
                Some(("magic_missile", "法系飞弹"))
            } else {
                Some(("phys_flak", "物理火炮"))
            }
        }
        "dawnbreaker" => {
            if top_aug_id.contains("solar_guardian") || role == Archetype::Frontline || role == Archetype::Support {
                Some(("front_solar", "天光前排"))
            } else {
                Some(("phys_luminosity", "物理辉光"))
            }
        }
        "dazzle" => {
            if role == Archetype::Physical || top_aug_id.contains("weave") {
                Some(("phys_weave", "物理编织"))
            } else if role == Archetype::Magic {
                Some(("magic_poison", "法系暗影"))
            } else {
                Some(("supp_grave", "辅助薄葬"))
            }
        }
        "snapfire" => Some(("phys_shredder", "霹雳铁手")),
        "kez" => {
            if top_aug_id.contains("sai")
                || top_aug_id.contains("falcon")
                || top_items.iter().take(3).any(|i| i == "item_mjollnir" || i == "item_skadi")
            {
                Some(("phys_sai", "影武双钗"))
            } else {
                Some(("phys_katana", "影武长刀"))
            }
        }
        "marci" => Some(("phys_unleash", "物理怒拳")),
        "invoker" => Some(("magic_alacrity", "法系灵动")),
        _ => None,
    };

    if let Some((slug, zh)) = explicit {
        return (format!("{hero_short}_{slug}"), zh.to_string());
    }

    // Generic deterministic 3-4 char name from dominant skill augment + role
    let abil = ability_prefix_zh(top_aug_zh);
    let zh = if !abil.is_empty() && abil.chars().count() >= 2 {
        abil
    } else {
        match role {
            Archetype::Physical => "物理输出".to_string(),
            Archetype::Magic => "法系输出".to_string(),
            Archetype::Frontline => "前排承伤".to_string(),
            Archetype::Support => "团队辅助".to_string(),
        }
    };
    let slug_tail: String = top_aug_id
        .split('_')
        .take(3)
        .collect::<Vec<_>>()
        .join("_");
    let slug = if slug_tail.is_empty() {
        format!("{hero_short}_{}", role.key())
    } else {
        format!("{hero_short}_{slug_tail}")
    };
    (slug, zh)
}

/// Mine 1..=3 distinct gameplay-nature high-difficulty archetypes for every hero in `heroes`
/// plus cross-hero high-winrate neutral souvenir archetypes (`NeutralBuildArchetype`).
pub fn mine_all_hero_archetypes(
    lean_path: &Path,
    heroes: &mut [MidwayHero],
    items: &[MidwayItem],
    affixes: &[MidwayAffix],
    souvenirs: &[MidwaySouvenir],
) -> Result<Vec<NeutralBuildArchetype>, String> {
    if !lean_path.is_file() {
        return Err(format!(
            "High-diff lean snapshot not found: {}",
            lean_path.display()
        ));
    }

    let items_map: HashMap<String, &MidwayItem> =
        items.iter().map(|it| (it.id.clone(), it)).collect();
    let affixes_map: HashMap<String, &MidwayAffix> =
        affixes.iter().map(|a| (a.short.clone(), a)).collect();
    let souvs_map: HashMap<String, &MidwaySouvenir> =
        souvenirs.iter().map(|s| (s.short.clone(), s)).collect();

    let file = File::open(lean_path)
        .map_err(|e| format!("open {}: {e}", lean_path.display()))?;
    let reader = BufReader::new(GzDecoder::new(file));

    let mut by_hero: HashMap<String, Vec<PlayerRec>> = HashMap::new();
    let mut total_matches = 0usize;
    let mut total_players = 0usize;

    for line in reader.lines() {
        let line = line.map_err(|e| format!("read lean line: {e}"))?;
        if line.is_empty() {
            continue;
        }
        let Ok(m) = serde_json::from_str::<LeanMatch>(&line) else {
            continue;
        };
        total_matches += 1;
        let win = m.w != 0;
        for p in m.p {
            total_players += 1;
            let hero = p.h.clone();
            by_hero.entry(hero.clone()).or_default().push(PlayerRec {
                hero,
                win,
                mr: m.mr,
                fi: p.fi,
                fr: p.fr,
                augs: p.a,
                souvs: p.s,
                dp: p.dp,
                so: p.so,
                ps: p.ps,
                nw: p.nw,
            });
        }
    }

    println!(
        "Mining 31-hero & neutral archetypes from {} ({} matches, {} high-diff player-matches)...",
        lean_path.display(),
        total_matches,
        total_players
    );

    // Identify neutral souvenirs (observed on >= 10 distinct heroes)
    let mut souv_heroes: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (h_npc, recs) in &by_hero {
        for r in recs {
            if let Some(dp) = &r.dp {
                souv_heroes.entry(dp.as_str()).or_default().insert(h_npc.as_str());
            }
            for s in &r.souvs {
                souv_heroes.entry(s.as_str()).or_default().insert(h_npc.as_str());
            }
        }
    }
    let neutral_souv_set: HashSet<String> = souv_heroes
        .iter()
        .filter(|(_, hs)| hs.len() >= 10)
        .map(|(s, _)| (*s).to_string())
        .collect();

    for hero in heroes.iter_mut() {
        let Some(recs) = by_hero.get(&hero.npc) else {
            continue;
        };
        let built = mine_single_hero(hero, recs, &items_map, &affixes_map, &neutral_souv_set);
        hero.build_archetypes = built;
    }

    let neutral_archetypes = mine_neutral_archetypes(
        &by_hero,
        &neutral_souv_set,
        &items_map,
        &affixes_map,
        &souvs_map,
    );

    println!(
        "Mined {} cross-hero neutral archetypes: {:?}",
        neutral_archetypes.len(),
        neutral_archetypes
            .iter()
            .map(|n| format!(
                "{}({} R0={:.1}% lift={:+.1}pp N={})",
                n.name_zh, n.souvenir_short, n.r0_win_rate, n.hero_adj_lift, n.sample_n
            ))
            .collect::<Vec<_>>()
    );

    Ok(neutral_archetypes)
}

fn mine_single_hero(
    hero: &MidwayHero,
    recs: &[PlayerRec],
    items_map: &HashMap<String, &MidwayItem>,
    affixes_map: &HashMap<String, &MidwayAffix>,
    neutral_souv_set: &HashSet<String>,
) -> Vec<HeroBuildArchetype> {
    let valid: Vec<&PlayerRec> = recs
        .iter()
        .filter(|r| r.mr >= 8 && r.fi.len() >= 2)
        .collect();
    if valid.len() < 60 {
        return Vec::new();
    }
    let n = valid.len();

    // Build skeleton_v2 feature matrix
    let mut doc_cnt: HashMap<String, usize> = HashMap::new();
    let mut row_feats: Vec<HashMap<String, f32>> = Vec::with_capacity(n);

    for r in &valid {
        let mut f: HashMap<String, f32> = HashMap::new();
        for iid in &r.fi {
            if is_noise_item(iid) {
                continue;
            }
            let rd = r.fr.get(iid).copied().unwrap_or(14);
            let it = items_map.get(iid);
            let is_ant = it.is_some_and(|x| x.category == ItemCategory::Antique);
            let cost = it.map(|x| x.cost).unwrap_or(0);
            let w = if rd <= 10 {
                1.6
            } else if rd == 11 {
                1.0
            } else if is_ant || cost >= 5500 {
                0.25
            } else {
                0.55
            };
            f.insert(format!("I:{iid}"), w);
        }
        let hero_prefix = format!("{}_", hero.short);
        for (aid, &cnt) in &r.augs {
            let is_hero_aug = affixes_map
                .get(aid)
                .is_some_and(|a| a.hero == hero.npc)
                || aid.starts_with(&hero_prefix);
            if is_hero_aug {
                f.insert(format!("A:{aid}"), 1.25 * (cnt.min(2) as f32));
            }
        }
        if !r.ps.is_empty() {
            f.insert(format!("S:{}", r.ps), 1.1);
        }
        for k in f.keys() {
            *doc_cnt.entry(k.clone()).or_insert(0) += 1;
        }
        row_feats.push(f);
    }

    let min_df = (n * 25 / 1000).max(10);
    let max_df = n * 85 / 100;
    let mut vocab: Vec<String> = doc_cnt
        .iter()
        .filter(|(_, &c)| c >= min_df && c <= max_df)
        .map(|(k, _)| k.clone())
        .collect();
    vocab.sort();
    let v2i: HashMap<&str, usize> = vocab
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();

    let idf: Vec<f32> = vocab
        .iter()
        .map(|k| (((n as f64) + 1.0) / ((doc_cnt[k] as f64) + 1.0)).ln() as f32 + 0.5)
        .collect();

    let mut x_all: Vec<Vec<f32>> = Vec::with_capacity(n);
    let mut kept_recs: Vec<&PlayerRec> = Vec::with_capacity(n);
    for (rec, f) in valid.into_iter().zip(row_feats.into_iter()) {
        let mut row = vec![0.0f32; vocab.len()];
        for (k, val) in f {
            if let Some(&j) = v2i.get(k.as_str()) {
                row[j] = val * idf[j];
            }
        }
        if norm(&row) > 1e-6 {
            x_all.push(row);
            kept_recs.push(rec);
        }
    }

    if kept_recs.is_empty() {
        return Vec::new();
    }
    let xn_all = normalize_rows(&x_all);

    // Stage 1: Mature runs (mr >= 14 && >= 3 finished items) for clean centroid discovery
    let mature_indices: Vec<usize> = kept_recs
        .iter()
        .enumerate()
        .filter(|(_, r)| r.mr >= 14 && r.fi.len() >= 3)
        .map(|(i, _)| i)
        .collect();
    let xn_mat: Vec<Vec<f32>> = if mature_indices.len() >= 80 {
        mature_indices.iter().map(|&i| xn_all[i].clone()).collect()
    } else {
        xn_all.clone()
    };

    let mut best_k = 1usize;
    let mut best_sil = 0.065f32;
    let mut best_centers: Option<Vec<Vec<f32>>> = None;

    for k in 2..=4 {
        if xn_mat.len() < k * 40 {
            continue;
        }
        let (m_labels, centers) = cosine_kmeans(&xn_mat, k, 10, 35);
        let mut cnts = vec![0usize; k];
        for &lb in &m_labels {
            cnts[lb] += 1;
        }
        let min_share = (*cnts.iter().min().unwrap_or(&0) as f32) / (xn_mat.len() as f32);
        let sil = approx_cosine_silhouette(&xn_mat, &m_labels, 900);
        if min_share >= 0.12 && sil > best_sil {
            best_sil = sil;
            best_k = k;
            best_centers = Some(centers);
        }
    }

    // Stage 2: Project ALL kept runs (including R8-R13 losses) onto discovered centroids
    let mut labels: Vec<usize> = if let Some(centers) = &best_centers {
        xn_all
            .iter()
            .map(|row| {
                let mut best_c = 0;
                let mut best_s = f32::NEG_INFINITY;
                for (c, cen) in centers.iter().enumerate() {
                    let s = dot(row, cen);
                    if s > best_s {
                        best_s = s;
                        best_c = c;
                    }
                }
                best_c
            })
            .collect()
    } else {
        vec![0usize; kept_recs.len()]
    };

    // Stage 3: Same-nature gameplay merger (eliminates duplicate shoe/single-augment subclusters,
    // e.g. Hoodwink C1+C3 physical acorn, Windranger 4x same-skeleton clusters, Troll 4x shoe variants)
    // while strictly preserving genuine secondary archetypes with distinct skills, souvenirs, or damage roles.
    if best_k > 1 {
        labels = merge_same_nature_clusters(
            hero,
            &kept_recs,
            labels,
            best_k,
            items_map,
            affixes_map,
            neutral_souv_set,
        );
    }

    // Re-index cluster IDs densely 0..M
    let mut uniq_ids: Vec<usize> = labels.clone();
    uniq_ids.sort_unstable();
    uniq_ids.dedup();
    let id_remap: HashMap<usize, usize> = uniq_ids
        .iter()
        .enumerate()
        .map(|(new_id, &old_id)| (old_id, new_id))
        .collect();
    for lb in &mut labels {
        *lb = id_remap[lb];
    }
    let m = uniq_ids.len();

    // Build HeroBuildArchetype for each cluster (opening_souvenirs populated AFTER sorting by WR)
    let mut out_with_cluster: Vec<(usize, HeroBuildArchetype)> = Vec::with_capacity(m);
    let mut used_names: HashSet<String> = HashSet::new();

    for c in 0..m {
        let c_recs: Vec<&PlayerRec> = kept_recs
            .iter()
            .zip(labels.iter())
            .filter(|(_, &lb)| lb == c)
            .map(|(&r, _)| r)
            .collect();
        let cn = c_recs.len();
        if cn == 0 {
            continue;
        }
        let c_wins = c_recs.iter().filter(|r| r.win).count();
        let c_wr = c_wins as f32 / cn as f32;

        // Equal-wealth quintiles WITHIN this archetype
        let mut nws: Vec<i32> = c_recs.iter().map(|r| r.nw).collect();
        nws.sort_unstable();
        let q_bounds = [
            nws[(cn / 5).min(cn - 1)],
            nws[(cn * 2 / 5).min(cn - 1)],
            nws[(cn * 3 / 5).min(cn - 1)],
            nws[(cn * 4 / 5).min(cn - 1)],
        ];
        let q_of = |nw: i32| -> usize {
            for (qi, &b) in q_bounds.iter().enumerate() {
                if nw <= b {
                    return qi;
                }
            }
            4
        };
        let mut q_tot = [0usize; 5];
        let mut q_win = [0usize; 5];
        for r in &c_recs {
            let qi = q_of(r.nw);
            q_tot[qi] += 1;
            if r.win {
                q_win[qi] += 1;
            }
        }
        let q_wr: [f32; 5] = std::array::from_fn(|qi| {
            if q_tot[qi] > 0 {
                q_win[qi] as f32 / q_tot[qi] as f32
            } else {
                c_wr
            }
        });

        // Per-item natural stats across ALL recommendable finished items (including BKB/Blink/utility items
        // so the right-hand Utility column has exact high-difficulty pick_rate & sample_n).
        let mut it_recs: HashMap<&str, Vec<&PlayerRec>> = HashMap::new();
        for r in &c_recs {
            for iid in &r.fi {
                let Some(it) = items_map.get(iid) else {
                    continue;
                };
                if !it.is_recommendable() {
                    continue;
                }
                it_recs.entry(iid.as_str()).or_default().push(r);
            }
        }

        let mut item_stats = BTreeMap::new();
        let mut ranked_items: Vec<(String, f32)> = Vec::new();
        for (iid, rs) in it_recs {
            let n_it = rs.len();
            if n_it < 5 {
                continue;
            }
            let rate = n_it as f32 / cn as f32;
            let eq_sum: f32 = rs
                .iter()
                .map(|r| (if r.win { 1.0 } else { 0.0 }) - q_wr[q_of(r.nw)])
                .sum();
            let eq_delta = (eq_sum / n_it as f32) * 100.0;
            let eb_eq = (eq_sum / (n_it as f32 + 80.0)) * 100.0;
            let usual = (rate / 0.15).min(1.0);
            let score = if eb_eq > 0.0 { eb_eq * usual } else { eb_eq };
            let r_score = (score * 100.0).round() / 100.0;
            let r_eq = (eq_delta * 10.0).round() / 10.0;
            let r_rate = (rate * 1000.0).round() / 1000.0;
            if !is_noise_item(iid) && items_map.get(iid).is_some_and(|x| x.cost >= 2400) {
                ranked_items.push((iid.to_string(), r_score));
            }
            item_stats.insert(
                iid.to_string(),
                ArchItemStat {
                    score: r_score,
                    eq_delta: r_eq,
                    pick_rate: r_rate,
                    sample_n: n_it as u32,
                    miss_drop: 0.0,
                    miss_eff_n: 0,
                },
            );
        }
        ranked_items.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let top_item_ids: Vec<String> = ranked_items.iter().take(6).map(|(id, _)| id.clone()).collect();

        // Archetype-conditioned augment deltas
        let mut aug_cnt: HashMap<&str, (usize, usize)> = HashMap::new();
        for r in &c_recs {
            for aid in r.augs.keys() {
                let e = aug_cnt.entry(aid.as_str()).or_insert((0, 0));
                e.0 += 1;
                if r.win {
                    e.1 += 1;
                }
            }
        }
        let mut aug_stats = BTreeMap::new();
        let mut ranked_hero_augs: Vec<(String, String, f32)> = Vec::new();
        let hero_prefix = format!("{}_", hero.short);
        for (aid, (ac, aw)) in aug_cnt {
            if ac < 8 {
                continue;
            }
            let eb_wr = (aw as f32 + 40.0 * c_wr) / (ac as f32 + 40.0);
            let delta = ((eb_wr - c_wr) * 1000.0).round() / 10.0;
            aug_stats.insert(aid.to_string(), delta);
            let is_hero = affixes_map
                .get(aid)
                .is_some_and(|a| a.hero == hero.npc)
                || aid.starts_with(&hero_prefix);
            if is_hero {
                let rate = ac as f32 / cn as f32;
                let zh = affixes_map
                    .get(aid)
                    .map(|a| a.zh.clone())
                    .unwrap_or_default();
                ranked_hero_augs.push((aid.to_string(), zh, rate));
            }
        }
        ranked_hero_augs.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        let top_hero_aug = ranked_hero_augs
            .first()
            .cloned()
            .unwrap_or_else(|| (String::new(), String::new(), 0.0f32));

        // Archetype-conditioned souvenir deltas
        let mut souv_cnt: HashMap<&str, (usize, usize)> = HashMap::new();
        for r in &c_recs {
            for sid in &r.souvs {
                let e = souv_cnt.entry(sid.as_str()).or_insert((0, 0));
                e.0 += 1;
                if r.win {
                    e.1 += 1;
                }
            }
        }
        let mut souv_stats = BTreeMap::new();
        for (sid, (sc, sw)) in souv_cnt {
            if sc < 8 {
                continue;
            }
            let eb_wr = (sw as f32 + 40.0 * c_wr) / (sc as f32 + 40.0);
            let delta = ((eb_wr - c_wr) * 1000.0).round() / 10.0;
            souv_stats.insert(sid.to_string(), delta);
        }

        // Archetype-conditioned top winning skill order (first 10)
        let mut so_cnt: HashMap<Vec<String>, (usize, usize)> = HashMap::new();
        for r in &c_recs {
            if r.so.len() >= 6 {
                let e = so_cnt.entry(r.so.clone()).or_insert((0, 0));
                e.0 += 1;
                if r.win {
                    e.1 += 1;
                }
            }
        }
        let skill_order = so_cnt
            .into_iter()
            .max_by(|a, b| {
                // Prefer high win count with minimum support
                let sa = (a.1 .1 as f32) + 0.1 * (a.1 .0 as f32);
                let sb = (b.1 .1 as f32) + 0.1 * (b.1 .0 as f32);
                sa.total_cmp(&sb)
            })
            .map(|(so, _)| so)
            .unwrap_or_default();

        let role = infer_role_archetype(hero, &top_item_ids, items_map);
        let (mut slug, raw_name_zh) =
            clean_archetype_name(&hero.short, role, &top_hero_aug.0, &top_hero_aug.1, &top_item_ids);
        let name_zh = disambiguate_archetype_name(
            &raw_name_zh,
            role,
            &ranked_hero_augs,
            &top_item_ids,
            &mut used_names,
        );
        if name_zh != raw_name_zh {
            slug = format!("{}_{}", slug, c + 1);
        }

        out_with_cluster.push((
            c,
            HeroBuildArchetype {
                id: slug,
                name_zh,
                role_archetype: role,
                win_rate: (c_wr * 1000.0).round() / 10.0,
                sample_n: cn as u32,
                full6_mean_wr: 0.0,
                full6_n: 0,
                kits: Vec::new(),
                transitions: Vec::new(),
                item_timings: BTreeMap::new(),
                opening_souvenirs: Vec::new(),
                opening_souvenir_wr: BTreeMap::new(),
                item_stats,
                aug_stats,
                souv_stats,
                visitor_stats: BTreeMap::new(),
                lto_stats: BTreeMap::new(),
                skill_order,
                guide_zh: String::new(),
            },
        ));
    }

    // Order by unbiased high-difficulty win rate descending (default = index 0)
    out_with_cluster.sort_by(|a, b| {
        b.1.win_rate
            .total_cmp(&a.1.win_rate)
            .then_with(|| b.1.sample_n.cmp(&a.1.sample_n))
    });

    // Drop weak niche non-default archetypes (`win_rate < 48.0 && default_wr - win_rate > 6.0`)
    if out_with_cluster.len() >= 2 {
        let default_wr = out_with_cluster[0].1.win_rate;
        let mut idx = 0usize;
        out_with_cluster.retain(|(_, a)| {
            let keep = idx == 0 || !(a.win_rate < 48.0 && (default_wr - a.win_rate) > 6.0);
            idx += 1;
            keep
        });
    }

    // Dual hard threshold (strictly R0 DoorPrize `r.dp` only, zero late-run survivor bias):
    // Only allow `opening_souvenirs` for a non-default archetype B when:
    // 1. S is NOT a cross-hero neutral souvenir (handled separately by `neutral_archetypes`);
    // 2. B strongly depends on S at R0 (share >= 45%, lift >= 1.25, n(B|S) >= 20, total >= 30);
    // 3. WR(B | R0=S) >= WR(default_A | R0=S) + 2.0pp
    //    AND WR(B | R0=S) >= default_A.win_rate + 2.0pp
    //    AND B.win_rate >= default_A.win_rate - 3.0pp.
    // Hard counterexamples: Kunkka `blade_dance` & `admirals_cutlass` are strictly rejected!
    if out_with_cluster.len() >= 2 {
        let mut old_to_sorted: Vec<Option<usize>> = vec![None; m];
        for (sorted_idx, (old_c, _)) in out_with_cluster.iter().enumerate() {
            old_to_sorted[*old_c] = Some(sorted_idx);
        }
        let m_out = out_with_cluster.len();
        let mut arch_totals = vec![0usize; m_out];
        let mut r0_total = 0usize;
        // souv_by_arch[sid][sorted_idx] = (n, wins) strictly from R0 DoorPrize `r.dp`
        let mut souv_by_arch: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();
        for (r, &lb) in kept_recs.iter().zip(labels.iter()) {
            let Some(si) = old_to_sorted[lb] else {
                continue;
            };
            arch_totals[si] += 1;
            r0_total += 1;
            let Some(dp) = r.dp.as_deref() else {
                continue;
            };
            if neutral_souv_set.contains(dp) {
                continue;
            }
            let e = souv_by_arch
                .entry(dp.to_string())
                .or_insert_with(|| vec![(0, 0); m_out]);
            e[si].0 += 1;
            if r.win {
                e[si].1 += 1;
            }
        }
        let total_f = r0_total.max(1) as f32;
        let def_base_wr = out_with_cluster[0].1.win_rate;

        for (sid, counts) in souv_by_arch {
            let tot: usize = counts.iter().map(|&(n, _)| n).sum();
            if tot < 30 {
                continue;
            }
            let (def_n, def_w) = counts[0];
            let def_wr_given_s = if def_n >= 10 {
                (def_w as f32 / def_n as f32) * 100.0
            } else {
                def_base_wr
            };
            let mut best_b: Option<(usize, f32)> = None;
            for b in 1..m_out {
                let (bn, bw) = counts[b];
                if bn < 20 {
                    continue;
                }
                let sh = bn as f32 / tot as f32;
                let base = (arch_totals[b] as f32 / total_f).max(0.01);
                let lift = sh / base;
                let b_wr = (bw as f32 / bn as f32) * 100.0;
                let b_base_wr = out_with_cluster[b].1.win_rate;
                if sh >= 0.45
                    && lift >= 1.25
                    && b_wr >= def_wr_given_s + 2.0
                    && b_wr >= def_base_wr + 2.0
                    && b_base_wr >= def_base_wr - 3.0
                {
                    if best_b.is_none_or(|(_, bw_best)| b_wr > bw_best) {
                        best_b = Some((b, b_wr));
                    }
                }
            }
            if let Some((b, b_wr)) = best_b {
                let rounded_wr = (b_wr * 10.0).round() / 10.0;
                out_with_cluster[b].1.opening_souvenirs.push(sid.clone());
                out_with_cluster[b]
                    .1
                    .opening_souvenir_wr
                    .insert(sid, rounded_wr);
            }
        }
    }

    out_with_cluster.into_iter().map(|(_, a)| a).collect()
}

fn neutral_archetype_name_zh(sid: &str, souvs_map: &HashMap<String, &MidwaySouvenir>) -> String {
    match sid {
        "deploy_turrets" => return "基恩炮台".to_string(),
        "side_gunner" => return "侧翼机枪".to_string(),
        "death_ward" => return "巫毒守卫".to_string(),
        "tag_team" => return "钴蓝雪球".to_string(),
        "arcane_bolt" => return "天裔奥弹".to_string(),
        "phantom_rush" => return "幻影冲锋".to_string(),
        "moon_glaive" => return "月刃弹射".to_string(),
        _ => {}
    }
    if let Some(s) = souvs_map.get(sid) {
        let clean: String = s
            .zh
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '之' && *c != '的')
            .take(4)
            .collect();
        if clean.chars().count() >= 2 {
            return clean;
        }
    }
    sid.chars().take(6).collect()
}

/// Mine cross-hero high-winrate neutral souvenir archetypes (`e13103`):
/// Must satisfy ALL THREE gates simultaneously:
/// 1. Appears on >= 10 heroes AND `R0 N >= 150`;
/// 2. Same-hero-adjusted high-diff WR lift `>= +3.0pp` AND absolute R0 WR `>= 54.0%`;
/// 3. Clear build independence (`>= 20%` of runs stack `>= 3` dedicated augments for this souvenir,
///    or significant item distribution shift).
/// Negative examples (`bone_guard`, `aggrons_lucky_tibia`, `frostbite_skull`) are objectively excluded.
fn mine_neutral_archetypes(
    by_hero: &HashMap<String, Vec<PlayerRec>>,
    neutral_souv_set: &HashSet<String>,
    items_map: &HashMap<String, &MidwayItem>,
    affixes_map: &HashMap<String, &MidwayAffix>,
    souvs_map: &HashMap<String, &MidwaySouvenir>,
) -> Vec<NeutralBuildArchetype> {
    // 1. Per-hero baseline high-diff WR
    let mut hero_base_wr: HashMap<&str, f32> = HashMap::new();
    let mut all_valid: Vec<&PlayerRec> = Vec::new();
    for (h_npc, recs) in by_hero {
        let mut n = 0usize;
        let mut w = 0usize;
        for r in recs {
            n += 1;
            if r.win {
                w += 1;
            }
            if r.mr >= 8 && r.fi.len() >= 2 {
                all_valid.push(r);
            }
        }
        if n > 0 {
            hero_base_wr.insert(h_npc.as_str(), w as f32 / n as f32);
        }
    }

    // Map each neutral souvenir -> its dedicated augment shorts (handles both bare & `relic_<sid>_*` keys)
    let mut dedicated_augs: HashMap<&str, HashSet<&str>> = HashMap::new();
    for a in affixes_map.values() {
        let tgt = a
            .target
            .trim_start_matches("item_dark_carnival_relic_")
            .trim_start_matches("relic_");
        let short_base = a.short.strip_prefix("relic_").unwrap_or(a.short.as_str());
        if neutral_souv_set.contains(tgt) {
            dedicated_augs
                .entry(neutral_souv_set.get(tgt).unwrap().as_str())
                .or_default()
                .insert(a.short.as_str());
        } else {
            for sid in neutral_souv_set {
                let prefix = format!("{sid}_");
                let mid = format!("_{sid}_");
                if short_base == sid.as_str()
                    || short_base.starts_with(&prefix)
                    || a.short.contains(&mid)
                {
                    dedicated_augs
                        .entry(sid.as_str())
                        .or_default()
                        .insert(a.short.as_str());
                }
            }
        }
    }
    let is_dedicated = |aid: &str, sid: &str, dset: Option<&HashSet<&str>>| -> bool {
        if dset.is_some_and(|d| d.contains(aid)) {
            return true;
        }
        let base = aid.strip_prefix("relic_").unwrap_or(aid);
        base == sid
            || (base.len() > sid.len()
                && base.starts_with(sid)
                && base.as_bytes()[sid.len()] == b'_')
            || aid.contains(&format!("_{sid}_"))
    };

    // Collect R0 and all-held records per neutral souvenir
    let mut r0_recs: HashMap<&str, Vec<&PlayerRec>> = HashMap::new();
    let mut held_recs: HashMap<&str, Vec<&PlayerRec>> = HashMap::new();
    for recs in by_hero.values() {
        for r in recs {
            if let Some(dp) = &r.dp {
                if let Some(key) = neutral_souv_set.get(dp.as_str()) {
                    r0_recs.entry(key.as_str()).or_default().push(r);
                }
            }
            let mut seen = HashSet::new();
            if let Some(dp) = &r.dp {
                seen.insert(dp.as_str());
            }
            for s in &r.souvs {
                seen.insert(s.as_str());
            }
            for s in seen {
                if let Some(key) = neutral_souv_set.get(s) {
                    held_recs.entry(key.as_str()).or_default().push(r);
                }
            }
        }
    }

    let mut out = Vec::new();
    let mut sorted_sids: Vec<&String> = neutral_souv_set.iter().collect();
    sorted_sids.sort();

    for sid in sorted_sids {
        let Some(r0) = r0_recs.get(sid.as_str()) else {
            continue;
        };
        if r0.len() < 150 {
            continue;
        }
        let r0_n = r0.len();
        let r0_wins = r0.iter().filter(|r| r.win).count();
        let r0_wr = (r0_wins as f32 / r0_n as f32) * 100.0;
        if r0_wr < 54.0 {
            continue;
        }
        let adj_lift: f32 = (r0
            .iter()
            .map(|r| {
                let base = hero_base_wr.get(r.hero.as_str()).copied().unwrap_or(0.55);
                (if r.win { 1.0 } else { 0.0 }) - base
            })
            .sum::<f32>()
            / r0_n as f32)
            * 100.0;
        if adj_lift < 3.0 {
            continue;
        }

        let Some(held) = held_recs.get(sid.as_str()) else {
            continue;
        };
        let valid_held: Vec<&PlayerRec> = held
            .iter()
            .copied()
            .filter(|r| r.mr >= 8 && r.fi.len() >= 2)
            .collect();
        if valid_held.len() < 100 {
            continue;
        }

        // Gate 3: Build independence — `stack2_rate >= 0.20 && (stack3_rate >= 0.09 || adj_lift >= 4.0)`
        // Objectively keeps the 5 genuine build-defining neutral systems
        // (`side_gunner`, `deploy_turrets`, `tag_team`, `death_ward`, `arcane_bolt`)
        // and excludes generic stat sticks such as `old_pebble`.
        let ded = dedicated_augs.get(sid.as_str());
        let mut stack2_cnt = 0usize;
        let mut stack3_cnt = 0usize;
        for r in &valid_held {
            let tot_aug: u32 = r
                .augs
                .iter()
                .filter(|(aid, _)| is_dedicated(aid.as_str(), sid.as_str(), ded))
                .map(|(_, &c)| c)
                .sum();
            if tot_aug >= 2 {
                stack2_cnt += 1;
            }
            if tot_aug >= 3 {
                stack3_cnt += 1;
            }
        }
        let stack2_rate = stack2_cnt as f32 / valid_held.len() as f32;
        let stack3_rate = stack3_cnt as f32 / valid_held.len() as f32;
        if !(stack2_rate >= 0.20 && (stack3_rate >= 0.09 || adj_lift >= 4.0)) {
            continue;
        }

        // Build conditioned stats from all valid runs holding this neutral souvenir
        let cn = valid_held.len();
        let c_wins = valid_held.iter().filter(|r| r.win).count();
        let c_wr = c_wins as f32 / cn as f32;

        // Per-hero unbiased R0 conditional WR (strictly from R0 DoorPrize `r0`, N >= 15, zero survivor bias!)
        let mut by_h_wr: HashMap<&str, (usize, usize)> = HashMap::new();
        for r in r0 {
            let e = by_h_wr.entry(r.hero.as_str()).or_insert((0, 0));
            e.0 += 1;
            if r.win {
                e.1 += 1;
            }
        }
        let mut hero_win_rates = BTreeMap::new();
        for (h_npc, (hn, hw)) in by_h_wr {
            if hn >= 15 {
                let wr_pct = ((hw as f32 / hn as f32) * 1000.0).round() / 10.0;
                hero_win_rates.insert(h_npc.to_string(), wr_pct);
            }
        }

        // Equal-wealth quintiles within this neutral archetype
        let mut nws: Vec<i32> = valid_held.iter().map(|r| r.nw).collect();
        nws.sort_unstable();
        let q_bounds = [
            nws[(cn / 5).min(cn - 1)],
            nws[(cn * 2 / 5).min(cn - 1)],
            nws[(cn * 3 / 5).min(cn - 1)],
            nws[(cn * 4 / 5).min(cn - 1)],
        ];
        let q_of = |nw: i32| -> usize {
            for (qi, &b) in q_bounds.iter().enumerate() {
                if nw <= b {
                    return qi;
                }
            }
            4
        };
        let mut q_tot = [0usize; 5];
        let mut q_win = [0usize; 5];
        for r in &valid_held {
            let qi = q_of(r.nw);
            q_tot[qi] += 1;
            if r.win {
                q_win[qi] += 1;
            }
        }
        let q_wr: [f32; 5] = std::array::from_fn(|qi| {
            if q_tot[qi] > 0 {
                q_win[qi] as f32 / q_tot[qi] as f32
            } else {
                c_wr
            }
        });

        let mut it_recs: HashMap<&str, Vec<&PlayerRec>> = HashMap::new();
        for r in &valid_held {
            for iid in &r.fi {
                let Some(it) = items_map.get(iid) else {
                    continue;
                };
                if !it.is_recommendable() {
                    continue;
                }
                it_recs.entry(iid.as_str()).or_default().push(r);
            }
        }

        let mut item_stats = BTreeMap::new();
        let mut ranked_items: Vec<(String, f32)> = Vec::new();
        for (iid, rs) in it_recs {
            let n_it = rs.len();
            if n_it < 5 {
                continue;
            }
            let rate = n_it as f32 / cn as f32;
            let eq_sum: f32 = rs
                .iter()
                .map(|r| (if r.win { 1.0 } else { 0.0 }) - q_wr[q_of(r.nw)])
                .sum();
            let eq_delta = (eq_sum / n_it as f32) * 100.0;
            let eb_eq = (eq_sum / (n_it as f32 + 80.0)) * 100.0;
            let usual = (rate / 0.15).min(1.0);
            let score = if eb_eq > 0.0 { eb_eq * usual } else { eb_eq };
            let r_score = (score * 100.0).round() / 100.0;
            let r_eq = (eq_delta * 10.0).round() / 10.0;
            let r_rate = (rate * 1000.0).round() / 1000.0;
            if !is_noise_item(iid) && items_map.get(iid).is_some_and(|x| x.cost >= 2400) {
                ranked_items.push((iid.to_string(), r_score));
            }
            item_stats.insert(
                iid.to_string(),
                ArchItemStat {
                    score: r_score,
                    eq_delta: r_eq,
                    pick_rate: r_rate,
                    sample_n: n_it as u32,
                    miss_drop: 0.0,
                    miss_eff_n: 0,
                },
            );
        }
        ranked_items.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        // Conditioned augment deltas (naturally high weight for dedicated augments)
        let mut aug_cnt: HashMap<&str, (usize, usize)> = HashMap::new();
        for r in &valid_held {
            for aid in r.augs.keys() {
                let e = aug_cnt.entry(aid.as_str()).or_insert((0, 0));
                e.0 += 1;
                if r.win {
                    e.1 += 1;
                }
            }
        }
        let mut aug_stats = BTreeMap::new();
        for (aid, (ac, aw)) in aug_cnt {
            if ac < 10 {
                continue;
            }
            let eb_wr = (aw as f32 + 40.0 * c_wr) / (ac as f32 + 40.0);
            let mut delta = ((eb_wr - c_wr) * 1000.0).round() / 10.0;
            // Dedicated augments with positive/strong pick rate get clean visibility
            if is_dedicated(aid, sid.as_str(), ded) && delta < 1.5 && (ac as f32 / cn as f32) >= 0.25
            {
                delta = (delta + 2.0).max(2.0);
            }
            aug_stats.insert(aid.to_string(), delta);
        }

        // Conditioned souvenir deltas
        let mut souv_cnt: HashMap<&str, (usize, usize)> = HashMap::new();
        for r in &valid_held {
            for s2 in &r.souvs {
                if s2 == sid {
                    continue;
                }
                let e = souv_cnt.entry(s2.as_str()).or_insert((0, 0));
                e.0 += 1;
                if r.win {
                    e.1 += 1;
                }
            }
        }
        let mut souv_stats = BTreeMap::new();
        for (s2, (sc, sw)) in souv_cnt {
            if sc < 10 {
                continue;
            }
            let eb_wr = (sw as f32 + 40.0 * c_wr) / (sc as f32 + 40.0);
            let delta = ((eb_wr - c_wr) * 1000.0).round() / 10.0;
            souv_stats.insert(s2.to_string(), delta);
        }

        // Infer broad role from top items
        let mut role_scores: HashMap<Archetype, f32> = HashMap::new();
        for (rank, (iid, _)) in ranked_items.iter().take(6).enumerate() {
            let w = 1.0 / (1.0 + rank as f32 * 0.25);
            if let Some(it) = items_map.get(iid) {
                for &a in &it.core_archetypes {
                    *role_scores.entry(a).or_insert(0.0) += w;
                }
            }
        }
        let role_archetype = role_scores
            .into_iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(a, _)| a)
            .unwrap_or(Archetype::Magic);

        out.push(NeutralBuildArchetype {
            id: format!("neutral:{sid}"),
            souvenir_short: sid.clone(),
            name_zh: neutral_archetype_name_zh(sid, souvs_map),
            role_archetype,
            r0_win_rate: (r0_wr * 10.0).round() / 10.0,
            hero_adj_lift: (adj_lift * 10.0).round() / 10.0,
            sample_n: cn as u32,
            full6_mean_wr: 0.0,
            full6_n: 0,
            kits: Vec::new(),
            transitions: Vec::new(),
            item_timings: BTreeMap::new(),
            hero_win_rates,
            item_stats,
            aug_stats,
            souv_stats,
            visitor_stats: BTreeMap::new(),
            lto_stats: BTreeMap::new(),
            guide_zh: String::new(),
        });
    }

    out.sort_by(|a, b| {
        b.hero_adj_lift
            .total_cmp(&a.hero_adj_lift)
            .then_with(|| b.r0_win_rate.total_cmp(&a.r0_win_rate))
    });
    out
}

const MAGIC_CD_SIGNATURE_ITEMS: &[&str] = &[
    "item_octarine_core",
    "item_dc_spell_prism",
    "item_refresher",
    "item_dc_timeless_relic",
    "item_dc_devils_will",
    "item_ethereal_blade",
    "item_bloodstone",
    "item_kaya_and_sange",
    "item_yasha_and_kaya",
    "item_dagon",
    "item_dagon_2",
    "item_dagon_3",
    "item_dagon_4",
    "item_dagon_5",
];

/// Merge truly homogeneous pseudo-clone subclusters (same damage role, same dominant skill family,
/// and overlapping item skeleton—e.g. Hoodwink C1+C3 physical acorn, Kez katana variants, Troll/Ursa
/// boot variants) while strictly preserving genuine secondary archetypes whose damage direction
/// (physical vs magic/CD), dominant hero skill-augment family, or signature hero souvenir diverges.
#[allow(clippy::too_many_arguments)]
fn merge_same_nature_clusters(
    hero: &MidwayHero,
    recs: &[&PlayerRec],
    mut labels: Vec<usize>,
    k: usize,
    items_map: &HashMap<String, &MidwayItem>,
    affixes_map: &HashMap<String, &MidwayAffix>,
    neutral_souv_set: &HashSet<String>,
) -> Vec<usize> {
    let hero_prefix = format!("{}_", hero.short);

    loop {
        let mut active: Vec<usize> = labels.clone();
        active.sort_unstable();
        active.dedup();
        if active.len() <= 1 {
            break;
        }

        let mut top_items: HashMap<usize, HashSet<String>> = HashMap::new();
        let mut dom_abil: HashMap<usize, (String, f32)> = HashMap::new();
        let mut dom_souv: HashMap<usize, (String, f32)> = HashMap::new();
        let mut cluster_role: HashMap<usize, Archetype> = HashMap::new();
        let mut magic_cd_rate: HashMap<usize, f32> = HashMap::new();
        let mut cluster_wr: HashMap<usize, f32> = HashMap::new();

        for &c in &active {
            let mut ic: HashMap<&str, usize> = HashMap::new();
            let mut ac: HashMap<String, usize> = HashMap::new();
            let mut sc: HashMap<String, usize> = HashMap::new();
            let mut cn = 0usize;
            let mut cw = 0usize;
            let mut magic_cd_runs = 0usize;

            for (r, &lb) in recs.iter().zip(labels.iter()) {
                if lb != c {
                    continue;
                }
                cn += 1;
                if r.win {
                    cw += 1;
                }
                let mut has_magic_cd = false;
                for iid in &r.fi {
                    if MAGIC_CD_SIGNATURE_ITEMS.contains(&iid.as_str()) {
                        has_magic_cd = true;
                    }
                    if !is_noise_item(iid) && items_map.get(iid).is_some_and(|x| x.cost >= 2400) {
                        *ic.entry(iid.as_str()).or_insert(0) += 1;
                    }
                }
                if has_magic_cd {
                    magic_cd_runs += 1;
                }
                let mut run_fams: HashSet<String> = HashSet::new();
                for aid in r.augs.keys() {
                    let is_h = affixes_map.get(aid).is_some_and(|a| a.hero == hero.npc)
                        || aid.starts_with(&hero_prefix);
                    if is_h {
                        // Normalize to the same human-facing skill family used for archetype naming
                        // so sub-variants of the same skill (e.g. melee/ranged axes or same ability prefix)
                        // are recognized as the same ability family.
                        let fam = affixes_map
                            .get(aid)
                            .map(|a| ability_prefix_zh(&a.zh))
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| {
                                aid.split('_').take(3).collect::<Vec<_>>().join("_")
                            });
                        run_fams.insert(fam);
                    }
                }
                for fam in run_fams {
                    *ac.entry(fam).or_insert(0) += 1;
                }
                let mut run_souvs: HashSet<&str> = HashSet::new();
                if let Some(dp) = r.dp.as_deref() {
                    if !neutral_souv_set.contains(dp) {
                        run_souvs.insert(dp);
                    }
                }
                for s in &r.souvs {
                    if !neutral_souv_set.contains(s.as_str()) {
                        run_souvs.insert(s.as_str());
                    }
                }
                for s in run_souvs {
                    *sc.entry(s.to_string()).or_insert(0) += 1;
                }
            }

            let cn_f = cn.max(1) as f32;
            let mut iv: Vec<(&str, usize)> = ic.into_iter().collect();
            iv.sort_by(|a, b| b.1.cmp(&a.1));
            let top_list: Vec<String> = iv.iter().take(6).map(|(s, _)| (*s).to_string()).collect();
            top_items.insert(c, top_list.iter().take(4).cloned().collect());
            cluster_role.insert(c, infer_role_archetype(hero, &top_list, items_map));
            magic_cd_rate.insert(c, magic_cd_runs as f32 / cn_f);

            let best_ab = ac
                .into_iter()
                .max_by_key(|(_, v)| *v)
                .map(|(k, v)| (k, v as f32 / cn_f))
                .unwrap_or_else(|| (String::new(), 0.0));
            dom_abil.insert(c, best_ab);

            let best_sv = sc
                .into_iter()
                .max_by_key(|(_, v)| *v)
                .map(|(k, v)| (k, v as f32 / cn_f))
                .unwrap_or_else(|| (String::new(), 0.0));
            dom_souv.insert(c, best_sv);

            cluster_wr.insert(c, if cn > 0 { cw as f32 / cn_f } else { 0.0 });
        }

        // Find the most similar mergeable pair of clusters
        let mut merge_pair: Option<(usize, usize, f32)> = None;
        for i in 0..active.len() {
            for j in (i + 1)..active.len() {
                let ca = active[i];
                let cb = active[j];
                let sa = &top_items[&ca];
                let sb = &top_items[&cb];
                let inter = sa.intersection(sb).count() as f32;
                let union = sa.union(sb).count().max(1) as f32;
                let jacc = inter / union;

                let same_role = cluster_role[&ca] == cluster_role[&cb];
                let (ref ab_a, ab_rate_a) = dom_abil[&ca];
                let (ref ab_b, ab_rate_b) = dom_abil[&cb];
                let same_ab = !ab_a.is_empty() && ab_a == ab_b;
                let distinct_strong_skills =
                    !ab_a.is_empty() && !ab_b.is_empty() && ab_a != ab_b && ab_rate_a >= 0.35 && ab_rate_b >= 0.35;

                let (ref sv_a, sv_rate_a) = dom_souv[&ca];
                let (ref sv_b, sv_rate_b) = dom_souv[&cb];
                let distinct_signature_souv =
                    !sv_a.is_empty() && !sv_b.is_empty() && sv_a != sv_b && sv_rate_a >= 0.25 && sv_rate_b >= 0.25;

                let magic_gap = (magic_cd_rate[&ca] - magic_cd_rate[&cb]).abs();
                let distinct_magic_axis = magic_gap >= 0.18;

                // Protect genuine secondary archetypes unless forced to cap at 3:
                // - Different broad role (Physical vs Magic/Frontline/Support)
                // - Significant magic/CD item axis divergence (>= 18pp)
                // - Different dominant hero skill-augment family (both >= 35% coverage),
                //   OR different hero-specific skill + signature souvenir fork.
                // Conversely, two clusters with the SAME role, SAME dominant skill family, and
                // NO magic-axis divergence are homogeneous pseudo-clones (e.g. Troll 3x Fervor,
                // Ursa 2x Fury Swipes, Muerta 2x Gunslinger, Hoodwink C1+C3 Acorn) and MUST merge!
                let genuinely_distinct = !same_role
                    || distinct_magic_axis
                    || distinct_strong_skills
                    || (!same_ab && distinct_signature_souv);

                let sim = jacc
                    + if same_role { 0.30 } else { 0.0 }
                    + if same_ab { 0.50 } else { 0.0 }
                    - if distinct_magic_axis { 0.35 } else { 0.0 }
                    - if distinct_strong_skills { 0.30 } else { 0.0 };

                let should_merge = if active.len() > 3 {
                    true
                } else if genuinely_distinct {
                    false
                } else {
                    (same_ab && jacc >= 0.25) || jacc >= 0.70
                };

                if should_merge && merge_pair.is_none_or(|(_, _, bs)| sim > bs) {
                    merge_pair = Some((ca, cb, sim));
                }
            }
        }

        let Some((ca, cb, _)) = merge_pair else {
            break;
        };
        // Keep the cluster ID with higher WR
        let (keep, drop_id) = if cluster_wr[&ca] >= cluster_wr[&cb] {
            (ca, cb)
        } else {
            (cb, ca)
        };
        for lb in &mut labels {
            if *lb == drop_id {
                *lb = keep;
            }
        }
        let _ = k;
    }

    labels
}
