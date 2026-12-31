//! Pure-Rust Diff-5 `(Hero x Archetype)` streaming analyzer & `assets/midway_data.json` baker.
//!
//! Ground truth: `madonchik123/dc-build-brain` Release `dc-brain-rows` (`difficulty == 5` ONLY).
//! Supports three modes:
//! - Default (`bake-midway-n5 [--summary <path>]`): bakes `assets/midway_data.json` from a verified
//!   zero-error Diff-5 `summary.json` artifact (default `target/verify/n5_summary.json`).
//! - Live (`bake-midway-n5 --live [--out <summary.json>]`): streams all `dc-brain-rows` `.jsonl.gz`
//!   shards with 8 worker threads, builds the verified Diff-5 summary, computes counterfactual
//!   `Kit-LOO` / `miss_drop` values, and bakes `assets/midway_data.json`.
//! - Local Lean (`bake-midway-n5 --local-lean [<path>]`): streams a local lean `.jsonl.gz` match
//!   sample (`d >= 5 && |fi| >= 5`) and computes counterfactual `Kit-LOO` / `miss_drop` values into
//!   `assets/midway_data.json` using the exact same `compute_counterfactual_miss_drops` engine.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use flate2::read::GzDecoder;
use dbt::core::midway::data::{
    ArchItemStat, ArchItemTiming, ArchKit, ArchTransitionItem, Archetype, AugmentItemSynergy,
    HeroBuildArchetype, ItemCategory, MidwayData, MidwayItem,
};
use serde::{Deserialize, Deserializer, Serialize};

const DEFAULT_SUMMARY_PATH: &str = "target/verify/n5_summary.json";
const RELEASE_API_URL: &str =
    "https://api.github.com/repos/madonchik123/dc-build-brain/releases/tags/dc-brain-rows";
const ITEM_IDS_URL: &str =
    "https://raw.githubusercontent.com/madonchik123/dc-build-brain/main/data/item_ids.json";
const WORKER_THREADS: usize = 8;

/// Max item cost eligible for early/mid transition recommendations (excludes 4700g Radiance, late core items).
const MAX_TRANSITION_COST: i32 = 3200;
/// Minimum hero offer multiplier in `offers.json` for a transition item to be considered native/shop-reachable.
const MIN_TRANSITION_HERO_MULT: f64 = 0.5;

