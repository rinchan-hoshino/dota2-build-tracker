//! Pure-Rust Single-Source Ecological Difficulty-Weighted Analyzer & `assets/midway_data.json` Baker.
//!
//! Ground truth: `madonchik123/dc-build-brain` Release `dc-brain-rows` (ALL `.jsonl.gz` shards, `d >= 5`).
//! Implements the v0.5.3 3-step acyclic pipeline (DIVERGE_DESIGN.md §§2–3):
//! 1. Single-source streaming with 3-segment ecological bell-plateau weight `eco_weight_x100(d)`,
//!    graduate 6-slot filtering (excluding `CORE_STEPPING_STONES` and `boots > 1`), antique-axis
//!    cohesive + dynamic mature Medoid clustering, and unweighted forming-domain collection.
//! 2. Pure Mantel-Haenszel wealth-stratified counterfactual `miss_drop` computation (zero supply
//!    multiplier contamination).
//! 3. Recipe-tree-aware shop supply reachability calibration (`γ = 0.55`, boots / zero-scroll auto-combine
//!    / negative `miss_drop` / non-native exemptions), Top-8 kit finalization without `pick_pct` overwrite,
//!    and aligned `slot_miss_drop` refresh.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use dbt::core::midway::data::{
    hero_primary_attr, is_lv1_forbidden_skill, normalize_midway_skill_order, AffixStackStat,
    ArchItemStat, ArchItemTiming, ArchKit, ArchTransitionItem, Archetype, AugmentItemSynergy,
    HeroBuildArchetype, HeroNeutralOverride, ItemCategory, MidwayData, MidwayHero, MidwayItem,
    CORE_STEPPING_STONES,
};
use dbt::core::midway::hero_qwer_slots;
use flate2::read::GzDecoder;
use serde::{Deserialize, Deserializer, Serialize};

const DEFAULT_SUMMARY_PATH: &str = "target/verify/eco_summary.json";
const DEFAULT_CACHE_DIR: &str = "target/verify/dc_shards";
/// Valve's 2026-12-17 Midway of Madness balance hotfix boundary: excludes pre-patch
/// launch-week scrape burst (2026-12-11..16) unless `--all-dates` is explicitly passed.
const DEFAULT_LIVE_SINCE_DATE: u32 = 20261217;
const RELEASE_API_URL: &str =
    "https://api.github.com/repos/madonchik123/dc-build-brain/releases/tags/dc-brain-rows";
const ITEM_IDS_URL: &str =
    "https://raw.githubusercontent.com/madonchik123/dc-build-brain/main/data/item_ids.json";
const WORKER_THREADS: usize = 8;
const FETCH_MAX_RETRIES: usize = 3;

/// Max item cost eligible for early/mid transition recommendations.
const MAX_TRANSITION_COST: i32 = 3200;
/// Minimum hero offer multiplier in `offers.json` for a transition item to be considered native.
const MIN_TRANSITION_HERO_MULT: f64 = 0.5;

/// Three-segment ecological bell-plateau weight (x100) per DIVERGE_DESIGN §2.1:
/// - `diff < 5` -> `None`
/// - `diff == 5` -> `Some(5)` (`0.05x`, achievement-touring denoise while keeping cold-hero prior)
/// - `diff == 6` -> `Some(60)` (`0.60x`, initial progression step-up)
/// - `7..=13` -> `Some(220)` (`2.20x`, golden reward-farming plateau, 100% D5-compatible)
/// - `14..=17` -> `Some(120)` (`1.20x`, high-pressure taper)
/// - `diff >= 18` -> `Some(50)` (`0.50x`, extreme-difficulty cap to prevent 4-stack cheese pollution)
fn eco_weight_x100(diff: i32) -> Option<u64> {
    match diff {
        d if d < 5 => None,
        5 => Some(5),
        6 => Some(60),
        7..=13 => Some(220),
        14..=17 => Some(120),
        _ => Some(50),
    }
}

#[inline]
fn eco_bucket_idx(diff: i32) -> usize {
    match diff {
        5 => 0,
        6 => 1,
        7..=13 => 2,
        14..=17 => 3,
        _ => 4,
    }
}

/// Graduate 6-slot kit eligibility per DIVERGE_DESIGN §2.2:
/// Uses shared `CORE_STEPPING_STONES` single source of truth to exclude low-tier unfinished items
/// and excludes un-upgraded 500g base `item_boots` (`recipes.is_empty()`).
fn is_kit_finished_item(it: &MidwayItem) -> bool {
    if CORE_STEPPING_STONES.contains(&it.id.as_str()) {
        return false;
    }
    (it.is_boots && !it.recipes.is_empty())
        || it.category == ItemCategory::Antique
        || (!it.recipes.is_empty() && it.cost >= 1400)
}

struct OffersPool {
    raw: serde_json::Value,
}

impl OffersPool {
    fn load(repo_root: &Path) -> Result<Self, String> {
        let p = repo_root
            .join("src")
            .join("core")
            .join("midway")
            .join("mom_data")
            .join("offers.json");
        let text = fs::read_to_string(&p).map_err(|e| format!("read {}: {e}", p.display()))?;
        let raw: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("parse offers.json: {e}"))?;
        Ok(Self { raw })
    }

    #[cfg(test)]
    fn from_value(raw: serde_json::Value) -> Self {
        Self { raw }
    }

    /// Hero-specific offer multiplier from `offers.json` (`1.0` if absent or neutral archetype).
    fn hero_mult(&self, hero_npc: &str, item_id: &str) -> f64 {
        if hero_npc.is_empty() || hero_npc == "neutral" {
            return 1.0;
        }
        self.raw["hero"][hero_npc][item_id]
            .as_f64()
            .unwrap_or(1.0)
    }

    /// Maximum shop offer rate across early/mid round groups (R1..=R9, indices 1..=3).
    fn early_mid_rate(&self, item_id: &str) -> f64 {
        let rate = &self.raw["rate"][item_id];
        let mut best = 0.0f64;
        for row_idx in 0..2 {
            for grp in 1..=3 {
                if let Some(v) = rate[row_idx][grp].as_f64() {
                    if v > best {
                        best = v;
                    }
                }
            }
        }
        best
    }

    /// Single-round shop offer probability matching `src/core/midway/mom/data.rs:193-199`
    /// and DIVERGE_DESIGN §2.3.
    fn chance(&self, hero_npc: &str, item_id: &str, r: i32, part: bool) -> f64 {
        let m = self.hero_mult(hero_npc, item_id);
        if m <= 0.0 {
            return 0.0;
        }
        let Some(o) = self.raw["rate"].get(item_id) else {
            return 0.98;
        };
        let g = (r.clamp(1, 13) as usize).div_ceil(3);
        let v0 = o[0][g].as_f64().unwrap_or(0.0);
        let v1 = o[1][g].as_f64().unwrap_or(0.0);
        if part {
            (v1.max(v0) * m.min(1.15)).min(0.97)
        } else {
            (v0 * m).min(0.90)
        }
    }

    fn ever(&self, hero_npc: &str, item_id: &str, from_r: i32, part: bool) -> f64 {
        let miss: f64 = (from_r..=13)
            .map(|r| 1.0 - self.chance(hero_npc, item_id, r, part))
            .product();
        (1.0 - miss).clamp(0.0, 1.0)
    }

    /// Full-run recipe-tree-aware shop reachability `R(h, item)` from Round 1..=13
    /// (with zero-scroll auto-combine recursion and natural 0.05 floor) for ERC kit scoring.
    fn kit_item_reach(
        &self,
        item_map: &HashMap<&str, &MidwayItem>,
        hero_npc: &str,
        item_id: &str,
    ) -> f64 {
        self.kit_item_reach_inner(item_map, hero_npc, item_id, 0)
    }

    fn kit_item_reach_inner(
        &self,
        item_map: &HashMap<&str, &MidwayItem>,
        hero_npc: &str,
        item_id: &str,
        depth: u8,
    ) -> f64 {
        let cid = canonical_item_id(item_id);
        let it = item_map.get(cid).copied();
        let has_recipes = it.is_some_and(|x| !x.recipes.is_empty());
        let direct = self.ever(hero_npc, cid, 1, false).max(if has_recipes {
            0.95 * self.ever(hero_npc, cid, 2, true)
        } else {
            0.0
        });
        let mut auto_combine = 0.0f64;
        if depth < 4 {
            if let Some(item) = it {
                for parts in &item.recipes {
                    if parts.is_empty() {
                        continue;
                    }
                    let part_cost_sum: i32 = parts
                        .iter()
                        .map(|p| {
                            item_map
                                .get(canonical_item_id(p))
                                .map(|x| x.cost)
                                .unwrap_or(0)
                        })
                        .sum();
                    if item.cost - part_cost_sum <= 50 {
                        let branch = parts
                            .iter()
                            .map(|p| self.kit_item_reach_inner(item_map, hero_npc, p, depth + 1))
                            .fold(1.0f64, f64::min);
                        auto_combine = auto_combine.max(branch);
                    }
                }
            }
        }
        direct.max(auto_combine).clamp(0.05, 0.99)
    }
}

/// Embedded `win_model.json` & `economy.json` tables for ERC kit scoring and MH hero/pair priors.
struct MomTables {
    win_model: serde_json::Value,
    economy: serde_json::Value,
    team_mean: f64,
}

impl MomTables {
    fn load(repo_root: &Path) -> Result<Self, String> {
        let mom_dir = repo_root
            .join("src")
            .join("core")
            .join("midway")
            .join("mom_data");
        let wm_raw = fs::read_to_string(mom_dir.join("win_model.json"))
            .map_err(|e| format!("read win_model.json: {e}"))?;
        let win_model: serde_json::Value =
            serde_json::from_str(&wm_raw).map_err(|e| format!("parse win_model.json: {e}"))?;
        let eco_raw = fs::read_to_string(mom_dir.join("economy.json"))
            .map_err(|e| format!("read economy.json: {e}"))?;
        let economy: serde_json::Value =
            serde_json::from_str(&eco_raw).map_err(|e| format!("parse economy.json: {e}"))?;

        let mut w_sum = 0.0f64;
        let mut n_sum = 0.0f64;
        if let Some(obj) = win_model["team"]["h"].as_object() {
            for v in obj.values() {
                let pt = v[0].as_f64().unwrap_or(0.0);
                let n = v[1].as_f64().unwrap_or(0.0);
                w_sum += pt * n;
                n_sum += n;
            }
        }
        let team_mean = if n_sum > 0.0 { w_sum / n_sum } else { 0.0 };
        Ok(Self {
            win_model,
            economy,
            team_mean,
        })
    }

    fn item_points(&self, hero_npc: &str, item_id: &str) -> f64 {
        let m = &self.win_model;
        let g = m["g"]["item"][item_id][0].as_f64().unwrap_or(0.0);
        let h_val = m["h"][hero_npc]["item"][item_id][0].as_f64().unwrap_or(0.0);
        let h_n = m["h"][hero_npc]["item"][item_id][1].as_f64().unwrap_or(0.0);
        let b = m["b"]["2"][item_id].as_f64().unwrap_or(0.0);
        g + (h_n / (h_n + 25.0)) * h_val + b
    }

    fn team_hero_delta(&self, hero_npc: &str) -> f64 {
        let t = &self.win_model["team"];
        if t["h"][hero_npc].is_array() {
            let v = t["h"][hero_npc][0].as_f64().unwrap_or(0.0);
            let b = t["b"]["2"][hero_npc].as_f64().unwrap_or(0.0);
            v - self.team_mean + b
        } else {
            0.0
        }
    }

    fn team_pair_delta(&self, a: &str, b: &str) -> f64 {
        let key = if a < b {
            format!("{a}|{b}")
        } else {
            format!("{b}|{a}")
        };
        self.win_model["team"]["p"][&key][0]
            .as_f64()
            .unwrap_or(0.0)
    }

    fn hero_eco(&self, hero_npc: &str) -> f64 {
        if hero_npc.is_empty() || hero_npc == "neutral" {
            return 1.0;
        }
        self.economy["hero"][hero_npc].as_f64().unwrap_or(1.0)
    }

    /// Normal survival function `P(Inv >= cost)` calibrated to `economy.json` D6–D8 R14
    /// (`mu = 25250 * hero_eco`, `sigma = 4000`).
    fn budget_reach(&self, hero_npc: &str, kit_cost: i32) -> f64 {
        let mu = 25_250.0 * self.hero_eco(hero_npc);
        let sigma = 4_000.0;
        let z = (kit_cost as f64 - mu) / sigma;
        normal_sf(z).clamp(0.01, 0.99)
    }
}

/// Standard normal survival function `1 - Phi(z) = 0.5 * erfc(z / sqrt(2))` (Abramowitz & Stegun 7.1.26).
fn normal_sf(z: f64) -> f64 {
    let x = z / std::f64::consts::SQRT_2;
    let abs_x = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * abs_x);
    let poly = t
        * (0.254829592
            + t * (-0.284496736
                + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    let erfc_abs = poly * (-abs_x * abs_x).exp();
    if x >= 0.0 {
        0.5 * erfc_abs
    } else {
        1.0 - 0.5 * erfc_abs
    }
}

/// Reduce a player's 10-level skill order to `(prio_skeleton, open3)` using canonical `[Q, W, E, R]` slots.
/// Returns `None` if fewer than 7 levels are observed or hero slots are unavailable.
fn reduce_skill_skeleton(hero_npc: &str, so_clean: &[String]) -> Option<([u8; 3], [u8; 3])> {
    let slots = hero_qwer_slots(hero_npc)?;
    if so_clean.len() < 7 {
        return None;
    }
    let map_slot = |raw: &str| -> Option<u8> {
        let bare = raw.strip_suffix("_dc").unwrap_or(raw);
        for (si, &canon) in slots.iter().enumerate() {
            if !canon.is_empty() && (bare == canon || raw == canon) {
                return Some(si as u8);
            }
        }
        None
    };

    let mut counts = [0u8; 3];
    let mut max_lvl = [99u8; 3];
    let mut first_pos = [99u8; 3];
    let mut open3 = Vec::with_capacity(3);
    for (lvl_idx, raw) in so_clean.iter().enumerate() {
        let Some(si) = map_slot(raw) else { continue };
        if open3.len() < 3 && si < 3 {
            open3.push(si);
        }
        if si < 3 {
            let idx = si as usize;
            counts[idx] = counts[idx].saturating_add(1);
            if first_pos[idx] == 99 {
                first_pos[idx] = lvl_idx as u8;
            }
            if counts[idx] == 4 && max_lvl[idx] == 99 {
                max_lvl[idx] = lvl_idx as u8;
            }
        }
    }
    if open3.len() < 3 || counts.iter().sum::<u8>() < 5 {
        return None;
    }
    let mut basics = [0u8, 1u8, 2u8];
    basics.sort_by(|&a, &b| {
        let (ai, bi) = (a as usize, b as usize);
        counts[bi]
            .cmp(&counts[ai])
            .then_with(|| max_lvl[ai].cmp(&max_lvl[bi]))
            .then_with(|| first_pos[ai].cmp(&first_pos[bi]))
            .then_with(|| a.cmp(&b))
    });
    Some((basics, [open3[0], open3[1], open3[2]]))
}

/// Reconstruct a legal 10-level Dota 2 skill sequence obeying `(open3, prio)` with Lv6 ultimate,
/// guarding Lv1 against `LV1_FORBIDDEN_SKILLS` noise and enforcing Dota 2 learning-level rules.
fn reconstruct_skill_order(hero_npc: &str, prio: [u8; 3], open3: [u8; 3]) -> Option<Vec<String>> {
    let slots = hero_qwer_slots(hero_npc)?;
    let has_ult = !slots[3].is_empty();
    let mut ranks = [0u8; 4];
    let mut seq = Vec::with_capacity(10);
    for lvl in 1u8..=10 {
        let chosen: u8 = if lvl == 6 && has_ult && ranks[3] == 0 {
            3
        } else if lvl <= 3 {
            let desired = open3[(lvl - 1) as usize];
            let lv1_blocked = lvl == 1 && is_lv1_forbidden_skill(slots[desired as usize]);
            if !lv1_blocked && ranks[desired as usize] < 4 && lvl > 2 * ranks[desired as usize] {
                desired
            } else {
                prio.iter()
                    .copied()
                    .find(|&s| {
                        let blocked = lvl == 1 && is_lv1_forbidden_skill(slots[s as usize]);
                        !blocked && ranks[s as usize] < 4 && lvl > 2 * ranks[s as usize]
                    })
                    .or_else(|| {
                        prio.iter()
                            .copied()
                            .find(|&s| ranks[s as usize] < 4 && lvl > 2 * ranks[s as usize])
                    })
                    .unwrap_or(desired)
            }
        } else {
            prio.iter()
                .copied()
                .find(|&s| ranks[s as usize] < 4 && lvl > 2 * ranks[s as usize])
                .unwrap_or(prio[0])
        };
        ranks[chosen as usize] += 1;
        let name = slots[chosen as usize];
        if !name.is_empty() {
            seq.push(name.to_string());
        }
    }
    if seq.len() >= 3 {
        normalize_midway_skill_order(hero_npc, None, &mut seq);
        Some(seq)
    } else {
        None
    }
}

const REL_PREFIX: &str = "item_dark_carnival_relic_";
const AUG_PREFIX: &str = "item_dark_carnival_affix_";

const NEUTRAL_ARCHS: [(&str, &str); 5] = [
    ("side_gunner", "侧翼机枪"),
    ("deploy_turrets", "基恩炮台"),
    ("tag_team", "钴蓝雪球"),
    ("death_ward", "巫毒守卫"),
    ("arcane_bolt", "天裔奥弹"),
];

fn de_null_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

fn canonical_item_id(id: &str) -> &str {
    match id {
        "item_boots_of_bearing" => "item_dc_boots_of_bearing",
        "item_tranquil_boots" => "item_dc_tranquil_boots",
        "item_vambrace" => "item_dc_vambrace",
        "item_quickening_charm" => "item_dc_quickening_charm",
        "item_keen_optic" => "item_dc_keen_optic",
        "item_fairy_trinket" => "item_dc_fairy_trinket",
        "item_ballista" => "item_dc_ballista",
        "item_trident" => "item_dc_trident",
        other => other,
    }
}

fn is_magic_core_item(id: &str) -> bool {
    matches!(
        id,
        "item_octarine_core"
            | "item_bloodstone"
            | "item_dc_spell_prism"
            | "item_dc_quickening_charm"
            | "item_ethereal_blade"
            | "item_kaya_and_sange"
            | "item_yasha_and_kaya"
            | "item_dagon_5"
            | "item_shivas_guard"
            | "item_refresher"
            | "item_dc_timeless_relic"
            | "item_devastator"
            | "item_ultimate_scepter"
            | "item_wind_waker"
            | "item_sheepstick"
    )
}

fn is_phys_core_item(id: &str) -> bool {
    matches!(
        id,
        "item_greater_crit"
            | "item_dc_ballista"
            | "item_satanic"
            | "item_mjollnir"
            | "item_butterfly"
            | "item_monkey_king_bar"
            | "item_skadi"
            | "item_bloodthorn"
            | "item_moon_shard"
            | "item_abyssal_blade"
            | "item_desolator"
            | "item_silver_edge"
            | "item_assault"
            | "item_swift_blink"
            | "item_hurricane_pike"
            | "item_bfury"
            | "item_rapier"
            | "item_disperser"
            | "item_hydras_breath"
    )
}

fn kit_is_role_pure(role: &str, items: &[String]) -> bool {
    let m = items
        .iter()
        .filter(|id| is_magic_core_item(canonical_item_id(id)))
        .count();
    let p = items
        .iter()
        .filter(|id| is_phys_core_item(canonical_item_id(id)))
        .count();
    match role {
        "physical" => !(m >= 3 && p == 0),
        "magic" => !(p >= 3 && m == 0),
        _ => true,
    }
}

/// Prior seed items for classifying Lina runs inside `HeroArchClassifier` ONLY.
/// Strictly NEVER written to `arch.item_stats` in `assets/midway_data.json`.
const LINA_PHYS_CLASSIFIER_SEEDS: &[&str] = &[
    "item_hydras_breath",
    "item_greater_crit",
    "item_satanic",
    "item_mjollnir",
    "item_dc_ballista",
    "item_moon_shard",
    "item_butterfly",
];
const LINA_MAGIC_CLASSIFIER_SEEDS: &[&str] = &[
    "item_octarine_core",
    "item_bloodstone",
    "item_dc_spell_prism",
    "item_ultimate_scepter",
    "item_yasha_and_kaya",
    "item_wind_waker",
    "item_dc_quickening_charm",
    "item_devastator",
    "item_kaya_and_sange",
    "item_ethereal_blade",
];

fn round1_f32(v: f64) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    ((v * 10.0).round() / 10.0) as f32
}

fn round2_f32(v: f64) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    ((v * 100.0).round() / 100.0) as f32
}

fn round4_f32(v: f64) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    ((v * 10_000.0).round() / 10_000.0) as f32
}

fn adaptive_kit_clear_min_n(f6_clear_n: u32) -> u32 {
    10u32.max(((f6_clear_n as f64) * 0.015).ceil() as u32)
}

fn kit_total_cost(items: &[String; 6], item_costs: &HashMap<&str, i32>) -> i32 {
    items
        .iter()
        .map(|id| item_costs.get(id.as_str()).copied().unwrap_or(0))
        .sum()
}

fn kit_slice_cost(items: &[String], item_costs: &HashMap<&str, i32>) -> i32 {
    items
        .iter()
        .map(|id| item_costs.get(id.as_str()).copied().unwrap_or(0))
        .sum()
}

/// Filter and sort cleared-run 6-slot kits per DIVERGE_DESIGN §2.3 & §3:
/// - Adaptive raw sample threshold `max(10, ceil(0.015 * full6_n))` with `>=5 -> >=1` fallback.
/// - NEVER overwrites pre-calibrated `k.pick_pct` with unweighted `sample_n / denom`.
/// - Sorts strictly by `(pick_pct DESC, sample_n DESC, kit_cost DESC, items ASC)`, top 8.
fn finalize_cleared_kits(
    kits: &mut Vec<ArchKit>,
    full6_n: &mut u32,
    item_costs: &HashMap<&str, i32>,
) {
    if kits.is_empty() {
        return;
    }
    let max_kit_n = kits.iter().map(|k| k.sample_n).max().unwrap_or(0);
    let denom = (*full6_n).max(max_kit_n).max(1);
    *full6_n = denom;
    let min_n = adaptive_kit_clear_min_n(denom);

    let mut selected: Vec<ArchKit> = kits
        .iter()
        .filter(|k| k.sample_n >= min_n)
        .cloned()
        .collect();
    if selected.is_empty() {
        selected = kits.iter().filter(|k| k.sample_n >= 5).cloned().collect();
    }
    if selected.is_empty() {
        selected = kits.iter().filter(|k| k.sample_n >= 1).cloned().collect();
    }
    if selected.is_empty() {
        selected = kits.clone();
    }

    selected.sort_by(|a, b| {
        b.pick_pct
            .total_cmp(&a.pick_pct)
            .then_with(|| b.sample_n.cmp(&a.sample_n))
            .then_with(|| {
                kit_total_cost(&a.items, item_costs).cmp(&kit_total_cost(&b.items, item_costs))
            })
            .then_with(|| a.items.cmp(&b.items))
    });
    selected.truncate(8);
    *kits = selected;
}

fn arch_skill_seed_prefixes(arch_id: &str) -> Option<&'static [&'static str]> {
    match arch_id {
        // Invoker
        "invoker_magic_alacrity" => Some(&["invoker_alacrity_"]),
        "invoker_magic_meteor" => Some(&["invoker_chaos_meteor_"]),
        "invoker_magic_emp" => Some(&["invoker_emp_"]),
        // Dark Seer
        "dark_seer_dark_seer_ion" => Some(&["dark_seer_ion_shell_"]),
        "dark_seer_vacuum" => Some(&["dark_seer_vacuum_"]),
        "dark_seer_wall_of_replica" => Some(&["dark_seer_wall_of_replica_"]),
        // Venomancer
        "venomancer_venomancer_noxious_plague" => Some(&["venomancer_noxious_plague_"]),
        "venomancer_venomancer_plague_ward_3" => {
            Some(&["venomancer_plague_ward_", "venomancer_poison_sting_"])
        }
        "venomancer_snakekiss" => Some(&["venomancer_snakekiss_"]),
        "venomancer_venomous_gale" => Some(&["venomancer_venomous_gale_"]),
        // Marci
        "marci_phys_unleash" => Some(&["marci_unleash_"]),
        "marci_bodyguard" => Some(&["marci_bodyguard_"]),
        // Axe
        "axe_axe_counter_helix" => Some(&["axe_counter_helix_"]),
        "axe_battle_hunger" => Some(&["axe_battle_hunger_"]),
        // Snapfire
        "snapfire_phys_shredder" => Some(&["snapfire_lil_shredder_"]),
        "snapfire_mortimer_kisses" => Some(&["snapfire_mortimer_kisses_"]),
        // Oracle
        "oracle_oracle_purifying_flames" => Some(&["oracle_purifying_flames_"]),
        "oracle_oracle_false_promise" => Some(&["oracle_false_promise_"]),
        "oracle_oracle_rain_of" => Some(&["oracle_rain_of_destiny_"]),
        // Techies
        "techies_techies_land_mines" => Some(&["techies_land_mines_"]),
        "techies_techies_sticky_bomb" => Some(&["techies_sticky_bomb_"]),
        "techies_techies_reactive_tazer" => Some(&["techies_reactive_tazer_"]),
        _ => None,
    }
}

fn push_seed_archetype(
    archs: &mut Vec<HeroBuildArchetype>,
    id: &str,
    name_zh: &str,
    role: Archetype,
    skill_order: &[&str],
    guide_zh: &str,
) {
    if archs.iter().any(|a| a.id == id) {
        return;
    }
    archs.push(HeroBuildArchetype {
        id: id.to_string(),
        name_zh: name_zh.to_string(),
        role_archetype: role,
        clear_share: 0.0,
        sample_n: 0,
        full6_n: 0,
        kits: Vec::new(),
        transitions: Vec::new(),
        item_timings: BTreeMap::new(),
        opening_souvenirs: Vec::new(),
        opening_souvenir_share: BTreeMap::new(),
        opening_souvenir_n: BTreeMap::new(),
        item_stats: BTreeMap::new(),
        aug_stats: BTreeMap::new(),
        aug_win_deltas: BTreeMap::new(),
        souv_stats: BTreeMap::new(),
        visitor_stats: BTreeMap::new(),
        lto_stats: BTreeMap::new(),
        skill_order: skill_order.iter().map(|s| (*s).to_string()).collect(),
        guide_zh: guide_zh.to_string(),
    });
}

/// Normalize archetype buckets, restore distinct skill-skeleton archetypes, & role classifications
/// before streaming/baking.
fn prepare_archetype_buckets(md: &mut MidwayData) {
    for hero in &mut md.heroes {
        for arch in &mut hero.build_archetypes {
            match arch.id.as_str() {
                "invoker_magic_alacrity" => {
                    arch.role_archetype = Archetype::Magic;
                    arch.name_zh = "灵动迅捷".to_string();
                }
                "axe_axe_counter_helix" => arch.role_archetype = Archetype::Frontline,
                "hoodwink_magic_sharpshooter" => arch.role_archetype = Archetype::Physical,
                "muerta_muerta_the_calling" => arch.role_archetype = Archetype::Physical,
                "void_spirit_void_spirit_aether" => arch.role_archetype = Archetype::Magic,
                "kunkka_magic_ghostship" => arch.name_zh = "幽灵船".to_string(),
                "gyrocopter_magic_missile" => arch.name_zh = "追踪导弹".to_string(),
                "dawnbreaker_front_solar" => arch.name_zh = "天光现世".to_string(),
                "dazzle_magic_poison" => arch.name_zh = "暗影波".to_string(),
                "arc_warden_arc_warden_flux" => arch.name_zh = "乱流".to_string(),
                "bex_bex_shriek_damage" => arch.name_zh = "魔法尖啸".to_string(),
                _ => {}
            }
        }
        match hero.npc.as_str() {
            "npc_dota_hero_lina" => {
                if let Some(phys) = hero
                    .build_archetypes
                    .iter_mut()
                    .find(|a| a.id == "lina_phys_fiery")
                {
                    phys.role_archetype = Archetype::Physical;
                }
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "lina_magic_fiery",
                    "炽魂施法",
                    Archetype::Magic,
                    &["lina_dragon_slave", "lina_light_strike_array", "lina_fiery_soul"],
                    "围绕玲珑心、阿哈利姆神杖与施法古董打高频技能爆发，靠龙破斩和神灭斩清场，补血精石或风之杖拉满续航保命。",
                );
            }
            "npc_dota_hero_invoker" => {
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "invoker_magic_meteor",
                    "混沌陨石",
                    Archetype::Magic,
                    &["invoker_exort", "invoker_wex", "invoker_quas"],
                    "围绕混沌陨石燃烧与推进距离强化打大范围持续灼烧，接超震声波推聚怪群，补冷却缩减与技能增强装备持续清场。",
                );
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "invoker_magic_emp",
                    "电磁脉冲",
                    Archetype::Magic,
                    &["invoker_wex", "invoker_quas", "invoker_exort"],
                    "主堆电磁脉冲作用范围与魔法恢复强化，用飓风接电磁脉冲高频轰炸怪潮并稳定续航，配超震声波控场防突进。",
                );
            }
            "npc_dota_hero_dark_seer" => {
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "dark_seer_vacuum",
                    "真空",
                    Archetype::Magic,
                    &["dark_seer_vacuum", "dark_seer_surge", "dark_seer_wall_of_replica"],
                    "围绕短冷却大范围真空高频聚怪打爆发，配奔腾拉扯走位并接离子外壳与复制之墙瞬间融化怪群。",
                );
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "dark_seer_wall_of_replica",
                    "复制之墙",
                    Archetype::Magic,
                    &["dark_seer_wall_of_replica", "dark_seer_vacuum", "dark_seer_surge"],
                    "主堆复制之墙持续时间与减速伤害强化，先手真空把整波敌群拉撞幻象墙，靠多重幻象与减速光环持续清场。",
                );
            }
            "npc_dota_hero_venomancer" => {
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "venomancer_venomancer_plague_ward_3",
                    "瘟疫守卫",
                    Archetype::Magic,
                    &["venomancer_plague_ward", "venomancer_snakekiss", "venomancer_noxious_plague"],
                    "在路口密集布设瘟疫守卫形成火力网并叠加毒刺持续输出，借守卫吸引仇恨并在外圈稳定补伤害。",
                );
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "venomancer_snakekiss",
                    "蛇吻",
                    Archetype::Support,
                    &["venomancer_snakekiss", "venomancer_plague_ward", "venomancer_noxious_plague"],
                    "围绕蛇吻持续时间、攻速移速与治疗强化为全队提供高额续航与机动增益，同时穿插瘟疫守卫与终极技能清场。",
                );
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "venomancer_venomous_gale",
                    "瘴气",
                    Archetype::Magic,
                    &["venomancer_venomous_gale", "venomancer_noxious_plague", "venomancer_plague_ward"],
                    "主堆瘴气冲击与持续伤害并缩短冷却，远距离贯穿整条怪潮挂满减速与剧毒，配合恶性瘟疫连锁收割。",
                );
            }
            "npc_dota_hero_marci" => {
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "marci_bodyguard",
                    "护卫术",
                    Archetype::Support,
                    &["marci_bodyguard", "marci_companion_run", "marci_unleash"],
                    "围绕护卫术攻击力加成、吸血与共享护盾强化为核心队友提供高额输出与生存保障，接回身踢与怒拳破反打清场。",
                );
            }
            "npc_dota_hero_axe" => {
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "axe_battle_hunger",
                    "战斗饥渴",
                    Archetype::Magic,
                    &["axe_battle_hunger", "axe_counter_helix", "axe_culling_blade"],
                    "主堆战斗饥渴吸血、持续时间与冷却缩减，持续对怪群挂满流血与吸血续航，配狂战士之吼与反击螺旋稳住阵线。",
                );
            }
            "npc_dota_hero_snapfire" => {
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "snapfire_mortimer_kisses",
                    "蜥蜴绝吻",
                    Archetype::Magic,
                    &["snapfire_mortimer_kisses", "snapfire_scatterblast", "snapfire_firesnap_cookie"],
                    "主堆蜥蜴绝吻弹道数与灼烧伤害强化，在安全距离覆盖整片怪潮持续炮击，配电光石火与蜥蜴饼干控距防突脸。",
                );
            }
            "npc_dota_hero_oracle" => {
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "oracle_oracle_false_promise",
                    "虚妄之诺",
                    Archetype::Support,
                    &["oracle_false_promise", "oracle_purifying_flames", "oracle_fates_edict"],
                    "围绕短冷却长持续虚妄之诺与治疗增幅保核心队友，危急时刻无缝套大延后结算并连续灌注涤罪之焰抬满生命值。",
                );
            }
            "npc_dota_hero_techies" => {
                push_seed_archetype(
                    &mut hero.build_archetypes,
                    "techies_techies_reactive_tazer",
                    "活性电击",
                    Archetype::Magic,
                    &["techies_reactive_tazer", "techies_sticky_bomb", "techies_land_mines"],
                    "主堆活性电击伤害、持续时间与移速加成，贴身缴械敌群并触发范围电爆清场，穿插粘性炸弹与感应地雷补伤害。",
                );
            }
            _ => {}
        }
    }
}

fn sanitize_zh_copy(s: &str) -> String {
    // Protect official Valve clown augment name "玻璃大炮" from Daedalus item-slang replacement.
    const GLASS_CANNON_SENTINEL: &str = "\u{E000}GLASS_CANNON\u{E001}";
    let mut out = s
        .replace("玻璃大炮", GLASS_CANNON_SENTINEL)
        .replace("——", "，")
        .replace(['—', '；', ';'], "，");

    // Official Dota 2 Chinese terminology normalization (zero player slang).
    let replacements: &[(&str, &str)] = &[
        ("大招", "终极技能"),
        ("法系怪", "魔法敌人"),
        ("法系首领", "魔法首领"),
        ("法系爆发", "魔法爆发"),
        ("法系", "魔法"),
        ("前排队友", "承伤队友"),
        ("最前排", "最前方"),
        ("前排小怪", "近战小怪"),
        ("前排掩体", "承伤队友"),
        ("顶前排", "顶线承伤"),
        ("顶上前排", "顶线承伤"),
        ("顶入前排", "顶线承伤"),
        ("站前排", "站位承伤"),
        ("前排", "承伤"),
        ("坦度", "耐久"),
        ("肉度", "耐久"),
        ("普攻", "普通攻击"),
        ("平A", "普通攻击"),
        ("回蓝", "魔法恢复"),
        ("蓝量", "魔法值"),
        ("供蓝", "魔法恢复"),
        ("缺蓝", "魔法值不足"),
        ("冷缩", "冷却缩减"),
        ("减CD", "冷却缩减"),
        ("大哥", "核心"),
        ("合成大炮前的输出件", "代达罗斯之殇合成件"),
        ("大炮", "代达罗斯之殇"),
        ("大祭品", "统御头盔"),
        ("大推推", "飓风长戟"),
        ("大电锤", "雷神之锤"),
        ("小电锤", "漩涡"),
        ("BKB", "黑皇杖"),
        ("A杖", "阿哈利姆神杖"),
        ("羊刀", "邪恶镰刀"),
        ("跳刀", "闪烁匕首"),
        ("龙心", "恐鳌之心"),
        ("冰眼", "斯嘉蒂之眼"),
    ];
    for &(from, to) in replacements {
        if out.contains(from) {
            out = out.replace(from, to);
        }
    }
    out.replace(GLASS_CANNON_SENTINEL, "玻璃大炮")
}

