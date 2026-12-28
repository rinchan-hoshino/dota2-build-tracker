//! Pure-Rust Diff-5 `(Hero x Archetype)` streaming analyzer & `assets/midway_data.json` baker.
//!
//! Ground truth: `madonchik123/dc-build-brain` Release `dc-brain-rows` (`difficulty == 5` ONLY).
//! Supports two modes:
//! - Default (`bake-midway-n5 [--summary <path>]`): bakes `assets/midway_data.json` from a verified
//!   zero-error Diff-5 `summary.json` artifact (default `target/verify/n5_summary.json`).
//! - Live (`bake-midway-n5 --live [--out <summary.json>]`): streams all `dc-brain-rows` `.jsonl.gz`
//!   shards with 8 worker threads, builds the verified Diff-5 summary, and bakes `assets/midway_data.json`.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use flate2::read::GzDecoder;
use fulcrum::core::midway::data::{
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

/// Normalize archetype buckets & role classifications before Diff-5 streaming/baking:
/// 1) Split Lina into `lina_phys_fiery` (物理炽魂, Physical) and `lina_magic_fiery` (法核炽魂, Magic)
///    with clean prior seeds so pure-caster runs never pollute the physical Fiery Soul bucket.
/// 2) Fix misclassified role labels on existing single/multi archetypes so purity guards match reality.
fn prepare_archetype_buckets(md: &mut MidwayData) {
    let mk_stat = |pr: f32| ArchItemStat {
        pick_rate: pr,
        score: 55.0,
        eq_delta: 3.0,
        sample_n: 500,
    };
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
                for id in [
                    "item_hydras_breath",
                    "item_greater_crit",
                    "item_satanic",
                    "item_mjollnir",
                    "item_dc_ballista",
                    "item_moon_shard",
                    "item_butterfly",
                ] {
                    phys.item_stats.insert(id.to_string(), mk_stat(0.65));
                }
                for id in [
                    "item_octarine_core",
                    "item_bloodstone",
                    "item_dc_spell_prism",
                    "item_dc_quickening_charm",
                    "item_ethereal_blade",
                    "item_ultimate_scepter",
                ] {
                    phys.item_stats.remove(id);
                }
            }
            if !hero
                .build_archetypes
                .iter()
                .any(|a| a.id == "lina_magic_fiery")
            {
                let mut magic_items = BTreeMap::new();
                for id in [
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
                ] {
                    magic_items.insert(id.to_string(), mk_stat(0.65));
                }
                hero.build_archetypes.push(HeroBuildArchetype {
                    id: "lina_magic_fiery".to_string(),
                    name_zh: "法核炽魂".to_string(),
                    role_archetype: Archetype::Magic,
                    win_rate: 35.0,
                    sample_n: 0,
                    full6_mean_wr: 55.0,
                    full6_n: 0,
                    kits: Vec::new(),
                    transitions: Vec::new(),
                    item_timings: BTreeMap::new(),
                    opening_souvenirs: Vec::new(),
                    opening_souvenir_wr: BTreeMap::new(),
                    item_stats: magic_items,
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
    let mut live_fetch = false;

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
            "--live" => {
                live_fetch = true;
                i += 1;
            }
            other => return Err(format!("Unknown bake-midway-n5 arg: {other}")),
        }
    }

    let offers = OffersPool::load(repo_root)?;
    let data_path = repo_root.join("assets").join("midway_data.json");
    let before_bytes = fs::metadata(&data_path).map(|m| m.len()).unwrap_or(0);
    let raw_json =
        fs::read_to_string(&data_path).map_err(|e| format!("read {}: {e}", data_path.display()))?;
    let mut md: MidwayData =
        serde_json::from_str(&raw_json).map_err(|e| format!("parse midway_data.json: {e}"))?;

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
                    (a.id.clone(), a.win_rate, a.sample_n, top_kit, trans)
                })
                .collect();
            Some((h.zh.clone(), archs))
        })
        .collect();

    prepare_archetype_buckets(&mut md);

    let summary = if live_fetch {
        let s = run_live_diff5_stream(&md)?;
        if let Some(parent) = summary_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let s_json = serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?;
        fs::write(&summary_path, s_json)
            .map_err(|e| format!("write {}: {e}", summary_path.display()))?;
        println!("Wrote live Diff 5..=8 summary to {}", summary_path.display());
        s
    } else {
        let s_raw = fs::read_to_string(&summary_path)
            .map_err(|e| format!("read summary {}: {e}", summary_path.display()))?;
        serde_json::from_str::<SummaryFile>(&s_raw)
            .map_err(|e| format!("parse summary {}: {e}", summary_path.display()))?
    };

    let report = apply_diff5_to_midway_data(&mut md, &summary, &offers)?;
    md.augment_item_synergy = summary.augment_item_synergy.clone();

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

    md.schema_version = md.schema_version.max(3);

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
                    "    AFTER  {:24} wr={:5.1}% n={:5} | kit=[{}] | trans=[{}]",
                    a.id,
                    a.win_rate,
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
                    format!("{zh}(wr={:.1}%,d={:+.1}%,p={:.1}%,n={})", e.win_rate, e.wr_delta, e.pick_pct, e.sample_n)
                })
                .collect();
            let arcane = list
                .iter()
                .find(|e| e.item_id == "item_arcane_boots")
                .map(|e| format!("arcane(wr={:.1}%,d={:+.1}%,p={:.1}%,n={})", e.win_rate, e.wr_delta, e.pick_pct, e.sample_n))
                .unwrap_or_else(|| "arcane=none".to_string());
            println!("  {key}: {} | {arcane}", top.join(", "));
        }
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
    let f6n = sa.six_slot_n;
    let f6wr = sa.six_slot_wr;
    let min_n = 15u32.max(((f6n as f64) * 0.02).ceil() as u32);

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
            win_rate: (b.cluster_wr as f32 * 10.0).round() / 10.0,
            wr_delta: ((b.cluster_wr - f6wr) as f32 * 10.0).round() / 10.0,
            pick_pct: (b.share_pct as f32 * 10.0).round() / 10.0,
            sample_n: b.cluster_n,
            flex_items,
        })
    };

    let mut passed: Vec<ArchKit> = sa
        .builds_6slot
        .iter()
        .filter(|b| {
            b.cluster_n >= min_n
                && b.cluster_wr >= f6wr - 2.0
                && kit_is_role_pure(&sa.role, &b.canonical_items)
        })
        .filter_map(convert)
        .collect();

    let mut used_fallback = false;
    if passed.is_empty() {
        let mut fb: Vec<ArchKit> = sa
            .builds_6slot
            .iter()
            .filter(|b| b.cluster_n >= 10 && kit_is_role_pure(&sa.role, &b.canonical_items))
            .filter_map(convert)
            .collect();
        if fb.is_empty() {
            fb = sa
                .builds_6slot
                .iter()
                .filter(|b| kit_is_role_pure(&sa.role, &b.canonical_items))
                .filter_map(convert)
                .collect();
        }
        if fb.is_empty() {
            fb = sa.builds_6slot.iter().filter_map(convert).collect();
        }
        fb.sort_by(|a, b| {
            b.win_rate
                .partial_cmp(&a.win_rate)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.sample_n.cmp(&a.sample_n))
        });
        if let Some(best) = fb.into_iter().next() {
            passed.push(best);
            used_fallback = true;
        }
    }

    passed.sort_by(|a, b| {
        b.win_rate
            .partial_cmp(&a.win_rate)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.sample_n.cmp(&a.sample_n))
    });
    passed.truncate(8);
    (passed, used_fallback)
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
        // First update Diff-5 stats from summary.json on every archetype
        for arch in &mut hero.build_archetypes {
            if let Some(sa) = summary.archetypes.get(&arch.id) {
                arch.win_rate = (sa.wr as f32 * 10.0).round() / 10.0;
                arch.sample_n = sa.n;
                arch.full6_mean_wr = (sa.six_slot_wr as f32 * 10.0).round() / 10.0;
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

                // Update opening skill order from top Diff-5 winning 3-skill opening while keeping tail
                if let Some(best_sk) = sa.skill3.iter().filter(|s| s.n >= 30).max_by(|a, b| {
                    a.wr.partial_cmp(&b.wr)
                        .unwrap_or(std::cmp::Ordering::Equal)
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

        // Compute Diff-5 hero baseline WR (sample-weighted across hero's archetypes)
        let tot_n: u64 = hero.build_archetypes.iter().map(|a| a.sample_n as u64).sum();
        let hero_base_wr: f32 = if tot_n > 0 {
            (hero
                .build_archetypes
                .iter()
                .map(|a| a.win_rate as f64 * a.sample_n as f64)
                .sum::<f64>()
                / tot_n as f64) as f32
        } else {
            36.8
        };

        // Sort descending by Diff-5 win_rate
        hero.build_archetypes.sort_by(|a, b| {
            b.win_rate
                .partial_cmp(&a.win_rate)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.sample_n.cmp(&a.sample_n))
        });

        // Apply Owner pruning rule (`2 隐藏`), calibrated for Diff 5..=8 weighted clear rates,
        // preserving hard invariant >= 1 highest-WR archetype
        let mut kept = Vec::new();
        for (idx, arch) in hero.build_archetypes.drain(..).enumerate() {
            let should_hide =
                arch.win_rate < 20.0 || (arch.win_rate < hero_base_wr - 12.0 && arch.win_rate < 26.0);
            if should_hide && idx > 0 {
                report.hidden_archs.push(HiddenArchInfo {
                    hero_npc: hero.npc.clone(),
                    arch_id: arch.id,
                    name_zh: arch.name_zh,
                    diff5_wr: arch.win_rate,
                    hero_base_wr,
                    sample_n: arch.sample_n,
                });
            } else {
                report.hero_kits += arch.kits.len();
                report.total_transitions += arch.transitions.len();
                kept.push(arch);
            }
        }
        if kept.is_empty() {
            return Err(format!("Hero {} ended up with 0 archetypes!", hero.npc));
        }
        report.hero_archs_kept += kept.len();
        let default_role = kept
            .first()
            .map(|a| a.role_archetype)
            .or_else(|| hero.archetypes.first().copied())
            .unwrap_or(fulcrum::core::midway::data::Archetype::Physical);
        let default_skills = kept
            .first()
            .map(|a| a.skill_order.clone())
            .unwrap_or_default();
        hero.build_archetypes = kept;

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
            if let Some(best_sk) = sa.skill3.iter().filter(|s| s.n >= 10).max_by(|a, b| {
                a.wr.partial_cmp(&b.wr)
                    .unwrap_or(std::cmp::Ordering::Equal)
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

            // Build concise, mechanism-grounded Chinese Aghanim guide from top kit's core non-boot items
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

            hero.aghanim_archetype = Some(HeroBuildArchetype {
                id: agha_id,
                name_zh: "阿哈利姆".to_string(),
                role_archetype: default_role,
                win_rate: (sa.wr as f32 * 10.0).round() / 10.0,
                sample_n: sa.n,
                full6_mean_wr: (sa.six_slot_wr as f32 * 10.0).round() / 10.0,
                full6_n: sa.six_slot_n,
                kits,
                transitions,
                item_timings,
                opening_souvenirs: Vec::new(),
                opening_souvenir_wr: BTreeMap::new(),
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
            narch.r0_win_rate = (sa.wr as f32 * 10.0).round() / 10.0;
            narch.sample_n = sa.n;
            narch.full6_mean_wr = (sa.six_slot_wr as f32 * 10.0).round() / 10.0;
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

fn run_live_diff5_stream(md: &MidwayData) -> Result<SummaryFile, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(120))
        .build();

    let item_ids_raw: HashMap<String, String> = agent
        .get(ITEM_IDS_URL)
        .set("User-Agent", "Fulcrum-xtask/0.2")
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
        .set("User-Agent", "Fulcrum-xtask/0.2")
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
    let hero_archs: HashMap<String, Vec<(String, String, String, HashMap<String, f64>, HashMap<String, f64>)>> = md
        .heroes
        .iter()
        .map(|h| {
            let v = h
                .build_archetypes
                .iter()
                .map(|a| {
                    let ipr = a
                        .item_stats
                        .iter()
                        .map(|(k, st)| (k.clone(), st.pick_rate as f64))
                        .collect();
                    let apr = a
                        .aug_stats
                        .iter()
                        .map(|(k, &v)| (k.clone(), (v as f64 / 15.0).clamp(-0.9, 2.0) + 1.0))
                        .collect();
                    (
                        a.id.clone(),
                        a.name_zh.clone(),
                        a.role_archetype.key().to_string(),
                        ipr,
                        apr,
                    )
                })
                .collect();
            (h.npc.clone(), v)
        })
        .collect();

    let queue = Arc::new(Mutex::new(VecDeque::from(assets)));
    let seen_matches = Arc::new(Mutex::new(HashSet::<String>::new()));
    let finished_set = Arc::new(finished_set);
    let valid_shop_items = Arc::new(valid_shop_items);
    let item_pool_affixes = Arc::new(item_pool_affixes);
    let hero_archs = Arc::new(hero_archs);
    let item_ids = Arc::new(item_ids);

    let mut handles = Vec::new();
    for _ in 0..WORKER_THREADS {
        let q = Arc::clone(&queue);
        let seen = Arc::clone(&seen_matches);
        let fin = Arc::clone(&finished_set);
        let vsi = Arc::clone(&valid_shop_items);
        let ipa = Arc::clone(&item_pool_affixes);
        let ha = Arc::clone(&hero_archs);
        let iids = Arc::clone(&item_ids);
        let ag = agent.clone();
        handles.push(thread::spawn(move || -> WorkerOut {
            let mut out = WorkerOut::default();
            loop {
                let asset = { q.lock().unwrap().pop_front() };
                let Some(asset) = asset else { break };
                let Ok(resp) = ag
                    .get(&asset.browser_download_url)
                    .set("User-Agent", "Fulcrum-xtask/0.2")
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

                        // Record real (item_id x augment_id) socket synergy on regular Diff 5..=8 runs
                        if !is_agha_run {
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
                                        .add_w(win, weight);
                                    out.aug_item_stats
                                        .entry((aug_short.to_string(), cid.to_string()))
                                        .or_default()
                                        .add_w(win, weight);
                                }
                            }
                        }

                        // Classify target archetypes (Diff 5..=8 regular/neutral vs Diff 6..=8 Aghanim route)
                        let mut target_archs = Vec::new();
                        if is_agha_run {
                            let hshort = p.hero.trim_start_matches("npc_dota_hero_");
                            if !hshort.is_empty() {
                                target_archs.push(format!("aghanim:{hshort}"));
                            }
                        } else {
                            if let Some(archs) = ha.get(&p.hero) {
                                if archs.len() == 1 {
                                    target_archs.push(archs[0].0.clone());
                                } else if !archs.is_empty() {
                                    let n_arch = archs.len() as f64;
                                    let has_phys_arch = archs.iter().any(|a| a.2 == "physical");
                                    let has_magic_arch = archs.iter().any(|a| a.2 == "magic");
                                    let all_have_augs = archs.iter().all(|a| !a.4.is_empty());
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
                                            if magic_cnt >= 2 && phys_cnt == 0 && a.2 == "physical" {
                                                continue;
                                            }
                                            if phys_cnt >= 2 && magic_cnt == 0 && a.2 == "magic" {
                                                continue;
                                            }
                                        }
                                        let mut sc = 0.0f64;
                                        if has_phys_arch && has_magic_arch {
                                            if magic_cnt > phys_cnt {
                                                if a.2 == "magic" {
                                                    sc += 4.0 * (magic_cnt - phys_cnt) as f64;
                                                } else if a.2 == "physical" {
                                                    sc -= 4.0 * (magic_cnt - phys_cnt) as f64;
                                                }
                                            } else if phys_cnt > magic_cnt {
                                                if a.2 == "physical" {
                                                    sc += 4.0 * (phys_cnt - magic_cnt) as f64;
                                                } else if a.2 == "magic" {
                                                    sc -= 4.0 * (phys_cnt - magic_cnt) as f64;
                                                }
                                            }
                                        }
                                        if all_have_augs {
                                            for &aug in &final_augs {
                                                let pa = a.4.get(aug).copied().unwrap_or(0.0);
                                                let avg = archs
                                                    .iter()
                                                    .map(|x| x.4.get(aug).copied().unwrap_or(0.0))
                                                    .sum::<f64>()
                                                    / n_arch;
                                                if avg > 0.005 {
                                                    sc += 2.5 * ((pa + 0.01) / (avg + 0.01)).ln();
                                                }
                                            }
                                        }
                                        for &it in &final_items {
                                            let pa = a.3.get(it).copied().unwrap_or(0.0);
                                            let avg = archs
                                                .iter()
                                                .map(|x| x.3.get(it).copied().unwrap_or(0.0))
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
                                    target_archs.push(archs[best].0.clone());
                                }
                            }
                            for (short, _) in NEUTRAL_ARCHS {
                                if final_relics.contains(&short) {
                                    target_archs.push(format!("neutral:{short}"));
                                }
                            }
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

    // Build compact empirical `(augment_short -> compatible items)` synergy table
    let mut augment_item_synergy: BTreeMap<String, Vec<AugmentItemSynergy>> = BTreeMap::new();
    let mut grouped_aug_items: BTreeMap<String, Vec<(String, WinStat)>> = BTreeMap::new();
    for ((aug_short, item_id), st) in merged_aug_items {
        if st.raw_total >= 30 {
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
        let base_wr = tot.wr();
        let mut list: Vec<AugmentItemSynergy> = entries
            .into_iter()
            .map(|(item_id, st)| {
                let wr = st.wr();
                let pick_pct = st.total_w as f64 * 100.0 / tot.total_w as f64;
                AugmentItemSynergy {
                    item_id,
                    win_rate: (wr as f32 * 10.0).round() / 10.0,
                    wr_delta: ((wr - base_wr) as f32 * 10.0).round() / 10.0,
                    pick_pct: (pick_pct as f32 * 100.0).round() / 100.0,
                    sample_n: st.raw_total as u32,
                }
            })
            .collect();
        // Sort by empirical synergy quality: win-rate delta weighted by adoption confidence
        list.sort_by(|a, b| {
            let sa = a.wr_delta + (a.pick_pct.min(10.0) * 0.4);
            let sb = b.wr_delta + (b.pick_pct.min(10.0) * 0.4);
            sb.partial_cmp(&sa)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.sample_n.cmp(&a.sample_n))
        });
        list.truncate(45);
        if !list.is_empty() {
            augment_item_synergy.insert(aug_short, list);
        }
    }

    Ok(SummaryFile {
        stream_stats,
        archetypes: out_archs,
        augment_item_synergy,
    })
}