/// Integer weight scale (x10) for Diff 5..=8 weighted regular pool:
/// Diff 5 -> 1.0x (10), Diff 6 -> 2.0x (20), Diff 7 -> 2.5x (25), Diff 8 -> 3.0x (30).
/// Diff 9+ is strictly excluded from regular pool.
fn difficulty_weight_x10(diff: i32) -> Option<u64> {
    match diff {
        5 => Some(10),
        6 => Some(20),
        7 => Some(25),
        8 => Some(30),
        _ => None,
    }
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

    /// Hero-specific offer multiplier from `offers.json` (`1.0` if hero override absent).
    fn hero_mult(&self, hero_npc: &str, item_id: &str) -> f64 {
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

fn adaptive_kit_clear_min_n(f6_clear_n: u32) -> u32 {
    10u32.max(((f6_clear_n as f64) * 0.015).ceil() as u32)
}

fn kit_total_cost(items: &[String; 6], item_costs: &HashMap<&str, i32>) -> i32 {
    items
        .iter()
        .map(|id| item_costs.get(id.as_str()).copied().unwrap_or(0))
        .sum()
}

/// Filter and sort cleared-run 6-slot kits per DIVERGE_DESIGN §3.2:
/// threshold `max(10, ceil(0.015 * C6(h,A)))` with `>=5 -> >=1` fallback;
/// sort by `(C6(K) DESC, clear_share DESC, kit_cost DESC, items ASC)`, top 8.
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

    for k in &mut selected {
        let pct = (100.0 * k.sample_n as f64 / denom as f64).clamp(0.0, 100.0);
        k.pick_pct = round1_f32(pct);
    }

    selected.sort_by(|a, b| {
        b.sample_n
            .cmp(&a.sample_n)
            .then_with(|| b.pick_pct.total_cmp(&a.pick_pct))
            .then_with(|| {
                kit_total_cost(&b.items, item_costs).cmp(&kit_total_cost(&a.items, item_costs))
            })
            .then_with(|| a.items.cmp(&b.items))
    });
    selected.truncate(8);
    *kits = selected;
}

/// Normalize archetype buckets & role classifications before Diff-5 streaming/baking:
/// 1) Ensure Lina has both `lina_phys_fiery` (物理炽魂, Physical) and `lina_magic_fiery` (法核炽魂, Magic)
///    buckets without injecting any fabricated `item_stats` entries (classifier priors live purely
///    inside `HeroArchClassifier`).
/// 2) Fix misclassified role labels on existing single/multi archetypes so purity guards match reality.
fn prepare_archetype_buckets(md: &mut MidwayData) {
    for hero in &mut md.heroes {
        for arch in &mut hero.build_archetypes {
            match arch.id.as_str() {
                "invoker_magic_alacrity" => arch.role_archetype = Archetype::Magic,
                "axe_axe_counter_helix" => arch.role_archetype = Archetype::Frontline,
                "hoodwink_magic_sharpshooter" => arch.role_archetype = Archetype::Physical,
                "muerta_muerta_the_calling" => arch.role_archetype = Archetype::Physical,
                "void_spirit_void_spirit_aether" => arch.role_archetype = Archetype::Magic,
                _ => {}
            }
        }
        if hero.npc == "npc_dota_hero_lina" {
            if let Some(phys) = hero
                .build_archetypes
                .iter_mut()
                .find(|a| a.id == "lina_phys_fiery")
            {
                phys.role_archetype = Archetype::Physical;
            }
            if !hero
                .build_archetypes
                .iter()
                .any(|a| a.id == "lina_magic_fiery")
            {
                hero.build_archetypes.push(HeroBuildArchetype {
                    id: "lina_magic_fiery".to_string(),
                    name_zh: "法核炽魂".to_string(),
                    role_archetype: Archetype::Magic,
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
                    souv_stats: BTreeMap::new(),
                    visitor_stats: BTreeMap::new(),
                    lto_stats: BTreeMap::new(),
                    skill_order: vec![
                        "lina_dragon_slave".to_string(),
                        "lina_light_strike_array".to_string(),
                        "lina_fiery_soul".to_string(),
                    ],
                    guide_zh: "围绕玲珑心、神杖与法术古董打高频技能爆发，靠龙破斩和神灭斩清场，补血精石或风之杖拉满续航保命。".to_string(),
                });
            }
        }
    }
}

fn sanitize_zh_copy(s: &str) -> String {
    s.replace("——", "，")
        .replace('—', "，")
        .replace('；', "，")
        .replace(';', "，")
}

// ==================== Summary JSON Schema ====================

#[derive(Debug, Default, Deserialize, Serialize)]
struct StreamStats {
    #[serde(default)]
    regular_matches_by_diff: [u64; 4], // [d5, d6, d7, d8]
    #[serde(default)]
    agha_filtered_by_diff: [u64; 4],   // [d5, d6, d7, d8]
    #[serde(default)]
    skipped_diff9_plus: u64,
}

#[derive(Debug, Deserialize, Serialize)]
struct SummaryFile {
    #[serde(default)]
    stream_stats: StreamStats,
    archetypes: BTreeMap<String, SummaryArch>,
    #[serde(default)]
    augment_item_synergy: BTreeMap<String, Vec<AugmentItemSynergy>>,
}

#[derive(Debug, Deserialize, Serialize)]
struct SummaryArch {
    hero: String,
    name_zh: String,
    role: String,
    n: u32,
    wr: f64,
    #[serde(default)]
    six_slot_n: u32,
    #[serde(default)]
    six_slot_wr: f64,
    #[serde(default)]
    builds_6slot: Vec<SummaryKit>,
    #[serde(default)]
    transitions: Vec<SummaryTransition>,
    #[serde(default)]
    item_timings: Vec<SummaryTiming>,
    #[serde(default)]
    skill3: Vec<SummarySkill3>,
    #[serde(default)]
    dialogs: Vec<SummaryDialog>,
    #[serde(default)]
    scrolls: Vec<SummaryScroll>,
    #[serde(default)]
    lto: Vec<SummaryLto>,
}

#[derive(Debug, Deserialize, Serialize)]
struct SummaryKit {
    canonical_items: Vec<String>,
    cluster_n: u32,
    cluster_wr: f64,
    #[serde(default)]
    share_pct: f64,
    #[serde(default)]
    wr_delta_vs_arch_6slot: f64,
    #[serde(default)]
    flex_swaps: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct SummaryTransition {
    item: String,
    #[serde(alias = "delta_r8")]
    delta_pct: f64,
    replace_rate_pct: f64,
    #[serde(default)]
    pick_share_pct: f64,
    buy_p50: u8,
    sell_p50: u8,
    n: u32,
}

#[derive(Debug, Deserialize, Serialize)]
struct SummaryTiming {
    item: String,
    p25: u8,
    p50: u8,
    p75: u8,
    #[serde(default)]
    r11_early_wr: f64,
    #[serde(default)]
    r11_mid_wr: f64,
    #[serde(default)]
    r11_late_wr: f64,
}

#[derive(Debug, Deserialize, Serialize)]
struct SummarySkill3 {
    order: String,
    n: u32,
    wr: f64,
}

#[derive(Debug, Deserialize, Serialize)]
struct SummaryDialog {
    npc: String,
    option: String,
    delta: f64,
    #[serde(default)]
    picked_n: u32,
    #[serde(default)]
    not_picked_n: u32,
}

#[derive(Debug, Deserialize, Serialize)]
struct SummaryScroll {
    affix: String,
    delta: f64,
    #[serde(default)]
    bought_n: u32,
}

#[derive(Debug, Deserialize, Serialize)]
struct SummaryLto {
    item: String,
    delta: f64,
    #[serde(default)]
    bought_n: u32,
}

// ==================== Entry Point ====================

pub fn cmd_bake_midway_n5(repo_root: &Path, args: &[String]) -> Result<(), String> {
    let mut summary_path = PathBuf::from(DEFAULT_SUMMARY_PATH);
    let mut explicit_summary = false;
    let mut live_fetch = false;
    let mut local_lean = false;
    let mut local_lean_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--summary" => {
                let p = args
                    .get(i + 1)
                    .ok_or_else(|| "Missing path after --summary".to_string())?;
                summary_path = PathBuf::from(p);
                explicit_summary = true;
                i += 2;
            }
            "--live" => {
                live_fetch = true;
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

    let data_path = repo_root.join("assets").join("midway_data.json");
    let before_bytes = fs::metadata(&data_path).map(|m| m.len()).unwrap_or(0);
    let raw_json =
        fs::read_to_string(&data_path).map_err(|e| format!("read {}: {e}", data_path.display()))?;
    let raw_val: serde_json::Value =
        serde_json::from_str(&raw_json).map_err(|e| format!("parse midway_data.json value: {e}"))?;
    let mut md: MidwayData =
        serde_json::from_str(&raw_json).map_err(|e| format!("parse midway_data.json: {e}"))?;

    // Fast path: `--local-lean` without `--live`/`--summary` performs lossless v3->v4 cleared-run
    // conversion of existing 288-shard archetypes/kits (idempotent on v4+) AND recomputes all
    // 31 heroes' & 5 neutrals' cleared-pool stats (`d>=5 && w==1`) + counterfactual miss_drops.
    if local_lean && !live_fetch && !explicit_summary {
        prepare_archetype_buckets(&mut md);
        let lean_path = resolve_local_lean_path(repo_root, local_lean_path.as_deref())?;
        // Build classifier BEFORE mutating item_stats/aug_stats so v3->v4 and v4->v4 are clean.
        let classifier = HeroArchClassifier::from_midway_data(&md);
        let migrated_v3 = md.schema_version < 4;
        if migrated_v3 {
            convert_v3_winrate_data_to_cleared_counts(&mut md, &raw_val);
        }
        let item_costs: HashMap<String, i32> =
            md.items.iter().map(|it| (it.id.clone(), it.cost)).collect();
        let item_costs_ref: HashMap<&str, i32> = item_costs
            .iter()
            .map(|(k, &v)| (k.as_str(), v))
            .collect();
        for hero in &mut md.heroes {
            for arch in &mut hero.build_archetypes {
                finalize_cleared_kits(&mut arch.kits, &mut arch.full6_n, &item_costs_ref);
            }
            let arch_sum: u32 = hero
                .build_archetypes
                .iter()
                .map(|a| a.sample_n)
                .sum::<u32>()
                .max(1);
            for arch in &mut hero.build_archetypes {
                arch.clear_share = round1_f32(100.0 * arch.sample_n as f64 / arch_sum as f64);
            }
            hero.build_archetypes
                .sort_by(|a, b| b.sample_n.cmp(&a.sample_n).then_with(|| a.id.cmp(&b.id)));
            if let Some(ag) = hero.aghanim_archetype.as_mut() {
                finalize_cleared_kits(&mut ag.kits, &mut ag.full6_n, &item_costs_ref);
                let ag_den = (arch_sum + ag.sample_n).max(1);
                ag.clear_share =
                    round1_f32((100.0 * ag.sample_n as f64 / ag_den as f64).min(100.0));
            }
        }
        for narch in &mut md.neutral_archetypes {
            finalize_cleared_kits(&mut narch.kits, &mut narch.full6_n, &item_costs_ref);
        }

        let lean_summary = recompute_cleared_pool_from_lean(&mut md, &lean_path, &classifier)?;
        let forming_records = load_local_lean_forming_records(&lean_path, &classifier)?;
        let cf_report = compute_counterfactual_miss_drops(&mut md, &forming_records);

        md.schema_version = 4;
        let out_json =
            serde_json::to_string(&md).map_err(|e| format!("serialize midway_data: {e}"))?;
        fs::write(&data_path, &out_json)
            .map_err(|e| format!("write {}: {e}", data_path.display()))?;
        let after_bytes = out_json.len() as u64;

        println!(
            "=== Local-Lean Cleared-Run (v4) Re-Bake Complete (migrated_v3={migrated_v3}) ===\n\
             Cleared matches (d>=5 && w==1): {} | Cleared player records P_clear: {}\n\
             Heroes updated: {} | Hero archetypes updated: {} | Neutral archetypes updated: {}",
            lean_summary.cleared_matches,
            lean_summary.cleared_players,
            lean_summary.heroes_updated,
            lean_summary.hero_archs_updated,
            lean_summary.neutral_archs_updated,
        );
        print_counterfactual_report(
            &lean_path.display().to_string(),
            &cf_report,
            before_bytes,
            after_bytes,
            &md,
        );
        return Ok(());
    }

    let offers = OffersPool::load(repo_root)?;

    // Snapshot representative heroes BEFORE baking for clean before/after comparison.
    let rep_heroes = [
        "npc_dota_hero_axe",
        "npc_dota_hero_crystal_maiden",
        "npc_dota_hero_troll_warlord",
        "npc_dota_hero_venomancer",
        "npc_dota_hero_lina",
    ];
    let before_snap: Vec<(String, Vec<(String, f32, u32, Vec<String>, Vec<String>)>)> = rep_heroes
        .iter()
        .filter_map(|&npc| {
            let h = md.heroes.iter().find(|x| x.npc == npc)?;
            let archs = h
                .build_archetypes
                .iter()
                .map(|a| {
                    let top_kit = a
                        .kits
                        .first()
                        .map(|k| k.items.to_vec())
                        .unwrap_or_default();
                    let trans = a
                        .transitions
                        .iter()
                        .map(|t| t.item_id.clone())
                        .collect();
                    (a.id.clone(), a.clear_share, a.sample_n, top_kit, trans)
                })
                .collect();
            Some((h.zh.clone(), archs))
        })
        .collect();

    prepare_archetype_buckets(&mut md);

    let (summary, live_forming_records) = if live_fetch {
        let (s, recs) = run_live_diff5_stream(&md)?;
        if let Some(parent) = summary_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let s_json = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
        fs::write(&summary_path, s_json)
            .map_err(|e| format!("write {}: {e}", summary_path.display()))?;
        println!("Wrote live Diff 5..=8 summary to {}", summary_path.display());
        (s, Some(recs))
    } else {
        let s_raw = fs::read_to_string(&summary_path)
            .map_err(|e| format!("read summary {}: {e}", summary_path.display()))?;
        let s = serde_json::from_str::<SummaryFile>(&s_raw)
            .map_err(|e| format!("parse summary {}: {e}", summary_path.display()))?;
        (s, None)
    };

    let report = apply_diff5_to_midway_data(&mut md, &summary, &offers)?;
    md.augment_item_synergy = summary.augment_item_synergy.clone();

    let cf_report = if let Some(recs) = live_forming_records {
        Some((
            "live dc-brain-rows".to_string(),
            compute_counterfactual_miss_drops(&mut md, &recs),
        ))
    } else if local_lean {
        let lean_path = resolve_local_lean_path(repo_root, local_lean_path.as_deref())?;
        let classifier = HeroArchClassifier::from_midway_data(&md);
        let _ = recompute_cleared_pool_from_lean(&mut md, &lean_path, &classifier)?;
        let recs = load_local_lean_forming_records(&lean_path, &classifier)?;
        Some((
            lean_path.display().to_string(),
            compute_counterfactual_miss_drops(&mut md, &recs),
        ))
    } else {
        None
    };

    // Sanitize all Chinese player-facing copy (0 semicolons, 0 em-dashes)
    for it in &mut md.items {
        it.blurb_zh = sanitize_zh_copy(&it.blurb_zh);
    }
    for h in &mut md.heroes {
        for a in &mut h.build_archetypes {
            a.guide_zh = sanitize_zh_copy(&a.guide_zh);
        }
    }
    for n in &mut md.neutral_archetypes {
        n.guide_zh = sanitize_zh_copy(&n.guide_zh);
    }

    md.schema_version = 4;

    let out_json = serde_json::to_string(&md).map_err(|e| format!("serialize midway_data: {e}"))?;
    fs::write(&data_path, &out_json)
        .map_err(|e| format!("write {}: {e}", data_path.display()))?;
    let after_bytes = out_json.len() as u64;

    let ss = &summary.stream_stats;
    let total_reg: u64 = ss.regular_matches_by_diff.iter().sum();
    let total_agha: u64 = ss.agha_filtered_by_diff.iter().sum();
    println!(
        "=== Diff 5..=8 Weighted Bake Complete ===\n\
         Regular pool matches (d5=1x, d6=2x, d7=2.5x, d8=3x): {} (d5={}, d6={}, d7={}, d8={})\n\
         Filtered Rubick Aghanim matches (d6..=8 -> aghanim:<hero>): {} (d6={}, d7={}, d8={})\n\
         Skipped Diff 9+ matches: {}\n\
         Augment x Item synergy affixes baked: {} (total pairs: {})\n\
         Heroes: {} (all >= 1 archetype)\n\
         Hero archetypes kept: {} | hidden: {}\n\
         Neutral archetypes kept: {}\n\
         Total 6-slot kits retained: {} (hero: {}, neutral: {}, sole-fallbacks: {})\n\
         Total transition items retained: {}\n\
         assets/midway_data.json: {:.1} KB -> {:.1} KB ({:+.1} KB)",
        total_reg,
        ss.regular_matches_by_diff[0],
        ss.regular_matches_by_diff[1],
        ss.regular_matches_by_diff[2],
        ss.regular_matches_by_diff[3],
        total_agha,
        ss.agha_filtered_by_diff[1],
        ss.agha_filtered_by_diff[2],
        ss.agha_filtered_by_diff[3],
        ss.skipped_diff9_plus,
        md.augment_item_synergy.len(),
        md.augment_item_synergy.values().map(|v| v.len()).sum::<usize>(),
        md.heroes.len(),
        report.hero_archs_kept,
        report.hidden_archs.len(),
        md.neutral_archetypes.len(),
        report.hero_kits + report.neutral_kits,
        report.hero_kits,
        report.neutral_kits,
        report.fallback_kits,
        report.total_transitions,
        before_bytes as f64 / 1024.0,
        after_bytes as f64 / 1024.0,
        (after_bytes as f64 - before_bytes as f64) / 1024.0,
    );
    for h in &report.hidden_archs {
        println!(
            "  HIDDEN: {} | {} ({}) wr={:.1}% (hero_base={:.1}%, n={})",
            h.hero_npc, h.arch_id, h.name_zh, h.diff5_wr, h.hero_base_wr, h.sample_n
        );
    }

    let item_zh_map: HashMap<&str, &str> = md
        .items
        .iter()
        .map(|i| (i.id.as_str(), i.zh.as_str()))
        .collect();
    let fmt_items = |ids: &[String]| -> String {
        ids.iter()
            .map(|id| item_zh_map.get(id.as_str()).copied().unwrap_or(id.as_str()))
            .collect::<Vec<_>>()
            .join("/")
    };
    println!("\n=== Representative Heroes Before -> After ===");
    for (idx, &npc) in rep_heroes.iter().enumerate() {
        if let Some(h) = md.heroes.iter().find(|x| x.npc == npc) {
            println!("  [{}]", h.zh);
            if let Some((_, b_archs)) = before_snap.get(idx) {
                for (aid, wr, n, kit, trans) in b_archs {
                    println!(
                        "    BEFORE {:24} wr={:5.1}% n={:5} | kit=[{}] | trans=[{}]",
                        aid,
                        wr,
                        n,
                        fmt_items(kit),
                        fmt_items(trans)
                    );
                }
            }
            for a in &h.build_archetypes {
                let kit: Vec<String> = a.kits.first().map(|k| k.items.to_vec()).unwrap_or_default();
                let trans_detail: Vec<String> = a
                    .transitions
                    .iter()
                    .map(|t| {
                        let zh = item_zh_map
                            .get(t.item_id.as_str())
                            .copied()
                            .unwrap_or(&t.item_id);
                        format!(
                            "{zh}({:+.1}%,rep={:.0}%,R{}->R{},n={})",
                            t.delta_pct, t.replace_rate, t.buy_p50_round, t.sell_p50_round, t.sample_n
                        )
                    })
                    .collect();
                println!(
                    "    AFTER  {:24} share={:5.1}% n={:5} | kit=[{}] | trans=[{}]",
                    a.id,
                    a.clear_share,
                    a.sample_n,
                    fmt_items(&kit),
                    trans_detail.join(", ")
                );
            }
        }
    }
    println!("\n=== Augment x Item Synergy Top Preview ===");
    for key in ["item_active_bonus", "item_stat_bonus", "item_extra_charge"] {
        if let Some(list) = md.augment_item_synergy.get(key) {
            let top: Vec<String> = list
                .iter()
                .take(8)
                .map(|e| {
                    let zh = item_zh_map.get(e.item_id.as_str()).copied().unwrap_or(&e.item_id);
                    format!("{zh}(p={:.1}%,n={})", e.pick_pct, e.sample_n)
                })
                .collect();
            let arcane = list
                .iter()
                .find(|e| e.item_id == "item_arcane_boots")
                .map(|e| format!("arcane(p={:.1}%,n={})", e.pick_pct, e.sample_n))
                .unwrap_or_else(|| "arcane=none".to_string());
            println!("  {key}: {} | {arcane}", top.join(", "));
        }
    }

    if let Some((src_label, cf_rep)) = cf_report {
        println!();
        print_counterfactual_report(&src_label, &cf_rep, before_bytes, after_bytes, &md);
    }

    Ok(())
}

struct HiddenArchInfo {
    hero_npc: String,
    arch_id: String,
    name_zh: String,
    diff5_wr: f32,
    hero_base_wr: f32,
    sample_n: u32,
}

struct BakeReport {
    hero_archs_kept: usize,
    hidden_archs: Vec<HiddenArchInfo>,
    hero_kits: usize,
    neutral_kits: usize,
    fallback_kits: usize,
    total_transitions: usize,
}

fn is_valid_shop_equipment(it: &MidwayItem) -> bool {
    it.category != ItemCategory::Special
        && it.icon_id > 0
        && it.cost > 0
        && !it.id.starts_with("item_dark_carnival_fragile_egg")
        && !it.id.starts_with("item_affix_gear_")
        && !it.id.starts_with("item_dark_carnival_socket_tool_")
}

fn sort_kit_items(items: &mut [String; 6], item_map: &HashMap<&str, &MidwayItem>) {
    items.sort_by(|a, b| {
        let ia = item_map.get(a.as_str());
        let ib = item_map.get(b.as_str());
        let rank = |it: Option<&&MidwayItem>| -> (u8, i32) {
            match it {
                Some(x) if x.is_boots => (0, -x.cost),
                Some(x) if x.category == ItemCategory::Antique => (1, -x.cost),
                Some(x) => (2, -x.cost),
                None => (3, 0),
            }
        };
        rank(ia).cmp(&rank(ib)).then_with(|| a.cmp(b))
    });
}

fn build_filtered_kits(
    sa: &SummaryArch,
    item_map: &HashMap<&str, &MidwayItem>,
    zh_to_id: &HashMap<&str, &str>,
) -> (Vec<ArchKit>, bool) {
    let mut f6_clear_n = sa.six_slot_n.max(1);
    let item_costs: HashMap<&str, i32> = item_map.iter().map(|(&k, v)| (k, v.cost)).collect();

    let convert = |b: &SummaryKit| -> Option<ArchKit> {
        if b.canonical_items.len() != 6 {
            return None;
        }
        let mut arr = [
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
        ];
        let mut kit_set = HashSet::new();
        for (idx, raw_id) in b.canonical_items.iter().enumerate() {
            let cid = canonical_item_id(raw_id);
            if !item_map.contains_key(cid) {
                return None;
            }
            arr[idx] = cid.to_string();
            kit_set.insert(cid.to_string());
        }
        sort_kit_items(&mut arr, item_map);

        let mut flex_items = Vec::new();
        for fl in &b.flex_swaps {
            let name_or_id = fl.split('(').next().unwrap_or(fl).trim();
            let resolved = if item_map.contains_key(canonical_item_id(name_or_id)) {
                Some(canonical_item_id(name_or_id))
            } else {
                zh_to_id.get(name_or_id).copied()
            };
            if let Some(fid) = resolved {
                if !kit_set.contains(fid)
                    && item_map.get(fid).is_some_and(|it| is_valid_shop_equipment(it))
                    && !flex_items.iter().any(|x| x == fid)
                {
                    flex_items.push(fid.to_string());
                    if flex_items.len() >= 3 {
                        break;
                    }
                }
            }
        }

        Some(ArchKit {
            items: arr,
            pick_pct: round1_f32(b.share_pct),
            sample_n: b.cluster_n,
            flex_items,
            slot_miss_drop: Vec::new(),
        })
    };

    let mut pure: Vec<ArchKit> = sa
        .builds_6slot
        .iter()
        .filter(|b| kit_is_role_pure(&sa.role, &b.canonical_items))
        .filter_map(convert)
        .collect();
    let used_fallback = pure.is_empty();
    if pure.is_empty() {
        pure = sa.builds_6slot.iter().filter_map(convert).collect();
    }
    finalize_cleared_kits(&mut pure, &mut f6_clear_n, &item_costs);
    (pure, used_fallback)
}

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

fn build_filtered_transitions(
    hero_npc: &str,
    sa: &SummaryArch,
    top_kit_tree: &HashSet<String>,
    item_map: &HashMap<&str, &MidwayItem>,
    offers: &OffersPool,
) -> Vec<ArchTransitionItem> {
    let is_hero_specific = !hero_npc.is_empty() && hero_npc != "neutral";
    let mut out: Vec<ArchTransitionItem> = sa
        .transitions
        .iter()
        .filter_map(|t| {
            let cid = canonical_item_id(&t.item);
            let it = item_map.get(cid)?;
            if !is_valid_shop_equipment(it) {
                return None;
            }
            // Exclude permanent core items AND all recursive intermediate/base components
            // of this archetype's top 6-slot kit so crafting ingredients never duplicate as transitions.
            if top_kit_tree.contains(cid) {
                return None;
            }
            // Role-purity gate: never leak strictly-Physical items (e.g. Mask of Madness) into Magic
            // archetypes, nor strictly-Magic items into Physical archetypes.
            match sa.role.as_str() {
                "magic" => {
                    let is_strictly_phys = it.core_archetypes.contains(&Archetype::Physical)
                        && !it.core_archetypes.contains(&Archetype::Magic)
                        && !it.utility_archetypes.contains(&Archetype::Magic);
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
            // Early/mid transition cost & category gate: exclude Antiques and expensive late-game cores (e.g. 4700g Radiance).
            if it.category == ItemCategory::Antique || it.cost > MAX_TRANSITION_COST {
                return None;
            }
            // Native shop pool gate: item must be genuinely offerable in early/mid shop for this hero.
            if offers.early_mid_rate(cid) <= 0.0 {
                return None;
            }
            if is_hero_specific {
                let is_native = it.heroes.is_empty() || it.heroes.iter().any(|h| h == hero_npc);
                if !is_native {
                    return None;
                }
                if offers.hero_mult(hero_npc, cid) < MIN_TRANSITION_HERO_MULT {
                    return None;
                }
            }
            // Unbiased transition authenticity & positive-delta gates:
            // - median buy round <= 7
            // - late-game (max_round >= 11) replace rate >= 40%
            // - genuine archetype presence: n >= 40 and pick_share >= 1.5%
            // - strictly positive unbiased WR delta vs matched buy-round baseline
            let rounded_delta = (t.delta_pct as f32 * 10.0).round() / 10.0;
            if t.buy_p50 == 0
                || t.buy_p50 > 7
                || t.replace_rate_pct < 40.0
                || t.n < 40
                || t.pick_share_pct < 1.5
                || rounded_delta <= 0.0
            {
                return None;
            }
            Some(ArchTransitionItem {
                item_id: cid.to_string(),
                delta_pct: rounded_delta,
                replace_rate: (t.replace_rate_pct as f32 * 10.0).round() / 10.0,
                buy_p50_round: t.buy_p50,
                sell_p50_round: t.sell_p50,
                sample_n: t.n,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        b.delta_pct
            .partial_cmp(&a.delta_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.sample_n.cmp(&a.sample_n))
    });
    out.truncate(6);
    out
}

fn build_timings(
    sa: &SummaryArch,
    item_map: &HashMap<&str, &MidwayItem>,
) -> BTreeMap<String, ArchItemTiming> {
    let mut map = BTreeMap::new();
    for tm in &sa.item_timings {
        let cid = canonical_item_id(&tm.item);
        if item_map.contains_key(cid) {
            map.insert(
                cid.to_string(),
                ArchItemTiming {
                    p25_round: tm.p25,
                    p50_round: tm.p50,
                    p75_round: tm.p75,
                    early_wr: (tm.r11_early_wr as f32 * 10.0).round() / 10.0,
                    mid_wr: (tm.r11_mid_wr as f32 * 10.0).round() / 10.0,
                    late_wr: (tm.r11_late_wr as f32 * 10.0).round() / 10.0,
                },
            );
        }
    }
    map
}

fn merge_dialogs_and_scrolls(
    sa: &SummaryArch,
    aug_stats: &mut BTreeMap<String, f32>,
    souv_stats: &mut BTreeMap<String, f32>,
    visitor_stats: &mut BTreeMap<String, f32>,
    lto_stats: &mut BTreeMap<String, f32>,
    item_map: &HashMap<&str, &MidwayItem>,
) {
    // Same-stage unbiased scroll deltas overwrite stale values when sample is meaningful
    for sc in &sa.scrolls {
        if sc.bought_n >= 15 {
            let short = sc
                .affix
                .trim_start_matches(AUG_PREFIX)
                .to_string();
            let val = (sc.delta as f32 * 10.0).round() / 10.0;
            // Keep the highest-confidence / latest entry
            aug_stats.insert(short, val);
        }
    }
    for d in &sa.dialogs {
        if d.picked_n + d.not_picked_n >= 20 {
            let val = (d.delta as f32 * 10.0).round() / 10.0;
            visitor_stats.insert(format!("{}:{}", d.npc, d.option), val);
            if d.npc == "DoorPrize" {
                let short = d.option.trim_start_matches(REL_PREFIX).to_string();
                souv_stats.insert(short, val);
            }
        }
    }
    for lto in &sa.lto {
        if lto.bought_n >= 15 {
            let cid = canonical_item_id(&lto.item);
            if item_map.contains_key(cid) || cid.starts_with(REL_PREFIX) {
                lto_stats.insert(cid.to_string(), (lto.delta as f32 * 10.0).round() / 10.0);
            }
        }
    }
}

fn apply_diff5_to_midway_data(
    md: &mut MidwayData,
    summary: &SummaryFile,
    offers: &OffersPool,
) -> Result<BakeReport, String> {
    let item_clone = md.items.clone();
    let item_map: HashMap<&str, &MidwayItem> =
        item_clone.iter().map(|i| (i.id.as_str(), i)).collect();
    let zh_to_id: HashMap<&str, &str> = item_clone
        .iter()
        .map(|i| (i.zh.as_str(), i.id.as_str()))
        .collect();

    let mut report = BakeReport {
        hero_archs_kept: 0,
        hidden_archs: Vec::new(),
        hero_kits: 0,
        neutral_kits: 0,
        fallback_kits: 0,
        total_transitions: 0,
    };

    for hero in &mut md.heroes {
        // First update Diff-5 cleared-run stats from summary.json on every archetype
        for arch in &mut hero.build_archetypes {
            if let Some(sa) = summary.archetypes.get(&arch.id) {
                arch.sample_n = sa.n;
                arch.full6_n = sa.six_slot_n;

                let (kits, fb) = build_filtered_kits(sa, &item_map, &zh_to_id);
                if fb {
                    report.fallback_kits += 1;
                }
                let mut top_kit_tree = HashSet::new();
                if let Some(first_kit) = kits.first() {
                    for id in &first_kit.items {
                        collect_recursive_components(id, &item_map, &mut top_kit_tree);
                    }
                }
                arch.transitions =
                    build_filtered_transitions(&hero.npc, sa, &top_kit_tree, &item_map, offers);
                arch.kits = kits;
                arch.item_timings = build_timings(sa, &item_map);

                // Update opening skill order from top cleared-run 3-skill opening while keeping tail
                if let Some(best_sk) = sa.skill3.iter().filter(|s| s.n >= 10).max_by(|a, b| {
                    a.n.cmp(&b.n).then_with(|| b.order.cmp(&a.order))
                }) {
                    let prefix: Vec<String> = best_sk
                        .order
                        .split("->")
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if prefix.len() == 3 {
                        if arch.skill_order.len() >= 3 {
                            arch.skill_order[0] = prefix[0].clone();
                            arch.skill_order[1] = prefix[1].clone();
                            arch.skill_order[2] = prefix[2].clone();
                        } else {
                            arch.skill_order = prefix;
                        }
                    }
                }

                merge_dialogs_and_scrolls(
                    sa,
                    &mut arch.aug_stats,
                    &mut arch.souv_stats,
                    &mut arch.visitor_stats,
                    &mut arch.lto_stats,
                    &item_map,
                );
            }
        }

        // Compute archetype cleared-run share and sort by (clear_count DESC, id ASC)
        let tot_n: u32 = hero
            .build_archetypes
            .iter()
            .map(|a| a.sample_n)
            .sum::<u32>()
            .max(1);
        for arch in &mut hero.build_archetypes {
            arch.clear_share = round1_f32(100.0 * arch.sample_n as f64 / tot_n as f64);
            report.hero_kits += arch.kits.len();
            report.total_transitions += arch.transitions.len();
        }
        hero.build_archetypes
            .sort_by(|a, b| b.sample_n.cmp(&a.sample_n).then_with(|| a.id.cmp(&b.id)));
        if hero.build_archetypes.is_empty() {
            return Err(format!("Hero {} ended up with 0 archetypes!", hero.npc));
        }
        report.hero_archs_kept += hero.build_archetypes.len();
        let default_role = hero
            .build_archetypes
            .first()
            .map(|a| a.role_archetype)
            .or_else(|| hero.archetypes.first().copied())
            .unwrap_or(dbt::core::midway::data::Archetype::Physical);
        let default_skills = hero
            .build_archetypes
            .first()
            .map(|a| a.skill_order.clone())
            .unwrap_or_default();

        // Bake standalone secret Aghanim (The Apex Mage) build archetype for this hero
        let agha_id = format!("aghanim:{}", hero.short);
        if let Some(sa) = summary.archetypes.get(&agha_id) {
            let (kits, fb) = build_filtered_kits(sa, &item_map, &zh_to_id);
            if fb {
                report.fallback_kits += 1;
            }
            let mut top_kit_tree = HashSet::new();
            if let Some(first_kit) = kits.first() {
                for id in &first_kit.items {
                    collect_recursive_components(id, &item_map, &mut top_kit_tree);
                }
            }
            let transitions =
                build_filtered_transitions(&hero.npc, sa, &top_kit_tree, &item_map, offers);
            let item_timings = build_timings(sa, &item_map);
            let mut skill_order = default_skills;
            if let Some(best_sk) = sa.skill3.iter().filter(|s| s.n >= 5).max_by(|a, b| {
                a.n.cmp(&b.n).then_with(|| b.order.cmp(&a.order))
            }) {
                let prefix: Vec<String> = best_sk
                    .order
                    .split("->")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                if prefix.len() == 3 {
                    if skill_order.len() >= 3 {
                        skill_order[0] = prefix[0].clone();
                        skill_order[1] = prefix[1].clone();
                        skill_order[2] = prefix[2].clone();
                    } else {
                        skill_order = prefix;
                    }
                }
            }
            let mut aug_stats = BTreeMap::new();
            let mut souv_stats = BTreeMap::new();
            let mut visitor_stats = BTreeMap::new();
            let mut lto_stats = BTreeMap::new();
            merge_dialogs_and_scrolls(
                sa,
                &mut aug_stats,
                &mut souv_stats,
                &mut visitor_stats,
                &mut lto_stats,
                &item_map,
            );

            let core_names: Vec<String> = kits
                .first()
                .map(|k| {
                    k.items
                        .iter()
                        .filter(|id| !item_map.get(id.as_str()).is_some_and(|m| m.is_boots))
                        .take(3)
                        .map(|id| {
                            item_map
                                .get(id.as_str())
                                .map(|m| m.zh.clone())
                                .unwrap_or_else(|| id.clone())
                        })
                        .collect()
                })
                .unwrap_or_default();
            let guide_zh = if core_names.len() >= 3 {
                format!(
                    "阿哈利姆隐藏路线，首关遇拉比克买书留包不吃，成型核心优先做{}、{}与{}，终局交书直面巅峰法师。",
                    core_names[0], core_names[1], core_names[2]
                )
            } else {
                "阿哈利姆隐藏路线，首关遇拉比克买书留包不吃，优先拉满持续输出与生存装，终局交书直面巅峰法师。".to_string()
            };
            let ag_den = (tot_n + sa.n).max(1);
            hero.aghanim_archetype = Some(HeroBuildArchetype {
                id: agha_id,
                name_zh: "阿哈利姆".to_string(),
                role_archetype: default_role,
                clear_share: round1_f32((100.0 * sa.n as f64 / ag_den as f64).min(100.0)),
                sample_n: sa.n,
                full6_n: sa.six_slot_n,
                kits,
                transitions,
                item_timings,
                opening_souvenirs: Vec::new(),
                opening_souvenir_share: BTreeMap::new(),
                opening_souvenir_n: BTreeMap::new(),
                item_stats: BTreeMap::new(),
                aug_stats,
                souv_stats,
                visitor_stats,
                lto_stats,
                skill_order,
                guide_zh: sanitize_zh_copy(&guide_zh),
            });
        }
    }

    // Update all 5 neutral souvenir archetypes (all retained, owned-only visibility in UI)
    for narch in &mut md.neutral_archetypes {
        if let Some(sa) = summary.archetypes.get(&narch.id) {
            narch.sample_n = sa.n;
            narch.full6_n = sa.six_slot_n;

            let (kits, fb) = build_filtered_kits(sa, &item_map, &zh_to_id);
            if fb {
                report.fallback_kits += 1;
            }
            report.neutral_kits += kits.len();
            let mut top_kit_tree = HashSet::new();
            if let Some(first_kit) = kits.first() {
                for id in &first_kit.items {
                    collect_recursive_components(id, &item_map, &mut top_kit_tree);
                }
            }
            narch.transitions =
                build_filtered_transitions("neutral", sa, &top_kit_tree, &item_map, offers);
            narch.kits = kits;
            report.total_transitions += narch.transitions.len();
            narch.item_timings = build_timings(sa, &item_map);

            merge_dialogs_and_scrolls(
                sa,
                &mut narch.aug_stats,
                &mut narch.souv_stats,
                &mut narch.visitor_stats,
                &mut narch.lto_stats,
                &item_map,
            );
        }
    }

    Ok(report)
}

// ==================== Live 8-Thread Diff-5 Streaming Analyzer ====================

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
    #[serde(default, deserialize_with = "de_null_default")]
    scrolls_offered: Vec<Vec<Option<i64>>>,
    #[serde(default, deserialize_with = "de_null_default")]
    scrolls_bought: Vec<Vec<Option<i64>>>,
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

#[derive(Default, Clone, Copy)]
struct WinStat {
    wins_w: u64,
    total_w: u64,
    raw_total: u64,
}
impl WinStat {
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

#[derive(Default)]
struct WorkerOut {
    archs: HashMap<String, LiveArchAgg>,
    aug_totals: HashMap<String, WinStat>,
    aug_item_stats: HashMap<(String, String), WinStat>,
    stats: StreamStats,
    forming_records: Vec<FormingRecord>,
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
    total: WinStat,
    round_reached: [WinStat; 16],
    six_slot: WinStat,
    builds_6slot: HashMap<Vec<String>, WinStat>,
    transitions: HashMap<String, LiveTransitionAgg>,
    item_timings: HashMap<String, ([u64; 16], WinStat, WinStat, WinStat)>,
    skill3: HashMap<String, WinStat>,
    dialogs: HashMap<(String, String), OfferStat>,
    scrolls: HashMap<String, OfferStat>,
    lto: HashMap<String, OfferStat>,
}

impl LiveArchAgg {
    fn merge(&mut self, o: Self) {
        self.total.merge(&o.total);
        for i in 0..16 {
            self.round_reached[i].merge(&o.round_reached[i]);
        }
        self.six_slot.merge(&o.six_slot);
        for (k, v) in o.builds_6slot {
            self.builds_6slot.entry(k).or_default().merge(&v);
        }
        for (k, tr) in o.transitions {
            self.transitions.entry(k).or_default().merge(&tr);
        }
        for (k, (fh, er, md, lt)) in o.item_timings {
            let e = self.item_timings.entry(k).or_insert_with(|| {
                ([0; 16], WinStat::default(), WinStat::default(), WinStat::default())
            });
            for i in 0..16 {
                e.0[i] += fh[i];
            }
            e.1.merge(&er);
            e.2.merge(&md);
            e.3.merge(&lt);
        }
        for (k, v) in o.skill3 {
            self.skill3.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.dialogs {
            self.dialogs.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.scrolls {
            self.scrolls.entry(k).or_default().merge(&v);
        }
        for (k, v) in o.lto {
            self.lto.entry(k).or_default().merge(&v);
        }
    }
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

fn run_live_diff5_stream(md: &MidwayData) -> Result<(SummaryFile, Vec<FormingRecord>), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(120))
        .build();

    let item_ids_raw: HashMap<String, String> = agent
        .get(ITEM_IDS_URL)
        .set("User-Agent", "DBT-xtask/0.5")
        .call()
        .map_err(|e| format!("fetch item_ids.json: {e}"))?
        .into_json()
        .map_err(|e| format!("parse item_ids.json: {e}"))?;
    let item_ids: HashMap<i64, String> = item_ids_raw
        .into_iter()
        .filter_map(|(k, v)| k.parse::<i64>().ok().map(|id| (id, v)))
        .collect();

    let meta: ReleaseMeta = agent
        .get(RELEASE_API_URL)
        .set("User-Agent", "DBT-xtask/0.5")
        .call()
        .map_err(|e| format!("fetch release meta: {e}"))?
        .into_json()
        .map_err(|e| format!("parse release meta: {e}"))?;
    let assets: Vec<ReleaseAsset> = meta
        .assets
        .into_iter()
        .filter(|a| a.name.ends_with(".jsonl.gz"))
        .collect();
    println!(
        "Live Diff 5..=8 weighted streaming {} shards ({} threads)...",
        assets.len(),
        WORKER_THREADS
    );

    // Precompute lookup maps
    let finished_set: HashSet<String> = md
        .items
        .iter()
        .filter(|it| it.is_boots || it.category == ItemCategory::Antique || (!it.recipes.is_empty() && it.cost >= 1400))
        .map(|it| it.id.clone())
        .collect();
    let valid_shop_items: HashSet<String> = md
        .items
        .iter()
        .filter(|it| is_valid_shop_equipment(it))
        .map(|it| it.id.clone())
        .collect();
    let item_pool_affixes: HashSet<String> = md
        .affixes
        .iter()
        .filter(|a| a.pool == "Item")
        .map(|a| a.short.clone())
        .collect();
    let classifier = Arc::new(HeroArchClassifier::from_midway_data(md));
    let item_cost_map: Arc<HashMap<String, i32>> = Arc::new(
        md.items
            .iter()
            .map(|it| (it.id.clone(), it.cost))
            .collect(),
    );

    let queue = Arc::new(Mutex::new(VecDeque::from(assets)));
    let seen_matches = Arc::new(Mutex::new(HashSet::<String>::new()));
    let finished_set = Arc::new(finished_set);
    let valid_shop_items = Arc::new(valid_shop_items);
    let item_pool_affixes = Arc::new(item_pool_affixes);
    let item_ids = Arc::new(item_ids);

    let mut handles = Vec::new();
    for _ in 0..WORKER_THREADS {
        let q = Arc::clone(&queue);
        let seen = Arc::clone(&seen_matches);
        let fin = Arc::clone(&finished_set);
        let vsi = Arc::clone(&valid_shop_items);
        let ipa = Arc::clone(&item_pool_affixes);
        let cls = Arc::clone(&classifier);
        let costs = Arc::clone(&item_cost_map);
        let iids = Arc::clone(&item_ids);
        let ag = agent.clone();
        handles.push(thread::spawn(move || -> WorkerOut {
            let mut out = WorkerOut::default();
            loop {
                let asset = { q.lock().unwrap().pop_front() };
                let Some(asset) = asset else { break };
                let Ok(resp) = ag
                    .get(&asset.browser_download_url)
                    .set("User-Agent", "DBT-xtask/0.5")
                    .call()
                else {
                    continue;
                };
                let mut dec = GzDecoder::new(resp.into_reader());
                let mut text = String::new();
                if dec.read_to_string(&mut text).is_err() {
                    continue;
                }
                for line in text.lines() {
                    if line.trim().is_empty() {
                        continue;
                    }
                    let Ok(m) = serde_json::from_str::<RawMatch>(line) else {
                        continue;
                    };
                    let Some(diff) = m.difficulty else {
                        continue;
                    };
                    if diff >= 9 {
                        out.stats.skipped_diff9_plus += 1;
                        continue;
                    }
                    let Some(weight) = difficulty_weight_x10(diff) else {
                        continue;
                    };
                    let mid = m.match_id.to_string();
                    if !mid.is_empty() && !seen.lock().unwrap().insert(mid) {
                        continue;
                    }
                    let is_agha_run = diff >= 6
                        && m.players.iter().any(|pl| {
                            pl.dialogs.iter().any(|d| {
                                d.npc == "Rubick"
                                    && (d.round == Some(1)
                                        || d.offered.iter().any(|o| {
                                            matches!(
                                                o.key().as_deref(),
                                                Some("give_item")
                                                    | Some("buy_item_dark_carnival_tome_of_aghanim")
                                            )
                                        })
                                        || matches!(
                                            d.picked.as_ref().and_then(|o| o.key()).as_deref(),
                                            Some("give_item")
                                                | Some("buy_item_dark_carnival_tome_of_aghanim")
                                        ))
                            }) || pl.rounds.values().any(|r| {
                                r.items
                                    .iter()
                                    .any(|it| it.item == "item_dark_carnival_tome_of_aghanim")
                            })
                        });
                    let diff_idx = (diff - 5) as usize;
                    if is_agha_run {
                        out.stats.agha_filtered_by_diff[diff_idx] += 1;
                    } else {
                        out.stats.regular_matches_by_diff[diff_idx] += 1;
                    }
                    let win = m.winner == Some(2);
                    for p in &m.players {
                        let Some(fs_st) = &p.final_state else { continue };
                        let final_items: Vec<&str> = fs_st
                            .items
                            .iter()
                            .map(|s| canonical_item_id(s.item.as_str()))
                            .filter(|s| !s.is_empty())
                            .collect();
                        let final_augs: Vec<&str> = fs_st
                            .items
                            .iter()
                            .flat_map(|s| s.sockets.iter())
                            .filter_map(|sk| sk.augment.as_deref())
                            .map(|a| a.trim_start_matches(AUG_PREFIX))
                            .collect();
                        let final_relics: Vec<&str> = fs_st
                            .relics
                            .iter()
                            .filter_map(|r| r.relic.as_deref())
                            .map(|r| r.trim_start_matches(REL_PREFIX))
                            .collect();

                        // Record real (item_id x augment_id) socket synergy ONLY on cleared regular Diff 5..=8 runs
                        if !is_agha_run && win {
                            for slot_item in &fs_st.items {
                                let cid = canonical_item_id(slot_item.item.as_str());
                                if !vsi.contains(cid) {
                                    continue;
                                }
                                for sk in &slot_item.sockets {
                                    let Some(raw_aug) = sk.augment.as_deref() else {
                                        continue;
                                    };
                                    let aug_short = raw_aug.trim_start_matches(AUG_PREFIX);
                                    if !ipa.contains(aug_short) {
                                        continue;
                                    }
                                    out.aug_totals
                                        .entry(aug_short.to_string())
                                        .or_default()
                                        .add_w(true, weight);
                                    out.aug_item_stats
                                        .entry((aug_short.to_string(), cid.to_string()))
                                        .or_default()
                                        .add_w(true, weight);
                                }
                            }
                        }

                        // Classify target archetypes (Diff 5..=8 regular/neutral vs Diff 6..=8 Aghanim route)
                        let mut target_archs = Vec::new();
                        let mut hero_arch_id: Option<String> = None;
                        let mut neutral_relics: Vec<String> = Vec::new();
                        if is_agha_run {
                            let hshort = p.hero.trim_start_matches("npc_dota_hero_");
                            if !hshort.is_empty() {
                                target_archs.push(format!("aghanim:{hshort}"));
                            }
                        } else {
                            if let Some(aid) = cls.classify(&p.hero, &final_items, &final_augs) {
                                hero_arch_id = Some(aid.clone());
                                target_archs.push(aid);
                            }
                            for (short, _) in NEUTRAL_ARCHS {
                                if final_relics.contains(&short) {
                                    neutral_relics.push(short.to_string());
                                    target_archs.push(format!("neutral:{short}"));
                                }
                            }
                        }

                        // Record forming-domain observation (`d >= 5 && |fi_p| >= 5`, finished items only)
                        let mut dedup_fi: Vec<String> = Vec::with_capacity(final_items.len());
                        for &cid in &final_items {
                            if fin.contains(cid) && !dedup_fi.iter().any(|x| x == cid) {
                                dedup_fi.push(cid.to_string());
                            }
                        }
                        if dedup_fi.len() >= 5 {
                            let nw = p
                                .net_worth
                                .or(p.nw)
                                .or(fs_st.net_worth)
                                .or(fs_st.nw)
                                .unwrap_or_else(|| {
                                    dedup_fi
                                        .iter()
                                        .map(|id| costs.get(id).copied().unwrap_or(0))
                                        .sum()
                                });
                            out.forming_records.push(FormingRecord {
                                hero_npc: p.hero.clone(),
                                win,
                                nw,
                                final_items: dedup_fi,
                                hero_arch_id,
                                is_agha_run,
                                neutral_relics,
                            });
                        }

                        // Finished 6-slot kit
                        let mut fin6: Vec<String> = final_items
                            .iter()
                            .filter(|&&it| fin.contains(it))
                            .map(|s| s.to_string())
                            .collect();
                        fin6.sort();
                        let is_full6 = fin6.len() == 6;

                        // First/last round per item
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
                        let final_set: HashSet<&str> = final_items.iter().copied().collect();

                        // Aggregate archetype/kit/skill stats strictly on cleared runs (`w == 1`)
                        if !win {
                            continue;
                        }
                        for aid in &target_archs {
                            let agg = out.archs.entry(aid.clone()).or_default();
                            agg.total.add_w(win, weight);
                            let max_r = (m.max_round as usize).min(15);
                            for r in 0..=max_r {
                                agg.round_reached[r].add_w(win, weight);
                            }
                            if is_full6 {
                                agg.six_slot.add_w(win, weight);
                                agg.builds_6slot
                                    .entry(fin6.clone())
                                    .or_default()
                                    .add_w(win, weight);
                            }
                            // Unbiased early-item tracking (zero future peeking):
                            // Every match that bought `it` at fr <= 7 is counted in `all_holders`
                            // regardless of win/loss, survival round, or whether sold later.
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
                            }
                            for (it, &fr) in &first_r {
                                if fin.contains(it) {
                                    let e = agg.item_timings.entry(it.clone()).or_insert_with(|| {
                                        ([0; 16], WinStat::default(), WinStat::default(), WinStat::default())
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
                            }
                            if p.skill_order.len() >= 3 {
                                let sk = format!(
                                    "{} -> {} -> {}",
                                    p.skill_order[0], p.skill_order[1], p.skill_order[2]
                                );
                                agg.skill3.entry(sk).or_default().add_w(win, weight);
                            }
                            for d in &p.dialogs {
                                let picked_key = d.picked.as_ref().and_then(|x| x.key());
                                let mut seen_opt = HashSet::new();
                                for opt in &d.offered {
                                    let Some(k) = opt.key() else { continue };
                                    if !seen_opt.insert(k.clone()) {
                                        continue;
                                    }
                                    let st = agg
                                        .dialogs
                                        .entry((d.npc.clone(), k.clone()))
                                        .or_default();
                                    if picked_key.as_deref() == Some(k.as_str()) {
                                        st.bought.add_w(win, weight);
                                    } else {
                                        st.not_bought.add_w(win, weight);
                                    }
                                }
                            }
                            for sr in &p.shop {
                                let mut bought_sc = HashSet::new();
                                for row in &sr.scrolls_bought {
                                    for x in row.iter().flatten() {
                                        bought_sc.insert(*x);
                                    }
                                }
                                let mut seen_sc = HashSet::new();
                                for row in &sr.scrolls_offered {
                                    for x in row.iter().flatten() {
                                        if !seen_sc.insert(*x) {
                                            continue;
                                        }
                                        if let Some(name) = iids.get(x) {
                                            let st = agg.scrolls.entry(name.clone()).or_default();
                                            if bought_sc.contains(x) {
                                                st.bought.add_w(win, weight);
                                            } else {
                                                st.not_bought.add_w(win, weight);
                                            }
                                        }
                                    }
                                }
                                let bought_lto: HashSet<i64> =
                                    sr.lto_bought.iter().flatten().copied().collect();
                                let mut seen_lto = HashSet::new();
                                for x in sr.lto_offered.iter().flatten() {
                                    if !seen_lto.insert(*x) {
                                        continue;
                                    }
                                    if let Some(name) = iids.get(x) {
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
                    }
                }
            }
            out
        }));
    }

    let mut merged: HashMap<String, LiveArchAgg> = HashMap::new();
    let mut merged_aug_totals: HashMap<String, WinStat> = HashMap::new();
    let mut merged_aug_items: HashMap<(String, String), WinStat> = HashMap::new();
    let mut forming_records: Vec<FormingRecord> = Vec::new();
    let mut stream_stats = StreamStats::default();
    for h in handles {
        let local = h.join().map_err(|_| "worker thread panicked".to_string())?;
        for (k, v) in local.archs {
            merged.entry(k).or_default().merge(v);
        }
        for (k, v) in local.aug_totals {
            merged_aug_totals.entry(k).or_default().merge(&v);
        }
        for (k, v) in local.aug_item_stats {
            merged_aug_items.entry(k).or_default().merge(&v);
        }
        forming_records.extend(local.forming_records);
        for i in 0..4 {
            stream_stats.regular_matches_by_diff[i] += local.stats.regular_matches_by_diff[i];
            stream_stats.agha_filtered_by_diff[i] += local.stats.agha_filtered_by_diff[i];
        }
        stream_stats.skipped_diff9_plus += local.stats.skipped_diff9_plus;
    }

    // Build SummaryFile from merged live aggregates
    let mut arch_meta: HashMap<String, (String, String, String)> = HashMap::new();
    for h in &md.heroes {
        for a in &h.build_archetypes {
            arch_meta.insert(
                a.id.clone(),
                (h.npc.clone(), a.name_zh.clone(), a.role_archetype.key().to_string()),
            );
        }
        let default_role = h
            .build_archetypes
            .first()
            .map(|a| a.role_archetype.key())
            .unwrap_or("physical");
        arch_meta.insert(
            format!("aghanim:{}", h.short),
            (h.npc.clone(), "阿哈利姆".to_string(), default_role.to_string()),
        );
    }
    for (short, zh) in NEUTRAL_ARCHS {
        arch_meta.insert(
            format!("neutral:{short}"),
            ("neutral".to_string(), zh.to_string(), "neutral".to_string()),
        );
    }

    let mut out_archs = BTreeMap::new();
    for (aid, agg) in merged {
        let (hero, name_zh, role) = arch_meta
            .get(&aid)
            .cloned()
            .unwrap_or_else(|| ("unknown".into(), aid.clone(), "physical".into()));
        let f6n = agg.six_slot.raw_total as u32;
        let f6w = agg.six_slot.total_w;
        let f6wr = agg.six_slot.wr();

        // 4/6 overlap clustering (weighted priority, raw_total for sample counts)
        let mut variants: Vec<(Vec<String>, WinStat)> = agg.builds_6slot.into_iter().collect();
        variants.sort_by(|a, b| b.1.total_w.cmp(&a.1.total_w));
        let mut clusters: Vec<(Vec<String>, WinStat, HashMap<String, u64>)> = Vec::new();
        for (items, st) in variants {
            let mut best_c = None;
            for (ci, (rep, _, _)) in clusters.iter().enumerate() {
                let ov = items.iter().filter(|x| rep.contains(x)).count();
                if ov >= 4 {
                    best_c = Some(ci);
                    break;
                }
            }
            if let Some(ci) = best_c {
                clusters[ci].1.merge(&st);
                let rep = clusters[ci].0.clone();
                for it in &items {
                    if !rep.contains(it) {
                        *clusters[ci].2.entry(it.clone()).or_insert(0) += st.total_w;
                    }
                }
            } else {
                clusters.push((items, st, HashMap::new()));
            }
        }
        clusters.sort_by(|a, b| b.1.total_w.cmp(&a.1.total_w));
        let builds_6slot: Vec<SummaryKit> = clusters
            .into_iter()
            .take(16)
            .map(|(rep, st, swaps)| {
                let mut sw: Vec<(String, u64)> = swaps.into_iter().collect();
                sw.sort_by(|a, b| b.1.cmp(&a.1));
                let flex_swaps = sw.into_iter().take(3).map(|(k, c)| format!("{k}({c})")).collect();
                let wr = st.wr();
                SummaryKit {
                    canonical_items: rep,
                    cluster_n: st.raw_total as u32,
                    cluster_wr: wr,
                    share_pct: if f6w > 0 { st.total_w as f64 * 100.0 / f6w as f64 } else { 0.0 },
                    wr_delta_vs_arch_6slot: wr - f6wr,
                    flex_swaps,
                }
            })
            .collect();

        let agg_total_w = agg.total.total_w;
        let transitions: Vec<SummaryTransition> = agg
            .transitions
            .into_iter()
            .filter(|(_, tr)| tr.all_holders.raw_total >= 40 && agg_total_w > 0)
            .map(|(it, tr)| {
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
                    agg.total.wr()
                };
                let replace_rate_pct = if tr.late_holders_w > 0 {
                    tr.late_replaced_w as f64 * 100.0 / tr.late_holders_w as f64
                } else {
                    0.0
                };
                let pick_share_pct = tr.all_holders.total_w as f64 * 100.0 / agg_total_w as f64;
                SummaryTransition {
                    item: it,
                    delta_pct: tr.all_holders.wr() - matched_baseline_wr,
                    replace_rate_pct,
                    pick_share_pct,
                    buy_p50: hist_percentile(&tr.buy_hist_all, 0.5),
                    sell_p50: hist_percentile(&tr.sell_hist_replaced, 0.5),
                    n: tr.all_holders.raw_total as u32,
                }
            })
            .collect();

        let item_timings: Vec<SummaryTiming> = agg
            .item_timings
            .into_iter()
            .filter(|(_, (fh, _, _, _))| fh.iter().sum::<u64>() >= 200)
            .map(|(it, (fh, er, md_s, lt))| SummaryTiming {
                item: it,
                p25: hist_percentile(&fh, 0.25),
                p50: hist_percentile(&fh, 0.50),
                p75: hist_percentile(&fh, 0.75),
                r11_early_wr: er.wr(),
                r11_mid_wr: md_s.wr(),
                r11_late_wr: lt.wr(),
            })
            .collect();

        let mut skill3: Vec<SummarySkill3> = agg
            .skill3
            .into_iter()
            .map(|(order, ws)| SummarySkill3 {
                order,
                n: ws.raw_total as u32,
                wr: ws.wr(),
            })
            .collect();
        skill3.sort_by(|a, b| b.n.cmp(&a.n));
        skill3.truncate(5);

        let dialogs: Vec<SummaryDialog> = agg
            .dialogs
            .into_iter()
            .filter(|(_, st)| st.bought.raw_total >= 15 && st.not_bought.raw_total >= 15)
            .map(|((npc, option), st)| SummaryDialog {
                npc,
                option,
                delta: st.bought.wr() - st.not_bought.wr(),
                picked_n: st.bought.raw_total as u32,
                not_picked_n: st.not_bought.raw_total as u32,
            })
            .collect();

        let scrolls: Vec<SummaryScroll> = agg
            .scrolls
            .into_iter()
            .filter(|(_, st)| st.bought.raw_total >= 15 && st.not_bought.raw_total >= 15)
            .map(|(affix, st)| SummaryScroll {
                affix,
                delta: st.bought.wr() - st.not_bought.wr(),
                bought_n: st.bought.raw_total as u32,
            })
            .collect();

        let lto: Vec<SummaryLto> = agg
            .lto
            .into_iter()
            .filter(|(_, st)| st.bought.raw_total >= 15 && st.not_bought.raw_total >= 15)
            .map(|(item, st)| SummaryLto {
                item,
                delta: st.bought.wr() - st.not_bought.wr(),
                bought_n: st.bought.raw_total as u32,
            })
            .collect();

        out_archs.insert(
            aid,
            SummaryArch {
                hero,
                name_zh,
                role,
                n: agg.total.raw_total as u32,
                wr: agg.total.wr(),
                six_slot_n: f6n,
                six_slot_wr: f6wr,
                builds_6slot,
                transitions,
                item_timings,
                skill3,
                dialogs,
                scrolls,
                lto,
            },
        );
    }

    // Build compact empirical cleared-run `(augment_short -> compatible items)` synergy table
    let mut augment_item_synergy: BTreeMap<String, Vec<AugmentItemSynergy>> = BTreeMap::new();
    let mut grouped_aug_items: BTreeMap<String, Vec<(String, WinStat)>> = BTreeMap::new();
    for ((aug_short, item_id), st) in merged_aug_items {
        if st.raw_total >= 5 {
            grouped_aug_items
                .entry(aug_short)
                .or_default()
                .push((item_id, st));
        }
    }
    for (aug_short, entries) in grouped_aug_items {
        let Some(tot) = merged_aug_totals.get(&aug_short) else {
            continue;
        };
        if tot.total_w == 0 {
            continue;
        }
        let mut list: Vec<AugmentItemSynergy> = entries
            .into_iter()
            .map(|(item_id, st)| {
                let pick_pct = st.total_w as f64 * 100.0 / tot.total_w as f64;
                AugmentItemSynergy {
                    item_id,
                    pick_pct: round2_f32(pick_pct),
                    sample_n: st.raw_total as u32,
                }
            })
            .collect();
        list.sort_by(|a, b| {
            b.sample_n
                .cmp(&a.sample_n)
                .then_with(|| b.pick_pct.total_cmp(&a.pick_pct))
                .then_with(|| a.item_id.cmp(&b.item_id))
        });
        list.truncate(45);
        if !list.is_empty() {
            augment_item_synergy.insert(aug_short, list);
        }
    }

    Ok((
        SummaryFile {
            stream_stats,
            archetypes: out_archs,
            augment_item_synergy,
        },
        forming_records,
    ))
}

// ==================== Counterfactual Kit-LOO & Miss-Drop Engine ====================

const WORK_LOCAL_LEAN_PATH: &str = "/Users/rin/.rin/work/fulcrum/high_diff_lean.jsonl.gz";

struct ArchClassifierEntry {
    id: String,
    role: String,
    item_pr: HashMap<String, f64>,
    aug_weight: HashMap<String, f64>,
}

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
                        // Internal symmetric classifier priors for Lina's dual Fiery Soul split
                        // (never persisted into `arch.item_stats`). Replace item_pr & clear
                        // asymmetric legacy aug_weight so classification is 100% symmetric and
                        // idempotent across re-bakes.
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
                        } else {
                            let pr = a
                                .item_stats
                                .iter()
                                .map(|(k, st)| (k.clone(), st.pick_rate as f64))
                                .collect();
                            let aw = a
                                .aug_stats
                                .iter()
                                .map(|(k, &v)| {
                                    let w = if md.schema_version >= 4 {
                                        (v as f64 / 100.0).clamp(0.0, 1.0)
                                    } else {
                                        (v as f64 / 15.0).clamp(-0.9, 2.0) + 1.0
                                    };
                                    (k.clone(), w)
                                })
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

/// Unified forming-domain (`d >= 5 && |fi_p| >= 5`) observation shared by `--local-lean` and `--live`.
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

#[derive(Debug, Deserialize)]
struct LeanMatchRow {
    d: i32,
    w: u8,
    p: Vec<LeanPlayerRow>,
}

#[derive(Debug, Deserialize)]
struct LeanPlayerRow {
    h: String,
    #[serde(default)]
    fi: Vec<String>,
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

/// Lossless v3 -> v4 cleared-count conversion of existing 288-shard archetypes, 6-slot kits
/// (including 31 Aghanim routes and 5 neutral archetypes), and `augment_item_synergy`.
/// Uses `raw_val` (raw v3 JSON) to read legacy `win_rate` / `raw_win_rate` / `full6_mean_wr`
/// without keeping dead win-rate fields on `MidwayData` runtime structs.
fn convert_v3_winrate_data_to_cleared_counts(md: &mut MidwayData, raw_val: &serde_json::Value) {
    let conv_arch_val = |arch: &mut HeroBuildArchetype, aval: &serde_json::Value| {
        let arch_wr = aval
            .get("win_rate")
            .and_then(|v| v.as_f64())
            .unwrap_or(50.0)
            .clamp(0.0, 100.0);
        let f6_wr = aval
            .get("full6_mean_wr")
            .and_then(|v| v.as_f64())
            .filter(|&w| w > 0.0)
            .unwrap_or(arch_wr)
            .clamp(0.0, 100.0);
        arch.sample_n = ((arch.sample_n as f64) * (arch_wr / 100.0)).round().max(0.0) as u32;
        arch.full6_n = ((arch.full6_n as f64) * (f6_wr / 100.0)).round().max(0.0) as u32;
        if let Some(kvals) = aval.get("kits").and_then(|v| v.as_array()) {
            for (k, kv) in arch.kits.iter_mut().zip(kvals.iter()) {
                let k_wr = kv
                    .get("raw_win_rate")
                    .and_then(|v| v.as_f64())
                    .or_else(|| kv.get("win_rate").and_then(|v| v.as_f64()))
                    .unwrap_or(f6_wr)
                    .clamp(0.0, 100.0);
                k.sample_n = ((k.sample_n as f64) * (k_wr / 100.0)).round().max(0.0) as u32;
            }
        }
    };

    if let Some(hvals) = raw_val.get("heroes").and_then(|v| v.as_array()) {
        let hero_vmap: HashMap<&str, &serde_json::Value> = hvals
            .iter()
            .filter_map(|hv| hv.get("npc").and_then(|s| s.as_str()).map(|npc| (npc, hv)))
            .collect();
        for hero in &mut md.heroes {
            let Some(&hv) = hero_vmap.get(hero.npc.as_str()) else {
                continue;
            };
            if let Some(avals) = hv.get("build_archetypes").and_then(|v| v.as_array()) {
                let arch_vmap: HashMap<&str, &serde_json::Value> = avals
                    .iter()
                    .filter_map(|av| av.get("id").and_then(|s| s.as_str()).map(|id| (id, av)))
                    .collect();
                for arch in &mut hero.build_archetypes {
                    if let Some(&av) = arch_vmap.get(arch.id.as_str()) {
                        conv_arch_val(arch, av);
                    }
                }
            }
            if let (Some(ag), Some(agv)) = (hero.aghanim_archetype.as_mut(), hv.get("aghanim_archetype")) {
                if !agv.is_null() {
                    conv_arch_val(ag, agv);
                }
            }
        }
    }

    if let Some(nvals) = raw_val.get("neutral_archetypes").and_then(|v| v.as_array()) {
        let nvmap: HashMap<&str, &serde_json::Value> = nvals
            .iter()
            .filter_map(|nv| nv.get("id").and_then(|s| s.as_str()).map(|id| (id, nv)))
            .collect();
        for narch in &mut md.neutral_archetypes {
            let Some(&nv) = nvmap.get(narch.id.as_str()) else {
                continue;
            };
            let n_wr = nv
                .get("r0_win_rate")
                .and_then(|v| v.as_f64())
                .unwrap_or(50.0)
                .clamp(0.0, 100.0);
            let f6_wr = nv
                .get("full6_mean_wr")
                .and_then(|v| v.as_f64())
                .filter(|&w| w > 0.0)
                .unwrap_or(n_wr)
                .clamp(0.0, 100.0);
            narch.sample_n = ((narch.sample_n as f64) * (n_wr / 100.0)).round().max(0.0) as u32;
            narch.full6_n = ((narch.full6_n as f64) * (f6_wr / 100.0)).round().max(0.0) as u32;
            if let Some(kvals) = nv.get("kits").and_then(|v| v.as_array()) {
                for (k, kv) in narch.kits.iter_mut().zip(kvals.iter()) {
                    let k_wr = kv
                        .get("raw_win_rate")
                        .and_then(|v| v.as_f64())
                        .or_else(|| kv.get("win_rate").and_then(|v| v.as_f64()))
                        .unwrap_or(f6_wr)
                        .clamp(0.0, 100.0);
                    k.sample_n = ((k.sample_n as f64) * (k_wr / 100.0)).round().max(0.0) as u32;
                }
            }
        }
    }

    if let Some(syn_map) = raw_val
        .get("augment_item_synergy")
        .and_then(|v| v.as_object())
    {
        for (aug_short, list) in &mut md.augment_item_synergy {
            let wr_by_item: HashMap<&str, f64> = syn_map
                .get(aug_short)
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|e| {
                            let id = e.get("item_id")?.as_str()?;
                            let wr = e.get("win_rate")?.as_f64()?;
                            Some((id, wr.clamp(0.0, 100.0)))
                        })
                        .collect()
                })
                .unwrap_or_default();
            for entry in list.iter_mut() {
                let wr = wr_by_item.get(entry.item_id.as_str()).copied().unwrap_or(50.0);
                entry.sample_n = ((entry.sample_n as f64) * (wr / 100.0)).round().max(0.0) as u32;
            }
            let tot_clear: u64 = list.iter().map(|e| e.sample_n as u64).sum::<u64>().max(1);
            for entry in list.iter_mut() {
                entry.pick_pct = round2_f32(100.0 * entry.sample_n as f64 / tot_clear as f64);
            }
            list.sort_by(|a, b| {
                b.sample_n
                    .cmp(&a.sample_n)
                    .then_with(|| b.pick_pct.total_cmp(&a.pick_pct))
                    .then_with(|| a.item_id.cmp(&b.item_id))
            });
        }
    }
}

struct LeanClearedSummary {
    cleared_matches: u64,
    cleared_players: u64,
    heroes_updated: usize,
    hero_archs_updated: usize,
    neutral_archs_updated: usize,
}

/// Recompute ALL cleared-pool (`d >= 5 && w == 1`) counts & shares across all 31 heroes
/// and 5 neutral archetypes from `/Users/rin/.rin/work/fulcrum/high_diff_lean.jsonl.gz`:
/// - Hero `clear_count`, `clear_share`, pairwise `team_pairs` co-clear counts, `global_items`
/// - Per-archetype `item_stats` (ALL `C >= 1`, zero `n>=5` cutoff), `aug_stats` (`S_aug`),
///   `souv_stats` (`S_souv`), `skill_order` (top cleared 10-skill sequence), `opening_souvenirs`
/// - Per-neutral `clear_share`, `hero_clear_shares`, `hero_clear_counts`, `item_stats`, `aug_stats`, `souv_stats`
fn recompute_cleared_pool_from_lean(
    md: &mut MidwayData,
    lean_path: &Path,
    classifier: &HeroArchClassifier,
) -> Result<LeanClearedSummary, String> {
    let recommendable_items: HashSet<String> = md
        .items
        .iter()
        .filter(|it| it.is_recommendable())
        .map(|it| it.id.clone())
        .collect();
    let valid_affixes: HashSet<String> = md.affixes.iter().map(|a| a.short.clone()).collect();
    let valid_souvs: HashSet<String> = md.souvenirs.iter().map(|s| s.short.clone()).collect();
    let neutral_set: HashSet<&str> = NEUTRAL_ARCHS.iter().map(|(s, _)| *s).collect();

    let mut cleared_matches = 0u64;
    let mut cleared_players = 0u64;
    let mut hero_c: HashMap<String, u32> = HashMap::new();
    let mut pair_c: HashMap<(String, String), u32> = HashMap::new();
    let mut global_item_c: HashMap<String, u32> = HashMap::new();
    let mut hero_item_c: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let mut hero_aug_c: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let mut hero_souv_c: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let mut hero_dp_c: HashMap<String, HashMap<String, u32>> = HashMap::new();

    let mut arch_c: HashMap<String, u32> = HashMap::new();
    let mut arch_item_c: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let mut arch_aug_c: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let mut arch_souv_c: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let mut arch_dp_c: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let mut arch_skill10_c: HashMap<String, HashMap<Vec<String>, u32>> = HashMap::new();

    let mut neut_c: HashMap<String, u32> = HashMap::new();
    let mut neut_hero_c: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let mut neut_item_c: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let mut neut_aug_c: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let mut neut_souv_c: HashMap<String, HashMap<String, u32>> = HashMap::new();

    let file = fs::File::open(lean_path)
        .map_err(|e| format!("open local lean {}: {e}", lean_path.display()))?;
    let reader = BufReader::new(GzDecoder::new(file));

    for (line_idx, line_res) in reader.lines().enumerate() {
        let line = line_res
            .map_err(|e| format!("read {} line {}: {e}", lean_path.display(), line_idx + 1))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let m: LeanMatchRow = serde_json::from_str(trimmed)
            .map_err(|e| format!("parse {} line {}: {e}", lean_path.display(), line_idx + 1))?;
        if m.d < 5 || m.w != 1 {
            continue;
        }
        cleared_matches += 1;

        let match_heroes: Vec<String> = m.p.iter().map(|p| p.h.clone()).collect();
        for i in 0..match_heroes.len() {
            for j in (i + 1)..match_heroes.len() {
                let (a, b) = if match_heroes[i] < match_heroes[j] {
                    (match_heroes[i].clone(), match_heroes[j].clone())
                } else {
                    (match_heroes[j].clone(), match_heroes[i].clone())
                };
                if a != b {
                    *pair_c.entry((a, b)).or_insert(0) += 1;
                }
            }
        }

        for p in m.p {
            cleared_players += 1;
            *hero_c.entry(p.h.clone()).or_insert(0) += 1;

            let mut fi_dedup: Vec<String> = Vec::with_capacity(p.fi.len());
            for raw_it in &p.fi {
                let cid = canonical_item_id(raw_it);
                if !cid.is_empty() && !fi_dedup.iter().any(|x| x == cid) {
                    fi_dedup.push(cid.to_string());
                }
            }

            let mut rec_items: Vec<&str> = Vec::new();
            for iid in &fi_dedup {
                if recommendable_items.contains(iid) {
                    rec_items.push(iid.as_str());
                    *global_item_c.entry(iid.clone()).or_insert(0) += 1;
                    *hero_item_c
                        .entry(p.h.clone())
                        .or_default()
                        .entry(iid.clone())
                        .or_insert(0) += 1;
                }
            }

            let mut augs_dedup: Vec<String> = Vec::with_capacity(p.a.len());
            for raw_aug in p.a.keys() {
                let short = raw_aug.trim_start_matches(AUG_PREFIX);
                if !short.is_empty() && !augs_dedup.iter().any(|x| x == short) {
                    augs_dedup.push(short.to_string());
                    if valid_affixes.contains(short) {
                        *hero_aug_c
                            .entry(p.h.clone())
                            .or_default()
                            .entry(short.to_string())
                            .or_insert(0) += 1;
                    }
                }
            }

            let mut souvs_dedup: Vec<String> = Vec::with_capacity(p.s.len() + 1);
            for raw_s in &p.s {
                let short = raw_s.trim_start_matches(REL_PREFIX);
                if !short.is_empty() && !souvs_dedup.iter().any(|x| x == short) {
                    souvs_dedup.push(short.to_string());
                }
            }
            let dp_short = p
                .dp
                .as_deref()
                .map(|s| s.trim_start_matches(REL_PREFIX))
                .filter(|s| !s.is_empty());
            if let Some(dp) = dp_short {
                if !souvs_dedup.iter().any(|x| x == dp) {
                    souvs_dedup.push(dp.to_string());
                }
                *hero_dp_c
                    .entry(p.h.clone())
                    .or_default()
                    .entry(dp.to_string())
                    .or_insert(0) += 1;
            }
            for s in &souvs_dedup {
                if valid_souvs.contains(s) {
                    *hero_souv_c
                        .entry(p.h.clone())
                        .or_default()
                        .entry(s.clone())
                        .or_insert(0) += 1;
                }
            }

            let fi_refs: Vec<&str> = fi_dedup.iter().map(|s| s.as_str()).collect();
            let aug_refs: Vec<&str> = augs_dedup.iter().map(|s| s.as_str()).collect();
            if let Some(aid) = classifier.classify(&p.h, &fi_refs, &aug_refs) {
                *arch_c.entry(aid.clone()).or_insert(0) += 1;
                let a_items = arch_item_c.entry(aid.clone()).or_default();
                for &iid in &rec_items {
                    *a_items.entry(iid.to_string()).or_insert(0) += 1;
                }
                let a_augs = arch_aug_c.entry(aid.clone()).or_default();
                for aug in &augs_dedup {
                    if valid_affixes.contains(aug) {
                        *a_augs.entry(aug.clone()).or_insert(0) += 1;
                    }
                }
                let a_souvs = arch_souv_c.entry(aid.clone()).or_default();
                for s in &souvs_dedup {
                    if valid_souvs.contains(s) {
                        *a_souvs.entry(s.clone()).or_insert(0) += 1;
                    }
                }
                if let Some(dp) = dp_short {
                    *arch_dp_c
                        .entry(aid.clone())
                        .or_default()
                        .entry(dp.to_string())
                        .or_insert(0) += 1;
                }
                let so_clean: Vec<String> = p
                    .so
                    .into_iter()
                    .filter(|sk| !sk.is_empty() && !sk.contains("attribute_bonus"))
                    .take(10)
                    .collect();
                if so_clean.len() >= 3 {
                    *arch_skill10_c
                        .entry(aid)
                        .or_default()
                        .entry(so_clean)
                        .or_insert(0) += 1;
                }
            }

            for (ns, _) in NEUTRAL_ARCHS {
                if souvs_dedup.iter().any(|s| s == ns) {
                    let ns_key = ns.to_string();
                    *neut_c.entry(ns_key.clone()).or_insert(0) += 1;
                    *neut_hero_c
                        .entry(ns_key.clone())
                        .or_default()
                        .entry(p.h.clone())
                        .or_insert(0) += 1;
                    let n_items = neut_item_c.entry(ns_key.clone()).or_default();
                    for &iid in &rec_items {
                        *n_items.entry(iid.to_string()).or_insert(0) += 1;
                    }
                    let n_augs = neut_aug_c.entry(ns_key.clone()).or_default();
                    for aug in &augs_dedup {
                        if valid_affixes.contains(aug) {
                            *n_augs.entry(aug.clone()).or_insert(0) += 1;
                        }
                    }
                    let n_souvs = neut_souv_c.entry(ns_key).or_default();
                    for s in &souvs_dedup {
                        if valid_souvs.contains(s) {
                            *n_souvs.entry(s.clone()).or_insert(0) += 1;
                        }
                    }
                }
            }
        }
    }

    let p_clear_f = cleared_players.max(1) as f64;
    md.global_items.clear();
    for (iid, cnt) in global_item_c {
        let share = round2_f32(100.0 * cnt as f64 / p_clear_f);
        md.global_items.insert(iid, (share, cnt as f32));
    }

    md.team_pairs.clear();
    for ((a, b), cnt) in pair_c {
        md.team_pairs.insert(format!("{a}|{b}"), (cnt as f32, 0.0));
    }

    let mut heroes_updated = 0usize;
    let mut hero_archs_updated = 0usize;
    for hero in &mut md.heroes {
        let ch = hero_c.get(&hero.npc).copied().unwrap_or(0);
        hero.clear_count = ch;
        hero.clear_share = round1_f32(100.0 * ch as f64 / p_clear_f);
        let ch_f = ch.max(1) as f64;
        if ch > 0 {
            heroes_updated += 1;
        }

        hero.item_stats.clear();
        if let Some(m) = hero_item_c.get(&hero.npc) {
            for (iid, &cnt) in m {
                hero.item_stats
                    .insert(iid.clone(), (round2_f32(100.0 * cnt as f64 / ch_f), cnt as f32));
            }
        }
        hero.aug_stats.clear();
        if let Some(m) = hero_aug_c.get(&hero.npc) {
            for (aug, &cnt) in m {
                hero.aug_stats
                    .insert(aug.clone(), (round1_f32(100.0 * cnt as f64 / ch_f), cnt as f32));
            }
        }
        hero.souv_stats.clear();
        if let Some(m) = hero_souv_c.get(&hero.npc) {
            for (s, &cnt) in m {
                hero.souv_stats
                    .insert(s.clone(), (round1_f32(100.0 * cnt as f64 / ch_f), cnt as f32));
            }
        }

        let h_dp_map = hero_dp_c.get(&hero.npc);
        for arch in &mut hero.build_archetypes {
            let Some(&ca) = arch_c.get(&arch.id) else {
                continue;
            };
            if ca == 0 {
                continue;
            }
            hero_archs_updated += 1;
            let ca_f = ca as f64;

            // ALL items with C(h, A, it) >= 1 (zero n>=5 cutoff!)
            let mut new_items = BTreeMap::new();
            if let Some(im) = arch_item_c.get(&arch.id) {
                for (iid, &cnt) in im {
                    if cnt == 0 {
                        continue;
                    }
                    let pr = ((cnt as f64 / ca_f) * 100_000.0).round() as f32 / 100_000.0;
                    new_items.insert(
                        iid.clone(),
                        ArchItemStat {
                            pick_rate: pr.clamp(0.00001, 1.0),
                            sample_n: cnt,
                            miss_drop: 0.0,
                            miss_eff_n: 0,
                        },
                    );
                }
            }
            arch.item_stats = new_items;

            let mut new_augs = BTreeMap::new();
            if let Some(am) = arch_aug_c.get(&arch.id) {
                for (aug, &cnt) in am {
                    if cnt == 0 {
                        continue;
                    }
                    let pct = round1_f32((100.0 * cnt as f64 / ca_f).clamp(0.1, 100.0));
                    new_augs.insert(aug.clone(), pct);
                }
            }
            arch.aug_stats = new_augs;

            let mut new_souvs = BTreeMap::new();
            if let Some(sm) = arch_souv_c.get(&arch.id) {
                for (s, &cnt) in sm {
                    if cnt == 0 {
                        continue;
                    }
                    let pct = round1_f32((100.0 * cnt as f64 / ca_f).clamp(0.1, 100.0));
                    new_souvs.insert(s.clone(), pct);
                }
            }
            arch.souv_stats = new_souvs;

            if let Some(sk_map) = arch_skill10_c.get(&arch.id) {
                if let Some((best_seq, _)) = sk_map.iter().max_by(|a, b| {
                    a.1.cmp(b.1).then_with(|| b.0.cmp(a.0))
                }) {
                    arch.skill_order = best_seq.clone();
                }
            }

            // Conditional opening souvenirs: `share >= 55% && C >= 10` (excluding neutral souvenirs)
            arch.opening_souvenirs.clear();
            arch.opening_souvenir_share.clear();
            arch.opening_souvenir_n.clear();
            if let (Some(adp), Some(hdp)) = (arch_dp_c.get(&arch.id), h_dp_map) {
                let mut qualified: Vec<(String, u32, f32)> = Vec::new();
                for (dp, &cnt) in adp {
                    if neutral_set.contains(dp.as_str()) {
                        continue;
                    }
                    let tot_h_dp = hdp.get(dp).copied().unwrap_or(cnt).max(1);
                    let share = round1_f32((100.0 * cnt as f64 / tot_h_dp as f64).min(100.0));
                    arch.opening_souvenir_share.insert(dp.clone(), share);
                    arch.opening_souvenir_n.insert(dp.clone(), cnt);
                    if cnt >= 10 && share >= 55.0 {
                        qualified.push((dp.clone(), cnt, share));
                    }
                }
                qualified.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                arch.opening_souvenirs = qualified.into_iter().map(|(s, _, _)| s).collect();
            }
        }
    }

    // Sort 31 heroes by `(clear_count DESC, npc ASC)`
    md.heroes
        .sort_by(|a, b| b.clear_count.cmp(&a.clear_count).then_with(|| a.npc.cmp(&b.npc)));

    let mut neutral_archs_updated = 0usize;
    for narch in &mut md.neutral_archetypes {
        let ns = narch.souvenir_short.as_str();
        let cn = neut_c.get(ns).copied().unwrap_or(0);
        narch.clear_share = round1_f32(100.0 * cn as f64 / p_clear_f);
        if cn == 0 {
            continue;
        }
        neutral_archs_updated += 1;
        let cn_f = cn as f64;

        narch.hero_clear_shares.clear();
        narch.hero_clear_counts.clear();
        if let Some(hm) = neut_hero_c.get(ns) {
            for (h_npc, &cnt) in hm {
                let ch = hero_c.get(h_npc).copied().unwrap_or(cnt).max(1);
                let sh = round1_f32((100.0 * cnt as f64 / ch as f64).min(100.0));
                narch.hero_clear_counts.insert(h_npc.clone(), cnt);
                narch.hero_clear_shares.insert(h_npc.clone(), sh);
            }
        }

        let mut new_items = BTreeMap::new();
        if let Some(im) = neut_item_c.get(ns) {
            for (iid, &cnt) in im {
                if cnt == 0 {
                    continue;
                }
                let pr = ((cnt as f64 / cn_f) * 100_000.0).round() as f32 / 100_000.0;
                new_items.insert(
                    iid.clone(),
                    ArchItemStat {
                        pick_rate: pr.clamp(0.00001, 1.0),
                        sample_n: cnt,
                        miss_drop: 0.0,
                        miss_eff_n: 0,
                    },
                );
            }
        }
        narch.item_stats = new_items;

        let mut new_augs = BTreeMap::new();
        if let Some(am) = neut_aug_c.get(ns) {
            for (aug, &cnt) in am {
                if cnt == 0 {
                    continue;
                }
                let pct = round1_f32((100.0 * cnt as f64 / cn_f).clamp(0.1, 100.0));
                new_augs.insert(aug.clone(), pct);
            }
        }
        narch.aug_stats = new_augs;

        let mut new_souvs = BTreeMap::new();
        if let Some(sm) = neut_souv_c.get(ns) {
            for (s, &cnt) in sm {
                if cnt == 0 {
                    continue;
                }
                let pct = round1_f32((100.0 * cnt as f64 / cn_f).clamp(0.1, 100.0));
                new_souvs.insert(s.clone(), pct);
            }
        }
        narch.souv_stats = new_souvs;
    }

    Ok(LeanClearedSummary {
        cleared_matches,
        cleared_players,
        heroes_updated,
        hero_archs_updated,
        neutral_archs_updated,
    })
}

fn load_local_lean_forming_records(
    lean_path: &Path,
    classifier: &HeroArchClassifier,
) -> Result<Vec<FormingRecord>, String> {
    let file = fs::File::open(lean_path)
        .map_err(|e| format!("open local lean {}: {e}", lean_path.display()))?;
    let reader = BufReader::new(GzDecoder::new(file));
    let mut records = Vec::new();

    for (line_idx, line_res) in reader.lines().enumerate() {
        let line = line_res
            .map_err(|e| format!("read {} line {}: {e}", lean_path.display(), line_idx + 1))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let m: LeanMatchRow = serde_json::from_str(trimmed)
            .map_err(|e| format!("parse {} line {}: {e}", lean_path.display(), line_idx + 1))?;
        if m.d < 5 {
            continue;
        }
        let win = m.w == 1;
        for p in m.p {
            let mut fi_dedup: Vec<String> = Vec::with_capacity(p.fi.len());
            for raw_it in &p.fi {
                let cid = canonical_item_id(raw_it);
                if !cid.is_empty() && !fi_dedup.iter().any(|x| x == cid) {
                    fi_dedup.push(cid.to_string());
                }
            }
            if fi_dedup.len() < 5 {
                continue;
            }
            let fi_refs: Vec<&str> = fi_dedup.iter().map(|s| s.as_str()).collect();
            let aug_refs: Vec<&str> = p
                .a
                .keys()
                .map(|k| k.trim_start_matches(AUG_PREFIX))
                .collect();
            let hero_arch_id = classifier.classify(&p.h, &fi_refs, &aug_refs);

            let mut neutral_relics = Vec::new();
            for (short, _) in NEUTRAL_ARCHS {
                let has_in_s = p
                    .s
                    .iter()
                    .any(|s| s.trim_start_matches(REL_PREFIX) == short);
                let has_in_dp = p
                    .dp
                    .as_deref()
                    .is_some_and(|dp| dp.trim_start_matches(REL_PREFIX) == short);
                if has_in_s || has_in_dp {
                    neutral_relics.push(short.to_string());
                }
            }

            records.push(FormingRecord {
                hero_npc: p.h,
                win,
                nw: p.nw,
                final_items: fi_dedup,
                hero_arch_id,
                is_agha_run: false,
                neutral_relics,
            });
        }
    }

    Ok(records)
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
/// Returns `(raw_drop, U_eff, prior_applied)`.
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

/// Shared counterfactual `Kit-LOO` & `miss_drop` baker for both `--local-lean` and `--live`.
/// Zero single-item hardcoding; strictly follows DIVERGE_DESIGN.md §1.1–§1.2.
fn compute_counterfactual_miss_drops(
    md: &mut MidwayData,
    records: &[FormingRecord],
) -> CounterfactualReport {
    let mut interner = ItemInterner::new();

    // Intern all items referenced in md kits and item_stats so lookups always resolve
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
    }

    // Group forming records (`|fi_p| >= 5`) by hero for 3-tertile hero `nw` bucketing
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
                    neutral_domains
                        .entry(nr.clone())
                        .or_default()
                        .push(InternedFormingRec {
                            win: rec.win,
                            bucket: rec.bucket,
                            items: rec.items.clone(),
                            arch_id: None,
                        });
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

    let mut report = CounterfactualReport {
        forming_rows,
        ..Default::default()
    };

    // 1) Hero regular build archetypes & Aghanim archetypes
    for hero in &mut md.heroes {
        let (reg_domain, reg_mean_wr) = hero_domains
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
                        .filter_map(|id| interner.get(id))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();

            let mut d_arch_cache: HashMap<String, f64> = HashMap::new();
            let arch_id = arch.id.clone();

            for (item_id, st) in &mut arch.item_stats {
                let x_id = interner.get(item_id).unwrap_or(u16::MAX);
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
                d_arch_cache.insert(item_id.clone(), d_arch);
                report.hero_item_stats_updated += 1;
            }

            for kit in &mut arch.kits {
                let mut kit_ids = [u16::MAX; 6];
                for (idx, id) in kit.items.iter().enumerate() {
                    kit_ids[idx] = interner.get(id).unwrap_or(u16::MAX);
                }
                let mut slot_drops = Vec::with_capacity(6);
                for (idx, item_id) in kit.items.iter().enumerate() {
                    let x_id = kit_ids[idx];
                    let d_arch = if let Some(&cached) = d_arch_cache.get(item_id) {
                        cached
                    } else {
                        let (raw_a, u_a, pu) = if x_id != u16::MAX && !reg_domain.is_empty() {
                            eval_arch_drop(
                                reg_domain,
                                reg_mean_wr,
                                Some(&arch_id),
                                x_id,
                                &top_kit_ids,
                            )
                        } else {
                            (0.0, 0.0, false)
                        };
                        if pu {
                            report.extreme_prior_triggers += 1;
                        }
                        let mu0 = compute_mu0(None);
                        let val = shrink_d_arch(u_a, raw_a, mu0);
                        d_arch_cache.insert(item_id.clone(), val);
                        val
                    };

                    let (raw_kit, u_kit, prior_used) = if x_id != u16::MAX && !reg_domain.is_empty()
                    {
                        eval_kit_loo_drop(reg_domain, reg_mean_wr, x_id, &kit_ids)
                    } else {
                        (0.0, 0.0, false)
                    };
                    if prior_used {
                        report.extreme_prior_triggers += 1;
                    }
                    let d_kit = shrink_d_kit(u_kit, raw_kit, d_arch);
                    slot_drops.push(round_drop(d_kit));
                }
                kit.slot_miss_drop = slot_drops;
                report.hero_kits_updated += 1;
            }
        }

        if let Some(agha) = &mut hero.aghanim_archetype {
            let (agha_domain, agha_mean_wr) = hero_agha_domains
                .get(&hero.npc)
                .map(|(v, m)| (v.as_slice(), *m))
                .unwrap_or((&[], 0.5));
            let top_kit_ids: Vec<u16> = agha
                .kits
                .first()
                .map(|k| {
                    k.items
                        .iter()
                        .filter_map(|id| interner.get(id))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let mut d_arch_cache: HashMap<String, f64> = HashMap::new();

            for (item_id, st) in &mut agha.item_stats {
                let x_id = interner.get(item_id).unwrap_or(u16::MAX);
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
                d_arch_cache.insert(item_id.clone(), d_arch);
            }

            for kit in &mut agha.kits {
                let mut kit_ids = [u16::MAX; 6];
                for (idx, id) in kit.items.iter().enumerate() {
                    kit_ids[idx] = interner.get(id).unwrap_or(u16::MAX);
                }
                let mut slot_drops = Vec::with_capacity(6);
                for (idx, item_id) in kit.items.iter().enumerate() {
                    let x_id = kit_ids[idx];
                    let d_arch = if let Some(&cached) = d_arch_cache.get(item_id) {
                        cached
                    } else {
                        let (raw_a, u_a, pu) = if x_id != u16::MAX && !agha_domain.is_empty() {
                            eval_arch_drop(
                                agha_domain,
                                agha_mean_wr,
                                Some("__agha__"),
                                x_id,
                                &top_kit_ids,
                            )
                        } else {
                            (0.0, 0.0, false)
                        };
                        if pu {
                            report.extreme_prior_triggers += 1;
                        }
                        let mu0 = compute_mu0(None);
                        let val = shrink_d_arch(u_a, raw_a, mu0);
                        d_arch_cache.insert(item_id.clone(), val);
                        val
                    };
                    let (raw_kit, u_kit, pu) = if x_id != u16::MAX && !agha_domain.is_empty() {
                        eval_kit_loo_drop(agha_domain, agha_mean_wr, x_id, &kit_ids)
                    } else {
                        (0.0, 0.0, false)
                    };
                    if pu {
                        report.extreme_prior_triggers += 1;
                    }
                    slot_drops.push(round_drop(shrink_d_kit(u_kit, raw_kit, d_arch)));
                }
                kit.slot_miss_drop = slot_drops;
                report.agha_kits_updated += 1;
            }
        }
    }

    // 2) Neutral souvenir archetypes
    for narch in &mut md.neutral_archetypes {
        let domain = neutral_domains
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
                    .filter_map(|id| interner.get(id))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut d_arch_cache: HashMap<String, f64> = HashMap::new();

        for (item_id, st) in &mut narch.item_stats {
            let x_id = interner.get(item_id).unwrap_or(u16::MAX);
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
            d_arch_cache.insert(item_id.clone(), d_arch);
            report.neutral_item_stats_updated += 1;
        }

        for kit in &mut narch.kits {
            let mut kit_ids = [u16::MAX; 6];
            for (idx, id) in kit.items.iter().enumerate() {
                kit_ids[idx] = interner.get(id).unwrap_or(u16::MAX);
            }
            let mut slot_drops = Vec::with_capacity(6);
            for (idx, item_id) in kit.items.iter().enumerate() {
                let x_id = kit_ids[idx];
                let d_arch = if let Some(&cached) = d_arch_cache.get(item_id) {
                    cached
                } else {
                    let (raw_a, u_a, pu) = if x_id != u16::MAX && !domain.is_empty() {
                        eval_arch_drop(domain, mean_wr, None, x_id, &top_kit_ids)
                    } else {
                        (0.0, 0.0, false)
                    };
                    if pu {
                        report.extreme_prior_triggers += 1;
                    }
                    let mu0 = compute_mu0(None);
                    let val = shrink_d_arch(u_a, raw_a, mu0);
                    d_arch_cache.insert(item_id.clone(), val);
                    val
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
            report.neutral_kits_updated += 1;
        }
    }

    report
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
         Forming-domain rows (d>=5 && |fi|>=5): {}\n\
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
    println!("\n=== Representative Top-Kit slot_miss_drop ===");
    let sample_heroes = [
        "npc_dota_hero_mirana",
        "npc_dota_hero_windrunner",
        "npc_dota_hero_muerta",
        "npc_dota_hero_snapfire",
        "npc_dota_hero_crystal_maiden",
        "npc_dota_hero_venomancer",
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
                            format!("{zh}:{:+.1}%", d * 100.0)
                        })
                        .collect();
                    println!("  {} | {:34} -> [{}]", h.zh, arch.id, pairs.join(", "));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbt::core::midway::data::{MidwayHero, NeutralBuildArchetype};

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
        }
    }

    #[test]
    fn test_mh_tertile_bucketing_and_overlap_weights() {
        // Kit has 6 generic items i0..i5:
        // - i1 is a true core item: in EVERY wealth tertile, having i1 gives +20pp WR.
        // - i5 is a win-more luxury item: only bought in high-wealth bucket (nw=30000),
        //   where WR is 80% BOTH with and without i5 (0pp within-bucket drop!).
        // Also tests overlap weight w_p = c_p - 2: high-overlap (c_p=5, w=3) dominates low-overlap (c_p=3, w=1).
        let kit = ["i0", "i1", "i2", "i3", "i4", "i5"];
        let mut md = make_minimal_md("npc_hero_a", "arch_a", kit);
        // Zero out mu0 priors so empirical MH drop is crystal clear
        for st in md.heroes[0].build_archetypes[0].item_stats.values_mut() {
            st.pick_rate = 0.0;
        }

        let mut recs = Vec::new();
        // Low wealth (nw=10000): base WR 30% without i1, 50% with i1; nobody buys i5
        for k in 0..40 {
            let win_with = k < 20; // 50%
            let win_without = k < 12; // 30%
            recs.push(make_rec("npc_hero_a", win_with, 10_000, &["i0", "i1", "i2", "i3", "i4", "alt_a"], Some("arch_a")));
            recs.push(make_rec("npc_hero_a", win_without, 10_000, &["i0", "i2", "i3", "i4", "alt_a", "alt_b"], Some("arch_a")));
        }
        // Mid wealth (nw=20000): base WR 50% without i1, 70% with i1; nobody buys i5
        for k in 0..40 {
            let win_with = k < 28; // 70%
            let win_without = k < 20; // 50%
            recs.push(make_rec("npc_hero_a", win_with, 20_000, &["i0", "i1", "i2", "i3", "i4", "alt_a"], Some("arch_a")));
            recs.push(make_rec("npc_hero_a", win_without, 20_000, &["i0", "i2", "i3", "i4", "alt_a", "alt_b"], Some("arch_a")));
        }
        // High wealth (nw=30000): rich games have high WR (~80%), i5 adds 0pp within bucket!
        for k in 0..40 {
            let win = k < 32; // 80% both with and without i5
            recs.push(make_rec("npc_hero_a", win, 30_000, &["i0", "i1", "i2", "i3", "i4", "i5"], Some("arch_a")));
            recs.push(make_rec("npc_hero_a", win, 30_000, &["i0", "i1", "i2", "i3", "i4", "alt_c"], Some("arch_a")));
        }

        compute_counterfactual_miss_drops(&mut md, &recs);
        let arch = &md.heroes[0].build_archetypes[0];
        let drops = &arch.kits[0].slot_miss_drop;
        assert_eq!(drops.len(), 6);

        // i1 has strong positive miss_drop (~+0.18..+0.20 after light shrinkage)
        assert!(
            drops[1] > 0.14,
            "core item i1 should have high miss_drop, got {}",
            drops[1]
        );
        // i5 is pure wealth-confounded luxury: stratified MH removes wealth bias -> ~0.0
        assert!(
            drops[5].abs() < 0.02,
            "wealth-confounded luxury item i5 should have ~0 miss_drop, got {}",
            drops[5]
        );

        // Direct test of overlap weighting w_p = c_p - 2:
        // Two observations in bucket 0 without x:
        // - c_p = 5 -> w_p = 3, win = 0.0
        // - c_p = 3 -> w_p = 1, win = 1.0
        // Weighted WR_- = (3*0 + 1*1)/(3+1) = 0.25 (not unweighted 0.50!).
        let dom = vec![
            InternedFormingRec { win: 1.0, bucket: 0, items: vec![0, 1, 2, 3, 4, 5], arch_id: None }, // has 0, c=5, w=3
            InternedFormingRec { win: 0.0, bucket: 0, items: vec![1, 2, 3, 4, 5, 9], arch_id: None }, // lacks 0, c=5, w=3
            InternedFormingRec { win: 1.0, bucket: 0, items: vec![1, 2, 3, 7, 8, 9], arch_id: None }, // lacks 0, c=3, w=1
        ];
        let (raw, u, prior) = eval_kit_loo_drop(&dom, 0.5, 0, &[0, 1, 2, 3, 4, 5]);
        assert!(!prior);
        // N+ = 3, W+ = 3 (WR+ = 1.0); N- = 4, W- = 1 (WR- = 0.25) -> raw = 0.75, u = 12/7
        assert!((raw - 0.75).abs() < 1e-9, "expected raw=0.75, got {raw}");
        assert!((u - 12.0 / 7.0).abs() < 1e-9, "expected u=12/7, got {u}");
    }

    #[test]
    fn test_extreme_value_prior_protection() {
        // N+ = 30 (WR+ = 0.80), N- = 0 (< 5), mean_WR(F_h) = 0.50 -> WR_{-0} = 0.45, N_{-0} = 5.
        let pos = [(8.0, 10.0), (8.0, 10.0), (8.0, 10.0)];
        let neg = [(0.0, 0.0), (0.0, 0.0), (0.0, 0.0)];
        let (raw, u, prior_applied) = mh_weighted_drop(pos, neg, 0.50);
        assert!(prior_applied, "extreme-value prior must trigger when N+>=20 && N-<5");
        let expected_raw = 0.80 - 0.45;
        let expected_u = (30.0 * 5.0) / 35.0;
        assert!((raw - expected_raw).abs() < 1e-9, "raw={raw}, expected={expected_raw}");
        assert!((u - expected_u).abs() < 1e-9, "u={u}, expected={expected_u}");

        // Below N+ = 20 threshold -> prior does NOT trigger -> u = 0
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
        // mu0 = (0.18 * 0.50).clamp(0.0, 0.14) = 0.09
        let mu0 = compute_mu0(Some(&st));
        assert!((mu0 - 0.09).abs() < 1e-9);

        // U_arch = 0 -> D_arch == mu0; U_kit = 0 -> D_kit == D_arch
        assert!((shrink_d_arch(0.0, 0.25, mu0) - mu0).abs() < 1e-9);
        assert!((shrink_d_kit(0.0, 0.30, mu0) - mu0).abs() < 1e-9);

        // Intermediate: U_arch = 24, raw_arch = 0.21 -> D_arch = (24*0.21 + 12*0.09)/36 = 0.17
        let d_arch = shrink_d_arch(24.0, 0.21, mu0);
        assert!((d_arch - 0.17).abs() < 1e-9);

        // U_kit = 16, raw_kit = 0.23 -> D_kit = (16*0.23 + 8*0.17)/24 = 0.21
        let d_kit = shrink_d_kit(16.0, 0.23, d_arch);
        assert!((d_kit - 0.21).abs() < 1e-9);

        // Clamping bounds: mu0 in [0.0, 0.14], D_arch/D_kit in [-0.5, 0.5]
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

        // No forming records & absent stat -> U_arch = 0, U_kit = 0, mu0 = 0.0 -> D_kit == 0.0
        compute_counterfactual_miss_drops(&mut md, &[]);
        let drops = &md.heroes[0].build_archetypes[0].kits[0].slot_miss_drop;
        assert_eq!(drops.len(), 6);
        assert!(
            drops[5].abs() < 1e-6,
            "missing arch stat must default mu0 to 0.0, got {}",
            drops[5]
        );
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
            souv_stats: BTreeMap::new(),
            visitor_stats: BTreeMap::new(),
            lto_stats: BTreeMap::new(),
            guide_zh: String::new(),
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
        assert!(
            n_drops[1] > 0.20,
            "neutral core item n1 should show strong drop, got {}",
            n_drops[1]
        );
        assert!(md.neutral_archetypes[0].item_stats["n1"].miss_eff_n > 0);
    }
}