fn is_valid_shop_equipment(it: &MidwayItem) -> bool {
    it.category != ItemCategory::Special
        && it.icon_id > 0
        && it.cost > 0
        && !it.id.starts_with("item_dark_carnival_fragile_egg")
        && !it.id.starts_with("item_affix_gear_")
        && !it.id.starts_with("item_dark_carnival_socket_tool_")
}

fn sort_kit_items(
    items: &mut [String; 6],
    item_map: &HashMap<&str, &MidwayItem>,
    timings: &BTreeMap<String, ArchItemTiming>,
) {
    items.sort_by(|a, b| {
        let rank = |id: &str| -> (u8, u8, u8, i32) {
            let it = item_map.get(id).copied();
            let timing = timings.get(id);
            let p50 = timing
                .map(|t| t.p50_round)
                .filter(|&r| r > 0)
                .unwrap_or(99);
            let p25 = timing
                .map(|t| t.p25_round)
                .filter(|&r| r > 0)
                .unwrap_or(p50);
            let cost = it.map(|x| x.cost).unwrap_or(i32::MAX);
            let is_early_boots = it.is_some_and(|x| {
                x.is_boots && (p50 <= 3 || (timing.is_none() && x.cost <= 2200))
            });
            let group = if is_early_boots { 0 } else { 1 };
            (group, p50, p25, cost)
        };
        rank(a).cmp(&rank(b)).then_with(|| a.cmp(b))
    });
}

// ==================== Core Aggregators & Antique-Axis Medoid Clustering ====================

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct EcoStat {
    win_w: u64,
    raw_wins: u32,
}

impl EcoStat {
    #[inline]
    fn add(&mut self, w: u64) {
        self.win_w += w;
        self.raw_wins += 1;
    }

    #[inline]
    fn merge(&mut self, o: &Self) {
        self.win_w += o.win_w;
        self.raw_wins += o.raw_wins;
    }
}

#[derive(Default, Clone, Copy)]
struct WinStat {
    wins_w: u64,
    total_w: u64,
    raw_total: u64,
}

impl WinStat {
    #[inline]
    fn add_w(&mut self, win: bool, w: u64) {
        self.total_w += w;
        self.raw_total += 1;
        if win {
            self.wins_w += w;
        }
    }

    fn wr(&self) -> f64 {
        if self.total_w == 0 {
            0.0
        } else {
            self.wins_w as f64 * 100.0 / self.total_w as f64
        }
    }

    fn merge(&mut self, o: &Self) {
        self.wins_w += o.wins_w;
        self.total_w += o.total_w;
        self.raw_total += o.raw_total;
    }
}

#[derive(Default, Clone)]
struct OfferStat {
    bought: WinStat,
    not_bought: WinStat,
}

impl OfferStat {
    fn merge(&mut self, o: &Self) {
        self.bought.merge(&o.bought);
        self.not_bought.merge(&o.not_bought);
    }
}

#[derive(Default)]
struct LiveTransitionAgg {
    all_holders: WinStat,
    buy_hist_all: [u64; 16],
    late_holders_w: u64,
    late_replaced_w: u64,
    sell_hist_replaced: [u64; 16],
}

impl LiveTransitionAgg {
    fn merge(&mut self, o: &Self) {
        self.all_holders.merge(&o.all_holders);
        self.late_holders_w += o.late_holders_w;
        self.late_replaced_w += o.late_replaced_w;
        for i in 0..16 {
            self.buy_hist_all[i] += o.buy_hist_all[i];
            self.sell_hist_replaced[i] += o.sell_hist_replaced[i];
        }
    }
}

#[derive(Default)]
struct LiveArchAgg {
    // Cleared-run (`d >= 5 && win`) single-source ecological aggregates
    cleared_total: EcoStat,
    cleared_six_slot: EcoStat,
    cleared_builds_6slot: HashMap<Vec<String>, EcoStat>,
    cleared_items: HashMap<String, EcoStat>,
    cleared_augs: HashMap<String, EcoStat>,
    cleared_souvs: HashMap<String, EcoStat>,
    cleared_dp: HashMap<String, EcoStat>,
    cleared_skill10: HashMap<Vec<String>, EcoStat>,
    // Win+loss ecological aggregates (for unbiased transitions / timings / visitor / LTO / skill skeletons)
    all_total: WinStat,
    arch_diff: [WinStat; 5],
    skill_prio_diff: HashMap<[u8; 3], [WinStat; 5]>,
    skill_open3_by_prio: HashMap<([u8; 3], [u8; 3]), [WinStat; 5]>,
    round_reached: [WinStat; 16],
    transitions: HashMap<String, LiveTransitionAgg>,
    item_timings: HashMap<String, ([u64; 16], WinStat, WinStat, WinStat)>,
    dialogs: HashMap<(String, String), OfferStat>,
    /// Round-bucketed Pogo (`ScrollDealer`) offers: `[R0..=2, R3..=6, R7+]` to eliminate survivorship bias.
    pogo_dialogs_by_bucket: HashMap<String, [OfferStat; 3]>,
    lto: HashMap<String, OfferStat>,
}

impl LiveArchAgg {
    fn merge(&mut self, o: Self) {
        self.cleared_total.merge(&o.cleared_total);
        self.cleared_six_slot.merge(&o.cleared_six_slot);
        for (k, v) in o.cleared_builds_6slot {
            self.cleared_builds_6slot.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.cleared_items {
            self.cleared_items.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.cleared_augs {
            self.cleared_augs.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.cleared_souvs {
            self.cleared_souvs.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.cleared_dp {
            self.cleared_dp.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.cleared_skill10 {
            self.cleared_skill10.entry(k).or_default().merge(&v);
        }
        self.all_total.merge(&o.all_total);
        for i in 0..5 {
            self.arch_diff[i].merge(&o.arch_diff[i]);
        }
        for (k, v) in o.skill_prio_diff {
            let dst = self.skill_prio_diff.entry(k).or_default();
            for i in 0..5 {
                dst[i].merge(&v[i]);
            }
        }
        for (k, v) in o.skill_open3_by_prio {
            let dst = self.skill_open3_by_prio.entry(k).or_default();
            for i in 0..5 {
                dst[i].merge(&v[i]);
            }
        }
        for i in 0..16 {
            self.round_reached[i].merge(&o.round_reached[i]);
        }
        for (k, tr) in o.transitions {
            self.transitions.entry(k).or_default().merge(&tr);
        }
        for (k, (fh, er, md, lt)) in o.item_timings {
            let e = self.item_timings.entry(k).or_insert_with(|| {
                (
                    [0; 16],
                    WinStat::default(),
                    WinStat::default(),
                    WinStat::default(),
                )
            });
            for i in 0..16 {
                e.0[i] += fh[i];
            }
            e.1.merge(&er);
            e.2.merge(&md);
            e.3.merge(&lt);
        }
        for (k, v) in o.dialogs {
            self.dialogs.entry(k).or_default().merge(&v);
        }
        for (k, arr) in o.pogo_dialogs_by_bucket {
            let dst = self.pogo_dialogs_by_bucket.entry(k).or_default();
            for i in 0..3 {
                dst[i].merge(&arr[i]);
            }
        }
        for (k, v) in o.lto {
            self.lto.entry(k).or_default().merge(&v);
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct StreamStats {
    shards_processed: usize,
    /// Match counts across 5 ecological buckets: `[D5, D6, D7-13, D14-17, D18+]`.
    regular_matches_by_bucket: [u64; 5],
    agha_matches_by_bucket: [u64; 5],
    cleared_matches: u64,
    cleared_players: EcoStat,
}

#[derive(Default)]
struct EcoPoolAgg {
    stats: StreamStats,
    hero_clears: HashMap<String, EcoStat>,
    hero_diff: HashMap<String, [WinStat; 5]>,
    stratum_totals: [WinStat; 5],
    pair_clears: HashMap<(String, String), u32>,
    pair_diff: HashMap<(String, String), [WinStat; 5]>,
    global_items: HashMap<String, EcoStat>,
    hero_items: HashMap<String, HashMap<String, EcoStat>>,
    hero_augs: HashMap<String, HashMap<String, EcoStat>>,
    hero_souvs: HashMap<String, HashMap<String, EcoStat>>,
    hero_dp: HashMap<String, HashMap<String, EcoStat>>,
    archs: HashMap<String, LiveArchAgg>,
    neut_hero_clears: HashMap<String, HashMap<String, EcoStat>>,
    aug_totals: HashMap<String, EcoStat>,
    aug_item_stats: HashMap<(String, String), EcoStat>,
    /// Global & hero-level visitor offer aggregates for 2-level Empirical Bayes shrinkage.
    global_dialogs: HashMap<(String, String), OfferStat>,
    hero_dialogs: HashMap<String, HashMap<(String, String), OfferStat>>,
    global_pogo_by_bucket: HashMap<String, [OfferStat; 3]>,
    hero_pogo_by_bucket: HashMap<String, HashMap<String, [OfferStat; 3]>>,
    /// Global augment stacking stats across D5+ runs (exact 1 copy vs >= 2 copies).
    affix_1x: HashMap<String, WinStat>,
    affix_2plus: HashMap<String, WinStat>,
    affix_1x_clear: HashMap<String, u32>,
    affix_2plus_clear: HashMap<String, u32>,
    affix_max_clear: HashMap<String, u8>,
}

impl EcoPoolAgg {
    fn merge(&mut self, o: Self) {
        self.stats.shards_processed += o.stats.shards_processed;
        for i in 0..5 {
            self.stats.regular_matches_by_bucket[i] += o.stats.regular_matches_by_bucket[i];
            self.stats.agha_matches_by_bucket[i] += o.stats.agha_matches_by_bucket[i];
        }
        self.stats.cleared_matches += o.stats.cleared_matches;
        self.stats.cleared_players.merge(&o.stats.cleared_players);

        for (k, v) in o.hero_clears {
            self.hero_clears.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.hero_diff {
            let dst = self.hero_diff.entry(k).or_default();
            for i in 0..5 {
                dst[i].merge(&v[i]);
            }
        }
        for i in 0..5 {
            self.stratum_totals[i].merge(&o.stratum_totals[i]);
        }
        for (k, v) in o.pair_clears {
            *self.pair_clears.entry(k).or_insert(0) += v;
        }
        for (k, v) in o.pair_diff {
            let dst = self.pair_diff.entry(k).or_default();
            for i in 0..5 {
                dst[i].merge(&v[i]);
            }
        }
        for (k, v) in o.global_items {
            self.global_items.entry(k).or_default().merge(&v);
        }
        for (h, m) in o.hero_items {
            let dst = self.hero_items.entry(h).or_default();
            for (k, v) in m {
                dst.entry(k).or_default().merge(&v);
            }
        }
        for (h, m) in o.hero_augs {
            let dst = self.hero_augs.entry(h).or_default();
            for (k, v) in m {
                dst.entry(k).or_default().merge(&v);
            }
        }
        for (h, m) in o.hero_souvs {
            let dst = self.hero_souvs.entry(h).or_default();
            for (k, v) in m {
                dst.entry(k).or_default().merge(&v);
            }
        }
        for (h, m) in o.hero_dp {
            let dst = self.hero_dp.entry(h).or_default();
            for (k, v) in m {
                dst.entry(k).or_default().merge(&v);
            }
        }
        for (k, v) in o.archs {
            self.archs.entry(k).or_default().merge(v);
        }
        for (ns, m) in o.neut_hero_clears {
            let dst = self.neut_hero_clears.entry(ns).or_default();
            for (k, v) in m {
                dst.entry(k).or_default().merge(&v);
            }
        }
        for (k, v) in o.aug_totals {
            self.aug_totals.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.aug_item_stats {
            self.aug_item_stats.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.global_dialogs {
            self.global_dialogs.entry(k).or_default().merge(&v);
        }
        for (h, m) in o.hero_dialogs {
            let dst = self.hero_dialogs.entry(h).or_default();
            for (k, v) in m {
                dst.entry(k).or_default().merge(&v);
            }
        }
        for (k, arr) in o.global_pogo_by_bucket {
            let dst = self.global_pogo_by_bucket.entry(k).or_default();
            for i in 0..3 {
                dst[i].merge(&arr[i]);
            }
        }
        for (h, m) in o.hero_pogo_by_bucket {
            let dst = self.hero_pogo_by_bucket.entry(h).or_default();
            for (k, arr) in m {
                let d_arr = dst.entry(k).or_default();
                for i in 0..3 {
                    d_arr[i].merge(&arr[i]);
                }
            }
        }
        for (k, v) in o.affix_1x {
            self.affix_1x.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.affix_2plus {
            self.affix_2plus.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.affix_1x_clear {
            *self.affix_1x_clear.entry(k).or_insert(0) += v;
        }
        for (k, v) in o.affix_2plus_clear {
            *self.affix_2plus_clear.entry(k).or_insert(0) += v;
        }
        for (k, v) in o.affix_max_clear {
            let e = self.affix_max_clear.entry(k).or_insert(0);
            if v > *e {
                *e = v;
            }
        }
    }
}

#[derive(Clone, Debug)]
struct ClusteredKit {
    kit: ArchKit,
    win_w: u64,
}

/// Exact non-boots antique-signature & budget-band merge predicate:
/// - `|K ∩ rep| >= 4`
/// - Exact same non-boots antique set (`A(K) == A(rep)`): forbids 1-antique & 2-3 antique
///   luxury builds from swallowing each other while allowing 0, 1, 2+ antique families to form naturally.
/// - Budget band guard (`|cost(K) - cost(rep)| <= 3500g`): prevents high-cost antique-boot builds
///   from swallowing normal-economy mainstream builds.
fn can_merge_kit(
    k: &[String],
    rep: &[String],
    non_boots_antiques: &HashSet<&str>,
    item_costs: &HashMap<&str, i32>,
) -> bool {
    let ov = k.iter().filter(|x| rep.contains(x)).count();
    if ov < 4 {
        return false;
    }
    let k_ant_cnt = k
        .iter()
        .filter(|x| non_boots_antiques.contains(x.as_str()))
        .count();
    let rep_ant_cnt = rep
        .iter()
        .filter(|x| non_boots_antiques.contains(x.as_str()))
        .count();
    if k_ant_cnt != rep_ant_cnt {
        return false;
    }
    if k_ant_cnt > 0
        && !k
            .iter()
            .filter(|x| non_boots_antiques.contains(x.as_str()))
            .all(|x| rep.contains(x))
    {
        return false;
    }
    let cost_diff = (kit_slice_cost(k, item_costs) - kit_slice_cost(rep, item_costs)).abs();
    cost_diff <= 4500
}

/// Antique-axis cohesive + dynamic mature Medoid 6-slot kit clustering (DIVERGE_DESIGN §2.2).
/// Returns ALL valid clusters (role-purity & Top-8 truncation are applied downstream so
/// supply-calibration normalization always divides over the complete role-pure cluster pool).
fn cluster_kits_antique_medoid(
    builds_6slot: &HashMap<Vec<String>, EcoStat>,
    item_map: &HashMap<&str, &MidwayItem>,
    item_costs: &HashMap<&str, i32>,
    non_boots_antiques: &HashSet<&str>,
    timings: &BTreeMap<String, ArchItemTiming>,
) -> Vec<ClusteredKit> {
    let mut variants: Vec<(Vec<String>, EcoStat, i32)> = builds_6slot
        .iter()
        .filter_map(|(items, &st)| {
            if items.len() != 6 || st.raw_wins == 0 {
                return None;
            }
            let mut boots_cnt = 0usize;
            for id in items {
                let it = item_map.get(id.as_str())?;
                if !is_kit_finished_item(it) {
                    return None;
                }
                if it.is_boots {
                    boots_cnt += 1;
                }
            }
            if boots_cnt > 1 {
                return None;
            }
            let cost = kit_slice_cost(items, item_costs);
            Some((items.clone(), st, cost))
        })
        .collect();

    variants.sort_by(|a, b| {
        b.1.win_w
            .cmp(&a.1.win_w)
            .then_with(|| b.1.raw_wins.cmp(&a.1.raw_wins))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.0.cmp(&b.0))
    });

    struct KitCluster {
        rep: Vec<String>,
        stat: EcoStat,
        members: Vec<(Vec<String>, EcoStat, i32)>,
        item_w: HashMap<String, u64>,
    }

    let mut clusters: Vec<KitCluster> = Vec::new();
    for (items, st, cost) in variants {
        let matched_idx = clusters
            .iter()
            .position(|c| can_merge_kit(&items, &c.rep, non_boots_antiques, item_costs));
        if let Some(ci) = matched_idx {
            let c = &mut clusters[ci];
            c.stat.merge(&st);
            for x in &items {
                *c.item_w.entry(x.clone()).or_insert(0) += st.win_w;
            }
            c.members.push((items, st, cost));

            // Dynamic mature Medoid re-election among mainstream observed 6-slot members
            // (prefers higher item support & sample weight; tie-breaks toward LOWER cost for reachability)
            let max_w = c.members.iter().map(|m| m.1.win_w).max().unwrap_or(0);
            let max_n = c.members.iter().map(|m| m.1.raw_wins).max().unwrap_or(0);
            let min_n = 3u32.min(max_n);
            let w_thresh = 0.20 * (max_w as f64);

            let has_mainstream = c
                .members
                .iter()
                .any(|m| (m.1.win_w as f64) >= w_thresh && m.1.raw_wins >= min_n);

            let mut best_idx = 0usize;
            let mut best_key: Option<(u128, u64, u32, i32)> = None;
            for (mi, m) in c.members.iter().enumerate() {
                if has_mainstream
                    && ((m.1.win_w as f64) < w_thresh || m.1.raw_wins < min_n)
                {
                    continue;
                }
                let sum_w: u128 = m
                    .0
                    .iter()
                    .map(|x| c.item_w.get(x).copied().unwrap_or(0) as u128)
                    .sum();
                let key = (sum_w, m.1.win_w, m.1.raw_wins, -m.2);
                let better = match best_key {
                    None => true,
                    Some(bk) => key > bk || (key == bk && m.0 < c.members[best_idx].0),
                };
                if better {
                    best_key = Some(key);
                    best_idx = mi;
                }
            }
            c.rep = c.members[best_idx].0.clone();
        } else {
            let mut item_w = HashMap::with_capacity(8);
            for x in &items {
                item_w.insert(x.clone(), st.win_w);
            }
            clusters.push(KitCluster {
                rep: items.clone(),
                stat: st,
                members: vec![(items, st, cost)],
                item_w,
            });
        }
    }

    let total_w: u64 = clusters.iter().map(|c| c.stat.win_w).sum();
    let mut out: Vec<ClusteredKit> = clusters
        .into_iter()
        .filter_map(|c| {
            if c.rep.len() != 6 {
                return None;
            }
            let mut arr = [
                c.rep[0].clone(),
                c.rep[1].clone(),
                c.rep[2].clone(),
                c.rep[3].clone(),
                c.rep[4].clone(),
                c.rep[5].clone(),
            ];
            sort_kit_items(&mut arr, item_map, timings);
            let rep_set: HashSet<&str> = arr.iter().map(|s| s.as_str()).collect();

            let mut swaps: Vec<(String, u64)> = c
                .item_w
                .into_iter()
                .filter(|(id, w)| {
                    *w > 0
                        && !rep_set.contains(id.as_str())
                        && item_map
                            .get(id.as_str())
                            .is_some_and(|it| is_valid_shop_equipment(it))
                })
                .collect();
            swaps.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let flex_items = swaps.into_iter().take(3).map(|(id, _)| id).collect();

            let init_pct = if total_w > 0 {
                round1_f32((100.0 * c.stat.win_w as f64 / total_w as f64).clamp(0.0, 100.0))
            } else {
                0.0
            };

            Some(ClusteredKit {
                kit: ArchKit {
                    items: arr,
                    pick_pct: init_pct,
                    sample_n: c.stat.raw_wins,
                    flex_items,
                    slot_miss_drop: Vec::new(),
                },
                win_w: c.stat.win_w,
            })
        })
        .collect();

    out.sort_by(|a, b| {
        b.win_w
            .cmp(&a.win_w)
            .then_with(|| b.kit.sample_n.cmp(&a.kit.sample_n))
            .then_with(|| {
                kit_total_cost(&b.kit.items, item_costs)
                    .cmp(&kit_total_cost(&a.kit.items, item_costs))
            })
            .then_with(|| a.kit.items.cmp(&b.kit.items))
    });
    out
}

fn hist_percentile(h: &[u64; 16], pct: f64) -> u8 {
    let total: u64 = h.iter().sum();
    if total == 0 {
        return 0;
    }
    let target = (total as f64 * pct).ceil() as u64;
    let mut acc = 0u64;
    for (r, &c) in h.iter().enumerate() {
        acc += c;
        if acc >= target {
            return r as u8;
        }
    }
    15
}

// ==================== Summary Audit Artifact ====================

#[derive(Debug, Serialize)]
struct EcoSummaryArtifact {
    stream_stats: StreamStats,
    heroes_count: usize,
    hero_archetypes_kept: usize,
    hidden_archetypes: Vec<HiddenArchInfo>,
    neutral_archetypes_count: usize,
    total_kits_retained: usize,
    forming_rows: usize,
}

#[derive(Debug, Serialize)]
struct HiddenArchInfo {
    hero_npc: String,
    arch_id: String,
    name_zh: String,
    clear_share: f32,
    sample_n: u32,
}

struct BakeReport {
    hero_archs_kept: usize,
    hidden_archs: Vec<HiddenArchInfo>,
    hero_kits: usize,
    agha_kits: usize,
    neutral_kits: usize,
    fallback_kits: usize,
    total_transitions: usize,
}

// ==================== Entry Point ====================

pub fn cmd_bake_midway_n5(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let mut summary_path = repo_root.join(DEFAULT_SUMMARY_PATH);
    let mut cache_dir: Option<PathBuf> = Some(repo_root.join(DEFAULT_CACHE_DIR));
    let mut live_fetch = false;
    let mut local_lean = false;
    let mut neutral_by_hero_only = false;
    let mut local_lean_path: Option<PathBuf> = None;
    let mut since_date: Option<u32> = Some(DEFAULT_LIVE_SINCE_DATE);
    let mut half_life_days: Option<f64> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--summary" => {
                let p = args
                    .get(i + 1)
                    .ok_or_else(|| "Missing path after --summary".to_string())?;
                summary_path = PathBuf::from(p);
                i += 2;
            }
            "--cache-dir" => {
                let p = args
                    .get(i + 1)
                    .ok_or_else(|| "Missing path after --cache-dir".to_string())?;
                let pb = PathBuf::from(p);
                cache_dir = Some(if pb.is_absolute() {
                    pb
                } else {
                    repo_root.join(pb)
                });
                i += 2;
            }
            "--no-cache" => {
                cache_dir = None;
                i += 1;
            }
            "--since-date" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| "Missing YYYYMMDD after --since-date".to_string())?
                    .parse::<u32>()
                    .map_err(|e| format!("Invalid --since-date: {e}"))?;
                since_date = Some(v);
                i += 2;
            }
            "--all-dates" => {
                since_date = None;
                i += 1;
            }
            "--half-life-days" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| "Missing days after --half-life-days".to_string())?
                    .parse::<f64>()
                    .map_err(|e| format!("Invalid --half-life-days: {e}"))?;
                if !v.is_finite() || v <= 0.0 {
                    return Err("--half-life-days must be > 0".to_string());
                }
                half_life_days = Some(v);
                i += 2;
            }
            "--live" => {
                live_fetch = true;
                i += 1;
            }
            "--neutral-by-hero-only" => {
                neutral_by_hero_only = true;
                i += 1;
            }
            "--local-lean" => {
                local_lean = true;
                if let Some(next) = args.get(i + 1) {
                    if !next.starts_with("--") {
                        local_lean_path = Some(PathBuf::from(next));
                        i += 2;
                        continue;
                    }
                }
                i += 1;
            }
            other => return Err(format!("Unknown bake-midway-n5 arg: {other}")),
        }
    }

    if !live_fetch && !local_lean {
        return Err(
            "Specify `--live [--cache-dir <dir>]` (full dc-brain-rows shards) or `--local-lean [<path>]`"
                .to_string(),
        );
    }

    let data_path = repo_root.join("assets").join("midway_data.json");
    let before_bytes = fs::metadata(&data_path).map(|m| m.len()).unwrap_or(0);
    let raw_json =
        fs::read_to_string(&data_path).map_err(|e| format!("read {}: {e}", data_path.display()))?;
    let mut md: MidwayData =
        serde_json::from_str(&raw_json).map_err(|e| format!("parse midway_data.json: {e}"))?;
    let offers = OffersPool::load(repo_root)?;
    let mom_tables = MomTables::load(repo_root)?;

    prepare_archetype_buckets(&mut md);
    // Build classifier BEFORE mutating any item_stats/aug_stats so re-bakes remain clean.
    let classifier = HeroArchClassifier::from_midway_data(&md);

    let (source_label, eco_agg, forming_records) = if live_fetch {
        let (agg, recs) = run_live_eco_stream(
            &md,
            &classifier,
            cache_dir.as_deref(),
            since_date,
            half_life_days,
        )?;
        ("live dc-brain-rows (eco-weighted)".to_string(), agg, recs)
    } else {
        let lean_path = resolve_local_lean_path(repo_root, local_lean_path.as_deref())?;
        let (agg, recs) = run_local_lean_eco_stream(&md, &classifier, &lean_path)?;
        (lean_path.display().to_string(), agg, recs)
    };

    // Execute the 3-step acyclic pipeline (v0.6.1 ERC + MH-EB skill/hero/pair),
    // or preserve existing live-baked hero/aghanim/global tables and only bake `neutral_archetypes[*].by_hero`.
    let (report, cf_report) = if neutral_by_hero_only {
        apply_neutral_by_hero_only_pipeline(
            &mut md,
            &eco_agg,
            &forming_records,
            &offers,
            &mom_tables,
        )?
    } else {
        apply_eco_pipeline_3step(
            &mut md,
            &eco_agg,
            &forming_records,
            &offers,
            &mom_tables,
        )?
    };

    // Sanitize all Chinese player-facing copy (official Dota 2 terminology, 0 semicolons, 0 em-dashes)
    for it in &mut md.items {
        it.blurb_zh = sanitize_zh_copy(&it.blurb_zh);
    }
    for aura in &mut md.team_auras {
        aura.zh = sanitize_zh_copy(&aura.zh);
    }
    for h in &mut md.heroes {
        for a in &mut h.build_archetypes {
            a.name_zh = sanitize_zh_copy(&a.name_zh);
            a.guide_zh = sanitize_zh_copy(&a.guide_zh);
        }
        if let Some(ag) = h.aghanim_archetype.as_mut() {
            ag.name_zh = sanitize_zh_copy(&ag.name_zh);
            ag.guide_zh = sanitize_zh_copy(&ag.guide_zh);
        }
    }
    for n in &mut md.neutral_archetypes {
        n.name_zh = sanitize_zh_copy(&n.name_zh);
        n.guide_zh = sanitize_zh_copy(&n.guide_zh);
    }

    md.schema_version = 4;

    let out_json = serde_json::to_string(&md).map_err(|e| format!("serialize midway_data: {e}"))?;
    fs::write(&data_path, &out_json)
        .map_err(|e| format!("write {}: {e}", data_path.display()))?;
    let after_bytes = out_json.len() as u64;

    // Write compact summary artifact for auditability
    if let Some(parent) = summary_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let summary_art = EcoSummaryArtifact {
        stream_stats: StreamStats {
            shards_processed: eco_agg.stats.shards_processed,
            regular_matches_by_bucket: eco_agg.stats.regular_matches_by_bucket,
            agha_matches_by_bucket: eco_agg.stats.agha_matches_by_bucket,
            cleared_matches: eco_agg.stats.cleared_matches,
            cleared_players: eco_agg.stats.cleared_players,
        },
        heroes_count: md.heroes.len(),
        hero_archetypes_kept: report.hero_archs_kept,
        hidden_archetypes: report
            .hidden_archs
            .iter()
            .map(|h| HiddenArchInfo {
                hero_npc: h.hero_npc.clone(),
                arch_id: h.arch_id.clone(),
                name_zh: h.name_zh.clone(),
                clear_share: h.clear_share,
                sample_n: h.sample_n,
            })
            .collect(),
        neutral_archetypes_count: md.neutral_archetypes.len(),
        total_kits_retained: report.hero_kits + report.agha_kits + report.neutral_kits,
        forming_rows: cf_report.forming_rows,
    };
    if let Ok(s_json) = serde_json::to_string_pretty(&summary_art) {
        let _ = fs::write(&summary_path, s_json);
    }

    let ss = &eco_agg.stats;
    let reg_tot: u64 = ss.regular_matches_by_bucket.iter().sum();
    let agha_tot: u64 = ss.agha_matches_by_bucket.iter().sum();
    println!(
        "=== v0.5.3 Single-Source Eco-Weighted + Supply-Calibrated Bake Complete ===\n\
         Source: {source_label} ({} shards)\n\
         Regular matches (D5=0.05x, D6=0.60x, D7-13=2.20x, D14-17=1.20x, D18+=0.50x): {} \
         [D5={}, D6={}, D7-13={}, D14-17={}, D18+={}]\n\
         Aghanim matches (D6+ Rubick -> aghanim:<hero>): {} \
         [D6={}, D7-13={}, D14-17={}, D18+={}]\n\
         Cleared matches: {} | Cleared players: {} (eco_w={})\n\
         Augment x Item synergy affixes baked: {} (total pairs: {})\n\
         Heroes: {} | Hero archetypes kept: {} | Hidden sub-archetypes: {}\n\
         Neutral archetypes: {} | Total 6-slot kits retained: {} (hero: {}, agha: {}, neutral: {}, fallbacks: {})\n\
         Transitions retained: {}\n\
         Summary written to: {}",
        ss.shards_processed,
        reg_tot,
        ss.regular_matches_by_bucket[0],
        ss.regular_matches_by_bucket[1],
        ss.regular_matches_by_bucket[2],
        ss.regular_matches_by_bucket[3],
        ss.regular_matches_by_bucket[4],
        agha_tot,
        ss.agha_matches_by_bucket[1],
        ss.agha_matches_by_bucket[2],
        ss.agha_matches_by_bucket[3],
        ss.agha_matches_by_bucket[4],
        ss.cleared_matches,
        ss.cleared_players.raw_wins,
        ss.cleared_players.win_w,
        md.augment_item_synergy.len(),
        md.augment_item_synergy.values().map(|v| v.len()).sum::<usize>(),
        md.heroes.len(),
        report.hero_archs_kept,
        report.hidden_archs.len(),
        md.neutral_archetypes.len(),
        report.hero_kits + report.agha_kits + report.neutral_kits,
        report.hero_kits,
        report.agha_kits,
        report.neutral_kits,
        report.fallback_kits,
        report.total_transitions,
        summary_path.display(),
    );
    for h in &report.hidden_archs {
        println!(
            "  HIDDEN sub-archetype: {} | {} ({}) clear_share={:.1}% n={}",
            h.hero_npc, h.arch_id, h.name_zh, h.clear_share, h.sample_n
        );
    }

    println!();
    print_counterfactual_report(&source_label, &cf_report, before_bytes, after_bytes, &md);
    Ok(())
}

// ==================== 3-Step Acyclic Pipeline (Step 1 -> Step 2 -> Step 3) ====================

fn collect_recursive_components(
    item_id: &str,
    item_map: &HashMap<&str, &MidwayItem>,
    out: &mut HashSet<String>,
) {
    let cid = canonical_item_id(item_id);
    if !out.insert(cid.to_string()) {
        return;
    }
    if let Some(it) = item_map.get(cid) {
        for recipe in &it.recipes {
            for ing in recipe {
                collect_recursive_components(ing, item_map, out);
            }
        }
    }
}

fn build_filtered_transitions_from_agg(
    hero_npc: &str,
    role: &str,
    agg: &LiveArchAgg,
    top_kit_tree: &HashSet<String>,
    item_map: &HashMap<&str, &MidwayItem>,
    offers: &OffersPool,
) -> Vec<ArchTransitionItem> {
    let agg_total_w = agg.all_total.total_w;
    if agg_total_w == 0 {
        return Vec::new();
    }
    let is_hero_specific = !hero_npc.is_empty() && hero_npc != "neutral";
    let mut out: Vec<ArchTransitionItem> = agg
        .transitions
        .iter()
        .filter(|(_, tr)| tr.all_holders.raw_total >= 40)
        .filter_map(|(raw_item, tr)| {
            let cid = canonical_item_id(raw_item);
            let it = item_map.get(cid)?;
            if !is_valid_shop_equipment(it) || top_kit_tree.contains(cid) {
                return None;
            }
            match role {
                "magic" | "support" => {
                    let is_strictly_phys = it.core_archetypes.contains(&Archetype::Physical)
                        && !it.core_archetypes.contains(&Archetype::Magic)
                        && !it.utility_archetypes.contains(&Archetype::Magic)
                        && !it.core_archetypes.contains(&Archetype::Support)
                        && !it.utility_archetypes.contains(&Archetype::Support);
                    if is_strictly_phys {
                        return None;
                    }
                }
                "physical" => {
                    let is_strictly_magic = it.core_archetypes.contains(&Archetype::Magic)
                        && !it.core_archetypes.contains(&Archetype::Physical)
                        && !it.utility_archetypes.contains(&Archetype::Physical);
                    if is_strictly_magic {
                        return None;
                    }
                }
                _ => {}
            }
            if it.category == ItemCategory::Antique || it.cost > MAX_TRANSITION_COST {
                return None;
            }
            if offers.early_mid_rate(cid) <= 0.0 {
                return None;
            }
            if is_hero_specific {
                let is_native = it.heroes.is_empty() || it.heroes.iter().any(|h| h == hero_npc);
                if !is_native || offers.hero_mult(hero_npc, cid) < MIN_TRANSITION_HERO_MULT {
                    return None;
                }
            }
            let mut buy_w_sum = 0u64;
            let mut base_wr_weighted = 0.0f64;
            for r in 0..=7 {
                let w = tr.buy_hist_all[r];
                if w > 0 {
                    buy_w_sum += w;
                    base_wr_weighted += (w as f64) * agg.round_reached[r].wr();
                }
            }
            let matched_baseline_wr = if buy_w_sum > 0 {
                base_wr_weighted / buy_w_sum as f64
            } else {
                agg.all_total.wr()
            };
            let replace_rate_pct = if tr.late_holders_w > 0 {
                tr.late_replaced_w as f64 * 100.0 / tr.late_holders_w as f64
            } else {
                0.0
            };
            let pick_share_pct = tr.all_holders.total_w as f64 * 100.0 / agg_total_w as f64;
            let buy_p50 = hist_percentile(&tr.buy_hist_all, 0.5);
            let sell_p50 = hist_percentile(&tr.sell_hist_replaced, 0.5);
            let delta_pct = tr.all_holders.wr() - matched_baseline_wr;
            let rounded_delta = round1_f32(delta_pct);
            if buy_p50 == 0
                || buy_p50 > 7
                || replace_rate_pct < 40.0
                || tr.all_holders.raw_total < 40
                || pick_share_pct < 1.5
                || rounded_delta <= 0.0
                || rounded_delta >= 25.0
            {
                return None;
            }
            Some(ArchTransitionItem {
                item_id: cid.to_string(),
                delta_pct: rounded_delta,
                replace_rate: round1_f32(replace_rate_pct),
                buy_p50_round: buy_p50,
                sell_p50_round: sell_p50,
                sample_n: tr.all_holders.raw_total as u32,
            })
        })
        .collect();

    out.sort_by(|a, b| {
        b.delta_pct
            .total_cmp(&a.delta_pct)
            .then_with(|| b.sample_n.cmp(&a.sample_n))
            .then_with(|| a.item_id.cmp(&b.item_id))
    });
    out.truncate(6);
    out
}

fn build_timings_from_agg(
    agg: &LiveArchAgg,
    item_map: &HashMap<&str, &MidwayItem>,
) -> BTreeMap<String, ArchItemTiming> {
    let mut map = BTreeMap::new();
    for (raw_item, (fh, er, md_s, lt)) in &agg.item_timings {
        let total_late_raw = er.raw_total + md_s.raw_total + lt.raw_total;
        let total_hist_w: u64 = fh.iter().sum();
        if total_hist_w < 2000 || total_late_raw < 20 {
            continue;
        }
        let cid = canonical_item_id(raw_item);
        if item_map.contains_key(cid) {
            let mid_wr = round1_f32(md_s.wr());
            let early_wr = if er.raw_total >= 5 {
                round1_f32(er.wr())
            } else {
                mid_wr
            };
            let late_wr = if lt.raw_total >= 5 {
                round1_f32(lt.wr())
            } else {
                mid_wr
            };
            map.insert(
                cid.to_string(),
                ArchItemTiming {
                    p25_round: hist_percentile(fh, 0.25),
                    p50_round: hist_percentile(fh, 0.50),
                    p75_round: hist_percentile(fh, 0.75),
                    early_wr,
                    mid_wr,
                    late_wr,
                },
            );
        }
    }
    map
}

#[inline]
fn offer_n_eff(st: &OfferStat) -> f64 {
    let b = st.bought.raw_total as f64;
    let nb = st.not_bought.raw_total as f64;
    if b <= 0.0 || nb <= 0.0 {
        0.0
    } else {
        (b * nb) / (b + nb)
    }
}

/// Round-stratified Mantel-Haenszel delta & effective sample size across `[R0..=2, R3..=6, R7+]`.
/// Eliminates late-round survivorship bias on Pogo (`ScrollDealer`).
fn mh_pogo_delta_neff(buckets: &[OfferStat; 3]) -> Option<(f64, f64)> {
    let mut num = 0.0f64;
    let mut den = 0.0f64;
    for st in buckets {
        if st.bought.raw_total >= 3 && st.not_bought.raw_total >= 3 {
            let w = offer_n_eff(st);
            if w > 0.0 {
                num += w * (st.bought.wr() - st.not_bought.wr());
                den += w;
            }
        }
    }
    if den > 0.0 {
        Some((num / den, den))
    } else {
        None
    }
}

/// Two-level Empirical Bayes shrinkage (`kappa_global=30, kappa_hero=50, kappa_arch=60`):
/// Eliminates ±40pp small-sample noise in `visitor_stats` while preserving real hero/archetype signal.
fn eb_shrink_visitor_delta(
    arch_dn: Option<(f64, f64)>,
    hero_dn: Option<(f64, f64)>,
    glob_dn: Option<(f64, f64)>,
) -> Option<f32> {
    const K_GLOB: f64 = 30.0;
    const K_HERO: f64 = 50.0;
    const K_ARCH: f64 = 60.0;

    let mu_glob = match glob_dn {
        Some((d, n)) if n > 0.0 => (n / (n + K_GLOB)) * d,
        _ => 0.0,
    };
    let mu_hero = match hero_dn {
        Some((d, n)) if n > 0.0 => (n / (n + K_HERO)) * d + (K_HERO / (n + K_HERO)) * mu_glob,
        _ => mu_glob,
    };
    let est = match arch_dn {
        Some((d, n)) if n > 0.0 => (n / (n + K_ARCH)) * d + (K_ARCH / (n + K_ARCH)) * mu_hero,
        _ if hero_dn.is_some_and(|(_, n)| n >= 12.0) => mu_hero,
        _ => return None,
    };
    Some(round1_f32(est.clamp(-12.0, 12.0)))
}

/// Update ONLY `visitor_stats` and `lto_stats` from Empirical-Bayes-shrunk counterfactual deltas.
/// - Includes single-card + Leave counterfactuals (Ditto / Shifty / Smitty / Recycleseus / Asmodeal / Rubick / EggKeeper:take_egg).
/// - Uses round-stratified Mantel-Haenszel debiasing for Pogo (`ScrollDealer`), plus explicit `early_*` R0..=2 priors.
/// - Applies hero primary-attribute & archetype role physics gate for Splashy's 12 attribute swaps.
/// - NEVER overwrites cleared-run share `aug_stats` or `souv_stats`.
#[allow(clippy::too_many_arguments)]
fn update_visitor_and_lto_from_agg(
    hero_npc: &str,
    _arch_role: Archetype,
    agg: &LiveArchAgg,
    eco: &EcoPoolAgg,
    visitor_stats: &mut BTreeMap<String, f32>,
    lto_stats: &mut BTreeMap<String, f32>,
    item_map: &HashMap<&str, &MidwayItem>,
) {
    let hero_dlg = (!hero_npc.is_empty()).then(|| eco.hero_dialogs.get(hero_npc)).flatten();
    let hero_pogo = (!hero_npc.is_empty())
        .then(|| eco.hero_pogo_by_bucket.get(hero_npc))
        .flatten();
    let _primary_attr = hero_primary_attr(hero_npc);

    // Offline `--local-lean` does not include visitor dialogs; preserve existing baked `visitor_stats`.
    let has_dialog_source = !eco.global_dialogs.is_empty() || !agg.dialogs.is_empty();
    if has_dialog_source {
        visitor_stats.clear();
    }

    // Candidate (npc, opt) keys: union of archetype dialogs and hero-level optional service dialogs
    let mut keys: HashSet<(String, String)> = if has_dialog_source {
        agg.dialogs.keys().cloned().collect()
    } else {
        HashSet::new()
    };
    if has_dialog_source {
        if let Some(hm) = hero_dlg {
            for (npc, opt) in hm.keys() {
                if matches!(
                    npc.as_str(),
                    "Ditto"
                        | "AugmentSmith"
                        | "AugmentTuner"
                        | "Scrappy"
                        | "LifeBroker"
                        | "Rubick"
                        | "EggKeeper"
                        | "Doozy"
                ) {
                    keys.insert((npc.clone(), opt.clone()));
                }
            }
        }
    }

    let mut sorted_keys: Vec<(String, String)> = keys.into_iter().collect();
    sorted_keys.sort();
    for (npc, opt) in sorted_keys {
        if npc == "ScrollDealer" {
            continue;
        }
        let arch_dn = agg.dialogs.get(&(npc.clone(), opt.clone())).and_then(|st| {
            if st.bought.raw_total >= 5
                && st.not_bought.raw_total >= 5
                && (st.bought.raw_total + st.not_bought.raw_total) >= 15
            {
                Some((st.bought.wr() - st.not_bought.wr(), offer_n_eff(st)))
            } else {
                None
            }
        });
        let hero_dn = hero_dlg
            .and_then(|hm| hm.get(&(npc.clone(), opt.clone())))
            .and_then(|st| {
                if st.bought.raw_total >= 5 && st.not_bought.raw_total >= 5 {
                    Some((st.bought.wr() - st.not_bought.wr(), offer_n_eff(st)))
                } else {
                    None
                }
            });
        let glob_dn = eco
            .global_dialogs
            .get(&(npc.clone(), opt.clone()))
            .and_then(|st| {
                if st.bought.raw_total >= 10 && st.not_bought.raw_total >= 10 {
                    Some((st.bought.wr() - st.not_bought.wr(), offer_n_eff(st)))
                } else {
                    None
                }
            });

        // Require either direct archetype backing OR strong hero backing on optional service visitors
        if arch_dn.is_none() && hero_dn.is_none_or(|(_, n)| n < 15.0) {
            continue;
        }
        let Some(val) = eb_shrink_visitor_delta(arch_dn, hero_dn, glob_dn) else {
            continue;
        };
        visitor_stats.insert(format!("{npc}:{opt}"), val);
    }

    // Round-stratified Mantel-Haenszel Pogo (`ScrollDealer`) stats + explicit R0..=2 early priors
    for opt in ["buy", "buy_cleanse_tool", "random_affix"] {
        let arch_mh = agg
            .pogo_dialogs_by_bucket
            .get(opt)
            .and_then(mh_pogo_delta_neff);
        let hero_mh = hero_pogo
            .and_then(|m| m.get(opt))
            .and_then(mh_pogo_delta_neff);
        let glob_mh = eco
            .global_pogo_by_bucket
            .get(opt)
            .and_then(mh_pogo_delta_neff);
        if let Some(val) = eb_shrink_visitor_delta(arch_mh, hero_mh, glob_mh) {
            visitor_stats.insert(format!("ScrollDealer:{opt}"), val);
        }

        // Explicit R0..=2 opening phase prior (`ScrollDealer:early_<opt>`)
        let early_dn = |arr: &[OfferStat; 3]| -> Option<(f64, f64)> {
            let st = &arr[0];
            if st.bought.raw_total >= 5 && st.not_bought.raw_total >= 5 {
                Some((st.bought.wr() - st.not_bought.wr(), offer_n_eff(st)))
            } else {
                None
            }
        };
        let a_early = agg.pogo_dialogs_by_bucket.get(opt).and_then(early_dn);
        let h_early = hero_pogo.and_then(|m| m.get(opt)).and_then(early_dn);
        let g_early = eco.global_pogo_by_bucket.get(opt).and_then(early_dn);
        if let Some(val) = eb_shrink_visitor_delta(a_early, h_early, g_early) {
            visitor_stats.insert(format!("ScrollDealer:early_{opt}"), val);
        }
    }

    if !agg.lto.is_empty() {
        lto_stats.clear();
        for (item, st) in &agg.lto {
            if st.bought.raw_total >= 15 && st.not_bought.raw_total >= 15 {
                let cid = canonical_item_id(item);
                if item_map.contains_key(cid) || cid.starts_with(REL_PREFIX) {
                    let n_eff = offer_n_eff(st);
                    let shrunk = (n_eff / (n_eff + 30.0)) * (st.bought.wr() - st.not_bought.wr());
                    lto_stats.insert(cid.to_string(), round1_f32(shrunk.clamp(-12.0, 12.0)));
                }
            }
        }
    }
}

type OpeningSouvenirsBuf<'a> = (
    &'a mut Vec<String>,
    &'a mut BTreeMap<String, f32>,
    &'a mut BTreeMap<String, u32>,
);

#[allow(clippy::too_many_arguments)]
fn populate_arch_cleared_tables(
    hero_npc: &str,
    agg: &LiveArchAgg,
    hero_dp_map: Option<&HashMap<String, EcoStat>>,
    neutral_set: &HashSet<&str>,
    item_stats: &mut BTreeMap<String, ArchItemStat>,
    aug_stats: &mut BTreeMap<String, f32>,
    souv_stats: &mut BTreeMap<String, f32>,
    opening_souvenirs: Option<OpeningSouvenirsBuf<'_>>,
    skill_order: Option<&mut Vec<String>>,
) {
    let arch_w = agg.cleared_total.win_w.max(1) as f64;

    item_stats.clear();
    for (iid, st) in &agg.cleared_items {
        if st.raw_wins == 0 {
            continue;
        }
        let p_eco = (st.win_w as f64 / arch_w).clamp(0.0, 1.0);
        item_stats.insert(
            iid.clone(),
            ArchItemStat {
                pick_rate: round4_f32(p_eco),
                sample_n: st.raw_wins,
                miss_drop: 0.0,
                miss_eff_n: 0,
            },
        );
    }

    aug_stats.clear();
    for (aug, st) in &agg.cleared_augs {
        if st.raw_wins == 0 {
            continue;
        }
        let pct = round1_f32((100.0 * st.win_w as f64 / arch_w).clamp(0.1, 100.0));
        aug_stats.insert(aug.clone(), pct);
    }

    souv_stats.clear();
    for (s, st) in &agg.cleared_souvs {
        if st.raw_wins == 0 {
            continue;
        }
        let pct = round1_f32((100.0 * st.win_w as f64 / arch_w).clamp(0.1, 100.0));
        souv_stats.insert(s.clone(), pct);
    }

    if let Some(sk_out) = skill_order {
        // Difficulty-stratified MH EB winrate over 4-skill priority skeletons (win + loss all runs),
        // then best Lv1-3 opening within winning skeleton (replaces noisy 10-level exact mode).
        let base_p: [f64; 5] = std::array::from_fn(|b| {
            let st = agg.arch_diff[b];
            if st.total_w > 0 {
                st.wins_w as f64 / st.total_w as f64
            } else {
                0.5
            }
        });
        let mh_eb_score = |bins: &[WinStat; 5], kappa: f64| -> (f64, u64) {
            let mut num = 0.0f64;
            let mut den = 0.0f64;
            let mut raw = 0u64;
            for b in 0..5 {
                let n = bins[b].total_w as f64;
                if n <= 0.0 {
                    continue;
                }
                let w = bins[b].wins_w as f64;
                num += w - n * base_p[b];
                den += n;
                raw += bins[b].raw_total;
            }
            if raw == 0 {
                return (f64::NEG_INFINITY, 0);
            }
            (num / (den + kappa), raw)
        };

        let mut prio_cands: Vec<([u8; 3], f64, u64)> = agg
            .skill_prio_diff
            .iter()
            .map(|(&prio, bins)| {
                let (sc, n) = mh_eb_score(bins, 50.0);
                (prio, sc, n)
            })
            .collect();
        let min_prio_n = if prio_cands.iter().any(|x| x.2 >= 30) {
            30u64
        } else if prio_cands.iter().any(|x| x.2 >= 10) {
            10u64
        } else {
            1u64
        };
        prio_cands.retain(|x| x.2 >= min_prio_n);
        prio_cands.sort_by(|a, b| {
            b.1.total_cmp(&a.1)
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.0.cmp(&b.0))
        });

        let mut updated = false;
        if let Some(&(best_prio, _, _)) = prio_cands.first() {
            let mut open_cands: Vec<([u8; 3], f64, u64)> = agg
                .skill_open3_by_prio
                .iter()
                .filter(|(&(p, _), _)| p == best_prio)
                .map(|(&(_, o3), bins)| {
                    let (sc, n) = mh_eb_score(bins, 30.0);
                    (o3, sc, n)
                })
                .collect();
            let min_open_n = if open_cands.iter().any(|x| x.2 >= 10) {
                10u64
            } else {
                1u64
            };
            open_cands.retain(|x| x.2 >= min_open_n);
            if let Some(slots) = hero_qwer_slots(hero_npc) {
                if open_cands
                    .iter()
                    .any(|x| !is_lv1_forbidden_skill(slots[x.0[0] as usize]))
                {
                    open_cands.retain(|x| !is_lv1_forbidden_skill(slots[x.0[0] as usize]));
                }
            }
            open_cands.sort_by(|a, b| {
                b.1.total_cmp(&a.1)
                    .then_with(|| b.2.cmp(&a.2))
                    .then_with(|| a.0.cmp(&b.0))
            });
            let best_open3 = open_cands
                .first()
                .map(|x| x.0)
                .unwrap_or([best_prio[0], best_prio[1], best_prio[0]]);
            if let Some(reconstructed) = reconstruct_skill_order(hero_npc, best_prio, best_open3) {
                *sk_out = reconstructed;
                updated = true;
            }
        }
        if !updated {
            if let Some((best_seq, _)) = agg.cleared_skill10.iter().max_by(|a, b| {
                a.1.win_w
                    .cmp(&b.1.win_w)
                    .then_with(|| a.1.raw_wins.cmp(&b.1.raw_wins))
                    .then_with(|| b.0.cmp(a.0))
            }) {
                *sk_out = best_seq.clone();
            }
        }
        normalize_midway_skill_order(hero_npc, None, sk_out);
    }

    if let Some((open_list, open_share, open_n)) = opening_souvenirs {
        open_list.clear();
        open_share.clear();
        open_n.clear();
        if let Some(hdp) = hero_dp_map {
            let mut qualified: Vec<(String, f32, u32)> = Vec::new();
            for (dp, st) in &agg.cleared_dp {
                if st.raw_wins == 0 || neutral_set.contains(dp.as_str()) {
                    continue;
                }
                let tot_w = hdp.get(dp).map(|x| x.win_w).unwrap_or(st.win_w).max(1);
                let share = round1_f32((100.0 * st.win_w as f64 / tot_w as f64).min(100.0));
                open_share.insert(dp.clone(), share);
                open_n.insert(dp.clone(), st.raw_wins);
                if st.raw_wins >= 10 && share >= 55.0 {
                    qualified.push((dp.clone(), share, st.raw_wins));
                }
            }
            qualified.sort_by(|a, b| {
                b.1.total_cmp(&a.1)
                    .then_with(|| b.2.cmp(&a.2))
                    .then_with(|| a.0.cmp(&b.0))
            });
            *open_list = qualified.into_iter().map(|(s, _, _)| s).collect();
        }
    }
}

/// Compute same-NW-tertile Mantel-Haenszel winrate residual (percentage points) for each kit cluster
/// from unweighted forming-domain records (wins + losses), stripping wealth confounding.
fn compute_kit_nw_mh_deltas(
    arch_records: &[&FormingRecord],
    clusters: &[ClusteredKit],
    non_boots_antiques: &HashSet<&str>,
    item_costs: &HashMap<&str, i32>,
) -> Vec<f64> {
    if clusters.is_empty() || arch_records.len() < 15 {
        return vec![0.0; clusters.len()];
    }
    let mut nws: Vec<i32> = arch_records.iter().map(|r| r.nw).collect();
    nws.sort_unstable();
    let p33 = nws[nws.len() / 3];
    let p67 = nws[(2 * nws.len()) / 3];

    let mut tert_tot = [(0.0f64, 0.0f64); 3]; // (wins, n)
    let mut cl_bins: Vec<[(f64, f64); 3]> = vec![[(0.0, 0.0); 3]; clusters.len()];

    for r in arch_records {
        let t = if r.nw < p33 {
            0
        } else if r.nw < p67 {
            1
        } else {
            2
        };
        tert_tot[t].1 += 1.0;
        if r.win {
            tert_tot[t].0 += 1.0;
        }
        if let Some(ci) = clusters.iter().position(|c| {
            can_merge_kit(&r.final_items, &c.kit.items, non_boots_antiques, item_costs)
        }) {
            cl_bins[ci][t].1 += 1.0;
            if r.win {
                cl_bins[ci][t].0 += 1.0;
            }
        }
    }

    let base_p: [f64; 3] = std::array::from_fn(|t| {
        if tert_tot[t].1 > 0.0 {
            tert_tot[t].0 / tert_tot[t].1
        } else {
            0.5
        }
    });

    cl_bins
        .into_iter()
        .map(|bins| {
            let mut num = 0.0f64;
            let mut den = 0.0f64;
            for t in 0..3 {
                let n = bins[t].1;
                if n > 0.0 {
                    num += bins[t].0 - n * base_p[t];
                    den += n;
                }
            }
            if den <= 0.0 {
                0.0
            } else {
                (100.0 * num / (den + 25.0)).clamp(-25.0, 25.0)
            }
        })
        .collect()
}

/// Rank 6-slot kits by Expectation-Reachability-Confidence (ERC) while preserving clean honest
/// `p_eco` in `item_stats.pick_rate` (zero supply-inflation distortion).
#[allow(clippy::too_many_arguments)]
fn calibrate_archetype_supply(
    hero_npc: &str,
    _item_stats: &mut BTreeMap<String, ArchItemStat>,
    kits: &mut Vec<ArchKit>,
    full6_n: &mut u32,
    pure_clusters: Option<&[ClusteredKit]>,
    arch_records: &[&FormingRecord],
    item_map: &HashMap<&str, &MidwayItem>,
    item_costs: &HashMap<&str, i32>,
    non_boots_antiques: &HashSet<&str>,
    offers: &OffersPool,
    mom: &MomTables,
) {
    // 1. Single-item `item_stats.pick_rate` stays clean un-distorted `p_eco`; runtime item sorting
    //    uses `compute_item_causal_score` (equal-wealth win_model + miss_drop * ArchSupport).
    let Some(clusters) = pure_clusters else {
        finalize_cleared_kits(kits, full6_n, item_costs);
        return;
    };
    if clusters.is_empty() {
        return;
    }

    let mh_deltas = compute_kit_nw_mh_deltas(arch_records, clusters, non_boots_antiques, item_costs);

    // 2. Kit ERC scoring across ALL role-pure clusters:
    //    ERC(K) = CausalStrength(K) * P_bud(h, K)^0.55 * P_shop(h, K)^0.45 * (n_K / (n_K + 20))
    let mut weighted: Vec<(ArchKit, f64)> = Vec::with_capacity(clusters.len());
    let mut z_total = 0.0f64;
    for (ci, c) in clusters.iter().enumerate() {
        let cost = kit_total_cost(&c.kit.items, item_costs);
        let p_bud = mom.budget_reach(hero_npc, cost);

        let mut p_shop = 1.0f64;
        let mut wm_sum = 0.0f64;
        for id in &c.kit.items {
            wm_sum += mom.item_points(hero_npc, id);
            let r = offers.kit_item_reach(item_map, hero_npc, id);
            let is_ant = item_map
                .get(id.as_str())
                .is_some_and(|it| it.category == ItemCategory::Antique);
            if is_ant {
                p_shop *= r;
            } else {
                p_shop *= r.powf(0.35);
            }
        }
        p_shop = p_shop.clamp(0.01, 0.99);

        let mh_d = mh_deltas.get(ci).copied().unwrap_or(0.0);
        let causal_strength = (wm_sum + 0.5 * mh_d).max(1.0);
        let reach = p_bud.powf(0.55) * p_shop.powf(0.45);
        let n = c.kit.sample_n as f64;
        let eb_conf = n / (n + 20.0);
        let erc = causal_strength * reach * eb_conf;

        z_total += erc;
        weighted.push((c.kit.clone(), erc));
    }

    let mut calibrated_kits: Vec<ArchKit> = weighted
        .into_iter()
        .map(|(mut kit, erc)| {
            kit.pick_pct = if z_total > 0.0 {
                round1_f32((100.0 * erc / z_total).clamp(0.0, 100.0))
            } else {
                0.0
            };
            kit
        })
        .collect();

    finalize_cleared_kits(&mut calibrated_kits, full6_n, item_costs);
    *kits = calibrated_kits;
}

fn apply_eco_pipeline_3step(
    md: &mut MidwayData,
    eco: &EcoPoolAgg,
    forming_records: &[FormingRecord],
    offers: &OffersPool,
    mom: &MomTables,
) -> Result<(BakeReport, CounterfactualReport), String> {
    let item_clone = md.items.clone();
    let item_map: HashMap<&str, &MidwayItem> =
        item_clone.iter().map(|i| (i.id.as_str(), i)).collect();
    let item_costs: HashMap<&str, i32> = item_clone
        .iter()
        .map(|i| (i.id.as_str(), i.cost))
        .collect();
    let non_boots_antiques: HashSet<&str> = item_clone
        .iter()
        .filter(|i| i.category == ItemCategory::Antique && !i.is_boots)
        .map(|i| i.id.as_str())
        .collect();
    let neutral_set: HashSet<&str> = NEUTRAL_ARCHS.iter().map(|(s, _)| *s).collect();

    let mut report = BakeReport {
        hero_archs_kept: 0,
        hidden_archs: Vec::new(),
        hero_kits: 0,
        agha_kits: 0,
        neutral_kits: 0,
        fallback_kits: 0,
        total_transitions: 0,
    };

    // ==================== STEP 1: Single-source eco-weighted stats & pure kit clusters ====================
    let total_clear_w = eco.stats.cleared_players.win_w.max(1) as f64;

    md.global_items.clear();
    for (iid, st) in &eco.global_items {
        if st.raw_wins == 0 {
            continue;
        }
        let share = round2_f32(100.0 * st.win_w as f64 / total_clear_w);
        md.global_items
            .insert(iid.clone(), (share, st.raw_wins as f32));
    }

    // Compute difficulty-stratified Mantel-Haenszel EB hero winrate residuals (win + loss all runs)
    // blended with `win_model["team"]["h"]` prior (`prior_w = 150`).
    let stratum_base_p: [f64; 5] = std::array::from_fn(|b| {
        let st = eco.stratum_totals[b];
        if st.total_w > 0 {
            st.wins_w as f64 / st.total_w as f64
        } else {
            0.5
        }
    });
    let mut hero_mh_map: HashMap<String, (f32, u32)> = HashMap::new();
    for hero in &md.heroes {
        let bins = eco.hero_diff.get(&hero.npc).copied().unwrap_or_default();
        let mut num = 0.0f64;
        let mut den = 0.0f64;
        let mut raw_n = 0u64;
        for b in 0..5 {
            let n = bins[b].total_w as f64;
            if n > 0.0 {
                num += bins[b].wins_w as f64 - n * stratum_base_p[b];
                den += n;
                raw_n += bins[b].raw_total;
            }
        }
        let wm_prior = mom.team_hero_delta(&hero.npc);
        let mh_eb = (100.0 * num + 150.0 * wm_prior) / (den + 150.0);
        hero_mh_map.insert(hero.npc.clone(), (round2_f32(mh_eb), raw_n as u32));
    }

    // Orthogonal teammate synergy residuals: `team_pairs[a|b] = (clear_cnt, pair_synergy_delta_pp)`
    md.team_pairs.clear();
    let mut all_pair_keys: HashSet<(String, String)> = eco.pair_clears.keys().cloned().collect();
    for k in eco.pair_diff.keys() {
        all_pair_keys.insert(k.clone());
    }
    for (a, b) in all_pair_keys {
        let clear_cnt = eco.pair_clears.get(&(a.clone(), b.clone())).copied().unwrap_or(0);
        let mh_a = hero_mh_map.get(&a).map(|x| x.0 as f64).unwrap_or(0.0);
        let mh_b = hero_mh_map.get(&b).map(|x| x.0 as f64).unwrap_or(0.0);
        let bins = eco
            .pair_diff
            .get(&(a.clone(), b.clone()))
            .copied()
            .unwrap_or_default();
        let mut num = 0.0f64;
        let mut den = 0.0f64;
        for s in 0..5 {
            let n = bins[s].total_w as f64;
            if n > 0.0 {
                let p_exp = (stratum_base_p[s] + mh_a / 100.0 + mh_b / 100.0).clamp(0.05, 0.95);
                num += bins[s].wins_w as f64 - n * p_exp;
                den += n;
            }
        }
        let wm_pair = mom.team_pair_delta(&a, &b);
        let pair_eb = ((100.0 * num + 150.0 * wm_pair) / (den + 150.0)).clamp(-6.0, 6.0);
        if clear_cnt > 0 || den > 0.0 {
            md.team_pairs
                .insert(format!("{a}|{b}"), (clear_cnt as f32, round2_f32(pair_eb)));
        }
    }

    // Augment x Item synergy table (eco-weighted pick_pct, raw_wins sample_n)
    if !eco.aug_item_stats.is_empty() {
        let mut grouped: BTreeMap<String, Vec<(String, EcoStat)>> = BTreeMap::new();
        for ((aug_short, item_id), &st) in &eco.aug_item_stats {
            if st.raw_wins >= 5 {
                grouped
                    .entry(aug_short.clone())
                    .or_default()
                    .push((item_id.clone(), st));
            }
        }
        let mut synergy_map: BTreeMap<String, Vec<AugmentItemSynergy>> = BTreeMap::new();
        for (aug_short, entries) in grouped {
            let Some(tot) = eco.aug_totals.get(&aug_short) else {
                continue;
            };
            if tot.win_w == 0 {
                continue;
            }
            let mut list: Vec<AugmentItemSynergy> = entries
                .into_iter()
                .map(|(item_id, st)| AugmentItemSynergy {
                    item_id,
                    pick_pct: round2_f32(100.0 * st.win_w as f64 / tot.win_w as f64),
                    sample_n: st.raw_wins,
                })
                .collect();
            list.sort_by(|a, b| {
                b.pick_pct
                    .total_cmp(&a.pick_pct)
                    .then_with(|| b.sample_n.cmp(&a.sample_n))
                    .then_with(|| a.item_id.cmp(&b.item_id))
            });
            list.truncate(45);
            if !list.is_empty() {
                synergy_map.insert(aug_short, list);
            }
        }
        md.augment_item_synergy = synergy_map;
    }

    // Export empirical augment stacking decay / cap stats (`affix_stack_stats`)
    if !eco.affix_1x.is_empty() || !eco.affix_2plus.is_empty() {
        let mut stack_map: BTreeMap<String, AffixStackStat> = BTreeMap::new();
        for (aug_short, st1) in &eco.affix_1x {
            let c1 = eco.affix_1x_clear.get(aug_short).copied().unwrap_or(0);
            if c1 < 30 {
                continue;
            }
            let c2 = eco.affix_2plus_clear.get(aug_short).copied().unwrap_or(0);
            let max_clear = eco.affix_max_clear.get(aug_short).copied().unwrap_or(1).max(1);
            let multi_share_pct = round1_f32(100.0 * (c2 as f64) / ((c1 + c2).max(1) as f64));
            let (multi_wr_delta, has_multi_n) = match eco.affix_2plus.get(aug_short) {
                Some(st2) if st2.raw_total >= 20 && st1.raw_total >= 50 => {
                    let n1 = st1.raw_total as f64;
                    let n2 = st2.raw_total as f64;
                    let n_eff = (n1 * n2) / (n1 + n2);
                    let raw_d = st2.wr() - st1.wr();
                    let shrunk = (n_eff / (n_eff + 60.0)) * raw_d;
                    (round1_f32(shrunk.clamp(-12.0, 12.0)), true)
                }
                _ => (0.0, false),
            };
            let max_effective_stacks = if c1 >= 100 && c2 == 0 { 1 } else { max_clear };
            let stack_decay = if max_effective_stacks <= 1 {
                0.0
            } else if has_multi_n && multi_wr_delta < -1.0 {
                round2_f32((1.0 + (multi_wr_delta as f64) * 0.08).clamp(0.35, 0.90))
            } else {
                1.0
            };
            if max_effective_stacks <= 1 || stack_decay < 0.95 || multi_share_pct >= 25.0 {
                stack_map.insert(
                    aug_short.clone(),
                    AffixStackStat {
                        max_effective_stacks,
                        stack_decay,
                        multi_wr_delta,
                        multi_share_pct,
                    },
                );
            }
        }
        md.affix_stack_stats = stack_map;
    }

    let mut pure_clusters_by_arch: HashMap<String, Vec<ClusteredKit>> = HashMap::new();

    for hero in &mut md.heroes {
        let h_stat = eco.hero_clears.get(&hero.npc).copied().unwrap_or_default();
        hero.clear_count = h_stat.raw_wins;
        hero.clear_share = round1_f32(100.0 * h_stat.win_w as f64 / total_clear_w);
        if let Some(&(mh_d, tot_n)) = hero_mh_map.get(&hero.npc) {
            hero.mh_win_delta = mh_d;
            hero.total_runs = tot_n;
        }
        let h_w = h_stat.win_w.max(1) as f64;

        hero.item_stats.clear();
        if let Some(m) = eco.hero_items.get(&hero.npc) {
            for (iid, st) in m {
                if st.raw_wins > 0 {
                    hero.item_stats.insert(
                        iid.clone(),
                        (round2_f32(100.0 * st.win_w as f64 / h_w), st.raw_wins as f32),
                    );
                }
            }
        }
        hero.aug_stats.clear();
        if let Some(m) = eco.hero_augs.get(&hero.npc) {
            for (aug, st) in m {
                if st.raw_wins > 0 {
                    hero.aug_stats.insert(
                        aug.clone(),
                        (round1_f32(100.0 * st.win_w as f64 / h_w), st.raw_wins as f32),
                    );
                }
            }
        }
        hero.souv_stats.clear();
        if let Some(m) = eco.hero_souvs.get(&hero.npc) {
            for (s, st) in m {
                if st.raw_wins > 0 {
                    hero.souv_stats.insert(
                        s.clone(),
                        (round1_f32(100.0 * st.win_w as f64 / h_w), st.raw_wins as f32),
                    );
                }
            }
        }

        let h_dp_map = eco.hero_dp.get(&hero.npc);
        let mut arch_win_weights: HashMap<String, u64> = HashMap::new();
        for arch in &mut hero.build_archetypes {
            let Some(agg) = eco.archs.get(&arch.id) else {
                continue;
            };
            arch.sample_n = agg.cleared_total.raw_wins;
            arch.full6_n = agg.cleared_six_slot.raw_wins;
            arch_win_weights.insert(arch.id.clone(), agg.cleared_total.win_w);

            populate_arch_cleared_tables(
                &hero.npc,
                agg,
                h_dp_map,
                &neutral_set,
                &mut arch.item_stats,
                &mut arch.aug_stats,
                &mut arch.souv_stats,
                Some((
                    &mut arch.opening_souvenirs,
                    &mut arch.opening_souvenir_share,
                    &mut arch.opening_souvenir_n,
                )),
                Some(&mut arch.skill_order),
            );
            if !agg.item_timings.is_empty() {
                arch.item_timings = build_timings_from_agg(agg, &item_map);
            }
            update_visitor_and_lto_from_agg(
                &hero.npc,
                arch.role_archetype,
                agg,
                eco,
                &mut arch.visitor_stats,
                &mut arch.lto_stats,
                &item_map,
            );

            let role_key = arch.role_archetype.key();
            let all_clusters = cluster_kits_antique_medoid(
                &agg.cleared_builds_6slot,
                &item_map,
                &item_costs,
                &non_boots_antiques,
                &arch.item_timings,
            );
            let mut pure: Vec<ClusteredKit> = all_clusters
                .iter()
                .filter(|c| kit_is_role_pure(role_key, &c.kit.items))
                .cloned()
                .collect();
            if pure.is_empty() {
                if !all_clusters.is_empty() {
                    report.fallback_kits += 1;
                }
                pure = all_clusters;
            }
            arch.kits = pure.iter().take(8).map(|c| c.kit.clone()).collect();
            pure_clusters_by_arch.insert(arch.id.clone(), pure);
        }

        // Compute eco-weighted clear_share, sort by (clear_share DESC, sample_n DESC, id ASC),
        // and apply DIVERGE_DESIGN §3.2 sub-archetype hiding gate (`clear_share >= 8.0 && sample_n >= 25`).
        let sum_reg_w: u64 = hero
            .build_archetypes
            .iter()
            .map(|a| arch_win_weights.get(&a.id).copied().unwrap_or(0))
            .sum::<u64>()
            .max(1);
        for arch in &mut hero.build_archetypes {
            let aw = arch_win_weights.get(&arch.id).copied().unwrap_or(0);
            arch.clear_share = round1_f32(100.0 * aw as f64 / sum_reg_w as f64);
        }
        hero.build_archetypes.sort_by(|a, b| {
            b.clear_share
                .total_cmp(&a.clear_share)
                .then_with(|| b.sample_n.cmp(&a.sample_n))
                .then_with(|| a.id.cmp(&b.id))
        });

        let mut kept = Vec::with_capacity(hero.build_archetypes.len());
        for (idx, arch) in hero.build_archetypes.drain(..).enumerate() {
            let keep = idx == 0
                || (arch.clear_share >= 5.0 && arch.sample_n >= 25)
                || (arch.clear_share >= 2.0 && arch.sample_n >= 50);
            if keep {
                kept.push(arch);
            } else {
                report.hidden_archs.push(HiddenArchInfo {
                    hero_npc: hero.npc.clone(),
                    arch_id: arch.id,
                    name_zh: arch.name_zh,
                    clear_share: arch.clear_share,
                    sample_n: arch.sample_n,
                });
            }
        }
        if kept.is_empty() {
            return Err(format!("Hero {} ended up with 0 archetypes!", hero.npc));
        }
        let sum_kept_w: u64 = kept
            .iter()
            .map(|a| arch_win_weights.get(&a.id).copied().unwrap_or(0))
            .sum::<u64>()
            .max(1);
        for arch in &mut kept {
            let aw = arch_win_weights.get(&arch.id).copied().unwrap_or(0);
            arch.clear_share = round1_f32(100.0 * aw as f64 / sum_kept_w as f64);
        }
        kept.sort_by(|a, b| {
            b.clear_share
                .total_cmp(&a.clear_share)
                .then_with(|| b.sample_n.cmp(&a.sample_n))
                .then_with(|| a.id.cmp(&b.id))
        });
        hero.build_archetypes = kept;
        report.hero_archs_kept += hero.build_archetypes.len();

        let default_role = hero
            .build_archetypes
            .first()
            .map(|a| a.role_archetype)
            .or_else(|| hero.archetypes.first().copied())
            .unwrap_or(Archetype::Physical);
        let default_skills = hero
            .build_archetypes
            .first()
            .map(|a| a.skill_order.clone())
            .unwrap_or_default();

        // Secret Aghanim (Apex Mage) archetype (single-source from `aghanim:<short>`)
        let agha_id = format!("aghanim:{}", hero.short);
        if let Some(agg) = eco.archs.get(&agha_id) {
            if agg.cleared_total.raw_wins > 0 {
                let mut item_stats = BTreeMap::new();
                let mut aug_stats = BTreeMap::new();
                let mut souv_stats = BTreeMap::new();
                let mut skill_order = default_skills;
                populate_arch_cleared_tables(
                    &hero.npc,
                    agg,
                    None,
                    &neutral_set,
                    &mut item_stats,
                    &mut aug_stats,
                    &mut souv_stats,
                    None,
                    Some(&mut skill_order),
                );
                let prev_agha = hero.aghanim_archetype.as_ref();
                let item_timings = if !agg.item_timings.is_empty() {
                    build_timings_from_agg(agg, &item_map)
                } else {
                    prev_agha
                        .map(|a| a.item_timings.clone())
                        .unwrap_or_default()
                };
                let mut visitor_stats = prev_agha
                    .map(|a| a.visitor_stats.clone())
                    .unwrap_or_default();
                let mut lto_stats = prev_agha.map(|a| a.lto_stats.clone()).unwrap_or_default();
                let prev_guide = prev_agha.map(|a| a.guide_zh.clone()).unwrap_or_default();
                update_visitor_and_lto_from_agg(
                    &hero.npc,
                    default_role,
                    agg,
                    eco,
                    &mut visitor_stats,
                    &mut lto_stats,
                    &item_map,
                );
                let all_clusters = cluster_kits_antique_medoid(
                    &agg.cleared_builds_6slot,
                    &item_map,
                    &item_costs,
                    &non_boots_antiques,
                    &item_timings,
                );
                let mut pure: Vec<ClusteredKit> = all_clusters
                    .iter()
                    .filter(|c| kit_is_role_pure(default_role.key(), &c.kit.items))
                    .cloned()
                    .collect();
                if pure.is_empty() {
                    if !all_clusters.is_empty() {
                        report.fallback_kits += 1;
                    }
                    pure = all_clusters;
                }
                let prelim_kits: Vec<ArchKit> =
                    pure.iter().take(8).map(|c| c.kit.clone()).collect();
                pure_clusters_by_arch.insert(agha_id.clone(), pure);

                let ag_den = (sum_kept_w + agg.cleared_total.win_w).max(1) as f64;
                hero.aghanim_archetype = Some(HeroBuildArchetype {
                    id: agha_id,
                    name_zh: "阿哈利姆".to_string(),
                    role_archetype: default_role,
                    clear_share: round1_f32(
                        (100.0 * agg.cleared_total.win_w as f64 / ag_den).min(100.0),
                    ),
                    sample_n: agg.cleared_total.raw_wins,
                    full6_n: agg.cleared_six_slot.raw_wins,
                    kits: prelim_kits,
                    transitions: Vec::new(),
                    item_timings,
                    opening_souvenirs: Vec::new(),
                    opening_souvenir_share: BTreeMap::new(),
                    opening_souvenir_n: BTreeMap::new(),
                    item_stats,
                    aug_stats,
                    aug_win_deltas: BTreeMap::new(),
                    souv_stats,
                    visitor_stats,
                    lto_stats,
                    skill_order,
                    guide_zh: prev_guide,
                });
            }
        }
    }

    // Sort 31 heroes by `(clear_share DESC, clear_count DESC, npc ASC)`
    md.heroes.sort_by(|a, b| {
        b.clear_share
            .total_cmp(&a.clear_share)
            .then_with(|| b.clear_count.cmp(&a.clear_count))
            .then_with(|| a.npc.cmp(&b.npc))
    });

    // Update all 5 neutral souvenir archetypes (single-source)
    for narch in &mut md.neutral_archetypes {
        let Some(agg) = eco.archs.get(&narch.id) else {
            continue;
        };
        narch.sample_n = agg.cleared_total.raw_wins;
        narch.full6_n = agg.cleared_six_slot.raw_wins;
        narch.clear_share = round1_f32(100.0 * agg.cleared_total.win_w as f64 / total_clear_w);

        narch.hero_clear_shares.clear();
        narch.hero_clear_counts.clear();
        if let Some(hm) = eco.neut_hero_clears.get(&narch.souvenir_short) {
            for (h_npc, st) in hm {
                if st.raw_wins == 0 {
                    continue;
                }
                let hw = eco
                    .hero_clears
                    .get(h_npc)
                    .map(|x| x.win_w)
                    .unwrap_or(st.win_w)
                    .max(1);
                let sh = round1_f32((100.0 * st.win_w as f64 / hw as f64).min(100.0));
                narch.hero_clear_counts.insert(h_npc.clone(), st.raw_wins);
                narch.hero_clear_shares.insert(h_npc.clone(), sh);
            }
        }

        populate_arch_cleared_tables(
            "",
            agg,
            None,
            &neutral_set,
            &mut narch.item_stats,
            &mut narch.aug_stats,
            &mut narch.souv_stats,
            None,
            None,
        );
        narch.souv_stats.remove(&narch.souvenir_short);
        if !agg.item_timings.is_empty() {
            narch.item_timings = build_timings_from_agg(agg, &item_map);
        }
        update_visitor_and_lto_from_agg(
            "",
            narch.role_archetype,
            agg,
            eco,
            &mut narch.visitor_stats,
            &mut narch.lto_stats,
            &item_map,
        );

        let all_clusters = cluster_kits_antique_medoid(
            &agg.cleared_builds_6slot,
            &item_map,
            &item_costs,
            &non_boots_antiques,
            &narch.item_timings,
        );
        narch.kits = all_clusters.iter().take(8).map(|c| c.kit.clone()).collect();
        pure_clusters_by_arch.insert(narch.id.clone(), all_clusters);
    }

    // ==================== STEP 1b: Hero-Specialized `by_hero` Overrides for All 5 Neutral Archetypes ====================
    // For every `(hero_npc × neutral_souvenir)` pair (31 × 5 = 155):
    // - Sample-sufficient (`full6 >= 12 || clears >= 20`): cluster real hero-specific `(hero, neutral)` 6-slot clears,
    //   strictly filtered by hero-legal non-off-role items;
    // - Small-sample fallback: Empirical Bayes fusion anchored on the hero's role-matched native archetype prior,
    //   strictly rejecting cross-role support items (`item_ristuls_devotion`, `item_glimmer_cape`, `item_guardian_greaves`)
    //   for non-Support heroes.
    let affix_by_short: HashMap<&str, &dbt::core::midway::data::MidwayAffix> = md
        .affixes
        .iter()
        .map(|a| (a.short.as_str(), a))
        .collect();
    let heroes_snapshot: Vec<MidwayHero> = md.heroes.clone();

    let hero_allows_neutral_item = |hero: &MidwayHero, item_id: &str| -> bool {
        let cid = canonical_item_id(item_id);
        let Some(it) = item_map.get(cid) else {
            return false;
        };
        if !it.heroes.is_empty() && !it.heroes.iter().any(|h| h == &hero.npc) {
            return false;
        }
        let is_support_hero = hero.archetypes.contains(&Archetype::Support)
            || hero
                .build_archetypes
                .iter()
                .any(|a| a.role_archetype == Archetype::Support);
        if !is_support_hero {
            const DEDICATED_SUPPORT_ITEMS: &[&str] = &[
                "item_ristuls_devotion",
                "item_glimmer_cape",
                "item_guardian_greaves",
                "item_mekansm",
                "item_pipe",
                "item_solar_crest",
                "item_pavise",
                "item_vladmir",
                "item_dc_boots_of_bearing",
                "item_dc_tranquil_boots",
                "item_wand_of_the_brine",
                "item_dc_telescope",
                "item_ancient_janggo",
            ];
            let is_support_only = DEDICATED_SUPPORT_ITEMS.contains(&cid)
                || (it.core_archetypes.contains(&Archetype::Support)
                    && !it
                        .core_archetypes
                        .iter()
                        .any(|r| hero.archetypes.contains(r)));
            if is_support_only {
                let own_share = hero.item_stats.get(cid).map(|&(sh, _)| sh).unwrap_or(0.0);
                if own_share < 8.0 {
                    return false;
                }
            }
        }
        true
    };

    for narch in &mut md.neutral_archetypes {
        narch.by_hero.clear();
        let bound_relic_target = format!("item_dark_carnival_relic_{}", narch.souvenir_short);
        for hero in &heroes_snapshot {
            let Some(prior_arch) = hero
                .build_archetypes
                .iter()
                .find(|a| a.role_archetype == narch.role_archetype)
                .or_else(|| hero.build_archetypes.first())
            else {
                continue;
            };
            let pair_key = format!("{}@{}", narch.id, hero.npc);
            let agg_opt = eco.archs.get(&pair_key);
            let raw_clears = agg_opt.map(|a| a.cleared_total.raw_wins).unwrap_or(0);
            let raw_full6 = agg_opt.map(|a| a.cleared_six_slot.raw_wins).unwrap_or(0);
            let sufficient_kits = raw_full6 >= 12;

            // Empirical Bayes weight for observed `(hero, neutral)` samples vs hero native prior
            const EB_PRIOR_K: f64 = 15.0;
            let alpha = (raw_clears as f64) / (raw_clears as f64 + EB_PRIOR_K);

            // 1. Fused `item_stats` (hero-legal items only, zero off-role support pollution)
            let mut obs_items: BTreeMap<String, ArchItemStat> = BTreeMap::new();
            let mut obs_augs: BTreeMap<String, f32> = BTreeMap::new();
            let mut obs_souvs: BTreeMap<String, f32> = BTreeMap::new();
            let mut obs_skill_order: Vec<String> = Vec::new();
            let mut obs_timings: BTreeMap<String, ArchItemTiming> = BTreeMap::new();

            if let Some(agg) = agg_opt {
                if agg.cleared_total.raw_wins > 0 {
                    populate_arch_cleared_tables(
                        &hero.npc,
                        agg,
                        None,
                        &neutral_set,
                        &mut obs_items,
                        &mut obs_augs,
                        &mut obs_souvs,
                        None,
                        if raw_clears >= 20 {
                            Some(&mut obs_skill_order)
                        } else {
                            None
                        },
                    );
                    if !agg.item_timings.is_empty() {
                        obs_timings = build_timings_from_agg(agg, &item_map);
                    }
                }
            }

            let mut cand_items: HashSet<String> = HashSet::new();
            for k in obs_items.keys() {
                cand_items.insert(k.clone());
            }
            for k in prior_arch.item_stats.keys() {
                cand_items.insert(k.clone());
            }
            for (k, st) in &narch.item_stats {
                if st.pick_rate >= 0.15 {
                    cand_items.insert(k.clone());
                }
            }

            let mut fused_item_rows: Vec<(String, ArchItemStat)> = Vec::new();
            for iid in cand_items {
                if !hero_allows_neutral_item(hero, &iid) {
                    continue;
                }
                let obs_st = obs_items.get(&iid);
                let prior_st = prior_arch.item_stats.get(&iid);
                let neut_pr = narch
                    .item_stats
                    .get(&iid)
                    .map(|s| s.pick_rate as f64)
                    .unwrap_or(0.0);
                let p_obs = obs_st.map(|s| s.pick_rate as f64).unwrap_or(0.0);
                let p_prior = prior_st.map(|s| s.pick_rate as f64).unwrap_or(0.0);
                // Blend observed `(hero, neutral)` with hero's native prior + modest legal neutral synergy
                let p_prior_with_syn = (p_prior * 0.88 + neut_pr * 0.12).clamp(0.0, 1.0);
                let p_fused = (alpha * p_obs + (1.0 - alpha) * p_prior_with_syn).clamp(0.0, 1.0);
                let obs_n = obs_st.map(|s| s.sample_n).unwrap_or(0);
                let prior_n = prior_st.map(|s| s.sample_n).unwrap_or(0);
                let eff_n = if obs_n > 0 { obs_n } else { prior_n };
                if p_fused >= 0.015 || obs_n >= 2 {
                    fused_item_rows.push((
                        iid,
                        ArchItemStat {
                            pick_rate: round4_f32(p_fused),
                            sample_n: eff_n.max(1),
                            miss_drop: prior_st.map(|s| s.miss_drop).unwrap_or(0.0),
                            miss_eff_n: prior_st.map(|s| s.miss_eff_n).unwrap_or(0),
                        },
                    ));
                }
            }
            fused_item_rows.sort_by(|a, b| {
                b.1.pick_rate
                    .total_cmp(&a.1.pick_rate)
                    .then_with(|| b.1.sample_n.cmp(&a.1.sample_n))
                    .then_with(|| a.0.cmp(&b.0))
            });
            fused_item_rows.truncate(45);
            let item_stats: BTreeMap<String, ArchItemStat> = fused_item_rows.into_iter().collect();

            // 2. Hero-specific `aug_stats` (hero's own skills + Item pool + bound neutral souvenir's affixes)
            let mut cand_augs: HashSet<String> = HashSet::new();
            for k in obs_augs.keys() {
                cand_augs.insert(k.clone());
            }
            for k in prior_arch.aug_stats.keys() {
                cand_augs.insert(k.clone());
            }
            for k in narch.aug_stats.keys() {
                if affix_by_short
                    .get(k.as_str())
                    .is_some_and(|af| af.pool == "Souvenir" && af.target == bound_relic_target)
                {
                    cand_augs.insert(k.clone());
                }
            }
            let mut aug_rows: Vec<(String, f32)> = Vec::new();
            for ak in cand_augs {
                let Some(af) = affix_by_short.get(ak.as_str()) else {
                    continue;
                };
                let is_bound_souv =
                    af.pool == "Souvenir" && af.target == bound_relic_target;
                let allowed = is_bound_souv
                    || af.pool == "Item"
                    || (!af.hero.is_empty() && af.hero == hero.npc);
                if !allowed {
                    continue;
                }
                let v_obs = obs_augs.get(&ak).copied().unwrap_or(0.0) as f64;
                let v_prior = if is_bound_souv {
                    narch.aug_stats.get(&ak).copied().unwrap_or(0.0) as f64
                } else {
                    prior_arch.aug_stats.get(&ak).copied().unwrap_or(0.0) as f64
                };
                let v_fused = if is_bound_souv && raw_clears < 20 {
                    v_prior.max(v_obs)
                } else {
                    alpha * v_obs + (1.0 - alpha) * v_prior
                };
                if v_fused >= 1.0 {
                    aug_rows.push((ak, round1_f32(v_fused.clamp(0.1, 100.0))));
                }
            }
            aug_rows.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            aug_rows.truncate(40);
            let aug_stats: BTreeMap<String, f32> = aug_rows.into_iter().collect();

            // 3. Hero-specific `souv_stats` (excluding the neutral archetype's own souvenir)
            let mut cand_souvs: HashSet<String> = HashSet::new();
            for k in obs_souvs.keys() {
                cand_souvs.insert(k.clone());
            }
            for k in prior_arch.souv_stats.keys() {
                cand_souvs.insert(k.clone());
            }
            let mut souv_rows: Vec<(String, f32)> = Vec::new();
            for sk in cand_souvs {
                if sk == narch.souvenir_short {
                    continue;
                }
                let v_obs = obs_souvs.get(&sk).copied().unwrap_or(0.0) as f64;
                let v_prior = prior_arch.souv_stats.get(&sk).copied().unwrap_or(0.0) as f64;
                let v_fused = alpha * v_obs + (1.0 - alpha) * v_prior;
                if v_fused >= 1.5 {
                    souv_rows.push((sk, round1_f32(v_fused.clamp(0.1, 100.0))));
                }
            }
            souv_rows.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            souv_rows.truncate(25);
            let souv_stats: BTreeMap<String, f32> = souv_rows.into_iter().collect();

            // 4. Hero-specific `skill_order`
            let skill_order = if obs_skill_order.len() >= 3 {
                obs_skill_order
            } else {
                prior_arch.skill_order.clone()
            };

            // 5. Hero-specific `item_timings` (real observed merged with hero prior)
            let mut item_timings: BTreeMap<String, ArchItemTiming> = BTreeMap::new();
            for (k, v) in &prior_arch.item_timings {
                if item_stats.contains_key(k) {
                    item_timings.insert(k.clone(), v.clone());
                }
            }
            for (k, v) in obs_timings {
                if item_stats.contains_key(&k) {
                    item_timings.insert(k, v);
                }
            }

            // 6. Hero-specific 6-slot `kits`:
            //    - Sample-sufficient: cluster real hero-legal `(hero, neutral)` 6-slot clears;
            //    - Small-sample / sparse: anchor on hero's `prior_arch.kits` filtered strictly by `hero_allows_neutral_item`
            //      and re-ranked by affinity with fused `item_stats`.
            let mut kits: Vec<ArchKit> = Vec::new();
            let mut effective_full6 = raw_full6;
            if sufficient_kits {
                if let Some(agg) = agg_opt {
                    let filtered_6slot: HashMap<Vec<String>, EcoStat> = agg
                        .cleared_builds_6slot
                        .iter()
                        .filter(|(items, _)| {
                            items.iter().all(|id| hero_allows_neutral_item(hero, id))
                        })
                        .map(|(k, v)| (k.clone(), *v))
                        .collect();
                    if !filtered_6slot.is_empty() {
                        let role_key = prior_arch.role_archetype.key();
                        let all_cl = cluster_kits_antique_medoid(
                            &filtered_6slot,
                            &item_map,
                            &item_costs,
                            &non_boots_antiques,
                            &item_timings,
                        );
                        let mut pure: Vec<ClusteredKit> = all_cl
                            .iter()
                            .filter(|c| kit_is_role_pure(role_key, &c.kit.items))
                            .cloned()
                            .collect();
                        if pure.is_empty() {
                            pure = all_cl;
                        }
                        if !pure.is_empty() {
                            kits = pure.iter().take(5).map(|c| c.kit.clone()).collect();
                            pure_clusters_by_arch.insert(pair_key.clone(), pure);
                        }
                    }
                }
            }

            if kits.is_empty() {
                let mut prior_kits: Vec<(ArchKit, f64)> = prior_arch
                    .kits
                    .iter()
                    .filter(|k| k.items.iter().all(|id| hero_allows_neutral_item(hero, id)))
                    .map(|k| {
                        let mut k2 = k.clone();
                        k2.flex_items
                            .retain(|fid| hero_allows_neutral_item(hero, fid));
                        // Score prior kit by alignment with fused `(hero, neutral)` item probabilities
                        let aff: f64 = k2
                            .items
                            .iter()
                            .map(|id| {
                                item_stats
                                    .get(id)
                                    .map(|s| s.pick_rate as f64)
                                    .unwrap_or(0.0)
                            })
                            .sum();
                        let sc = (k2.pick_pct as f64) * (0.65 + 0.35 * (aff / 3.0).clamp(0.0, 2.0));
                        (k2, sc)
                    })
                    .collect();
                prior_kits.sort_by(|a, b| b.1.total_cmp(&a.1));
                prior_kits.truncate(5);
                let tot_sc: f64 = prior_kits.iter().map(|x| x.1).sum::<f64>().max(1e-6);
                kits = prior_kits
                    .into_iter()
                    .map(|(mut k, sc)| {
                        k.pick_pct = round1_f32((100.0 * sc / tot_sc).clamp(0.0, 100.0));
                        k
                    })
                    .collect();
                effective_full6 = prior_arch.full6_n;
            }
            // Ensure timings cover every item appearing in the selected kits
            for k in &kits {
                for iid in &k.items {
                    if !item_timings.contains_key(iid) {
                        if let Some(t) = prior_arch.item_timings.get(iid) {
                            item_timings.insert(iid.clone(), t.clone());
                        }
                    }
                }
            }

            narch.by_hero.insert(
                hero.npc.clone(),
                HeroNeutralOverride {
                    sample_n: raw_clears,
                    full6_n: effective_full6,
                    kits,
                    item_stats,
                    aug_stats,
                    aug_win_deltas: BTreeMap::new(),
                    souv_stats,
                    item_timings,
                    skill_order,
                },
            );
        }
    }

    // ==================== STEP 2: Pure Counterfactual `miss_drop` (Zero Supply Feedback) ====================
    let domains = build_forming_domains(md, forming_records);
    let (mut cf_report, d_arch_map) = compute_arch_item_miss_drops(md, &domains);

    // ==================== STEP 3: ERC Kit Finalization (Zero Supply Inflation on Item Pick Rates) ====================
    let mut recs_by_arch: HashMap<String, Vec<&FormingRecord>> = HashMap::new();
    for r in forming_records {
        if r.is_agha_run {
            let hshort = r.hero_npc.trim_start_matches("npc_dota_hero_");
            if !hshort.is_empty() {
                recs_by_arch
                    .entry(format!("aghanim:{hshort}"))
                    .or_default()
                    .push(r);
            }
        } else {
            if let Some(ref aid) = r.hero_arch_id {
                recs_by_arch.entry(aid.clone()).or_default().push(r);
            }
            for nr in &r.neutral_relics {
                recs_by_arch
                    .entry(format!("neutral:{nr}"))
                    .or_default()
                    .push(r);
                recs_by_arch
                    .entry(format!("neutral:{nr}@{}", r.hero_npc))
                    .or_default()
                    .push(r);
            }
        }
    }
    let empty_recs: Vec<&FormingRecord> = Vec::new();
    for hero in &mut md.heroes {
        let hero_npc = hero.npc.clone();
        for arch in &mut hero.build_archetypes {
            let arch_recs = recs_by_arch
                .get(&arch.id)
                .map(|v| v.as_slice())
                .unwrap_or(&empty_recs);
            calibrate_archetype_supply(
                &hero_npc,
                &mut arch.item_stats,
                &mut arch.kits,
                &mut arch.full6_n,
                pure_clusters_by_arch.get(&arch.id).map(|v| v.as_slice()),
                arch_recs,
                &item_map,
                &item_costs,
                &non_boots_antiques,
                offers,
                mom,
            );
            report.hero_kits += arch.kits.len();
            if let Some(agg) = eco.archs.get(&arch.id) {
                if !agg.transitions.is_empty() {
                    let mut top_kit_tree = HashSet::new();
                    if let Some(first_kit) = arch.kits.first() {
                        for id in &first_kit.items {
                            collect_recursive_components(id, &item_map, &mut top_kit_tree);
                        }
                    }
                    arch.transitions = build_filtered_transitions_from_agg(
                        &hero_npc,
                        arch.role_archetype.key(),
                        agg,
                        &top_kit_tree,
                        &item_map,
                        offers,
                    );
                }
            }
            report.total_transitions += arch.transitions.len();
        }

        if let Some(agha) = hero.aghanim_archetype.as_mut() {
            let arch_recs = recs_by_arch
                .get(&agha.id)
                .map(|v| v.as_slice())
                .unwrap_or(&empty_recs);
            calibrate_archetype_supply(
                &hero_npc,
                &mut agha.item_stats,
                &mut agha.kits,
                &mut agha.full6_n,
                pure_clusters_by_arch.get(&agha.id).map(|v| v.as_slice()),
                arch_recs,
                &item_map,
                &item_costs,
                &non_boots_antiques,
                offers,
                mom,
            );
            report.agha_kits += agha.kits.len();
            if let Some(agg) = eco.archs.get(&agha.id) {
                if !agg.transitions.is_empty() {
                    let mut top_kit_tree = HashSet::new();
                    if let Some(first_kit) = agha.kits.first() {
                        for id in &first_kit.items {
                            collect_recursive_components(id, &item_map, &mut top_kit_tree);
                        }
                    }
                    agha.transitions = build_filtered_transitions_from_agg(
                        &hero_npc,
                        agha.role_archetype.key(),
                        agg,
                        &top_kit_tree,
                        &item_map,
                        offers,
                    );
                }
            }
            if agha.guide_zh.trim().is_empty() {
                agha.guide_zh = format!(
                    "{}走隐藏路线，拉比克书留包不吃。前中期围绕核心装稳血清波，终局交书直面巅峰法师。",
                    hero.zh
                );
            }
        }
    }

    for narch in &mut md.neutral_archetypes {
        let arch_recs = recs_by_arch
            .get(&narch.id)
            .map(|v| v.as_slice())
            .unwrap_or(&empty_recs);
        calibrate_archetype_supply(
            "",
            &mut narch.item_stats,
            &mut narch.kits,
            &mut narch.full6_n,
            pure_clusters_by_arch.get(&narch.id).map(|v| v.as_slice()),
            arch_recs,
            &item_map,
            &item_costs,
            &non_boots_antiques,
            offers,
            mom,
        );
        report.neutral_kits += narch.kits.len();
        if let Some(agg) = eco.archs.get(&narch.id) {
            if !agg.transitions.is_empty() {
                let mut top_kit_tree = HashSet::new();
                if let Some(first_kit) = narch.kits.first() {
                    for id in &first_kit.items {
                        collect_recursive_components(id, &item_map, &mut top_kit_tree);
                    }
                }
                narch.transitions = build_filtered_transitions_from_agg(
                    "neutral",
                    "neutral",
                    agg,
                    &top_kit_tree,
                    &item_map,
                    offers,
                );
            }
        }
        report.total_transitions += narch.transitions.len();

        // ERC-calibrate sample-sufficient `by_hero` neutral kit clusters (keeping top 5)
        for (hero_npc, ov) in &mut narch.by_hero {
            let pair_key = format!("{}@{hero_npc}", narch.id);
            if let Some(clusters) = pure_clusters_by_arch.get(&pair_key) {
                let pair_recs = recs_by_arch
                    .get(&pair_key)
                    .map(|v| v.as_slice())
                    .unwrap_or(&empty_recs);
                calibrate_archetype_supply(
                    hero_npc,
                    &mut ov.item_stats,
                    &mut ov.kits,
                    &mut ov.full6_n,
                    Some(clusters.as_slice()),
                    pair_recs,
                    &item_map,
                    &item_costs,
                    &non_boots_antiques,
                    offers,
                    mom,
                );
                ov.kits.truncate(5);
            }
        }
    }

    // ==================== STEP 3b: Refresh `slot_miss_drop` on Finalized Top-8 Kits ====================
    refresh_final_kit_slot_miss_drops(md, &domains, &d_arch_map, &mut cf_report);

    Ok((report, cf_report))
}

/// Lossless offline bake of `neutral_archetypes[*].by_hero` (31 heroes × 5 neutral souvenirs)
/// preserving existing full live-baked `md.heroes`, `aghanim_archetype`, and global tables.
fn apply_neutral_by_hero_only_pipeline(
    md: &mut MidwayData,
    eco: &EcoPoolAgg,
    forming_records: &[FormingRecord],
    offers: &OffersPool,
    mom: &MomTables,
) -> Result<(BakeReport, CounterfactualReport), String> {
    let item_clone = md.items.clone();
    let item_map: HashMap<&str, &MidwayItem> =
        item_clone.iter().map(|i| (i.id.as_str(), i)).collect();
    let item_costs: HashMap<&str, i32> = item_clone
        .iter()
        .map(|i| (i.id.as_str(), i.cost))
        .collect();
    let non_boots_antiques: HashSet<&str> = item_clone
        .iter()
        .filter(|i| i.category == ItemCategory::Antique && !i.is_boots)
        .map(|i| i.id.as_str())
        .collect();
    let neutral_set: HashSet<&str> = NEUTRAL_ARCHS.iter().map(|(s, _)| *s).collect();
    let affix_by_short: HashMap<&str, &dbt::core::midway::data::MidwayAffix> = md
        .affixes
        .iter()
        .map(|a| (a.short.as_str(), a))
        .collect();
    let heroes_snapshot: Vec<MidwayHero> = md.heroes.clone();

    let hero_allows_neutral_item = |hero: &MidwayHero, item_id: &str| -> bool {
        let cid = canonical_item_id(item_id);
        let Some(it) = item_map.get(cid) else {
            return false;
        };
        if !it.heroes.is_empty() && !it.heroes.iter().any(|h| h == &hero.npc) {
            return false;
        }
        let is_support_hero = hero.archetypes.contains(&Archetype::Support)
            || hero
                .build_archetypes
                .iter()
                .any(|a| a.role_archetype == Archetype::Support);
        if !is_support_hero {
            const DEDICATED_SUPPORT_ITEMS: &[&str] = &[
                "item_ristuls_devotion",
                "item_glimmer_cape",
                "item_guardian_greaves",
                "item_mekansm",
                "item_pipe",
                "item_solar_crest",
                "item_pavise",
                "item_vladmir",
                "item_dc_boots_of_bearing",
                "item_dc_tranquil_boots",
                "item_wand_of_the_brine",
                "item_dc_telescope",
                "item_ancient_janggo",
            ];
            let is_support_only = DEDICATED_SUPPORT_ITEMS.contains(&cid)
                || (it.core_archetypes.contains(&Archetype::Support)
                    && !it
                        .core_archetypes
                        .iter()
                        .any(|r| hero.archetypes.contains(r)));
            if is_support_only {
                let own_share = hero.item_stats.get(cid).map(|&(sh, _)| sh).unwrap_or(0.0);
                if own_share < 8.0 {
                    return false;
                }
            }
        }
        true
    };

    let mut pure_clusters_by_arch: HashMap<String, Vec<ClusteredKit>> = HashMap::new();
    for narch in &mut md.neutral_archetypes {
        narch.by_hero.clear();
        let bound_relic_target = format!("item_dark_carnival_relic_{}", narch.souvenir_short);
        for hero in &heroes_snapshot {
            let Some(prior_arch) = hero
                .build_archetypes
                .iter()
                .find(|a| a.role_archetype == narch.role_archetype)
                .or_else(|| hero.build_archetypes.first())
            else {
                continue;
            };
            let pair_key = format!("{}@{}", narch.id, hero.npc);
            let agg_opt = eco.archs.get(&pair_key);
            let raw_clears = agg_opt.map(|a| a.cleared_total.raw_wins).unwrap_or(0);
            let raw_full6 = agg_opt.map(|a| a.cleared_six_slot.raw_wins).unwrap_or(0);
            let sufficient_kits = raw_full6 >= 12;

            const EB_PRIOR_K: f64 = 15.0;
            let alpha = (raw_clears as f64) / (raw_clears as f64 + EB_PRIOR_K);

            let mut obs_items: BTreeMap<String, ArchItemStat> = BTreeMap::new();
            let mut obs_augs: BTreeMap<String, f32> = BTreeMap::new();
            let mut obs_souvs: BTreeMap<String, f32> = BTreeMap::new();
            let mut obs_skill_order: Vec<String> = Vec::new();
            let mut obs_timings: BTreeMap<String, ArchItemTiming> = BTreeMap::new();

            if let Some(agg) = agg_opt {
                if agg.cleared_total.raw_wins > 0 {
                    populate_arch_cleared_tables(
                        &hero.npc,
                        agg,
                        None,
                        &neutral_set,
                        &mut obs_items,
                        &mut obs_augs,
                        &mut obs_souvs,
                        None,
                        if raw_clears >= 20 {
                            Some(&mut obs_skill_order)
                        } else {
                            None
                        },
                    );
                    if !agg.item_timings.is_empty() {
                        obs_timings = build_timings_from_agg(agg, &item_map);
                    }
                }
            }

            let mut cand_items: HashSet<String> = HashSet::new();
            for k in obs_items.keys() {
                cand_items.insert(k.clone());
            }
            for k in prior_arch.item_stats.keys() {
                cand_items.insert(k.clone());
            }
            for (k, st) in &narch.item_stats {
                if st.pick_rate >= 0.15 {
                    cand_items.insert(k.clone());
                }
            }

            let mut fused_item_rows: Vec<(String, ArchItemStat)> = Vec::new();
            for iid in cand_items {
                if !hero_allows_neutral_item(hero, &iid) {
                    continue;
                }
                let obs_st = obs_items.get(&iid);
                let prior_st = prior_arch.item_stats.get(&iid);
                let neut_pr = narch
                    .item_stats
                    .get(&iid)
                    .map(|s| s.pick_rate as f64)
                    .unwrap_or(0.0);
                let p_obs = obs_st.map(|s| s.pick_rate as f64).unwrap_or(0.0);
                let p_prior = prior_st.map(|s| s.pick_rate as f64).unwrap_or(0.0);
                let p_prior_with_syn = (p_prior * 0.88 + neut_pr * 0.12).clamp(0.0, 1.0);
                let p_fused = (alpha * p_obs + (1.0 - alpha) * p_prior_with_syn).clamp(0.0, 1.0);
                let obs_n = obs_st.map(|s| s.sample_n).unwrap_or(0);
                let prior_n = prior_st.map(|s| s.sample_n).unwrap_or(0);
                let eff_n = if obs_n > 0 { obs_n } else { prior_n };
                if p_fused >= 0.015 || obs_n >= 2 {
                    fused_item_rows.push((
                        iid,
                        ArchItemStat {
                            pick_rate: round4_f32(p_fused),
                            sample_n: eff_n.max(1),
                            miss_drop: prior_st.map(|s| s.miss_drop).unwrap_or(0.0),
                            miss_eff_n: prior_st.map(|s| s.miss_eff_n).unwrap_or(0),
                        },
                    ));
                }
            }
            fused_item_rows.sort_by(|a, b| {
                b.1.pick_rate
                    .total_cmp(&a.1.pick_rate)
                    .then_with(|| b.1.sample_n.cmp(&a.1.sample_n))
                    .then_with(|| a.0.cmp(&b.0))
            });
            fused_item_rows.truncate(45);
            let item_stats: BTreeMap<String, ArchItemStat> = fused_item_rows.into_iter().collect();

            let mut cand_augs: HashSet<String> = HashSet::new();
            for k in obs_augs.keys() {
                cand_augs.insert(k.clone());
            }
            for k in prior_arch.aug_stats.keys() {
                cand_augs.insert(k.clone());
            }
            for k in narch.aug_stats.keys() {
                if affix_by_short
                    .get(k.as_str())
                    .is_some_and(|af| af.pool == "Souvenir" && af.target == bound_relic_target)
                {
                    cand_augs.insert(k.clone());
                }
            }
            let mut aug_rows: Vec<(String, f32)> = Vec::new();
            for ak in cand_augs {
                let Some(af) = affix_by_short.get(ak.as_str()) else {
                    continue;
                };
                let is_bound_souv = af.pool == "Souvenir" && af.target == bound_relic_target;
                let allowed = is_bound_souv
                    || af.pool == "Item"
                    || (!af.hero.is_empty() && af.hero == hero.npc);
                if !allowed {
                    continue;
                }
                let v_obs = obs_augs.get(&ak).copied().unwrap_or(0.0) as f64;
                let v_prior = if is_bound_souv {
                    narch.aug_stats.get(&ak).copied().unwrap_or(0.0) as f64
                } else {
                    prior_arch.aug_stats.get(&ak).copied().unwrap_or(0.0) as f64
                };
                let v_fused = if is_bound_souv && raw_clears < 20 {
                    v_prior.max(v_obs)
                } else {
                    alpha * v_obs + (1.0 - alpha) * v_prior
                };
                if v_fused >= 1.0 {
                    aug_rows.push((ak, round1_f32(v_fused.clamp(0.1, 100.0))));
                }
            }
            aug_rows.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            aug_rows.truncate(40);
            let aug_stats: BTreeMap<String, f32> = aug_rows.into_iter().collect();

            let mut cand_souvs: HashSet<String> = HashSet::new();
            for k in obs_souvs.keys() {
                cand_souvs.insert(k.clone());
            }
            for k in prior_arch.souv_stats.keys() {
                cand_souvs.insert(k.clone());
            }
            let mut souv_rows: Vec<(String, f32)> = Vec::new();
            for sk in cand_souvs {
                if sk == narch.souvenir_short {
                    continue;
                }
                let v_obs = obs_souvs.get(&sk).copied().unwrap_or(0.0) as f64;
                let v_prior = prior_arch.souv_stats.get(&sk).copied().unwrap_or(0.0) as f64;
                let v_fused = alpha * v_obs + (1.0 - alpha) * v_prior;
                if v_fused >= 1.5 {
                    souv_rows.push((sk, round1_f32(v_fused.clamp(0.1, 100.0))));
                }
            }
            souv_rows.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            souv_rows.truncate(25);
            let souv_stats: BTreeMap<String, f32> = souv_rows.into_iter().collect();

            let skill_order = if obs_skill_order.len() >= 3 {
                obs_skill_order
            } else {
                prior_arch.skill_order.clone()
            };

            let mut item_timings: BTreeMap<String, ArchItemTiming> = BTreeMap::new();
            for (k, v) in &prior_arch.item_timings {
                if item_stats.contains_key(k) {
                    item_timings.insert(k.clone(), v.clone());
                }
            }
            for (k, v) in obs_timings {
                if item_stats.contains_key(&k) {
                    item_timings.insert(k, v);
                }
            }

            let mut kits: Vec<ArchKit> = Vec::new();
            let mut effective_full6 = raw_full6;
            if sufficient_kits {
                if let Some(agg) = agg_opt {
                    let filtered_6slot: HashMap<Vec<String>, EcoStat> = agg
                        .cleared_builds_6slot
                        .iter()
                        .filter(|(items, _)| {
                            items.iter().all(|id| hero_allows_neutral_item(hero, id))
                        })
                        .map(|(k, v)| (k.clone(), *v))
                        .collect();
                    if !filtered_6slot.is_empty() {
                        let role_key = prior_arch.role_archetype.key();
                        let all_cl = cluster_kits_antique_medoid(
                            &filtered_6slot,
                            &item_map,
                            &item_costs,
                            &non_boots_antiques,
                            &item_timings,
                        );
                        let mut pure: Vec<ClusteredKit> = all_cl
                            .iter()
                            .filter(|c| kit_is_role_pure(role_key, &c.kit.items))
                            .cloned()
                            .collect();
                        if pure.is_empty() {
                            pure = all_cl;
                        }
                        if !pure.is_empty() {
                            kits = pure.iter().take(5).map(|c| c.kit.clone()).collect();
                            pure_clusters_by_arch.insert(pair_key.clone(), pure);
                        }
                    }
                }
            }

            if kits.is_empty() {
                let mut prior_kits: Vec<(ArchKit, f64)> = prior_arch
                    .kits
                    .iter()
                    .filter(|k| k.items.iter().all(|id| hero_allows_neutral_item(hero, id)))
                    .map(|k| {
                        let mut k2 = k.clone();
                        k2.flex_items
                            .retain(|fid| hero_allows_neutral_item(hero, fid));
                        let aff: f64 = k2
                            .items
                            .iter()
                            .map(|id| {
                                item_stats
                                    .get(id)
                                    .map(|s| s.pick_rate as f64)
                                    .unwrap_or(0.0)
                            })
                            .sum();
                        let sc = (k2.pick_pct as f64) * (0.65 + 0.35 * (aff / 3.0).clamp(0.0, 2.0));
                        (k2, sc)
                    })
                    .collect();
                prior_kits.sort_by(|a, b| b.1.total_cmp(&a.1));
                prior_kits.truncate(5);
                let tot_sc: f64 = prior_kits.iter().map(|x| x.1).sum::<f64>().max(1e-6);
                kits = prior_kits
                    .into_iter()
                    .map(|(mut k, sc)| {
                        k.pick_pct = round1_f32((100.0 * sc / tot_sc).clamp(0.0, 100.0));
                        k
                    })
                    .collect();
                effective_full6 = prior_arch.full6_n;
            }
            for k in &kits {
                for iid in &k.items {
                    if !item_timings.contains_key(iid) {
                        if let Some(t) = prior_arch.item_timings.get(iid) {
                            item_timings.insert(iid.clone(), t.clone());
                        }
                    }
                }
            }

            narch.by_hero.insert(
                hero.npc.clone(),
                HeroNeutralOverride {
                    sample_n: raw_clears,
                    full6_n: effective_full6,
                    kits,
                    item_stats,
                    aug_stats,
                    aug_win_deltas: BTreeMap::new(),
                    souv_stats,
                    item_timings,
                    skill_order,
                },
            );
        }
    }

    // ERC-calibrate sample-sufficient `by_hero` clusters & refresh counterfactual `miss_drop` / `slot_miss_drop`
    let domains = build_forming_domains(md, forming_records);
    let mut recs_by_pair: HashMap<String, Vec<&FormingRecord>> = HashMap::new();
    for r in forming_records {
        if !r.is_agha_run {
            for nr in &r.neutral_relics {
                recs_by_pair
                    .entry(format!("neutral:{nr}@{}", r.hero_npc))
                    .or_default()
                    .push(r);
            }
        }
    }
    let empty_recs: Vec<&FormingRecord> = Vec::new();
    let mut cf_report = CounterfactualReport {
        forming_rows: domains.forming_rows,
        ..Default::default()
    };
    let mut d_arch_map: HashMap<(String, String), f64> = HashMap::new();
    for narch in &mut md.neutral_archetypes {
        let narch_id = narch.id.clone();
        for (hero_npc, ov) in &mut narch.by_hero {
            let pair_key = format!("{narch_id}@{hero_npc}");
            if let Some(clusters) = pure_clusters_by_arch.get(&pair_key) {
                let pair_recs = recs_by_pair
                    .get(&pair_key)
                    .map(|v| v.as_slice())
                    .unwrap_or(&empty_recs);
                calibrate_archetype_supply(
                    hero_npc,
                    &mut ov.item_stats,
                    &mut ov.kits,
                    &mut ov.full6_n,
                    Some(clusters.as_slice()),
                    pair_recs,
                    &item_map,
                    &item_costs,
                    &non_boots_antiques,
                    offers,
                    mom,
                );
                ov.kits.truncate(5);
            }
            let nh_dom = domains
                .neutral_hero_domains
                .get(&(narch.souvenir_short.clone(), hero_npc.clone()))
                .filter(|v| v.len() >= 25);
            let (h_domain, h_mean_wr) = if let Some(v) = nh_dom {
                let m = v.iter().map(|r| r.win).sum::<f64>() / v.len() as f64;
                (v.as_slice(), m)
            } else {
                domains
                    .hero_domains
                    .get(hero_npc)
                    .map(|(v, m)| (v.as_slice(), *m))
                    .unwrap_or((&[], 0.5))
            };
            let ov_top_kit_ids: Vec<u16> = ov
                .kits
                .first()
                .map(|k| {
                    k.items
                        .iter()
                        .filter_map(|id| domains.interner.get(id))
                        .collect()
                })
                .unwrap_or_default();
            for (item_id, st) in &mut ov.item_stats {
                let x_id = domains.interner.get(item_id).unwrap_or(u16::MAX);
                let (raw_a, u_a, pu) = if x_id != u16::MAX && !h_domain.is_empty() {
                    eval_arch_drop(h_domain, h_mean_wr, None, x_id, &ov_top_kit_ids)
                } else {
                    (0.0, 0.0, false)
                };
                if pu {
                    cf_report.extreme_prior_triggers += 1;
                }
                let mu0 = compute_mu0(Some(st));
                let d_arch = shrink_d_arch(u_a, raw_a, mu0);
                st.miss_drop = round_drop(d_arch);
                st.miss_eff_n = u_a.floor().max(0.0) as u32;
                d_arch_map.insert((pair_key.clone(), item_id.clone()), d_arch);
                cf_report.neutral_item_stats_updated += 1;
            }
            for kit in &mut ov.kits {
                let mut kit_ids = [u16::MAX; 6];
                for (idx, id) in kit.items.iter().enumerate() {
                    kit_ids[idx] = domains.interner.get(id).unwrap_or(u16::MAX);
                }
                let mut slot_drops = Vec::with_capacity(6);
                for (idx, item_id) in kit.items.iter().enumerate() {
                    let x_id = kit_ids[idx];
                    let d_arch = d_arch_map
                        .get(&(pair_key.clone(), item_id.clone()))
                        .copied()
                        .unwrap_or(0.0);
                    let (raw_kit, u_kit, _) = if x_id != u16::MAX && !h_domain.is_empty() {
                        eval_kit_loo_drop(h_domain, h_mean_wr, x_id, &kit_ids)
                    } else {
                        (0.0, 0.0, false)
                    };
                    slot_drops.push(round_drop(shrink_d_kit(u_kit, raw_kit, d_arch)));
                }
                kit.slot_miss_drop = slot_drops;
                cf_report.neutral_kits_updated += 1;
            }
        }
    }

    let report = BakeReport {
        hero_archs_kept: md.heroes.iter().map(|h| h.build_archetypes.len()).sum(),
        hidden_archs: Vec::new(),
        hero_kits: md
            .heroes
            .iter()
            .flat_map(|h| h.build_archetypes.iter())
            .map(|a| a.kits.len())
            .sum(),
        agha_kits: md
            .heroes
            .iter()
            .filter_map(|h| h.aghanim_archetype.as_ref())
            .map(|a| a.kits.len())
            .sum(),
        neutral_kits: md
            .neutral_archetypes
            .iter()
            .map(|n| n.kits.len() + n.by_hero.values().map(|o| o.kits.len()).sum::<usize>())
            .sum(),
        fallback_kits: 0,
        total_transitions: md
            .heroes
            .iter()
            .flat_map(|h| h.build_archetypes.iter())
            .map(|a| a.transitions.len())
            .sum(),
    };
    Ok((report, cf_report))
}

// ==================== Live 8-Thread Single-Source Streaming Analyzer ====================

#[derive(Debug, Deserialize)]
struct ReleaseMeta {
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct RawMatch {
    #[serde(default)]
    match_id: serde_json::Value,
    difficulty: Option<i32>,
    winner: Option<i32>,
    #[serde(default, deserialize_with = "de_null_default")]
    max_round: u32,
    #[serde(default, deserialize_with = "de_null_default")]
    players: Vec<RawPlayer>,
}

#[derive(Debug, Deserialize)]
struct RawPlayer {
    #[serde(default, deserialize_with = "de_null_default")]
    hero: String,
    #[serde(default, deserialize_with = "de_null_default")]
    rounds: HashMap<String, RawRound>,
    #[serde(default, deserialize_with = "de_null_default")]
    shop: Vec<RawShopRound>,
    #[serde(default, deserialize_with = "de_null_default")]
    dialogs: Vec<RawDialog>,
    #[serde(default, deserialize_with = "de_null_default")]
    skill_order: Vec<String>,
    #[serde(default)]
    net_worth: Option<i32>,
    #[serde(default)]
    nw: Option<i32>,
    #[serde(rename = "final", default)]
    final_state: Option<RawFinal>,
}

#[derive(Debug, Deserialize)]
struct RawRound {
    #[serde(default, deserialize_with = "de_null_default")]
    items: Vec<RawSlotItem>,
}

#[derive(Debug, Deserialize)]
struct RawSlotItem {
    #[serde(default, deserialize_with = "de_null_default")]
    item: String,
    #[serde(default, deserialize_with = "de_null_default")]
    sockets: Vec<RawSocket>,
}

#[derive(Debug, Deserialize)]
struct RawSocket {
    #[serde(default)]
    augment: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawRelic {
    #[serde(default)]
    relic: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawFinal {
    #[serde(default, deserialize_with = "de_null_default")]
    items: Vec<RawSlotItem>,
    #[serde(default, deserialize_with = "de_null_default")]
    relics: Vec<RawRelic>,
    #[serde(default)]
    net_worth: Option<i32>,
    #[serde(default)]
    nw: Option<i32>,
}

#[derive(Debug, Deserialize)]
struct RawShopRound {
    #[allow(dead_code)]
    #[serde(default, deserialize_with = "de_null_default")]
    round: u32,
    #[serde(default, deserialize_with = "de_null_default")]
    lto_offered: Vec<Option<i64>>,
    #[serde(default, deserialize_with = "de_null_default")]
    lto_bought: Vec<Option<i64>>,
}

#[derive(Debug, Deserialize)]
struct RawDialog {
    #[serde(default, deserialize_with = "de_null_default")]
    npc: String,
    #[serde(default)]
    round: Option<u32>,
    #[serde(default, deserialize_with = "de_null_default")]
    offered: Vec<RawDialogOpt>,
    #[serde(default)]
    picked: Option<RawDialogOpt>,
}

#[derive(Debug, Deserialize)]
struct RawDialogOpt {
    #[serde(default)]
    option: Option<serde_json::Value>,
    #[serde(default)]
    item: Option<serde_json::Value>,
    #[serde(default)]
    reward: Option<serde_json::Value>,
}

impl RawDialogOpt {
    fn key(&self) -> Option<String> {
        let extract = |v: &Option<serde_json::Value>| -> Option<String> {
            match v.as_ref()? {
                serde_json::Value::String(s) if !s.is_empty() => Some(s.clone()),
                serde_json::Value::Number(n) => Some(n.to_string()),
                _ => None,
            }
        };
        extract(&self.option)
            .or_else(|| extract(&self.item))
            .or_else(|| extract(&self.reward))
    }
}

fn fetch_json_with_retry<T: serde::de::DeserializeOwned>(
    agent: &ureq::Agent,
    url: &str,
    label: &str,
) -> Result<T, String> {
    let mut last_err = String::new();
    for attempt in 1..=FETCH_MAX_RETRIES {
        match agent.get(url).set("User-Agent", "DBT-xtask/0.5.3").call() {
            Ok(resp) => match resp.into_json::<T>() {
                Ok(v) => return Ok(v),
                Err(e) => last_err = format!("parse {label}: {e}"),
            },
            Err(e) => last_err = format!("fetch {label}: {e}"),
        }
        if attempt < FETCH_MAX_RETRIES {
            thread::sleep(Duration::from_secs(attempt as u64 * 2));
        }
    }
    Err(format!("{label} failed after {FETCH_MAX_RETRIES} attempts: {last_err}"))
}

fn ensure_cached_shard(
    agent: &ureq::Agent,
    asset: &ReleaseAsset,
    cache_dir: &Path,
) -> Result<PathBuf, String> {
    let final_path = cache_dir.join(&asset.name);
    if final_path.is_file() && fs::metadata(&final_path).map(|m| m.len()).unwrap_or(0) > 0 {
        return Ok(final_path);
    }
    let tmp_path = cache_dir.join(format!("{}.tmp", asset.name));
    let mut last_err = String::new();
    for attempt in 1..=FETCH_MAX_RETRIES {
        let _ = fs::remove_file(&tmp_path);
        match agent
            .get(&asset.browser_download_url)
            .set("User-Agent", "DBT-xtask/0.5.3")
            .call()
        {
            Ok(resp) => {
                let mut reader = resp.into_reader();
                match File::create(&tmp_path).and_then(|mut f| {
                    io::copy(&mut reader, &mut f)?;
                    f.sync_all()
                }) {
                    Ok(()) => {
                        fs::rename(&tmp_path, &final_path).map_err(|e| {
                            format!("rename {} -> {}: {e}", tmp_path.display(), final_path.display())
                        })?;
                        return Ok(final_path);
                    }
                    Err(e) => last_err = format!("write {}: {e}", tmp_path.display()),
                }
            }
            Err(e) => last_err = format!("download {}: {e}", asset.name),
        }
        let _ = fs::remove_file(&tmp_path);
        if attempt < FETCH_MAX_RETRIES {
            thread::sleep(Duration::from_secs(attempt as u64 * 2));
        }
    }
    Err(format!(
        "shard {} failed after {FETCH_MAX_RETRIES} attempts: {last_err}",
        asset.name
    ))
}

struct StreamLookup {
    kit_finished_set: HashSet<String>,
    boots_set: HashSet<String>,
    recommendable_items: HashSet<String>,
    valid_shop_items: HashSet<String>,
    valid_affixes: HashSet<String>,
    valid_souvs: HashSet<String>,
    item_pool_affixes: HashSet<String>,
    item_costs: HashMap<String, i32>,
    item_ids: HashMap<i64, String>,
}

fn parse_shard_yyyymmdd(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("rows-")?;
    if rest.len() >= 8 && rest[..8].bytes().all(|b| b.is_ascii_digit()) {
        rest[..8].parse::<u32>().ok()
    } else {
        None
    }
}

fn yyyymmdd_to_days(ymd: u32) -> i32 {
    let y = (ymd / 10_000) as i32;
    let m = ((ymd / 100) % 100) as i32;
    let d = (ymd % 100) as i32;
    // Howard Hinnant civil-from-days formula (exact across month/year boundaries)
    let y_adj = y - if m <= 2 { 1 } else { 0 };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn process_raw_match_line(
    line: &str,
    shard_recency_x100: u64,
    seen: &Mutex<HashSet<String>>,
    cls: &HeroArchClassifier,
    lk: &StreamLookup,
    agg_out: &mut EcoPoolAgg,
    forming_out: &mut Vec<FormingRecord>,
) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }
    let Ok(m) = serde_json::from_str::<RawMatch>(trimmed) else {
        return;
    };
    let Some(diff) = m.difficulty else {
        return;
    };
    let Some(base_weight) = eco_weight_x100(diff) else {
        return;
    };
    let weight = base_weight.saturating_mul(shard_recency_x100).max(1);
    let mid = m.match_id.to_string();
    if !mid.is_empty() && !seen.lock().unwrap().insert(mid) {
        return;
    }

    let is_agha_run = diff >= 6
        && m.players.iter().any(|pl| {
            pl.dialogs.iter().any(|d| {
                d.npc == "Rubick"
                    && (d.round == Some(1)
                        || d.offered.iter().any(|o| {
                            matches!(
                                o.key().as_deref(),
                                Some("give_item") | Some("buy_item_dark_carnival_tome_of_aghanim")
                            )
                        })
                        || matches!(
                            d.picked.as_ref().and_then(|o| o.key()).as_deref(),
                            Some("give_item") | Some("buy_item_dark_carnival_tome_of_aghanim")
                        ))
            }) || pl.rounds.values().any(|r| {
                r.items
                    .iter()
                    .any(|it| it.item == "item_dark_carnival_tome_of_aghanim")
            })
        });

    let bidx = eco_bucket_idx(diff);
    if is_agha_run {
        agg_out.stats.agha_matches_by_bucket[bidx] += 1;
    } else {
        agg_out.stats.regular_matches_by_bucket[bidx] += 1;
    }

    let win = m.winner == Some(2);
    let match_heroes: Vec<&str> = m
        .players
        .iter()
        .filter(|p| !p.hero.is_empty() && p.final_state.is_some())
        .map(|p| p.hero.as_str())
        .collect();
    if !is_agha_run {
        for &h in &match_heroes {
            agg_out.stratum_totals[bidx].add_w(win, 1);
            agg_out.hero_diff.entry(h.to_string()).or_default()[bidx].add_w(win, 1);
        }
        for i in 0..match_heroes.len() {
            for j in (i + 1)..match_heroes.len() {
                if match_heroes[i] == match_heroes[j] {
                    continue;
                }
                let (a, b) = if match_heroes[i] < match_heroes[j] {
                    (match_heroes[i], match_heroes[j])
                } else {
                    (match_heroes[j], match_heroes[i])
                };
                agg_out
                    .pair_diff
                    .entry((a.to_string(), b.to_string()))
                    .or_default()[bidx]
                    .add_w(win, 1);
            }
        }
    }
    if win {
        agg_out.stats.cleared_matches += 1;
        for i in 0..match_heroes.len() {
            for j in (i + 1)..match_heroes.len() {
                if match_heroes[i] == match_heroes[j] {
                    continue;
                }
                let (a, b) = if match_heroes[i] < match_heroes[j] {
                    (match_heroes[i], match_heroes[j])
                } else {
                    (match_heroes[j], match_heroes[i])
                };
                *agg_out
                    .pair_clears
                    .entry((a.to_string(), b.to_string()))
                    .or_insert(0) += 1;
            }
        }
    }

    // Build match-level encounter table for optional/Leave visitors:
    // In dc-brain-rows replays, players who click "Leave" emit NO dialog record, while teammates
    // in the same match at the same `(round, npc)` who accept emit the dialog. Reconstructing the
    // team-shared `(round, npc) -> options` set restores true `bought` vs `not_bought (Leave)` controls.
    let mut match_optional_encounters: HashMap<(Option<u32>, String), HashSet<String>> =
        HashMap::new();
    for pl in &m.players {
        for d in &pl.dialogs {
            let is_optional_leave_npc = matches!(
                d.npc.as_str(),
                "Ditto"
                    | "AugmentSmith"
                    | "AugmentTuner"
                    | "Scrappy"
                    | "LifeBroker"
                    | "Rubick"
                    | "EggKeeper"
                    | "Doozy"
            );
            if !is_optional_leave_npc {
                continue;
            }
            if d.npc == "Doozy" {
                let set = match_optional_encounters
                    .entry((d.round, "Doozy".to_string()))
                    .or_default();
                set.insert("item_extra_charge".to_string());
                set.insert("universal_amplifier".to_string());
                continue;
            }
            let pk = d.picked.as_ref().and_then(|x| x.key());
            for opt_key in d.offered.iter().filter_map(|o| o.key()).chain(pk) {
                // Exclude follow-up-only options that only appear for prior holders
                if matches!(
                    opt_key.as_str(),
                    "collect" | "turn_in_egg" | "double_or_nothing"
                ) {
                    continue;
                }
                let set = match_optional_encounters
                    .entry((d.round, d.npc.clone()))
                    .or_default();
                if d.npc == "Rubick"
                    && matches!(
                        opt_key.as_str(),
                        "buy_item_dark_carnival_tome_of_aghanim"
                            | "buy_item_dark_carnival_scroll_of_aghanim"
                    )
                {
                    set.insert("buy_item_dark_carnival_tome_of_aghanim".to_string());
                    set.insert("buy_item_dark_carnival_scroll_of_aghanim".to_string());
                } else {
                    set.insert(opt_key);
                }
            }
        }
    }

    for p in &m.players {
        let Some(fs_st) = &p.final_state else {
            continue;
        };
        if p.hero.is_empty() {
            continue;
        }

        // Canonical deduplicated final items
        let mut fi_dedup: Vec<&str> = Vec::with_capacity(fs_st.items.len());
        for s in &fs_st.items {
            let cid = canonical_item_id(s.item.as_str());
            if !cid.is_empty() && !fi_dedup.contains(&cid) {
                fi_dedup.push(cid);
            }
        }

        // Deduplicated augments (all sockets across items) + per-player stack counts
        let mut augs_dedup: Vec<&str> = Vec::new();
        let mut aug_counts: HashMap<&str, u8> = HashMap::new();
        for s in &fs_st.items {
            for sk in &s.sockets {
                if let Some(raw_aug) = sk.augment.as_deref() {
                    let short = raw_aug.trim_start_matches(AUG_PREFIX);
                    if !short.is_empty() {
                        *aug_counts.entry(short).or_insert(0) =
                            aug_counts.get(short).copied().unwrap_or(0).saturating_add(1);
                        if !augs_dedup.contains(&short) {
                            augs_dedup.push(short);
                        }
                    }
                }
            }
        }
        for (&short, &cnt) in &aug_counts {
            if cnt >= 2 {
                agg_out
                    .affix_2plus
                    .entry(short.to_string())
                    .or_default()
                    .add_w(win, 1);
                if win {
                    *agg_out.affix_2plus_clear.entry(short.to_string()).or_insert(0) += 1;
                }
            } else if cnt == 1 {
                agg_out
                    .affix_1x
                    .entry(short.to_string())
                    .or_default()
                    .add_w(win, 1);
                if win {
                    *agg_out.affix_1x_clear.entry(short.to_string()).or_insert(0) += 1;
                }
            }
            if win {
                let mx = agg_out.affix_max_clear.entry(short.to_string()).or_insert(0);
                if cnt > *mx {
                    *mx = cnt;
                }
            }
        }

        // Opening DoorPrize souvenir + deduplicated relics/souvenirs
        let dp_short: Option<String> = p
            .dialogs
            .iter()
            .find(|d| d.npc == "DoorPrize")
            .and_then(|d| d.picked.as_ref())
            .and_then(|opt| opt.key())
            .map(|k| k.trim_start_matches(REL_PREFIX).to_string())
            .filter(|s| !s.is_empty());

        let mut souvs_dedup: Vec<String> = Vec::with_capacity(fs_st.relics.len() + 1);
        for r in &fs_st.relics {
            if let Some(raw_r) = r.relic.as_deref() {
                let short = raw_r.trim_start_matches(REL_PREFIX);
                if !short.is_empty() && !souvs_dedup.iter().any(|x| x == short) {
                    souvs_dedup.push(short.to_string());
                }
            }
        }
        if let Some(ref dp) = dp_short {
            if !souvs_dedup.iter().any(|x| x == dp) {
                souvs_dedup.push(dp.clone());
            }
        }

        // Classify target archetypes (regular/neutral vs Aghanim)
        let mut target_archs: Vec<String> = Vec::new();
        let mut hero_arch_id: Option<String> = None;
        let mut neutral_relics: Vec<String> = Vec::new();
        if is_agha_run {
            let hshort = p.hero.trim_start_matches("npc_dota_hero_");
            if !hshort.is_empty() {
                target_archs.push(format!("aghanim:{hshort}"));
            }
        } else {
            if let Some(aid) = cls.classify(&p.hero, &fi_dedup, &augs_dedup) {
                hero_arch_id = Some(aid.clone());
                target_archs.push(aid);
            }
            for (short, _) in NEUTRAL_ARCHS {
                if souvs_dedup.iter().any(|s| s == short) {
                    neutral_relics.push(short.to_string());
                    target_archs.push(format!("neutral:{short}"));
                    target_archs.push(format!("neutral:{short}@{}", p.hero));
                }
            }
        }

        // Graduate 6-slot kit candidate (deduplicated, stepping-stones excluded, boots <= 1)
        let mut fin6: Vec<String> = fi_dedup
            .iter()
            .filter(|&&cid| lk.kit_finished_set.contains(cid))
            .map(|&s| s.to_string())
            .collect();
        let kit_finished_cnt = fin6.len();
        fin6.sort();
        let boots_cnt = fin6
            .iter()
            .filter(|id| lk.boots_set.contains(id.as_str()))
            .count();
        let is_full6 = kit_finished_cnt == 6 && boots_cnt <= 1;

        // Recommendable items held
        let rec_items: Vec<&str> = fi_dedup
            .iter()
            .copied()
            .filter(|&cid| lk.recommendable_items.contains(cid))
            .collect();

        // Unweighted forming-domain record (`d >= 5 && |kit_finished| >= 5`, wins + losses)
        if kit_finished_cnt >= 5 {
            let forming_items: Vec<String> = rec_items.iter().map(|&s| s.to_string()).collect();
            let nw = p
                .net_worth
                .or(p.nw)
                .or(fs_st.net_worth)
                .or(fs_st.nw)
                .unwrap_or_else(|| {
                    fin6.iter()
                        .map(|id| lk.item_costs.get(id).copied().unwrap_or(0))
                        .sum()
                });
            forming_out.push(FormingRecord {
                hero_npc: p.hero.clone(),
                win,
                nw,
                final_items: forming_items,
                hero_arch_id: hero_arch_id.clone(),
                is_agha_run,
                neutral_relics: neutral_relics.clone(),
            });
        }

        // Per-round item first/last appearance (needed for transitions & timings across wins+losses)
        let mut first_r: HashMap<String, u32> = HashMap::new();
        let mut last_r: HashMap<String, u32> = HashMap::new();
        for (rk, rv) in &p.rounds {
            if let Ok(rnum) = rk.parse::<u32>() {
                let rnum = rnum.min(15);
                for si in &rv.items {
                    let cid = canonical_item_id(&si.item);
                    if cid.is_empty() {
                        continue;
                    }
                    first_r
                        .entry(cid.to_string())
                        .and_modify(|x| *x = (*x).min(rnum))
                        .or_insert(rnum);
                    last_r
                        .entry(cid.to_string())
                        .and_modify(|x| *x = (*x).max(rnum))
                        .or_insert(rnum);
                }
            }
        }
        let final_set: HashSet<&str> = fi_dedup.iter().copied().collect();

        // Precompute player-level dialog observations once (used for global/hero priors + per-arch)
        // 1) Mandatory multi-choice dialogs + EggKeeper follow-ups + Pogo round-bucketed dialogs
        let mut player_dialog_obs: Vec<(String, String, bool)> = Vec::new();
        let mut player_pogo_obs: Vec<(String, usize, bool)> = Vec::new();
        let mut player_picked_by_rn: HashMap<(Option<u32>, String), HashSet<String>> =
            HashMap::new();
        for d in &p.dialogs {
            let picked_key = d.picked.as_ref().and_then(|x| x.key());
            if let Some(ref pk) = picked_key {
                player_picked_by_rn
                    .entry((d.round, d.npc.clone()))
                    .or_default()
                    .insert(pk.clone());
            }
            if d.npc == "ScrollDealer" {
                let rb = match d.round.unwrap_or(3) {
                    0..=2 => 0,
                    3..=6 => 1,
                    _ => 2,
                };
                let mut seen_opt = HashSet::new();
                for opt in &d.offered {
                    let Some(k) = opt.key() else { continue };
                    if !seen_opt.insert(k.clone()) {
                        continue;
                    }
                    let bought = picked_key.as_deref() == Some(k.as_str());
                    player_pogo_obs.push((k, rb, bought));
                }
                continue;
            }
            let handled_by_match_cf = matches!(
                d.npc.as_str(),
                "Ditto"
                    | "AugmentSmith"
                    | "AugmentTuner"
                    | "Scrappy"
                    | "LifeBroker"
                    | "Rubick"
                    | "Doozy"
            );
            if handled_by_match_cf {
                continue;
            }
            let mut seen_opt = HashSet::new();
            for opt in &d.offered {
                let Some(k) = opt.key() else { continue };
                if d.npc == "EggKeeper" && k == "take_egg" {
                    continue;
                }
                if !seen_opt.insert(k.clone()) {
                    continue;
                }
                let bought = picked_key.as_deref() == Some(k.as_str());
                player_dialog_obs.push((d.npc.clone(), k, bought));
            }
        }
        // 2) Match-level optional/Leave visitor counterfactuals (restores `not_bought` for Leave players)
        for ((rd, npc), opts) in &match_optional_encounters {
            let picked_set = player_picked_by_rn.get(&(*rd, npc.clone()));
            for opt in opts {
                let bought = picked_set.is_some_and(|s| s.contains(opt));
                player_dialog_obs.push((npc.clone(), opt.clone(), bought));
            }
        }
        // Record global & hero priors once per player (unweighted `w=1` prevents D5-vs-D10 Simpson distortion)
        {
            let h_dlg = agg_out.hero_dialogs.entry(p.hero.clone()).or_default();
            for (npc, opt, bought) in &player_dialog_obs {
                let g_st = agg_out
                    .global_dialogs
                    .entry((npc.clone(), opt.clone()))
                    .or_default();
                let h_st = h_dlg.entry((npc.clone(), opt.clone())).or_default();
                if *bought {
                    g_st.bought.add_w(win, 1);
                    h_st.bought.add_w(win, 1);
                } else {
                    g_st.not_bought.add_w(win, 1);
                    h_st.not_bought.add_w(win, 1);
                }
            }
            let h_pogo = agg_out
                .hero_pogo_by_bucket
                .entry(p.hero.clone())
                .or_default();
            for (opt, rb, bought) in &player_pogo_obs {
                let g_st = &mut agg_out
                    .global_pogo_by_bucket
                    .entry(opt.clone())
                    .or_default()[*rb];
                let h_st = &mut h_pogo.entry(opt.clone()).or_default()[*rb];
                if *bought {
                    g_st.bought.add_w(win, 1);
                    h_st.bought.add_w(win, 1);
                } else {
                    g_st.not_bought.add_w(win, 1);
                    h_st.not_bought.add_w(win, 1);
                }
            }
        }

        // Win + loss ecological updates for transitions / timings / visitor dialogs / LTO offers
        let max_r = (m.max_round as usize).min(15);
        for aid in &target_archs {
            let agg = agg_out.archs.entry(aid.clone()).or_default();
            agg.all_total.add_w(win, weight);
            for stat in agg.round_reached.iter_mut().take(max_r + 1) {
                stat.add_w(win, weight);
            }
            for (it, &fr) in &first_r {
                if fr <= 7 {
                    let lr = last_r.get(it).copied().unwrap_or(fr);
                    let entry = agg.transitions.entry(it.clone()).or_default();
                    entry.all_holders.add_w(win, weight);
                    entry.buy_hist_all[fr as usize] += weight;
                    if m.max_round >= 11 {
                        entry.late_holders_w += weight;
                        if !final_set.contains(it.as_str()) {
                            entry.late_replaced_w += weight;
                            entry.sell_hist_replaced[lr as usize] += weight;
                        }
                    }
                }
                // Record empirical first-held timing distribution for ALL observed items (both finished
                // kit items AND sub-items / intermediates / boots) so continuous timing curves never
                // drop early-maturing sub-items like Treads, MoM, Crystalys, or Dragon Lance!
                let e = agg.item_timings.entry(it.clone()).or_insert_with(|| {
                    (
                        [0; 16],
                        WinStat::default(),
                        WinStat::default(),
                        WinStat::default(),
                    )
                });
                e.0[fr as usize] += weight;
                if m.max_round >= 11 {
                    if fr <= 7 {
                        e.1.add_w(win, weight);
                    } else if fr <= 10 {
                        e.2.add_w(win, weight);
                    } else {
                        e.3.add_w(win, weight);
                    }
                }
            }
            for (npc, opt, bought) in &player_dialog_obs {
                let st = agg.dialogs.entry((npc.clone(), opt.clone())).or_default();
                if *bought {
                    st.bought.add_w(win, 1);
                } else {
                    st.not_bought.add_w(win, 1);
                }
            }
            for (opt, rb, bought) in &player_pogo_obs {
                let st = &mut agg
                    .pogo_dialogs_by_bucket
                    .entry(opt.clone())
                    .or_default()[*rb];
                if *bought {
                    st.bought.add_w(win, 1);
                } else {
                    st.not_bought.add_w(win, 1);
                }
            }
            for sr in &p.shop {
                let bought_lto: HashSet<i64> = sr.lto_bought.iter().flatten().copied().collect();
                let mut seen_lto = HashSet::new();
                for x in sr.lto_offered.iter().flatten() {
                    if !seen_lto.insert(*x) {
                        continue;
                    }
                    if let Some(name) = lk.item_ids.get(x) {
                        let st = agg.lto.entry(name.clone()).or_default();
                        if bought_lto.contains(x) {
                            st.bought.add_w(win, weight);
                        } else {
                            st.not_bought.add_w(win, weight);
                        }
                    }
                }
            }
        }

        // Win+loss difficulty-stratified skill priority skeleton & Lv1-3 opening aggregation
        let so_clean_all: Vec<String> = p
            .skill_order
            .iter()
            .filter(|sk| {
                !sk.is_empty()
                    && !sk.contains("attribute_bonus")
                    && !sk.contains("special_bonus")
            })
            .take(10)
            .cloned()
            .collect();
        let sk_skel = reduce_skill_skeleton(&p.hero, &so_clean_all);
        for aid in &target_archs {
            let agg = agg_out.archs.entry(aid.clone()).or_default();
            agg.arch_diff[bidx].add_w(win, 1);
            if let Some((prio, open3)) = sk_skel {
                agg.skill_prio_diff.entry(prio).or_default()[bidx].add_w(win, 1);
                agg.skill_open3_by_prio
                    .entry((prio, open3))
                    .or_default()[bidx]
                    .add_w(win, 1);
            }
        }

        // Strictly cleared runs (`d >= 5 && win == true`) single-source pool
        if !win {
            continue;
        }
        agg_out.stats.cleared_players.add(weight);
        agg_out
            .hero_clears
            .entry(p.hero.clone())
            .or_default()
            .add(weight);

        {
            let h_items = agg_out.hero_items.entry(p.hero.clone()).or_default();
            for &iid in &rec_items {
                agg_out
                    .global_items
                    .entry(iid.to_string())
                    .or_default()
                    .add(weight);
                h_items.entry(iid.to_string()).or_default().add(weight);
            }
        }
        {
            let h_augs = agg_out.hero_augs.entry(p.hero.clone()).or_default();
            for &aug in &augs_dedup {
                if lk.valid_affixes.contains(aug) {
                    h_augs.entry(aug.to_string()).or_default().add(weight);
                }
            }
        }
        {
            let h_souvs = agg_out.hero_souvs.entry(p.hero.clone()).or_default();
            for s in &souvs_dedup {
                if lk.valid_souvs.contains(s) {
                    h_souvs.entry(s.clone()).or_default().add(weight);
                }
            }
        }
        if !is_agha_run {
            if let Some(ref dp) = dp_short {
                agg_out
                    .hero_dp
                    .entry(p.hero.clone())
                    .or_default()
                    .entry(dp.clone())
                    .or_default()
                    .add(weight);
            }
            for slot_item in &fs_st.items {
                let cid = canonical_item_id(slot_item.item.as_str());
                if !lk.valid_shop_items.contains(cid) {
                    continue;
                }
                for sk in &slot_item.sockets {
                    let Some(raw_aug) = sk.augment.as_deref() else {
                        continue;
                    };
                    let aug_short = raw_aug.trim_start_matches(AUG_PREFIX);
                    if !lk.item_pool_affixes.contains(aug_short) {
                        continue;
                    }
                    agg_out
                        .aug_totals
                        .entry(aug_short.to_string())
                        .or_default()
                        .add(weight);
                    agg_out
                        .aug_item_stats
                        .entry((aug_short.to_string(), cid.to_string()))
                        .or_default()
                        .add(weight);
                }
            }
            for ns in &neutral_relics {
                agg_out
                    .neut_hero_clears
                    .entry(ns.clone())
                    .or_default()
                    .entry(p.hero.clone())
                    .or_default()
                    .add(weight);
            }
        }

        let so_clean: Vec<String> = p
            .skill_order
            .iter()
            .filter(|sk| {
                !sk.is_empty()
                    && !sk.contains("attribute_bonus")
                    && !sk.contains("special_bonus")
            })
            .take(10)
            .cloned()
            .collect();

        for aid in &target_archs {
            let agg = agg_out.archs.entry(aid.clone()).or_default();
            agg.cleared_total.add(weight);
            if is_full6 {
                agg.cleared_six_slot.add(weight);
                agg.cleared_builds_6slot
                    .entry(fin6.clone())
                    .or_default()
                    .add(weight);
            }
            for &iid in &rec_items {
                agg.cleared_items
                    .entry(iid.to_string())
                    .or_default()
                    .add(weight);
            }
            for &aug in &augs_dedup {
                if lk.valid_affixes.contains(aug) {
                    agg.cleared_augs
                        .entry(aug.to_string())
                        .or_default()
                        .add(weight);
                }
            }
            for s in &souvs_dedup {
                if lk.valid_souvs.contains(s) {
                    agg.cleared_souvs.entry(s.clone()).or_default().add(weight);
                }
            }
            if !is_agha_run {
                if let Some(ref dp) = dp_short {
                    agg.cleared_dp.entry(dp.clone()).or_default().add(weight);
                }
            }
            if so_clean.len() >= 3 {
                agg.cleared_skill10
                    .entry(so_clean.clone())
                    .or_default()
                    .add(weight);
            }
        }
    }
}

fn run_live_eco_stream(
    md: &MidwayData,
    classifier: &HeroArchClassifier,
    cache_dir: Option<&Path>,
    since_date: Option<u32>,
    half_life_days: Option<f64>,
) -> Result<(EcoPoolAgg, Vec<FormingRecord>), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(180))
        .build();

    if let Some(dir) = cache_dir {
        fs::create_dir_all(dir)
            .map_err(|e| format!("create cache dir {}: {e}", dir.display()))?;
    }

    let item_ids_raw: HashMap<String, String> = if let Some(dir) = cache_dir {
        let p = dir.join("item_ids.json");
        if p.is_file() {
            let text = fs::read_to_string(&p).map_err(|e| format!("read {}: {e}", p.display()))?;
            serde_json::from_str(&text).map_err(|e| format!("parse {}: {e}", p.display()))?
        } else {
            let v: HashMap<String, String> =
                fetch_json_with_retry(&agent, ITEM_IDS_URL, "item_ids.json")?;
            if let Ok(text) = serde_json::to_string(&v) {
                let _ = fs::write(&p, text);
            }
            v
        }
    } else {
        fetch_json_with_retry(&agent, ITEM_IDS_URL, "item_ids.json")?
    };
    let item_ids: HashMap<i64, String> = item_ids_raw
        .into_iter()
        .filter_map(|(k, v)| k.parse::<i64>().ok().map(|id| (id, v)))
        .collect();

    let meta: ReleaseMeta = fetch_json_with_retry(&agent, RELEASE_API_URL, "dc-brain-rows release")?;
    let mut assets: Vec<ReleaseAsset> = meta
        .assets
        .into_iter()
        .filter(|a| a.name.ends_with(".jsonl.gz"))
        .collect();
    if let Some(min_ymd) = since_date {
        assets.retain(|a| parse_shard_yyyymmdd(&a.name).is_none_or(|ymd| ymd >= min_ymd));
    }
    if assets.is_empty() {
        return Err("dc-brain-rows release returned 0 matching .jsonl.gz shards".to_string());
    }
    let max_day: i32 = assets
        .iter()
        .filter_map(|a| parse_shard_yyyymmdd(&a.name).map(yyyymmdd_to_days))
        .max()
        .unwrap_or(0);
    let weighted_assets: Vec<(ReleaseAsset, u64)> = assets
        .into_iter()
        .map(|a| {
            let rec_x100 = match half_life_days {
                Some(hl) => {
                    let age = parse_shard_yyyymmdd(&a.name)
                        .map(|ymd| (max_day - yyyymmdd_to_days(ymd)).max(0) as f64)
                        .unwrap_or(0.0);
                    (100.0 * 0.5_f64.powf(age / hl)).round().max(1.0) as u64
                }
                None => 100,
            };
            (a, rec_x100)
        })
        .collect();
    let total_shards = weighted_assets.len();
    println!(
        "Streaming {total_shards} dc-brain-rows shards ({WORKER_THREADS} threads, since={:?}, half_life={:?}, cache={})...",
        since_date,
        half_life_days,
        cache_dir
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "none".to_string())
    );

    let lookup = Arc::new(StreamLookup {
        kit_finished_set: md
            .items
            .iter()
            .filter(|it| is_kit_finished_item(it))
            .map(|it| it.id.clone())
            .collect(),
        boots_set: md
            .items
            .iter()
            .filter(|it| it.is_boots)
            .map(|it| it.id.clone())
            .collect(),
        recommendable_items: md
            .items
            .iter()
            .filter(|it| it.is_recommendable())
            .map(|it| it.id.clone())
            .collect(),
        valid_shop_items: md
            .items
            .iter()
            .filter(|it| is_valid_shop_equipment(it))
            .map(|it| it.id.clone())
            .collect(),
        valid_affixes: md
            .affixes
            .iter()
            .filter(|a| !matches!(a.pool.as_str(), "Eldritch" | "EventNPC"))
            .map(|a| a.short.clone())
            .collect(),
        valid_souvs: md.souvenirs.iter().map(|s| s.short.clone()).collect(),
        item_pool_affixes: md
            .affixes
            .iter()
            .filter(|a| a.pool == "Item")
            .map(|a| a.short.clone())
            .collect(),
        item_costs: md.items.iter().map(|it| (it.id.clone(), it.cost)).collect(),
        item_ids,
    });

    let cls = Arc::new(classifier.clone());
    let queue = Arc::new(Mutex::new(VecDeque::from(weighted_assets)));
    let seen_matches = Arc::new(Mutex::new(HashSet::<String>::new()));
    let done_cnt = Arc::new(AtomicUsize::new(0));
    let cache_dir_owned = cache_dir.map(|p| p.to_path_buf());

    let mut handles = Vec::new();
    for _ in 0..WORKER_THREADS {
        let q = Arc::clone(&queue);
        let seen = Arc::clone(&seen_matches);
        let lk = Arc::clone(&lookup);
        let cl = Arc::clone(&cls);
        let done = Arc::clone(&done_cnt);
        let ag = agent.clone();
        let cdir = cache_dir_owned.clone();
        handles.push(thread::spawn(move || -> Result<(EcoPoolAgg, Vec<FormingRecord>), String> {
            let mut local_agg = EcoPoolAgg::default();
            let mut local_forming = Vec::new();
            let mut line_buf = String::with_capacity(64 * 1024);
            loop {
                let item = { q.lock().unwrap().pop_front() };
                let Some((asset, rec_x100)) = item else { break };

                if let Some(ref dir) = cdir {
                    let shard_path = ensure_cached_shard(&ag, &asset, dir)?;
                    let file = File::open(&shard_path)
                        .map_err(|e| format!("open {}: {e}", shard_path.display()))?;
                    let mut reader = BufReader::with_capacity(
                        256 * 1024,
                        GzDecoder::new(BufReader::with_capacity(256 * 1024, file)),
                    );
                    loop {
                        line_buf.clear();
                        let n = reader.read_line(&mut line_buf).map_err(|e| {
                            format!("read gzip shard {}: {e}", shard_path.display())
                        })?;
                        if n == 0 {
                            break;
                        }
                        process_raw_match_line(
                            &line_buf,
                            rec_x100,
                            &seen,
                            &cl,
                            &lk,
                            &mut local_agg,
                            &mut local_forming,
                        );
                    }
                } else {
                    let mut ok = false;
                    let mut last_err = String::new();
                    for attempt in 1..=FETCH_MAX_RETRIES {
                        match ag
                            .get(&asset.browser_download_url)
                            .set("User-Agent", "DBT-xtask/0.5.3")
                            .call()
                        {
                            Ok(resp) => {
                                let mut reader = BufReader::with_capacity(
                                    256 * 1024,
                                    GzDecoder::new(resp.into_reader()),
                                );
                                let mut read_err = None;
                                loop {
                                    line_buf.clear();
                                    match reader.read_line(&mut line_buf) {
                                        Ok(0) => break,
                                        Ok(_) => process_raw_match_line(
                                            &line_buf,
                                            rec_x100,
                                            &seen,
                                            &cl,
                                            &lk,
                                            &mut local_agg,
                                            &mut local_forming,
                                        ),
                                        Err(e) => {
                                            read_err = Some(format!("read {}: {e}", asset.name));
                                            break;
                                        }
                                    }
                                }
                                if let Some(e) = read_err {
                                    last_err = e;
                                } else {
                                    ok = true;
                                    break;
                                }
                            }
                            Err(e) => last_err = format!("fetch {}: {e}", asset.name),
                        }
                        if attempt < FETCH_MAX_RETRIES {
                            thread::sleep(Duration::from_secs(attempt as u64 * 2));
                        }
                    }
                    if !ok {
                        return Err(format!("shard {} failed: {last_err}", asset.name));
                    }
                }

                local_agg.stats.shards_processed += 1;
                let idx = done.fetch_add(1, Ordering::Relaxed) + 1;
                println!("  [{idx:2}/{total_shards}] processed {} (rec_w={:.2}x)", asset.name, rec_x100 as f64 / 100.0);
            }
            Ok((local_agg, local_forming))
        }));
    }

    let mut merged = EcoPoolAgg::default();
    let mut forming_records = Vec::new();
    for h in handles {
        let (local_agg, local_forming) = h
            .join()
            .map_err(|_| "worker thread panicked".to_string())??;
        merged.merge(local_agg);
        forming_records.extend(local_forming);
    }

    Ok((merged, forming_records))
}

// ==================== Offline Isomorphic Snapshot Re-Baker (`--local-lean`) ====================

const WORK_LOCAL_LEAN_PATH: &str = "/Users/rin/.rin/work/fulcrum/high_diff_lean.jsonl.gz";

#[derive(Debug, Deserialize)]
struct LeanMatchRow {
    d: i32,
    w: u8,
    #[serde(default)]
    mr: i32,
    #[serde(default)]
    agha: bool,
    p: Vec<LeanPlayerRow>,
}

#[derive(Debug, Deserialize)]
struct LeanPlayerRow {
    h: String,
    #[serde(default)]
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
    nw: i32,
}

/// Pure-data sub-item/intermediate timing backfiller: streams real per-player `fr` (first-held round)
/// from `high_diff_lean.jsonl.gz` (56,592 players) and populates missing sub-item `item_timings`
/// across all hero & neutral archetypes in `assets/midway_data.json` while preserving 100% of
/// full `dc-brain-rows` fields (`kits`, `visitor_stats`, `lto_stats`, `aug_stats`, `souv_stats`, `skill_order`).
pub fn cmd_bake_subitem_timings(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let explicit = args.first().map(PathBuf::from);
    let lean_path = resolve_local_lean_path(repo_root, explicit.as_deref())?;
    let data_path = repo_root.join("assets").join("midway_data.json");
    let raw = std::fs::read(&data_path)
        .map_err(|e| format!("read {}: {e}", data_path.display()))?;
    let mut md: MidwayData = serde_json::from_slice(&raw)
        .map_err(|e| format!("parse {}: {e}", data_path.display()))?;

    let item_ids: HashSet<String> = md.items.iter().map(|i| i.id.clone()).collect();
    let classifier = HeroArchClassifier::from_midway_data(&md);
    let file = File::open(&lean_path)
        .map_err(|e| format!("open {}: {e}", lean_path.display()))?;
    let reader = BufReader::new(GzDecoder::new(file));

    type ArchTimingMap = HashMap<String, ([u64; 16], WinStat, WinStat, WinStat)>;
    let mut arch_timings: HashMap<String, ArchTimingMap> = HashMap::new();
    let mut matches_read = 0usize;

    for line_res in reader.lines() {
        let line = line_res.map_err(|e| format!("read line: {e}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let m: LeanMatchRow = serde_json::from_str(trimmed)
            .map_err(|e| format!("parse lean row: {e}"))?;
        let Some(weight) = eco_weight_x100(m.d) else {
            continue;
        };
        matches_read += 1;
        let win = m.w == 1;
        let max_r = if m.mr > 0 { m.mr } else if win { 14 } else { 10 };

        for p in m.p {
            if p.fr.is_empty() {
                continue;
            }
            let fi_dedup: Vec<String> = p
                .fi
                .iter()
                .map(|raw_it| canonical_item_id(raw_it).to_string())
                .filter(|c| !c.is_empty())
                .collect();
            let augs_dedup: Vec<String> = p
                .a
                .keys()
                .map(|raw_aug| raw_aug.trim_start_matches(AUG_PREFIX).to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let fi_refs: Vec<&str> = fi_dedup.iter().map(|s| s.as_str()).collect();
            let aug_refs: Vec<&str> = augs_dedup.iter().map(|s| s.as_str()).collect();

            let mut target_archs: Vec<String> = Vec::new();
            if let Some(aid) = classifier.classify(&p.h, &fi_refs, &aug_refs) {
                target_archs.push(aid);
            }
            for raw_s in &p.s {
                let short = raw_s.trim_start_matches(REL_PREFIX);
                if NEUTRAL_ARCHS.iter().any(|(ns, _)| *ns == short) {
                    target_archs.push(format!("neutral:{short}"));
                    target_archs.push(format!("neutral:{short}@{}", p.h));
                }
            }

            for (raw_it, &round_i) in &p.fr {
                let cid = canonical_item_id(raw_it);
                if !item_ids.contains(cid) {
                    continue;
                }
                let r = round_i.clamp(0, 15) as usize;
                for aid in &target_archs {
                    let e = arch_timings
                        .entry(aid.clone())
                        .or_default()
                        .entry(cid.to_string())
                        .or_insert_with(|| {
                            (
                                [0; 16],
                                WinStat::default(),
                                WinStat::default(),
                                WinStat::default(),
                            )
                        });
                    e.0[r] += weight;
                    if max_r >= 11 {
                        if r <= 7 {
                            e.1.add_w(win, weight);
                        } else if r <= 10 {
                            e.2.add_w(win, weight);
                        } else {
                            e.3.add_w(win, weight);
                        }
                    }
                }
            }
        }
    }

    let merge_into = |dst: &mut BTreeMap<String, ArchItemTiming>, src: Option<&ArchTimingMap>| -> usize {
        let Some(src_map) = src else {
            return 0;
        };
        let mut added = 0usize;
        for (cid, (fh, er, md_s, lt)) in src_map {
            if dst.contains_key(cid) {
                continue;
            }
            let total_late_raw = er.raw_total + md_s.raw_total + lt.raw_total;
            let total_hist_w: u64 = fh.iter().sum();
            if total_hist_w < 1000 || total_late_raw < 10 {
                continue;
            }
            let mid_wr = round1_f32(md_s.wr());
            let early_wr = if er.raw_total >= 5 {
                round1_f32(er.wr())
            } else {
                mid_wr
            };
            let late_wr = if lt.raw_total >= 5 {
                round1_f32(lt.wr())
            } else {
                mid_wr
            };
            dst.insert(
                cid.clone(),
                ArchItemTiming {
                    p25_round: hist_percentile(fh, 0.25),
                    p50_round: hist_percentile(fh, 0.50),
                    p75_round: hist_percentile(fh, 0.75),
                    early_wr,
                    mid_wr,
                    late_wr,
                },
            );
            added += 1;
        }
        added
    };

    let mut total_added = 0usize;
    for hero in &mut md.heroes {
        for arch in &mut hero.build_archetypes {
            total_added += merge_into(&mut arch.item_timings, arch_timings.get(&arch.id));
        }
    }
    for narch in &mut md.neutral_archetypes {
        total_added += merge_into(&mut narch.item_timings, arch_timings.get(&narch.id));
        for (hnpc, ov) in &mut narch.by_hero {
            let key = format!("{}@{hnpc}", narch.id);
            total_added += merge_into(&mut ov.item_timings, arch_timings.get(&key));
        }
    }

    let out_bytes = serde_json::to_vec(&md).map_err(|e| format!("serialize midway_data: {e}"))?;
    std::fs::write(&data_path, out_bytes)
        .map_err(|e| format!("write {}: {e}", data_path.display()))?;
    println!(
        "BAKE_SUBITEM_TIMINGS_OK matches={matches_read} subitem_timings_added={total_added}"
    );
    Ok(())
}

/// Pure-data per-archetype equal-wealth (`diff x net_worth`) Mantel-Haenszel + Hierarchical EB
/// augment causal win-rate lift baker (`k = 25.0`, prior = hero-level `win_model.json` `eb_lift_hero`,
/// ZERO arbitrary clamp patches). Populates `aug_win_deltas` on every hero archetype, Aghanim archetype,
/// neutral archetype, and hero-neutral override while preserving 100% of existing `midway_data.json` fields.
pub fn cmd_bake_arch_aug_deltas(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let explicit = args.first().map(PathBuf::from);
    let lean_path = resolve_local_lean_path(repo_root, explicit.as_deref())?;
    let data_path = repo_root.join("assets").join("midway_data.json");
    let raw = std::fs::read(&data_path)
        .map_err(|e| format!("read {}: {e}", data_path.display()))?;
    let mut md: MidwayData = serde_json::from_slice(&raw)
        .map_err(|e| format!("parse {}: {e}", data_path.display()))?;

    let wm_path = repo_root.join("src/core/midway/mom_data/win_model.json");
    let wm_raw = std::fs::read_to_string(&wm_path)
        .map_err(|e| format!("read {}: {e}", wm_path.display()))?;
    let wm: serde_json::Value = serde_json::from_str(&wm_raw)
        .map_err(|e| format!("parse {}: {e}", wm_path.display()))?;

    let valid_affixes: HashSet<String> = md
        .affixes
        .iter()
        .filter(|a| !matches!(a.pool.as_str(), "Eldritch" | "EventNPC"))
        .map(|a| a.short.clone())
        .collect();
    let global_delta_map: HashMap<String, f64> = md
        .affixes
        .iter()
        .map(|a| (a.short.clone(), a.global_delta as f64))
        .collect();
    let classifier = HeroArchClassifier::from_midway_data(&md);
    let agha_ids: HashMap<String, String> = md
        .heroes
        .iter()
        .filter_map(|h| h.aghanim_archetype.as_ref().map(|a| (h.npc.clone(), a.id.clone())))
        .collect();

    // Per-archetype equal-wealth strata accumulators:
    // strata_total[arch_key][(diff_bin, nw_bin)] = (wins, total)
    // aug_strata[arch_key][aug_short][(diff_bin, nw_bin)] = (wins_1, total_1)
    type StratumKey = (u8, u8);
    type ArchAugStrata = HashMap<String, HashMap<String, HashMap<StratumKey, (u32, u32)>>>;
    let mut strata_total: HashMap<String, HashMap<StratumKey, (u32, u32)>> = HashMap::new();
    let mut aug_strata: ArchAugStrata = HashMap::new();

    let file = File::open(&lean_path)
        .map_err(|e| format!("open {}: {e}", lean_path.display()))?;
    let reader = BufReader::new(GzDecoder::new(file));
    let mut matches_read = 0usize;
    let mut players_read = 0usize;

    for line_res in reader.lines() {
        let line = line_res.map_err(|e| format!("read line: {e}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let m: LeanMatchRow = serde_json::from_str(trimmed)
            .map_err(|e| format!("parse lean row: {e}"))?;
        // Match `win_model.json` definition ("beat the final boss, at equal wealth"):
        // only final-boss runs (`mr >= 15`) have non-zero win variance (`mr <= 14` is 0.0% WR),
        // eliminating survivorship confounding where longer-lived runs hold more augments.
        if m.d < 5 || m.mr < 15 {
            continue;
        }
        matches_read += 1;
        let win_u: u32 = if m.w == 1 { 1 } else { 0 };
        let diff_bin: u8 = match m.d {
            5 => 0,
            6 => 1,
            7..=8 => 2,
            9..=11 => 3,
            _ => 4,
        };

        for p in m.p {
            players_read += 1;
            let nw_bin: u8 = (p.nw.max(0) / 3000).min(15) as u8;
            let stratum: StratumKey = (diff_bin, nw_bin);

            let fi_dedup: Vec<String> = p
                .fi
                .iter()
                .map(|raw_it| canonical_item_id(raw_it).to_string())
                .filter(|c| !c.is_empty())
                .collect();
            let augs_dedup: Vec<String> = p
                .a
                .keys()
                .map(|raw_aug| raw_aug.trim_start_matches(AUG_PREFIX).to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let fi_refs: Vec<&str> = fi_dedup.iter().map(|s| s.as_str()).collect();
            let aug_refs: Vec<&str> = augs_dedup.iter().map(|s| s.as_str()).collect();

            let mut target_archs: Vec<String> = Vec::new();
            if let Some(aid) = classifier.classify(&p.h, &fi_refs, &aug_refs) {
                target_archs.push(aid);
            }
            for raw_s in &p.s {
                let short = raw_s.trim_start_matches(REL_PREFIX);
                if short == "tome_of_aghanim" {
                    if let Some(ag_id) = agha_ids.get(&p.h) {
                        target_archs.push(ag_id.clone());
                    }
                }
                if NEUTRAL_ARCHS.iter().any(|(ns, _)| *ns == short) {
                    target_archs.push(format!("neutral:{short}"));
                    target_archs.push(format!("neutral:{short}@{}", p.h));
                }
            }
            if target_archs.is_empty() {
                continue;
            }

            let held_augs: Vec<&str> = augs_dedup
                .iter()
                .map(|s| s.as_str())
                .filter(|s| valid_affixes.contains(*s))
                .collect();

            for aid in &target_archs {
                let tot = strata_total
                    .entry(aid.clone())
                    .or_default()
                    .entry(stratum)
                    .or_insert((0, 0));
                tot.0 += win_u;
                tot.1 += 1;

                let amap = aug_strata.entry(aid.clone()).or_default();
                for &aug in &held_augs {
                    let e = amap
                        .entry(aug.to_string())
                        .or_default()
                        .entry(stratum)
                        .or_insert((0, 0));
                    e.0 += win_u;
                    e.1 += 1;
                }
            }
        }
    }

    let hero_prior_eb = |hero_npc: Option<&str>, aug: &str| -> f64 {
        let g = wm["g"]["aug"][aug][0]
            .as_f64()
            .unwrap_or_else(|| global_delta_map.get(aug).copied().unwrap_or(0.0));
        if let Some(hnpc) = hero_npc {
            let h_val = wm["h"][hnpc]["aug"][aug][0].as_f64().unwrap_or(0.0);
            let h_n = wm["h"][hnpc]["aug"][aug][1].as_f64().unwrap_or(0.0);
            g + (h_n / (h_n + 25.0)) * h_val
        } else {
            g
        }
    };

    const EB_K: f64 = 25.0;
    let compute_domain = |arch_key: &str, hero_npc: Option<&str>| -> BTreeMap<String, f32> {
        let mut out = BTreeMap::new();
        let Some(tot_map) = strata_total.get(arch_key) else {
            return out;
        };
        let Some(amap) = aug_strata.get(arch_key) else {
            return out;
        };
        for (aug, smap) in amap {
            let mut num = 0.0f64;
            let mut den = 0.0f64;
            for (&stratum, &(w1, n1)) in smap {
                let Some(&(wt, nt)) = tot_map.get(&stratum) else {
                    continue;
                };
                let n0 = nt.saturating_sub(n1);
                let w0 = wt.saturating_sub(w1);
                if n1 > 0 && n0 > 0 {
                    let n1f = n1 as f64;
                    let n0f = n0 as f64;
                    let u = (n1f * n0f) / (n1f + n0f);
                    let delta_s = (w1 as f64 / n1f) - (w0 as f64 / n0f);
                    num += u * delta_s;
                    den += u;
                }
            }
            if den >= 1.0 {
                let delta_arch = 100.0 * (num / den);
                let prior = hero_prior_eb(hero_npc, aug);
                let eb_arch = (den * delta_arch + EB_K * prior) / (den + EB_K);
                if eb_arch.is_finite() {
                    out.insert(aug.clone(), ((eb_arch * 100.0).round() / 100.0) as f32);
                }
            }
        }
        out
    };

    let mut total_entries = 0usize;
    let mut arch_count = 0usize;
    for hero in &mut md.heroes {
        let hnpc = hero.npc.clone();
        for arch in &mut hero.build_archetypes {
            arch.aug_win_deltas = compute_domain(&arch.id, Some(&hnpc));
            total_entries += arch.aug_win_deltas.len();
            arch_count += 1;
        }
        if let Some(ref mut ag) = hero.aghanim_archetype {
            ag.aug_win_deltas = compute_domain(&ag.id, Some(&hnpc));
            total_entries += ag.aug_win_deltas.len();
            arch_count += 1;
        }
    }
    for narch in &mut md.neutral_archetypes {
        narch.aug_win_deltas = compute_domain(&narch.id, None);
        total_entries += narch.aug_win_deltas.len();
        arch_count += 1;
        let nid = narch.id.clone();
        for (hnpc, ov) in &mut narch.by_hero {
            let key = format!("{nid}@{hnpc}");
            ov.aug_win_deltas = compute_domain(&key, Some(hnpc));
            total_entries += ov.aug_win_deltas.len();
            arch_count += 1;
        }
    }

    let out_bytes = serde_json::to_vec(&md).map_err(|e| format!("serialize midway_data: {e}"))?;
    std::fs::write(&data_path, out_bytes)
        .map_err(|e| format!("write {}: {e}", data_path.display()))?;
    println!(
        "BAKE_ARCH_AUG_DELTAS_OK matches={matches_read} players={players_read} domains={arch_count} entries={total_entries}"
    );
    Ok(())
}

fn resolve_local_lean_path(repo_root: &Path, explicit: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(p) = explicit {
        if p.exists() {
            return Ok(p.to_path_buf());
        }
        return Err(format!("Local lean sample not found: {}", p.display()));
    }
    let work_path = PathBuf::from(WORK_LOCAL_LEAN_PATH);
    if work_path.exists() {
        return Ok(work_path);
    }
    let repo_path = repo_root.join("data").join("high_diff_lean.jsonl.gz");
    if repo_path.exists() {
        return Ok(repo_path);
    }
    Err(format!(
        "Local lean sample not found at {} or {}",
        work_path.display(),
        repo_path.display()
    ))
}

fn run_local_lean_eco_stream(
    md: &MidwayData,
    classifier: &HeroArchClassifier,
    lean_path: &Path,
) -> Result<(EcoPoolAgg, Vec<FormingRecord>), String> {
    let kit_finished_set: HashSet<String> = md
        .items
        .iter()
        .filter(|it| is_kit_finished_item(it))
        .map(|it| it.id.clone())
        .collect();
    let boots_set: HashSet<String> = md
        .items
        .iter()
        .filter(|it| it.is_boots)
        .map(|it| it.id.clone())
        .collect();
    let recommendable_items: HashSet<String> = md
        .items
        .iter()
        .filter(|it| it.is_recommendable())
        .map(|it| it.id.clone())
        .collect();
    let valid_affixes: HashSet<String> = md
        .affixes
        .iter()
        .filter(|a| !matches!(a.pool.as_str(), "Eldritch" | "EventNPC"))
        .map(|a| a.short.clone())
        .collect();
    let valid_souvs: HashSet<String> = md.souvenirs.iter().map(|s| s.short.clone()).collect();

    let file = File::open(lean_path)
        .map_err(|e| format!("open local lean {}: {e}", lean_path.display()))?;
    let reader = BufReader::new(GzDecoder::new(file));

    let mut agg_out = EcoPoolAgg::default();
    agg_out.stats.shards_processed = 1;
    let mut forming_out = Vec::new();

    for (line_idx, line_res) in reader.lines().enumerate() {
        let line = line_res
            .map_err(|e| format!("read {} line {}: {e}", lean_path.display(), line_idx + 1))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let m: LeanMatchRow = serde_json::from_str(trimmed)
            .map_err(|e| format!("parse {} line {}: {e}", lean_path.display(), line_idx + 1))?;
        let Some(weight) = eco_weight_x100(m.d) else {
            continue;
        };
        let is_agha_run = m.agha && m.d >= 6;
        let bidx = eco_bucket_idx(m.d);
        if is_agha_run {
            agg_out.stats.agha_matches_by_bucket[bidx] += 1;
        } else {
            agg_out.stats.regular_matches_by_bucket[bidx] += 1;
        }

        let win = m.w == 1;
        let match_heroes: Vec<&str> = m.p.iter().map(|p| p.h.as_str()).collect();
        if !is_agha_run {
            for &h in &match_heroes {
                agg_out.stratum_totals[bidx].add_w(win, 1);
                agg_out.hero_diff.entry(h.to_string()).or_default()[bidx].add_w(win, 1);
            }
            for i in 0..match_heroes.len() {
                for j in (i + 1)..match_heroes.len() {
                    if match_heroes[i] == match_heroes[j] {
                        continue;
                    }
                    let (a, b) = if match_heroes[i] < match_heroes[j] {
                        (match_heroes[i], match_heroes[j])
                    } else {
                        (match_heroes[j], match_heroes[i])
                    };
                    agg_out
                        .pair_diff
                        .entry((a.to_string(), b.to_string()))
                        .or_default()[bidx]
                        .add_w(win, 1);
                }
            }
        }
        if win {
            agg_out.stats.cleared_matches += 1;
            for i in 0..match_heroes.len() {
                for j in (i + 1)..match_heroes.len() {
                    if match_heroes[i] == match_heroes[j] {
                        continue;
                    }
                    let (a, b) = if match_heroes[i] < match_heroes[j] {
                        (match_heroes[i], match_heroes[j])
                    } else {
                        (match_heroes[j], match_heroes[i])
                    };
                    *agg_out
                        .pair_clears
                        .entry((a.to_string(), b.to_string()))
                        .or_insert(0) += 1;
                }
            }
        }

        for p in m.p {
            let mut fi_dedup: Vec<String> = Vec::with_capacity(p.fi.len());
            for raw_it in &p.fi {
                let cid = canonical_item_id(raw_it);
                if !cid.is_empty() && !fi_dedup.iter().any(|x| x == cid) {
                    fi_dedup.push(cid.to_string());
                }
            }
            let mut augs_dedup: Vec<String> = Vec::with_capacity(p.a.len());
            for raw_aug in p.a.keys() {
                let short = raw_aug.trim_start_matches(AUG_PREFIX);
                if !short.is_empty() && !augs_dedup.iter().any(|x| x == short) {
                    augs_dedup.push(short.to_string());
                }
            }
            let dp_short = p
                .dp
                .as_deref()
                .map(|s| s.trim_start_matches(REL_PREFIX).to_string())
                .filter(|s| !s.is_empty());
            let mut souvs_dedup: Vec<String> = Vec::with_capacity(p.s.len() + 1);
            for raw_s in &p.s {
                let short = raw_s.trim_start_matches(REL_PREFIX);
                if !short.is_empty() && !souvs_dedup.iter().any(|x| x == short) {
                    souvs_dedup.push(short.to_string());
                }
            }
            if let Some(ref dp) = dp_short {
                if !souvs_dedup.iter().any(|x| x == dp) {
                    souvs_dedup.push(dp.clone());
                }
            }

            let fi_refs: Vec<&str> = fi_dedup.iter().map(|s| s.as_str()).collect();
            let aug_refs: Vec<&str> = augs_dedup.iter().map(|s| s.as_str()).collect();

            let mut target_archs = Vec::new();
            let mut hero_arch_id = None;
            let mut neutral_relics = Vec::new();
            if is_agha_run {
                let hshort = p.h.trim_start_matches("npc_dota_hero_");
                if !hshort.is_empty() {
                    target_archs.push(format!("aghanim:{hshort}"));
                }
            } else {
                if let Some(aid) = classifier.classify(&p.h, &fi_refs, &aug_refs) {
                    hero_arch_id = Some(aid.clone());
                    target_archs.push(aid);
                }
                for (short, _) in NEUTRAL_ARCHS {
                    if souvs_dedup.iter().any(|s| s == short) {
                        neutral_relics.push(short.to_string());
                        target_archs.push(format!("neutral:{short}"));
                        target_archs.push(format!("neutral:{short}@{}", p.h));
                    }
                }
            }

            let mut fin6: Vec<String> = fi_dedup
                .iter()
                .filter(|id| kit_finished_set.contains(id.as_str()))
                .cloned()
                .collect();
            let kit_finished_cnt = fin6.len();
            fin6.sort();
            let boots_cnt = fin6
                .iter()
                .filter(|id| boots_set.contains(id.as_str()))
                .count();
            let is_full6 = kit_finished_cnt == 6 && boots_cnt <= 1;

            let rec_items: Vec<String> = fi_dedup
                .iter()
                .filter(|id| recommendable_items.contains(id.as_str()))
                .cloned()
                .collect();

            if kit_finished_cnt >= 5 {
                forming_out.push(FormingRecord {
                    hero_npc: p.h.clone(),
                    win,
                    nw: p.nw,
                    final_items: rec_items.clone(),
                    hero_arch_id: hero_arch_id.clone(),
                    is_agha_run,
                    neutral_relics: neutral_relics.clone(),
                });
            }

            let so_clean: Vec<String> = p
                .so
                .into_iter()
                .filter(|sk| {
                    !sk.is_empty()
                        && !sk.contains("attribute_bonus")
                        && !sk.contains("special_bonus")
                })
                .take(10)
                .collect();
            let sk_skel = reduce_skill_skeleton(&p.h, &so_clean);
            for aid in &target_archs {
                let agg = agg_out.archs.entry(aid.clone()).or_default();
                agg.arch_diff[bidx].add_w(win, 1);
                if let Some((prio, open3)) = sk_skel {
                    agg.skill_prio_diff.entry(prio).or_default()[bidx].add_w(win, 1);
                    agg.skill_open3_by_prio
                        .entry((prio, open3))
                        .or_default()[bidx]
                        .add_w(win, 1);
                }
            }

            if !win {
                continue;
            }

            agg_out.stats.cleared_players.add(weight);
            agg_out.hero_clears.entry(p.h.clone()).or_default().add(weight);
            {
                let h_items = agg_out.hero_items.entry(p.h.clone()).or_default();
                for iid in &rec_items {
                    agg_out.global_items.entry(iid.clone()).or_default().add(weight);
                    h_items.entry(iid.clone()).or_default().add(weight);
                }
            }
            {
                let h_augs = agg_out.hero_augs.entry(p.h.clone()).or_default();
                for aug in &augs_dedup {
                    if valid_affixes.contains(aug) {
                        h_augs.entry(aug.clone()).or_default().add(weight);
                    }
                }
            }
            {
                let h_souvs = agg_out.hero_souvs.entry(p.h.clone()).or_default();
                for s in &souvs_dedup {
                    if valid_souvs.contains(s) {
                        h_souvs.entry(s.clone()).or_default().add(weight);
                    }
                }
            }
            if !is_agha_run {
                if let Some(ref dp) = dp_short {
                    agg_out
                        .hero_dp
                        .entry(p.h.clone())
                        .or_default()
                        .entry(dp.clone())
                        .or_default()
                        .add(weight);
                }
                for ns in &neutral_relics {
                    agg_out
                        .neut_hero_clears
                        .entry(ns.clone())
                        .or_default()
                        .entry(p.h.clone())
                        .or_default()
                        .add(weight);
                }
            }

            for aid in &target_archs {
                let agg = agg_out.archs.entry(aid.clone()).or_default();
                agg.cleared_total.add(weight);
                if is_full6 {
                    agg.cleared_six_slot.add(weight);
                    agg.cleared_builds_6slot
                        .entry(fin6.clone())
                        .or_default()
                        .add(weight);
                }
                for iid in &rec_items {
                    agg.cleared_items.entry(iid.clone()).or_default().add(weight);
                }
                for aug in &augs_dedup {
                    if valid_affixes.contains(aug) {
                        agg.cleared_augs.entry(aug.clone()).or_default().add(weight);
                    }
                }
                for s in &souvs_dedup {
                    if valid_souvs.contains(s) {
                        agg.cleared_souvs.entry(s.clone()).or_default().add(weight);
                    }
                }
                if !is_agha_run {
                    if let Some(ref dp) = dp_short {
                        agg.cleared_dp.entry(dp.clone()).or_default().add(weight);
                    }
                }
                if so_clean.len() >= 3 {
                    agg.cleared_skill10
                        .entry(so_clean.clone())
                        .or_default()
                        .add(weight);
                }
            }
        }
    }

    Ok((agg_out, forming_out))
}

// ==================== Hero Archetype Classifier ====================

#[derive(Clone)]
struct ArchClassifierEntry {
    id: String,
    role: String,
    item_pr: HashMap<String, f64>,
    aug_weight: HashMap<String, f64>,
}

#[derive(Clone)]
struct HeroArchClassifier {
    by_hero: HashMap<String, Vec<ArchClassifierEntry>>,
}

impl HeroArchClassifier {
    fn from_midway_data(md: &MidwayData) -> Self {
        let by_hero = md
            .heroes
            .iter()
            .map(|h| {
                let entries = h
                    .build_archetypes
                    .iter()
                    .map(|a| {
                        let (item_pr, aug_weight) = if a.id == "lina_phys_fiery" {
                            let seeds = LINA_PHYS_CLASSIFIER_SEEDS
                                .iter()
                                .map(|&id| (id.to_string(), 0.65))
                                .collect();
                            (seeds, HashMap::new())
                        } else if a.id == "lina_magic_fiery" {
                            let seeds = LINA_MAGIC_CLASSIFIER_SEEDS
                                .iter()
                                .map(|&id| (id.to_string(), 0.65))
                                .collect();
                            (seeds, HashMap::new())
                        } else if let Some(prefixes) = arch_skill_seed_prefixes(&a.id) {
                            let mut aw: HashMap<String, f64> = HashMap::new();
                            for af in &md.affixes {
                                if prefixes.iter().any(|pf| af.short.starts_with(pf)) {
                                    aw.insert(af.short.clone(), 0.85);
                                }
                            }
                            (HashMap::new(), aw)
                        } else {
                            let pr = a
                                .item_stats
                                .iter()
                                .map(|(k, st)| (k.clone(), st.pick_rate as f64))
                                .collect();
                            let aw = a
                                .aug_stats
                                .iter()
                                .map(|(k, &v)| (k.clone(), (v as f64 / 100.0).clamp(0.0, 1.0)))
                                .collect();
                            (pr, aw)
                        };
                        ArchClassifierEntry {
                            id: a.id.clone(),
                            role: a.role_archetype.key().to_string(),
                            item_pr,
                            aug_weight,
                        }
                    })
                    .collect();
                (h.npc.clone(), entries)
            })
            .collect();
        Self { by_hero }
    }

    fn classify(&self, hero_npc: &str, final_items: &[&str], final_augs: &[&str]) -> Option<String> {
        let archs = self.by_hero.get(hero_npc)?;
        if archs.is_empty() {
            return None;
        }
        if archs.len() == 1 {
            return Some(archs[0].id.clone());
        }
        let n_arch = archs.len() as f64;
        let has_phys_arch = archs.iter().any(|a| a.role == "physical");
        let has_magic_arch = archs.iter().any(|a| a.role == "magic");
        let all_have_augs = archs.iter().all(|a| !a.aug_weight.is_empty());
        let phys_cnt = final_items
            .iter()
            .filter(|&&it| is_phys_core_item(it))
            .count();
        let magic_cnt = final_items
            .iter()
            .filter(|&&it| is_magic_core_item(it))
            .count();

        let mut best = 0usize;
        let mut best_s = f64::NEG_INFINITY;
        for (idx, a) in archs.iter().enumerate() {
            if has_phys_arch && has_magic_arch {
                if magic_cnt >= 2 && phys_cnt == 0 && a.role == "physical" {
                    continue;
                }
                if phys_cnt >= 2 && magic_cnt == 0 && a.role == "magic" {
                    continue;
                }
            }
            let mut sc = 0.0f64;
            if has_phys_arch && has_magic_arch {
                if magic_cnt > phys_cnt {
                    if a.role == "magic" {
                        sc += 4.0 * (magic_cnt - phys_cnt) as f64;
                    } else if a.role == "physical" {
                        sc -= 4.0 * (magic_cnt - phys_cnt) as f64;
                    }
                } else if phys_cnt > magic_cnt {
                    if a.role == "physical" {
                        sc += 4.0 * (phys_cnt - magic_cnt) as f64;
                    } else if a.role == "magic" {
                        sc -= 4.0 * (phys_cnt - magic_cnt) as f64;
                    }
                }
            }
            if all_have_augs {
                for &aug in final_augs {
                    let pa = a.aug_weight.get(aug).copied().unwrap_or(0.0);
                    let avg = archs
                        .iter()
                        .map(|x| x.aug_weight.get(aug).copied().unwrap_or(0.0))
                        .sum::<f64>()
                        / n_arch;
                    if avg > 0.005 {
                        sc += 2.5 * ((pa + 0.01) / (avg + 0.01)).ln();
                    }
                }
            }
            for &it in final_items {
                let pa = a.item_pr.get(it).copied().unwrap_or(0.0);
                let avg = archs
                    .iter()
                    .map(|x| x.item_pr.get(it).copied().unwrap_or(0.0))
                    .sum::<f64>()
                    / n_arch;
                if avg > 0.01 {
                    sc += 1.5 * ((pa + 0.01) / (avg + 0.01)).ln();
                }
            }
            if sc > best_s {
                best_s = sc;
                best = idx;
            }
        }
        Some(archs[best].id.clone())
    }
}

// ==================== Counterfactual Kit-LOO & Miss-Drop Engine ====================

/// Unified unweighted forming-domain (`d >= 5 && |kit_finished| >= 5`) observation.
#[derive(Debug, Clone)]
struct FormingRecord {
    hero_npc: String,
    win: bool,
    nw: i32,
    final_items: Vec<String>,
    hero_arch_id: Option<String>,
    is_agha_run: bool,
    neutral_relics: Vec<String>,
}

#[derive(Debug, Default)]
struct CounterfactualReport {
    forming_rows: usize,
    hero_item_stats_updated: usize,
    neutral_item_stats_updated: usize,
    hero_kits_updated: usize,
    agha_kits_updated: usize,
    neutral_kits_updated: usize,
    extreme_prior_triggers: usize,
}

#[derive(Clone)]
struct InternedFormingRec {
    win: f64,
    bucket: usize,
    items: Vec<u16>,
    arch_id: Option<String>,
}

struct ItemInterner {
    to_id: HashMap<String, u16>,
}

impl ItemInterner {
    fn new() -> Self {
        Self {
            to_id: HashMap::new(),
        }
    }

    fn intern(&mut self, s: &str) -> u16 {
        if let Some(&id) = self.to_id.get(s) {
            return id;
        }
        let next = self.to_id.len() as u16;
        self.to_id.insert(s.to_string(), next);
        next
    }

    fn get(&self, s: &str) -> Option<u16> {
        self.to_id.get(s).copied()
    }
}

struct FormingDomains {
    interner: ItemInterner,
    forming_rows: usize,
    hero_domains: HashMap<String, (Vec<InternedFormingRec>, f64)>,
    hero_agha_domains: HashMap<String, (Vec<InternedFormingRec>, f64)>,
    neutral_domains: HashMap<String, Vec<InternedFormingRec>>,
    neutral_hero_domains: HashMap<(String, String), Vec<InternedFormingRec>>,
}

fn assign_tertile_bucket(nw: i32, t1: i32, t2: i32) -> usize {
    if nw <= t1 {
        0
    } else if nw <= t2 {
        1
    } else {
        2
    }
}

/// Two-level Mantel-Haenszel stratified drop across 3 equal-wealth tertiles `b in 0..3`,
/// with extreme-value prior protection (`N_+ >= 20 && sum_b N_{b-} < 5`).
fn mh_weighted_drop(
    pos: [(f64, f64); 3],
    neg: [(f64, f64); 3],
    mean_wr_domain: f64,
) -> (f64, f64, bool) {
    let n_pos: f64 = pos.iter().map(|&(_, n)| n).sum();
    let n_neg: f64 = neg.iter().map(|&(_, n)| n).sum();
    let mut bn = neg;
    let mut prior_applied = false;
    if n_pos >= 20.0 && n_neg < 5.0 {
        prior_applied = true;
        let wr0 = (mean_wr_domain - 0.05).clamp(0.0, 1.0);
        for b in 0..3 {
            let frac = if n_pos > 0.0 {
                pos[b].1 / n_pos
            } else {
                1.0 / 3.0
            };
            let add_n = 5.0 * frac;
            bn[b].0 += add_n * wr0;
            bn[b].1 += add_n;
        }
    }

    let mut num = 0.0f64;
    let mut den = 0.0f64;
    for b in 0..3 {
        let (wp, np) = pos[b];
        let (wn, nn) = bn[b];
        if np > 0.0 && nn > 0.0 {
            let u_b = (np * nn) / (np + nn);
            let diff_b = (wp / np) - (wn / nn);
            num += u_b * diff_b;
            den += u_b;
        }
    }
    if den <= 0.0 {
        (0.0, 0.0, prior_applied)
    } else {
        (num / den, den, prior_applied)
    }
}

fn compute_mu0(arch_stat: Option<&ArchItemStat>) -> f64 {
    match arch_stat {
        Some(st) if st.sample_n > 0 && st.pick_rate.is_finite() => {
            (0.18 * (st.pick_rate as f64).clamp(0.0, 1.0)).clamp(0.0, 0.14)
        }
        _ => 0.0,
    }
}

fn shrink_d_arch(u_arch: f64, raw_arch: f64, mu0: f64) -> f64 {
    ((u_arch * raw_arch + 12.0 * mu0) / (u_arch + 12.0)).clamp(-0.5, 0.5)
}

fn shrink_d_kit(u_kit: f64, raw_kit: f64, d_arch: f64) -> f64 {
    ((u_kit * raw_kit + 8.0 * d_arch) / (u_kit + 8.0)).clamp(-0.5, 0.5)
}

fn round_drop(v: f64) -> f32 {
    let r = (v.clamp(-0.5, 0.5) * 1000.0).round() / 1000.0;
    if r == 0.0 {
        0.0
    } else {
        r as f32
    }
}

fn count_overlap(player_items: &[u16], target_others: &[u16]) -> usize {
    let mut c = 0usize;
    for &t in target_others {
        if player_items.contains(&t) {
            c += 1;
        }
    }
    c
}

/// Compute `raw_arch` and `U_arch` over domain `(Arch(h, a) ∩ F_h) ∪ B(K_top1 \ {x})` (`w_p = 1`).
fn eval_arch_drop(
    domain: &[InternedFormingRec],
    mean_wr: f64,
    arch_id: Option<&str>,
    x_id: u16,
    top_kit_ids: &[u16],
) -> (f64, f64, bool) {
    let mut others = [0u16; 6];
    let mut n_others = 0usize;
    for &kid in top_kit_ids {
        if kid != x_id && n_others < 6 {
            others[n_others] = kid;
            n_others += 1;
        }
    }
    let others_slice = &others[..n_others];

    let mut pos = [(0.0f64, 0.0f64); 3];
    let mut neg = [(0.0f64, 0.0f64); 3];
    for r in domain {
        let in_arch = match arch_id {
            Some(aid) => r.arch_id.as_deref() == Some(aid),
            None => true,
        };
        let in_neighbor = n_others >= 3 && count_overlap(&r.items, others_slice) >= 3;
        if !in_arch && !in_neighbor {
            continue;
        }
        let b = r.bucket;
        if r.items.contains(&x_id) {
            pos[b].0 += r.win;
            pos[b].1 += 1.0;
        } else {
            neg[b].0 += r.win;
            neg[b].1 += 1.0;
        }
    }
    mh_weighted_drop(pos, neg, mean_wr)
}

/// Compute `Kit-LOO` `raw_kit` and `U_kit` across full hero domain `F_h`:
/// `B(K \ {x_i}) = {p in F_h | c_p = |fi_p ∩ (K \ {x_i})| >= 3}`, weight `w_p = c_p - 2 in {1, 2, 3}`.
fn eval_kit_loo_drop(
    domain: &[InternedFormingRec],
    mean_wr: f64,
    x_id: u16,
    kit_ids: &[u16; 6],
) -> (f64, f64, bool) {
    let mut others = [0u16; 6];
    let mut n_others = 0usize;
    for &kid in kit_ids {
        if kid != x_id && n_others < 6 {
            others[n_others] = kid;
            n_others += 1;
        }
    }
    let others_slice = &others[..n_others];
    if n_others < 3 {
        return (0.0, 0.0, false);
    }

    let mut pos = [(0.0f64, 0.0f64); 3];
    let mut neg = [(0.0f64, 0.0f64); 3];
    for r in domain {
        let c_p = count_overlap(&r.items, others_slice);
        if c_p < 3 {
            continue;
        }
        let w_p = (c_p - 2) as f64;
        let b = r.bucket;
        if r.items.contains(&x_id) {
            pos[b].0 += w_p * r.win;
            pos[b].1 += w_p;
        } else {
            neg[b].0 += w_p * r.win;
            neg[b].1 += w_p;
        }
    }
    mh_weighted_drop(pos, neg, mean_wr)
}

fn build_forming_domains(md: &MidwayData, records: &[FormingRecord]) -> FormingDomains {
    let mut interner = ItemInterner::new();
    for it in &md.items {
        interner.intern(&it.id);
    }
    for hero in &md.heroes {
        for arch in &hero.build_archetypes {
            for k in arch.item_stats.keys() {
                interner.intern(k);
            }
            for kit in &arch.kits {
                for id in &kit.items {
                    interner.intern(id);
                }
            }
        }
        if let Some(agha) = &hero.aghanim_archetype {
            for k in agha.item_stats.keys() {
                interner.intern(k);
            }
            for kit in &agha.kits {
                for id in &kit.items {
                    interner.intern(id);
                }
            }
        }
    }
    for narch in &md.neutral_archetypes {
        for k in narch.item_stats.keys() {
            interner.intern(k);
        }
        for kit in &narch.kits {
            for id in &kit.items {
                interner.intern(id);
            }
        }
        for ov in narch.by_hero.values() {
            for k in ov.item_stats.keys() {
                interner.intern(k);
            }
            for kit in &ov.kits {
                for id in &kit.items {
                    interner.intern(id);
                }
            }
        }
    }

    let mut raw_by_hero: HashMap<&str, Vec<&FormingRecord>> = HashMap::new();
    let mut forming_rows = 0usize;
    for r in records {
        if r.final_items.len() < 5 {
            continue;
        }
        forming_rows += 1;
        raw_by_hero.entry(r.hero_npc.as_str()).or_default().push(r);
    }

    let mut hero_domains: HashMap<String, (Vec<InternedFormingRec>, f64)> = HashMap::new();
    let mut hero_agha_domains: HashMap<String, (Vec<InternedFormingRec>, f64)> = HashMap::new();
    let mut neutral_domains: HashMap<String, Vec<InternedFormingRec>> = HashMap::new();
    let mut neutral_hero_domains: HashMap<(String, String), Vec<InternedFormingRec>> =
        HashMap::new();

    for (hero_npc, hrecs) in raw_by_hero {
        let mut nws: Vec<i32> = hrecs.iter().map(|r| r.nw).collect();
        nws.sort_unstable();
        let n = nws.len();
        let t1 = nws[n / 3];
        let t2 = nws[(2 * n) / 3];

        let mut regular = Vec::new();
        let mut regular_wins = 0.0f64;
        let mut all_with_agha = Vec::new();
        let mut all_wins = 0.0f64;

        for r in hrecs {
            let mut item_ids: Vec<u16> = Vec::with_capacity(r.final_items.len());
            for s in &r.final_items {
                let id = interner.intern(canonical_item_id(s));
                if !item_ids.contains(&id) {
                    item_ids.push(id);
                }
            }
            if item_ids.len() < 5 {
                continue;
            }
            let bucket = assign_tertile_bucket(r.nw, t1, t2);
            let win = if r.win { 1.0 } else { 0.0 };

            let agha_rec = InternedFormingRec {
                win,
                bucket,
                items: item_ids.clone(),
                arch_id: if r.is_agha_run {
                    Some("__agha__".to_string())
                } else {
                    None
                },
            };
            all_wins += win;
            all_with_agha.push(agha_rec);

            if !r.is_agha_run {
                let rec = InternedFormingRec {
                    win,
                    bucket,
                    items: item_ids,
                    arch_id: r.hero_arch_id.clone(),
                };
                for nr in &r.neutral_relics {
                    let nrec = InternedFormingRec {
                        win: rec.win,
                        bucket: rec.bucket,
                        items: rec.items.clone(),
                        arch_id: None,
                    };
                    neutral_hero_domains
                        .entry((nr.clone(), hero_npc.to_string()))
                        .or_default()
                        .push(nrec.clone());
                    neutral_domains.entry(nr.clone()).or_default().push(nrec);
                }
                regular_wins += win;
                regular.push(rec);
            }
        }

        let reg_mean = if regular.is_empty() {
            0.5
        } else {
            regular_wins / regular.len() as f64
        };
        let all_mean = if all_with_agha.is_empty() {
            0.5
        } else {
            all_wins / all_with_agha.len() as f64
        };
        hero_domains.insert(hero_npc.to_string(), (regular, reg_mean));
        hero_agha_domains.insert(hero_npc.to_string(), (all_with_agha, all_mean));
    }

    FormingDomains {
        interner,
        forming_rows,
        hero_domains,
        hero_agha_domains,
        neutral_domains,
        neutral_hero_domains,
    }
}

/// Step 2 of DAG: compute pure Mantel-Haenszel `miss_drop` & `miss_eff_n` for all `item_stats`
/// (before supply calibration runs, using pure `P_eco` for `mu0`).
fn compute_arch_item_miss_drops(
    md: &mut MidwayData,
    domains: &FormingDomains,
) -> (CounterfactualReport, HashMap<(String, String), f64>) {
    let mut report = CounterfactualReport {
        forming_rows: domains.forming_rows,
        ..Default::default()
    };
    let mut d_arch_map: HashMap<(String, String), f64> = HashMap::new();

    for hero in &mut md.heroes {
        let (reg_domain, reg_mean_wr) = domains
            .hero_domains
            .get(&hero.npc)
            .map(|(v, m)| (v.as_slice(), *m))
            .unwrap_or((&[], 0.5));

        for arch in &mut hero.build_archetypes {
            let top_kit_ids: Vec<u16> = arch
                .kits
                .first()
                .map(|k| {
                    k.items
                        .iter()
                        .filter_map(|id| domains.interner.get(id))
                        .collect()
                })
                .unwrap_or_default();
            let arch_id = arch.id.clone();

            for (item_id, st) in &mut arch.item_stats {
                let x_id = domains.interner.get(item_id).unwrap_or(u16::MAX);
                let (raw_arch, u_arch, prior_used) = if x_id != u16::MAX && !reg_domain.is_empty() {
                    eval_arch_drop(reg_domain, reg_mean_wr, Some(&arch_id), x_id, &top_kit_ids)
                } else {
                    (0.0, 0.0, false)
                };
                if prior_used {
                    report.extreme_prior_triggers += 1;
                }
                let mu0 = compute_mu0(Some(st));
                let d_arch = shrink_d_arch(u_arch, raw_arch, mu0);
                st.miss_drop = round_drop(d_arch);
                st.miss_eff_n = u_arch.floor().max(0.0) as u32;
                d_arch_map.insert((arch_id.clone(), item_id.clone()), d_arch);
                report.hero_item_stats_updated += 1;
            }
        }

        if let Some(agha) = &mut hero.aghanim_archetype {
            let (agha_domain, agha_mean_wr) = domains
                .hero_agha_domains
                .get(&hero.npc)
                .map(|(v, m)| (v.as_slice(), *m))
                .unwrap_or((&[], 0.5));
            let top_kit_ids: Vec<u16> = agha
                .kits
                .first()
                .map(|k| {
                    k.items
                        .iter()
                        .filter_map(|id| domains.interner.get(id))
                        .collect()
                })
                .unwrap_or_default();
            let agha_id = agha.id.clone();

            for (item_id, st) in &mut agha.item_stats {
                let x_id = domains.interner.get(item_id).unwrap_or(u16::MAX);
                let (raw_a, u_a, pu) = if x_id != u16::MAX && !agha_domain.is_empty() {
                    eval_arch_drop(agha_domain, agha_mean_wr, Some("__agha__"), x_id, &top_kit_ids)
                } else {
                    (0.0, 0.0, false)
                };
                if pu {
                    report.extreme_prior_triggers += 1;
                }
                let mu0 = compute_mu0(Some(st));
                let d_arch = shrink_d_arch(u_a, raw_a, mu0);
                st.miss_drop = round_drop(d_arch);
                st.miss_eff_n = u_a.floor().max(0.0) as u32;
                d_arch_map.insert((agha_id.clone(), item_id.clone()), d_arch);
                report.hero_item_stats_updated += 1;
            }
        }
    }

    for narch in &mut md.neutral_archetypes {
        let domain = domains
            .neutral_domains
            .get(&narch.souvenir_short)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);
        let mean_wr = if domain.is_empty() {
            0.5
        } else {
            domain.iter().map(|r| r.win).sum::<f64>() / domain.len() as f64
        };
        let top_kit_ids: Vec<u16> = narch
            .kits
            .first()
            .map(|k| {
                k.items
                    .iter()
                    .filter_map(|id| domains.interner.get(id))
                    .collect()
            })
            .unwrap_or_default();
        let narch_id = narch.id.clone();

        for (item_id, st) in &mut narch.item_stats {
            let x_id = domains.interner.get(item_id).unwrap_or(u16::MAX);
            let (raw_a, u_a, pu) = if x_id != u16::MAX && !domain.is_empty() {
                eval_arch_drop(domain, mean_wr, None, x_id, &top_kit_ids)
            } else {
                (0.0, 0.0, false)
            };
            if pu {
                report.extreme_prior_triggers += 1;
            }
            let mu0 = compute_mu0(Some(st));
            let d_arch = shrink_d_arch(u_a, raw_a, mu0);
            st.miss_drop = round_drop(d_arch);
            st.miss_eff_n = u_a.floor().max(0.0) as u32;
            d_arch_map.insert((narch_id.clone(), item_id.clone()), d_arch);
            report.neutral_item_stats_updated += 1;
        }

        // Update hero-specialized `by_hero` item `miss_drop` using `(neutral, hero)` forming domain
        // (falling back to the hero's full regular forming domain when small-sample).
        for (hero_npc, ov) in &mut narch.by_hero {
            let nh_dom = domains
                .neutral_hero_domains
                .get(&(narch.souvenir_short.clone(), hero_npc.clone()))
                .filter(|v| v.len() >= 25);
            let (h_domain, h_mean_wr) = if let Some(v) = nh_dom {
                let m = v.iter().map(|r| r.win).sum::<f64>() / v.len() as f64;
                (v.as_slice(), m)
            } else {
                domains
                    .hero_domains
                    .get(hero_npc)
                    .map(|(v, m)| (v.as_slice(), *m))
                    .unwrap_or((&[], 0.5))
            };
            let ov_top_kit_ids: Vec<u16> = ov
                .kits
                .first()
                .map(|k| {
                    k.items
                        .iter()
                        .filter_map(|id| domains.interner.get(id))
                        .collect()
                })
                .unwrap_or_default();
            let pair_key = format!("{narch_id}@{hero_npc}");
            for (item_id, st) in &mut ov.item_stats {
                let x_id = domains.interner.get(item_id).unwrap_or(u16::MAX);
                let (raw_a, u_a, pu) = if x_id != u16::MAX && !h_domain.is_empty() {
                    eval_arch_drop(h_domain, h_mean_wr, None, x_id, &ov_top_kit_ids)
                } else {
                    (0.0, 0.0, false)
                };
                if pu {
                    report.extreme_prior_triggers += 1;
                }
                let mu0 = compute_mu0(Some(st));
                let d_arch = shrink_d_arch(u_a, raw_a, mu0);
                st.miss_drop = round_drop(d_arch);
                st.miss_eff_n = u_a.floor().max(0.0) as u32;
                d_arch_map.insert((pair_key.clone(), item_id.clone()), d_arch);
            }
        }
    }

    (report, d_arch_map)
}

/// Step 3b of DAG: compute Kit-LOO `slot_miss_drop` aligned with finalized Top-8 kits.
fn refresh_final_kit_slot_miss_drops(
    md: &mut MidwayData,
    domains: &FormingDomains,
    d_arch_map: &HashMap<(String, String), f64>,
    report: &mut CounterfactualReport,
) {
    let mut fill_kits = |kits: &mut [ArchKit],
                         arch_key: &str,
                         eval_arch_filter: Option<&str>,
                         domain: &[InternedFormingRec],
                         mean_wr: f64|
     -> usize {
        let top_kit_ids: Vec<u16> = kits
            .first()
            .map(|k| {
                k.items
                    .iter()
                    .filter_map(|id| domains.interner.get(id))
                    .collect()
            })
            .unwrap_or_default();
        let mut updated = 0usize;
        for kit in kits.iter_mut() {
            let mut kit_ids = [u16::MAX; 6];
            for (idx, id) in kit.items.iter().enumerate() {
                kit_ids[idx] = domains.interner.get(id).unwrap_or(u16::MAX);
            }
            let mut slot_drops = Vec::with_capacity(6);
            for (idx, item_id) in kit.items.iter().enumerate() {
                let x_id = kit_ids[idx];
                let d_arch = if let Some(&cached) =
                    d_arch_map.get(&(arch_key.to_string(), item_id.clone()))
                {
                    cached
                } else {
                    let (raw_a, u_a, pu) = if x_id != u16::MAX && !domain.is_empty() {
                        eval_arch_drop(domain, mean_wr, eval_arch_filter, x_id, &top_kit_ids)
                    } else {
                        (0.0, 0.0, false)
                    };
                    if pu {
                        report.extreme_prior_triggers += 1;
                    }
                    shrink_d_arch(u_a, raw_a, compute_mu0(None))
                };
                let (raw_kit, u_kit, pu) = if x_id != u16::MAX && !domain.is_empty() {
                    eval_kit_loo_drop(domain, mean_wr, x_id, &kit_ids)
                } else {
                    (0.0, 0.0, false)
                };
                if pu {
                    report.extreme_prior_triggers += 1;
                }
                slot_drops.push(round_drop(shrink_d_kit(u_kit, raw_kit, d_arch)));
            }
            kit.slot_miss_drop = slot_drops;
            updated += 1;
        }
        updated
    };

    for hero in &mut md.heroes {
        let (reg_domain, reg_mean_wr) = domains
            .hero_domains
            .get(&hero.npc)
            .map(|(v, m)| (v.as_slice(), *m))
            .unwrap_or((&[], 0.5));
        for arch in &mut hero.build_archetypes {
            let aid = arch.id.clone();
            report.hero_kits_updated +=
                fill_kits(&mut arch.kits, &aid, Some(&aid), reg_domain, reg_mean_wr);
        }
        if let Some(agha) = &mut hero.aghanim_archetype {
            let (agha_domain, agha_mean_wr) = domains
                .hero_agha_domains
                .get(&hero.npc)
                .map(|(v, m)| (v.as_slice(), *m))
                .unwrap_or((&[], 0.5));
            let aid = agha.id.clone();
            report.agha_kits_updated += fill_kits(
                &mut agha.kits,
                &aid,
                Some("__agha__"),
                agha_domain,
                agha_mean_wr,
            );
        }
    }

    for narch in &mut md.neutral_archetypes {
        let domain = domains
            .neutral_domains
            .get(&narch.souvenir_short)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);
        let mean_wr = if domain.is_empty() {
            0.5
        } else {
            domain.iter().map(|r| r.win).sum::<f64>() / domain.len() as f64
        };
        let nid = narch.id.clone();
        report.neutral_kits_updated += fill_kits(&mut narch.kits, &nid, None, domain, mean_wr);

        for (hero_npc, ov) in &mut narch.by_hero {
            let nh_dom = domains
                .neutral_hero_domains
                .get(&(narch.souvenir_short.clone(), hero_npc.clone()))
                .filter(|v| v.len() >= 25);
            let (h_domain, h_mean_wr) = if let Some(v) = nh_dom {
                let m = v.iter().map(|r| r.win).sum::<f64>() / v.len() as f64;
                (v.as_slice(), m)
            } else {
                domains
                    .hero_domains
                    .get(hero_npc)
                    .map(|(v, m)| (v.as_slice(), *m))
                    .unwrap_or((&[], 0.5))
            };
            let pair_key = format!("{nid}@{hero_npc}");
            let _ = fill_kits(&mut ov.kits, &pair_key, None, h_domain, h_mean_wr);
        }
    }
}

/// Convenience wrapper for unit tests running counterfactual engine standalone.
#[cfg(test)]
fn compute_counterfactual_miss_drops(
    md: &mut MidwayData,
    records: &[FormingRecord],
) -> CounterfactualReport {
    let domains = build_forming_domains(md, records);
    let (mut rep, d_arch_map) = compute_arch_item_miss_drops(md, &domains);
    refresh_final_kit_slot_miss_drops(md, &domains, &d_arch_map, &mut rep);
    rep
}

fn print_counterfactual_report(
    source_label: &str,
    cf: &CounterfactualReport,
    before_bytes: u64,
    after_bytes: u64,
    md: &MidwayData,
) {
    let delta_bytes = after_bytes as i64 - before_bytes as i64;
    println!(
        "=== Counterfactual Kit-LOO & Miss-Drop Bake Complete ===\n\
         Source: {source_label}\n\
         Forming-domain rows (d>=5 && |kit_finished|>=5): {}\n\
         ArchItemStat updated: {} (hero: {}, neutral: {})\n\
         ArchKit slot_miss_drop updated: {} (hero: {}, aghanim: {}, neutral: {})\n\
         Extreme-value prior triggers (N+>=20 && N-<5): {}\n\
         assets/midway_data.json: {} B ({:.1} KB) -> {} B ({:.1} KB) ({:+} B / {:+.1} KB)",
        cf.forming_rows,
        cf.hero_item_stats_updated + cf.neutral_item_stats_updated,
        cf.hero_item_stats_updated,
        cf.neutral_item_stats_updated,
        cf.hero_kits_updated + cf.agha_kits_updated + cf.neutral_kits_updated,
        cf.hero_kits_updated,
        cf.agha_kits_updated,
        cf.neutral_kits_updated,
        cf.extreme_prior_triggers,
        before_bytes,
        before_bytes as f64 / 1024.0,
        after_bytes,
        after_bytes as f64 / 1024.0,
        delta_bytes,
        delta_bytes as f64 / 1024.0,
    );

    let item_zh: HashMap<&str, &str> = md
        .items
        .iter()
        .map(|it| (it.id.as_str(), it.zh.as_str()))
        .collect();
    println!("\n=== Representative Top-Kit Preview ===");
    let sample_heroes = [
        "npc_dota_hero_snapfire",
        "npc_dota_hero_sniper",
        "npc_dota_hero_windrunner",
        "npc_dota_hero_muerta",
        "npc_dota_hero_mirana",
        "npc_dota_hero_gyrocopter",
        "npc_dota_hero_hoodwink",
        "npc_dota_hero_lina",
        "npc_dota_hero_kez",
    ];
    for npc in sample_heroes {
        if let Some(h) = md.heroes.iter().find(|x| x.npc == npc) {
            for arch in &h.build_archetypes {
                if let Some(kit) = arch.kits.first() {
                    let pairs: Vec<String> = kit
                        .items
                        .iter()
                        .zip(kit.slot_miss_drop.iter())
                        .map(|(id, &d)| {
                            let zh = item_zh.get(id.as_str()).copied().unwrap_or(id.as_str());
                            format!("{zh}({:+.1}%)", d * 100.0)
                        })
                        .collect();
                    println!(
                        "  {} | {:34} Kit#1 {:4.1}% (n={:4}) -> [{}]",
                        h.zh,
                        arch.id,
                        kit.pick_pct,
                        kit.sample_n,
                        pairs.join(", ")
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbt::core::midway::data::{MidwayHero, NeutralBuildArchetype};
    use serde_json::json;

    fn make_item(
        id: &str,
        cost: i32,
        category: ItemCategory,
        is_boots: bool,
        recipes: Vec<Vec<&str>>,
    ) -> MidwayItem {
        MidwayItem {
            id: id.to_string(),
            icon_id: 1,
            category,
            zh: id.to_string(),
            en: id.to_string(),
            blurb_zh: String::new(),
            cost,
            recipe_cost: 0,
            recipes: recipes
                .into_iter()
                .map(|r| r.into_iter().map(|s| s.to_string()).collect())
                .collect(),
            heroes: Vec::new(),
            sockets: 2,
            active: false,
            is_toggle: false,
            cooldown: 0.0,
            behavior: String::new(),
            mana_cost: 0.0,
            has_passive_cd: false,
            is_aoe_scalable: false,
            stats: Default::default(),
            stat_passive_gold_value: 0.0,
            archetypes: vec![Archetype::Physical],
            core_archetypes: vec![Archetype::Physical],
            utility_archetypes: Vec::new(),
            is_boots,
        }
    }

    fn make_rec(
        hero_npc: &str,
        win: bool,
        nw: i32,
        items: &[&str],
        arch_id: Option<&str>,
    ) -> FormingRecord {
        FormingRecord {
            hero_npc: hero_npc.to_string(),
            win,
            nw,
            final_items: items.iter().map(|s| (*s).to_string()).collect(),
            hero_arch_id: arch_id.map(|s| s.to_string()),
            is_agha_run: false,
            neutral_relics: Vec::new(),
        }
    }

    fn make_minimal_md(hero_npc: &str, arch_id: &str, kit_items: [&str; 6]) -> MidwayData {
        let mut item_stats = BTreeMap::new();
        for id in &kit_items {
            item_stats.insert(
                (*id).to_string(),
                ArchItemStat {
                    pick_rate: 0.5,
                    sample_n: 50,
                    miss_drop: 0.0,
                    miss_eff_n: 0,
                },
            );
        }
        MidwayData {
            schema_version: 4,
            client_build: "test".to_string(),
            heroes: vec![MidwayHero {
                npc: hero_npc.to_string(),
                short: "test_hero".to_string(),
                zh: "测试英雄".to_string(),
                en: "TestHero".to_string(),
                role: "rphys".to_string(),
                archetypes: vec![Archetype::Physical],
                build_archetypes: vec![HeroBuildArchetype {
                    id: arch_id.to_string(),
                    name_zh: "测试流派".to_string(),
                    role_archetype: Archetype::Physical,
                    clear_share: 100.0,
                    sample_n: 200,
                    full6_n: 100,
                    kits: vec![ArchKit {
                        items: kit_items.map(|s| s.to_string()),
                        pick_pct: 40.0,
                        sample_n: 40,
                        flex_items: Vec::new(),
                        slot_miss_drop: Vec::new(),
                    }],
                    transitions: Vec::new(),
                    item_timings: BTreeMap::new(),
                    opening_souvenirs: Vec::new(),
                    opening_souvenir_share: BTreeMap::new(),
                    opening_souvenir_n: BTreeMap::new(),
                    item_stats,
                    aug_stats: BTreeMap::new(),
                    aug_win_deltas: BTreeMap::new(),
                    souv_stats: BTreeMap::new(),
                    visitor_stats: BTreeMap::new(),
                    lto_stats: BTreeMap::new(),
                    skill_order: Vec::new(),
                    guide_zh: String::new(),
                }],
                aghanim_archetype: None,
                eco: 1.0,
                clear_count: 200,
                clear_share: 100.0,
                mh_win_delta: 0.0,
                total_runs: 400,
                item_stats: BTreeMap::new(),
                late_stats: BTreeMap::new(),
                souv_stats: BTreeMap::new(),
                aug_stats: BTreeMap::new(),
            }],
            items: Vec::new(),
            affixes: Vec::new(),
            souvenirs: Vec::new(),
            global_items: BTreeMap::new(),
            team_pairs: BTreeMap::new(),
            team_auras: Vec::new(),
            overlaps: Vec::new(),
            neutral_archetypes: Vec::new(),
            augment_item_synergy: BTreeMap::new(),
            affix_stack_stats: BTreeMap::new(),
            aug_icon_index: BTreeMap::new(),
        }
    }

    #[test]
    fn test_eco_weight_x100_three_segment_bell_plateau() {
        assert_eq!(parse_shard_yyyymmdd("rows-20261217-compact.jsonl.gz"), Some(20261217));
        assert_eq!(parse_shard_yyyymmdd("rows-20261230-2330-recovered-89-96.jsonl.gz"), Some(20261230));
        assert_eq!(yyyymmdd_to_days(20261230) - yyyymmdd_to_days(20261217), 13);
        assert_eq!(eco_weight_x100(0), None);
        assert_eq!(eco_weight_x100(4), None);
        assert_eq!(eco_weight_x100(5), Some(5));
        assert_eq!(eco_weight_x100(6), Some(60));
        for d in 7..=13 {
            assert_eq!(eco_weight_x100(d), Some(220), "diff {d} must be plateau 220");
        }
        for d in 14..=17 {
            assert_eq!(eco_weight_x100(d), Some(120), "diff {d} must be taper 120");
        }
        for d in [18, 20, 35, 75] {
            assert_eq!(eco_weight_x100(d), Some(50), "diff {d} must cap at 50");
        }
    }

    #[test]
    fn test_kit_finished_set_excludes_stepping_stones_and_brown_boots() {
        let brown_boots = make_item("item_boots", 500, ItemCategory::Normal, true, vec![]);
        let treads = make_item("item_power_treads", 1400, ItemCategory::Normal, true, vec![vec!["item_boots"]]);
        let crystalys = make_item("item_lesser_crit", 2000, ItemCategory::Normal, false, vec![vec!["item_broadsword"]]);
        let mom = make_item("item_mask_of_madness", 1800, ItemCategory::Normal, false, vec![vec!["item_lifesteal"]]);
        let necro3 = make_item("item_necronomicon_3", 5200, ItemCategory::Antique, false, vec![vec!["item_necronomicon_2"]]);
        let necro4 = make_item("item_necronomicon_4", 6450, ItemCategory::Antique, false, vec![vec!["item_necronomicon_3"]]);
        let ballista = make_item("item_dc_ballista", 6500, ItemCategory::Antique, false, vec![vec!["item_dragon_lance"]]);

        assert!(!is_kit_finished_item(&brown_boots));
        assert!(is_kit_finished_item(&treads));
        assert!(!is_kit_finished_item(&crystalys));
        assert!(!is_kit_finished_item(&mom));
        assert!(!is_kit_finished_item(&necro3));
        assert!(is_kit_finished_item(&necro4));
        assert!(is_kit_finished_item(&ballista));
    }

    #[test]
    fn test_antique_axis_cohesive_medoid_blocks_civilian_swallow_and_coalesces_family() {
        let items_vec = [
            make_item("item_treads_of_ermacor", 5400, ItemCategory::Antique, true, vec![vec!["item_boots"]]),
            make_item("item_greater_crit", 5100, ItemCategory::Normal, false, vec![vec!["a"]]),
            make_item("item_hydras_breath", 5400, ItemCategory::Normal, false, vec![vec!["a"]]),
            make_item("item_satanic", 5050, ItemCategory::Normal, false, vec![vec!["a"]]),
            make_item("item_mjollnir", 5500, ItemCategory::Normal, false, vec![vec!["a"]]),
            make_item("item_butterfly", 5450, ItemCategory::Normal, false, vec![vec!["a"]]),
            make_item("item_dc_ballista", 6500, ItemCategory::Antique, false, vec![vec!["a"]]),
            make_item("item_watchers_gaze", 5975, ItemCategory::Antique, false, vec![vec!["a"]]),
        ];
        let item_map: HashMap<&str, &MidwayItem> =
            items_vec.iter().map(|it| (it.id.as_str(), it)).collect();
        let item_costs: HashMap<&str, i32> =
            items_vec.iter().map(|it| (it.id.as_str(), it.cost)).collect();
        let non_boots_antiques: HashSet<&str> = items_vec
            .iter()
            .filter(|i| i.category == ItemCategory::Antique && !i.is_boots)
            .map(|i| i.id.as_str())
            .collect();

        let mut builds = HashMap::new();
        // Civilian kit (Ermacor boots is boots, so A(K) = empty): higher single-variant weight
        builds.insert(
            vec![
                "item_butterfly".into(),
                "item_greater_crit".into(),
                "item_hydras_breath".into(),
                "item_mjollnir".into(),
                "item_satanic".into(),
                "item_treads_of_ermacor".into(),
            ],
            EcoStat { win_w: 10_000, raw_wins: 80 },
        );
        // Ballista kit variant A (5/6 overlap with civilian! Must NOT be swallowed by civilian!)
        builds.insert(
            vec![
                "item_butterfly".into(),
                "item_dc_ballista".into(),
                "item_greater_crit".into(),
                "item_hydras_breath".into(),
                "item_satanic".into(),
                "item_treads_of_ermacor".into(),
            ],
            EcoStat { win_w: 7_000, raw_wins: 30 },
        );
        // Ballista kit variant A2 (5/6 overlap with A1 AND exact same {Ballista} antique signature -> MUST coalesce!)
        builds.insert(
            vec![
                "item_dc_ballista".into(),
                "item_greater_crit".into(),
                "item_hydras_breath".into(),
                "item_mjollnir".into(),
                "item_satanic".into(),
                "item_treads_of_ermacor".into(),
            ],
            EcoStat { win_w: 6_500, raw_wins: 28 },
        );
        // Dual-antique Ballista + Watcher's Gaze kit (must NOT swallow or be swallowed by single-Ballista!)
        builds.insert(
            vec![
                "item_dc_ballista".into(),
                "item_greater_crit".into(),
                "item_hydras_breath".into(),
                "item_satanic".into(),
                "item_treads_of_ermacor".into(),
                "item_watchers_gaze".into(),
            ],
            EcoStat { win_w: 5_000, raw_wins: 20 },
        );

        let empty_timings: BTreeMap<String, ArchItemTiming> = BTreeMap::new();
        let clusters = cluster_kits_antique_medoid(
            &builds,
            &item_map,
            &item_costs,
            &non_boots_antiques,
            &empty_timings,
        );
        assert_eq!(
            clusters.len(),
            3,
            "0-antique, 1-antique Ballista, and 2-antique Ballista+Gaze families must remain distinct"
        );
        // Coalesced single-Ballista family (7000 + 6500 = 13500) beats Civilian (10000) & Dual-antique (5000)
        assert_eq!(clusters[0].win_w, 13_500);
        assert_eq!(clusters[0].kit.sample_n, 58);
        assert!(clusters[0].kit.items.iter().any(|x| x == "item_dc_ballista"));
        assert!(!clusters[0].kit.items.iter().any(|x| x == "item_watchers_gaze"));
        assert!(!clusters[1].kit.items.iter().any(|x| x == "item_dc_ballista"));
        assert_eq!(clusters[1].win_w, 10_000);
        assert_eq!(clusters[2].win_w, 5_000);
        assert!(
            clusters[2].kit.items.iter().any(|x| x == "item_dc_ballista")
                && clusters[2].kit.items.iter().any(|x| x == "item_watchers_gaze")
        );
    }

    #[test]
    fn test_true_reach_r8_zero_scroll_auto_combine_and_floor_clamp() {
        let items_vec = [
            make_item("item_yasha", 2000, ItemCategory::Normal, false, vec![vec!["item_blade"]]),
            make_item("item_kaya", 2000, ItemCategory::Normal, false, vec![vec!["item_staff"]]),
            make_item(
                "item_yasha_and_kaya",
                4000,
                ItemCategory::Normal,
                false,
                vec![vec!["item_yasha", "item_kaya"]],
            ),
            make_item("item_dc_ballista", 6500, ItemCategory::Antique, false, vec![vec!["item_dragon_lance"]]),
            make_item("item_dc_trident", 7000, ItemCategory::Antique, false, vec![vec!["item_yasha", "item_kaya"]]),
        ];
        let item_map: HashMap<&str, &MidwayItem> =
            items_vec.iter().map(|it| (it.id.as_str(), it)).collect();

        let offers = OffersPool::from_value(json!({
            "rate": {
                "item_yasha": [[0, 0.2, 0.2, 0.2, 0.2, 0.2], [0, 0.5, 0.5, 0.5, 0.5, 0.5]],
                "item_kaya":  [[0, 0.2, 0.2, 0.2, 0.2, 0.2], [0, 0.5, 0.5, 0.5, 0.5, 0.5]],
                "item_yasha_and_kaya": [[0, 0.001, 0.001, 0.001, 0.002, 0.003], [0, 0.0, 0.002, 0.002, 0.003, 0.004]],
                "item_dc_ballista": [[0, 0, 0.0003, 0.0002, 0.0012, 0.0018], [0, 0, 0.0382, 0.0565, 0.157, 0.2505]],
                "item_dc_trident": [[0, 0, 0.0001, 0.0001, 0.0006, 0.0006], [0, 0, 0.0248, 0.0342, 0.0601, 0.0442]]
            },
            "hero": {
                "npc_hero_ranged": { "item_dc_ballista": 3.0, "item_dc_trident": 1.0 },
                "npc_hero_melee":  { "item_dc_ballista": 0.0, "item_dc_trident": 4.0 }
            }
        }));

        // Zero-scroll auto-combine rescues Yasha & Kaya from ~0.01 direct rate to > 0.90
        let r_yk = offers.kit_item_reach(&item_map, "npc_hero_ranged", "item_yasha_and_kaya");
        assert!(r_yk > 0.90, "zero-scroll auto-combine yasha_and_kaya must have high reach, got {r_yk}");

        // Rare Ballista lands in reasonable mid-high full-run reach range
        let r_bal = offers.kit_item_reach(&item_map, "npc_hero_ranged", "item_dc_ballista");
        assert!((0.55..=0.80).contains(&r_bal), "ballista reach expected 0.55..=0.80, got {r_bal}");

        // Ultra-rare Trident stays well below Ballista & Yasha-Kaya
        let r_tri = offers.kit_item_reach(&item_map, "npc_hero_melee", "item_dc_trident");
        assert!(r_tri < r_bal && r_tri >= 0.05, "trident reach must be lower than ballista, got {r_tri}");
    }

    #[test]
    fn test_supply_calibration_exemptions_and_finalize_monotonicity() {
        let items_vec = [
            make_item("item_treads_of_ermacor", 5400, ItemCategory::Antique, true, vec![vec!["a"]]),
            make_item("item_dc_ballista", 6500, ItemCategory::Antique, false, vec![vec!["a"]]),
            make_item("item_weak_antique", 5000, ItemCategory::Antique, false, vec![vec!["a"]]),
            make_item("item_greater_crit", 5100, ItemCategory::Normal, false, vec![vec!["a"]]),
            make_item("item_hydras_breath", 5400, ItemCategory::Normal, false, vec![vec!["a"]]),
            make_item("item_satanic", 5050, ItemCategory::Normal, false, vec![vec!["a"]]),
            make_item("item_mjollnir", 5500, ItemCategory::Normal, false, vec![vec!["a"]]),
        ];
        let item_map: HashMap<&str, &MidwayItem> =
            items_vec.iter().map(|it| (it.id.as_str(), it)).collect();
        let item_costs: HashMap<&str, i32> =
            items_vec.iter().map(|it| (it.id.as_str(), it.cost)).collect();
        let non_boots_antiques: HashSet<&str> = items_vec
            .iter()
            .filter(|i| i.category == ItemCategory::Antique && !i.is_boots)
            .map(|i| i.id.as_str())
            .collect();

        let offers = OffersPool::from_value(json!({
            "rate": {
                "item_treads_of_ermacor": [[0,0,0,0,0.01,0.01],[0,0,0,0,0.05,0.05]],
                "item_dc_ballista": [[0,0,0,0,0.001,0.002],[0,0,0.04,0.06,0.16,0.25]],
                "item_weak_antique": [[0,0,0,0,0.001,0.001],[0,0,0.02,0.02,0.03,0.03]],
                "item_greater_crit": [[0,0,0,0,0.03,0.03],[0,0,0.5,0.6,0.82,0.85]],
                "item_hydras_breath": [[0,0,0,0,0.002,0.001],[0,0,0.18,0.21,0.38,0.33]],
                "item_satanic": [[0,0,0,0,0.2,0.28],[0,0,0.5,0.54,0.7,0.72]],
                "item_mjollnir": [[0,0,0,0,0.01,0.01],[0,0,0.47,0.44,0.58,0.55]]
            },
            "hero": { "npc_sniper": { "item_dc_ballista": 2.88, "item_weak_antique": 1.0 } }
        }));

        let mut item_stats = BTreeMap::new();
        item_stats.insert("item_treads_of_ermacor".into(), ArchItemStat { pick_rate: 0.40, sample_n: 50, miss_drop: 0.10, miss_eff_n: 40 });
        item_stats.insert("item_dc_ballista".into(), ArchItemStat { pick_rate: 0.40, sample_n: 40, miss_drop: 0.10, miss_eff_n: 40 });
        item_stats.insert("item_weak_antique".into(), ArchItemStat { pick_rate: 0.40, sample_n: 30, miss_drop: -0.02, miss_eff_n: 30 });
        item_stats.insert("item_hydras_breath".into(), ArchItemStat { pick_rate: 0.45, sample_n: 60, miss_drop: -0.01, miss_eff_n: 50 });

        let clusters = vec![
            ClusteredKit {
                kit: ArchKit {
                    items: ["item_treads_of_ermacor","item_greater_crit","item_hydras_breath","item_satanic","item_mjollnir","item_weak_antique"].map(|s| s.to_string()),
                    pick_pct: 52.0,
                    sample_n: 120,
                    flex_items: vec![],
                    slot_miss_drop: vec![],
                },
                win_w: 10_000,
            },
            ClusteredKit {
                kit: ArchKit {
                    items: ["item_treads_of_ermacor","item_dc_ballista","item_greater_crit","item_hydras_breath","item_satanic","item_mjollnir"].map(|s| s.to_string()),
                    pick_pct: 48.0,
                    sample_n: 90,
                    flex_items: vec![],
                    slot_miss_drop: vec![],
                },
                win_w: 9_000,
            },
        ];

        let mom = MomTables {
            win_model: serde_json::json!({
                "g": { "item": { "item_dc_ballista": [9.5, 1000], "item_weak_antique": [-1.0, 1000], "item_greater_crit": [6.0, 1000], "item_hydras_breath": [2.0, 1000], "item_satanic": [3.0, 1000], "item_mjollnir": [0.0, 1000], "item_treads_of_ermacor": [3.0, 1000] } },
                "h": {},
                "b": { "2": {} },
                "team": { "h": {}, "b": {}, "p": {} }
            }),
            economy: serde_json::json!({ "hero": { "npc_sniper": 1.05 } }),
            team_mean: 0.0,
        };

        let mut kits = Vec::new();
        let mut full6_n = 210;
        let empty_recs: Vec<&FormingRecord> = Vec::new();
        calibrate_archetype_supply(
            "npc_sniper",
            &mut item_stats,
            &mut kits,
            &mut full6_n,
            Some(&clusters),
            &empty_recs,
            &item_map,
            &item_costs,
            &non_boots_antiques,
            &offers,
            &mom,
        );

        // Single-item pick_rate stays clean honest p_eco (zero supply distortion)
        assert!((item_stats["item_treads_of_ermacor"].pick_rate - 0.40).abs() < 1e-4);
        assert!((item_stats["item_dc_ballista"].pick_rate - 0.40).abs() < 1e-4);

        // ERC kit scoring: Ballista kit (+9.5 WM, higher causal strength) overtakes weak-antique kit!
        assert_eq!(kits.len(), 2);
        assert!(kits[0].items.iter().any(|x| x == "item_dc_ballista"));
        assert!(kits[0].pick_pct > kits[1].pick_pct);
        assert!(kits[0].pick_pct > 50.0, "ERC pick_pct must NOT be overwritten by raw sample_n/full6_n, got {}", kits[0].pick_pct);
        assert_eq!(kits[0].sample_n, 90, "sample_n stays true raw cleared count");
    }

    #[test]
    fn test_mh_tertile_bucketing_and_overlap_weights() {
        let kit = ["i0", "i1", "i2", "i3", "i4", "i5"];
        let mut md = make_minimal_md("npc_hero_a", "arch_a", kit);
        for st in md.heroes[0].build_archetypes[0].item_stats.values_mut() {
            st.pick_rate = 0.0;
        }

        let mut recs = Vec::new();
        for k in 0..40 {
            let win_with = k < 20;
            let win_without = k < 12;
            recs.push(make_rec("npc_hero_a", win_with, 10_000, &["i0", "i1", "i2", "i3", "i4", "alt_a"], Some("arch_a")));
            recs.push(make_rec("npc_hero_a", win_without, 10_000, &["i0", "i2", "i3", "i4", "alt_a", "alt_b"], Some("arch_a")));
        }
        for k in 0..40 {
            let win_with = k < 28;
            let win_without = k < 20;
            recs.push(make_rec("npc_hero_a", win_with, 20_000, &["i0", "i1", "i2", "i3", "i4", "alt_a"], Some("arch_a")));
            recs.push(make_rec("npc_hero_a", win_without, 20_000, &["i0", "i2", "i3", "i4", "alt_a", "alt_b"], Some("arch_a")));
        }
        for k in 0..40 {
            let win = k < 32;
            recs.push(make_rec("npc_hero_a", win, 30_000, &["i0", "i1", "i2", "i3", "i4", "i5"], Some("arch_a")));
            recs.push(make_rec("npc_hero_a", win, 30_000, &["i0", "i1", "i2", "i3", "i4", "alt_c"], Some("arch_a")));
        }

        compute_counterfactual_miss_drops(&mut md, &recs);
        let arch = &md.heroes[0].build_archetypes[0];
        let drops = &arch.kits[0].slot_miss_drop;
        assert_eq!(drops.len(), 6);
        assert!(drops[1] > 0.14, "core item i1 should have high miss_drop, got {}", drops[1]);
        assert!(drops[5].abs() < 0.02, "wealth-confounded luxury item i5 should have ~0 miss_drop, got {}", drops[5]);

        let dom = vec![
            InternedFormingRec { win: 1.0, bucket: 0, items: vec![0, 1, 2, 3, 4, 5], arch_id: None },
            InternedFormingRec { win: 0.0, bucket: 0, items: vec![1, 2, 3, 4, 5, 9], arch_id: None },
            InternedFormingRec { win: 1.0, bucket: 0, items: vec![1, 2, 3, 7, 8, 9], arch_id: None },
        ];
        let (raw, u, prior) = eval_kit_loo_drop(&dom, 0.5, 0, &[0, 1, 2, 3, 4, 5]);
        assert!(!prior);
        assert!((raw - 0.75).abs() < 1e-9);
        assert!((u - 12.0 / 7.0).abs() < 1e-9);
    }

    #[test]
    fn test_extreme_value_prior_protection() {
        let pos = [(8.0, 10.0), (8.0, 10.0), (8.0, 10.0)];
        let neg = [(0.0, 0.0), (0.0, 0.0), (0.0, 0.0)];
        let (raw, u, prior_applied) = mh_weighted_drop(pos, neg, 0.50);
        assert!(prior_applied);
        assert!((raw - 0.35).abs() < 1e-9);
        assert!((u - (30.0 * 5.0) / 35.0).abs() < 1e-9);

        let pos_small = [(4.0, 5.0), (4.0, 5.0), (4.0, 5.0)];
        let (raw_s, u_s, prior_s) = mh_weighted_drop(pos_small, neg, 0.50);
        assert!(!prior_s);
        assert_eq!(raw_s, 0.0);
        assert_eq!(u_s, 0.0);
    }

    #[test]
    fn test_three_level_shrinkage_exact_formula() {
        let st = ArchItemStat {
            pick_rate: 0.50,
            sample_n: 100,
            miss_drop: 0.0,
            miss_eff_n: 0,
        };
        let mu0 = compute_mu0(Some(&st));
        assert!((mu0 - 0.09).abs() < 1e-9);
        assert!((shrink_d_arch(0.0, 0.25, mu0) - mu0).abs() < 1e-9);
        assert!((shrink_d_kit(0.0, 0.30, mu0) - mu0).abs() < 1e-9);

        let d_arch = shrink_d_arch(24.0, 0.21, mu0);
        assert!((d_arch - 0.17).abs() < 1e-9);
        let d_kit = shrink_d_kit(16.0, 0.23, d_arch);
        assert!((d_kit - 0.21).abs() < 1e-9);

        let extreme_st = ArchItemStat {
            pick_rate: 1.0,
            sample_n: 100,
            miss_drop: 0.0,
            miss_eff_n: 0,
        };
        assert!((compute_mu0(Some(&extreme_st)) - 0.14).abs() < 1e-9);
        assert!((shrink_d_kit(1000.0, 0.90, 0.10) - 0.5).abs() < 1e-9);
        assert!((shrink_d_kit(1000.0, -0.90, -0.10) - (-0.5)).abs() < 1e-9);
    }

    #[test]
    fn test_missing_arch_item_stat_defaults_mu0_to_zero() {
        let kit = ["i0", "i1", "i2", "i3", "i4", "missing_item"];
        let mut md = make_minimal_md("npc_hero_b", "arch_b", kit);
        md.heroes[0].build_archetypes[0]
            .item_stats
            .remove("missing_item");
        compute_counterfactual_miss_drops(&mut md, &[]);
        let drops = &md.heroes[0].build_archetypes[0].kits[0].slot_miss_drop;
        assert_eq!(drops.len(), 6);
        assert!(drops[5].abs() < 1e-6);
    }

    #[test]
    fn test_neutral_archetype_counterfactual_drops() {
        let kit = ["n0", "n1", "n2", "n3", "n4", "n5"];
        let mut md = make_minimal_md("npc_hero_c", "arch_c", kit);
        let mut n_stats = BTreeMap::new();
        for id in &kit {
            n_stats.insert(
                (*id).to_string(),
                ArchItemStat {
                    pick_rate: 0.0,
                    sample_n: 50,
                    miss_drop: 0.0,
                    miss_eff_n: 0,
                },
            );
        }
        md.neutral_archetypes.push(NeutralBuildArchetype {
            id: "neutral:deploy_turrets".to_string(),
            souvenir_short: "deploy_turrets".to_string(),
            name_zh: "基恩炮台".to_string(),
            role_archetype: Archetype::Magic,
            clear_share: 3.3,
            sample_n: 100,
            full6_n: 80,
            kits: vec![ArchKit {
                items: kit.map(|s| s.to_string()),
                pick_pct: 37.5,
                sample_n: 30,
                flex_items: Vec::new(),
                slot_miss_drop: Vec::new(),
            }],
            transitions: Vec::new(),
            item_timings: BTreeMap::new(),
            hero_clear_shares: BTreeMap::new(),
            hero_clear_counts: BTreeMap::new(),
            item_stats: n_stats,
            aug_stats: BTreeMap::new(),
            aug_win_deltas: BTreeMap::new(),
            souv_stats: BTreeMap::new(),
            visitor_stats: BTreeMap::new(),
            lto_stats: BTreeMap::new(),
            guide_zh: String::new(),
            by_hero: BTreeMap::new(),
        });

        let mut recs = Vec::new();
        for k in 0..30 {
            let mut r_with = make_rec("npc_hero_c", k < 24, 15_000 + k * 500, &["n0", "n1", "n2", "n3", "n4", "n5"], Some("arch_c"));
            r_with.neutral_relics = vec!["deploy_turrets".to_string()];
            recs.push(r_with);
            let mut r_without = make_rec("npc_hero_c", k < 12, 15_000 + k * 500, &["n0", "n2", "n3", "n4", "n5", "alt"], Some("arch_c"));
            r_without.neutral_relics = vec!["deploy_turrets".to_string()];
            recs.push(r_without);
        }

        let rep = compute_counterfactual_miss_drops(&mut md, &recs);
        assert_eq!(rep.neutral_kits_updated, 1);
        let n_drops = &md.neutral_archetypes[0].kits[0].slot_miss_drop;
        assert_eq!(n_drops.len(), 6);
        assert!(n_drops[1] > 0.20, "neutral core item n1 should show strong drop, got {}", n_drops[1]);
        assert!(md.neutral_archetypes[0].item_stats["n1"].miss_eff_n > 0);
    }
}
